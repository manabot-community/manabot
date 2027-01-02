//! Match payments funded by independent taps.
//! A permanent can contribute its fixed bundle or one of its tap modes.
//! Concrete steps and receipts still use the engine.

use super::*;
use smallvec::SmallVec;

/// Pips in one demand; costs rarely name more than a few kinds of mana.
type Pips<'a> = SmallVec<[Pip<'a>; 8]>;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Unit {
    color: usize,
    restriction: Option<ManaRestriction>,
}

impl Unit {
    fn from_output(output: &Mana) -> Option<Self> {
        if output.total() != 1 {
            return None;
        }
        pooled_units(output)
            .next()
            .map(|(color, restriction, _)| Self {
                color,
                restriction: restriction.cloned(),
            })
    }
}

fn pooled_units(pool: &Mana) -> impl Iterator<Item = (usize, Option<&ManaRestriction>, u8)> {
    std::iter::once((None, &pool.mana))
        .chain(
            pool.classes()
                .iter()
                .map(|(class, amounts)| (class.restriction.as_ref(), amounts)),
        )
        .flat_map(|(restriction, amounts)| {
            amounts
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, count)| count > 0)
                .map(move |(color, count)| (color, restriction, count))
        })
}

/// Match only floating mana to a single concrete cost. A colored pip can
/// take its own color first without reducing the best hybrid match. Generic
/// pips can use any eligible units that remain after matching the hybrids.
pub(super) fn unfunded(cost: &ManaCost, pool: &Mana) -> ManaCost {
    if pool.has_nongeneric_mana() && cost.generic_requirement() != 0 {
        let mut pips = SmallVec::<[_; 12]>::new();
        let mut next = cost.clone();
        while let Some((colors, rest)) = next.pop_next_pip() {
            pips.push((colors, next.spent_generic(&rest), next.less(&rest)));
            next = rest;
        }
        let mut flow = Flow::new(&pips, |_| 1, 0);
        for (color, restriction, count) in pooled_units(pool) {
            flow.supply(u32::from(count), false, |(colors, generic, _)| {
                colors.contains(color) && cost.purpose.admits(restriction, *generic)
            });
        }
        flow.unpaid(pips.len() as u32);
        let mut remaining = next;
        for (_, _, pip) in flow.unfunded_pips() {
            remaining = remaining.plus(pip);
        }
        return remaining;
    }
    let mut available = [0_u32; 6];
    for (color, restriction, count) in pooled_units(pool) {
        if cost.purpose.admits(restriction, false) {
            available[color] += u32::from(count);
        }
    }
    let mut remaining = cost.clone();
    for (owed, amount) in remaining.cost.iter_mut().zip(&mut available) {
        let paid = u32::from(*owed).min(*amount);
        *owed -= paid as u8;
        *amount -= paid;
    }
    for (owed, amount) in remaining.phyrexian.iter_mut().zip(&mut available) {
        let paid = u32::from(*owed).min(*amount);
        *owed -= paid as u8;
        *amount -= paid;
    }
    let mut surplus = available.iter().sum::<u32>();
    if surplus != 0 && !cost.hybrid.is_empty() {
        let mut flow = Flow::new(&cost.hybrid, |_| 1, 0);
        for (color, amount) in available.into_iter().enumerate() {
            flow.supply(amount, false, |pair| {
                ManaTypeSet::hybrid(*pair).contains(color)
            });
        }
        let total = cost.hybrid.len() as u32;
        surplus -= total - flow.unpaid(total);
        remaining.hybrid = flow.unfunded_pips().copied().collect();
    }
    let generic = surplus.min(u32::from(remaining.generic()));
    surplus -= generic;
    remaining.phyrexian_any = remaining
        .phyrexian_any
        .saturating_sub(surplus.min(255) as u8);
    remaining.set_generic(remaining.generic() - generic as u8);
    remaining
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Units {
    ordinary: ManaTypeSet,
    restricted: Vec<Unit>,
}

impl Units {
    fn include_colors(&mut self, output: &Mana) {
        for (color, restriction, _) in pooled_units(output) {
            match restriction {
                None => self.ordinary.insert(ManaTypeSet::bit(color)),
                Some(_) => self.restricted.push(Unit {
                    color,
                    restriction: restriction.cloned(),
                }),
            }
        }
    }

    fn normalize(&mut self) {
        self.restricted.sort_unstable();
        self.restricted.dedup();
    }

    fn pays(&self, pip: &Pip<'_>) -> bool {
        (!self.ordinary.intersection(pip.colors).is_empty() && pip.purpose.allows_mana())
            || self
                .restricted
                .iter()
                .any(|unit| pip.accepts(unit.color, unit.restriction.as_ref()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct TapSupply {
    free: Units,
    life_delta: ManaTypeSet,
    graveyard: Units,
    convoke: ManaTypeSet,
    keyword: bool,
    waterbend: bool,
    /// An omitted tap can complete a payment the indexed subset cannot.
    incomplete: bool,
}

impl TapSupply {
    fn from_source<'a>(
        source: &ManaSource,
        abilities: impl Iterator<Item = &'a ManaActivation> + Clone,
        include_life: bool,
        payment_pool: Option<&mut Cow<'_, Mana>>,
    ) -> Self {
        let mut supply = Self {
            convoke: source.convoke_colors,
            keyword: source.keyword,
            waterbend: source.waterbend,
            ..Self::default()
        };
        let abilities = abilities.filter(|ability| ability.tap_source);
        let proving_payment = payment_pool.is_some();
        if let Some(fixed) = &source.fixed {
            match (fixed.total(), payment_pool) {
                (1, _) => supply.free.include_colors(fixed),
                // Committing the bundle gives up every other use of this tap.
                (2.., Some(pool)) => {
                    pool.to_mut().add(fixed);
                    return Self {
                        incomplete: source.waterbend
                            || source.keyword
                            || !source.convoke_colors.is_empty()
                            || abilities.clone().next().is_some(),
                        ..Self::default()
                    };
                }
                _ => supply.incomplete = true,
            }
        }
        let mut filters = false;
        for ability in abilities.clone() {
            if !fixed_fee_tap(ability) {
                supply.incomplete = true;
                continue;
            }
            let single_unit = ability.outputs.iter().all(|out| out.total() == 1);
            supply.incomplete |= !single_unit;
            if ability.life_delta != 0 || ability.facts.life {
                if include_life
                    && single_unit
                    && ability.cost.mana_value == 0
                    && ability.graveyard_exile == 0
                {
                    for output in ability.outputs.iter() {
                        for (color, restriction, _) in pooled_units(output) {
                            if restriction.is_some() {
                                supply.incomplete = true;
                            } else {
                                supply.life_delta.insert(ManaTypeSet::bit(color));
                            }
                        }
                    }
                } else {
                    supply.incomplete = true;
                }
            } else if ability.graveyard_exile != 0 {
                if ability.graveyard_exile == 1 && ability.cost.mana_value == 0 && single_unit {
                    for output in ability.outputs.iter() {
                        supply.graveyard.include_colors(output);
                    }
                } else {
                    supply.incomplete = true;
                }
            } else if ability.cost.mana_value > 0 {
                filters = true;
            } else if single_unit || proving_payment {
                // One unit of any free mode suffices for a proof. An ordered
                // witness can only use modes it can execute as single units.
                for output in ability.outputs.iter() {
                    supply.free.include_colors(output);
                }
            }
        }
        supply.free.normalize();
        supply.graveyard.normalize();
        supply.incomplete |= filters && !supply.life_delta.is_empty();
        if filters && !supply.incomplete {
            // Taking the free alternative leaves the fee unspent and offers
            // the same unit from the same tap, without a later output stage.
            supply.incomplete = abilities.filter(|a| a.cost.mana_value > 0).any(|a| {
                a.outputs.iter().any(|output| {
                    let unit = Unit::from_output(output).unwrap();
                    !supply.free.ordinary.contains(unit.color)
                        && supply.free.restricted.binary_search(&unit).is_err()
                })
            });
        }
        supply
    }

    fn pays(&self, pip: &Pip<'_>, uses_life: bool) -> bool {
        (match pip.help {
            Taps::None => false,
            Taps::Convoke => !self.convoke.intersection(pip.colors).is_empty(),
            Taps::Keyword => self.keyword,
            Taps::Any => self.waterbend,
        }) || self.free.pays(pip)
            || (!uses_life
                && !self.life_delta.intersection(pip.colors).is_empty()
                && pip.purpose.allows_mana())
    }
}

fn pays_with(output: &Mana, pip: &Pip<'_>) -> bool {
    pooled_units(output).any(|(color, restriction, _)| pip.accepts(color, restriction))
}

/// An independent tap whose other costs are fixed amounts of mana and graveyard cards.
/// The caller must check life changes against the demand.
pub(super) fn fixed_fee_tap(ability: &ManaActivation) -> bool {
    !ability.facts.chooses_graveyard() && ability.tap_source
        && ability.chosen.is_none()
        && !ability.limited
        // A counter tap already survived counter and source reservations.
        // Its departure consumes nothing another tap could use.
        && (ability.facts.counter_tap || (ability.source_departure.is_none()
            && ability.counter_cost.is_none() && !ability.facts.sacrifices))
        && ability.life_cost == 0
        && !ability.facts.counters
        && !ability.facts.funded_tap_cost
        && !ability.facts.exhaust_closes_reuse
        && !ability.facts.unverified_suffix
        && ability.cost.monocolored_hybrid.is_none()
        && !ability.outputs.is_empty()
}

fn fixed_fee_unit_tap(ability: &ManaActivation) -> bool {
    fixed_fee_tap(ability)
        && ability.life_delta == 0
        && !ability.facts.life
        && ability.outputs.iter().all(|output| output.total() == 1)
}

/// A non-tapping ability whose mana is bounded by a shared set of chosen taps.
fn counted_unit_cost(ability: &ManaActivation) -> Option<&ChosenObjects> {
    let cost = ability.chosen.as_ref()?;
    (cost.how == How::Tapped
        && cost.remaining > 0
        && ability.cost.mana_value == 0
        && ability.source_departure.is_none()
        && ability.life_cost == 0
        && ability.life_delta == 0
        && !ability.facts.chooses_graveyard()
        && ability.graveyard_exile == 0
        && !ability.facts.life
        && !ability.facts.unverified_suffix
        && ability.outputs.iter().all(|out| out.total() == 1))
    .then_some(cost)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CountedMana {
    capacity: u32,
    units: Units,
}

/// Totals and identity-to-class lookup for one source projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SupplyIndex {
    classes: Vec<(TapSupply, u32)>,
    has_life_supply: bool,
    has_graveyard_supply: bool,
    incomplete_non_taps: bool,
    counted_mana: CountedMana,
    /// Untapped sources and their class, sorted by permanent.
    untapped: Vec<(PermanentId, usize)>,
}

/// Classes found linearly on small boards; hashed once a board has many.
enum Groups {
    Few(Vec<(TapSupply, u32)>),
    Many(FastHashMap<TapSupply, (usize, u32)>),
}

impl Groups {
    const FEW: usize = 16;

    fn add(&mut self, supply: TapSupply) -> usize {
        match self {
            Self::Few(classes) => {
                if let Some(class) = classes.iter().position(|(known, _)| *known == supply) {
                    classes[class].1 += 1;
                    return class;
                }
                if classes.len() < Self::FEW {
                    classes.push((supply, 1));
                    return classes.len() - 1;
                }
                let mut many: FastHashMap<_, _> = std::mem::take(classes)
                    .into_iter()
                    .enumerate()
                    .map(|(class, (known, count))| (known, (class, count)))
                    .collect();
                let class = many.len();
                many.insert(supply, (class, 1));
                *self = Self::Many(many);
                class
            }
            Self::Many(groups) => {
                let next = groups.len();
                let (class, count) = groups.entry(supply).or_insert((next, 0));
                *count += 1;
                *class
            }
        }
    }

    fn into_classes(self) -> Vec<(TapSupply, u32)> {
        match self {
            Self::Few(classes) => classes,
            Self::Many(groups) => {
                let mut classes: Vec<_> = (0..groups.len())
                    .map(|_| (TapSupply::default(), 0))
                    .collect();
                for (supply, (class, count)) in groups {
                    classes[class] = (supply, count);
                }
                classes
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct CountedTaps<'a> {
    pub(super) candidates: &'a [PermanentId],
    pub(super) count: usize,
    pub(super) selected: Option<PermanentId>,
}

/// CR 605.3b. Each activation spends one tap and, for an exile mode,
/// one card. Put the shared capacity before or after the tap classes.
enum ExileCapacity {
    Disabled,
    Before { budget: usize },
    After { input: usize, output: usize },
}

impl ExileCapacity {
    fn supply(
        &self,
        flow: &mut Flow<'_, Pip<'_>>,
        tap: &TapSupply,
        uses_life: bool,
        count: u32,
        counted: bool,
    ) -> Option<usize> {
        if count == 0 {
            return None;
        }
        match *self {
            Self::Disabled => flow.supply(count, counted, |pip| tap.pays(pip, uses_life)),
            _ if !flow.pips.iter().any(|pip| tap.graveyard.pays(pip)) => {
                flow.supply(count, counted, |pip| tap.pays(pip, uses_life))
            }
            Self::Before { budget } => {
                flow.supply_from(budget, count, false, |pip| tap.graveyard.pays(pip))
            }
            Self::After { input, .. } => {
                let node = flow
                    .supply(count, counted, |pip| tap.pays(pip, uses_life))
                    .unwrap_or_else(|| {
                        let node = flow.node();
                        flow.connect(Flow::<Pip>::SOURCE, node, count);
                        node
                    });
                flow.connect(node, input, count);
                Some(node)
            }
        }
    }
}

impl SupplyIndex {
    fn exile_capacity(
        &self,
        flow: &mut Flow<'_, Pip<'_>>,
        capacity: u32,
        uses_life: bool,
        available: impl Fn(usize, u32) -> (u32, u32),
    ) -> Option<ExileCapacity> {
        if !self.has_graveyard_supply || capacity == 0 {
            return Some(ExileCapacity::Disabled);
        }
        let mut profile: Option<&Units> = None;
        let mut distinct = false;
        let mut mixed = false;
        for (i, (tap, count)) in self.classes.iter().enumerate() {
            let (count, eligible) = available(i, *count);
            if count == 0 || !flow.pips.iter().any(|pip| tap.graveyard.pays(pip)) {
                continue;
            }
            mixed |= eligible > 0 || flow.pips.iter().any(|pip| tap.pays(pip, uses_life));
            let first = *profile.get_or_insert(&tap.graveyard);
            distinct |= flow
                .pips
                .iter()
                .any(|pip| first.pays(pip) != tap.graveyard.pays(pip));
        }
        if !mixed {
            // Disjoint taps retain their own colors and spending permissions.
            let budget = flow.node();
            flow.connect(Flow::<Pip>::SOURCE, budget, capacity);
            return Some(ExileCapacity::Before { budget });
        }
        // Convoke or a free mode shares the tap with exile. Merging the
        // exile edges after the tap is exact only for identical destinations.
        if distinct {
            return None;
        }
        let profile = profile?;
        let input = flow.node();
        let output = flow.supply_from(input, capacity, false, |pip| profile.pays(pip))?;
        Some(ExileCapacity::After { input, output })
    }

    pub(super) fn all(sources: &[ManaSource]) -> Self {
        Self::projected(
            sources
                .iter()
                .map(|source| (source, true, source.abilities.iter())),
        )
    }

    pub(super) fn projected<'a, A>(sources: impl Iterator<Item = (&'a ManaSource, bool, A)>) -> Self
    where
        A: Iterator<Item = &'a ManaActivation> + Clone,
    {
        Self::build(sources, None, true)
    }

    /// This projection has no reserved or counted tap candidates. Fold fixed
    /// bundles into its pool only after the mutating taps have been excluded.
    pub(super) fn projected_payable<'a, A>(
        sources: impl Iterator<Item = (&'a ManaSource, bool, A)>,
        pool: &Mana,
        demand: &Demand<'_>,
    ) -> Option<bool>
    where
        A: Iterator<Item = &'a ManaActivation> + Clone,
    {
        let mut pool = Cow::Borrowed(pool);
        let index = Self::build(sources, Some(&mut pool), true);
        index.payable(&pool, demand, [None; 3], None)
    }

    fn build<'a, A>(
        sources: impl Iterator<Item = (&'a ManaSource, bool, A)>,
        mut payment_pool: Option<&mut Cow<'_, Mana>>,
        include_life: bool,
    ) -> Self
    where
        A: Iterator<Item = &'a ManaActivation> + Clone,
    {
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::supply_index();
        let mut groups = Groups::Few(Vec::new());
        let mut untapped = Vec::new();
        let mut has_life_supply = false;
        let mut incomplete_non_taps = false;
        let mut candidates = FastHashSet::default();
        let mut cheapest = usize::MAX;
        let mut units = Units::default();
        for (source, keep_tap, abilities) in sources {
            for ability in abilities.clone().filter(|ability| !ability.tap_source) {
                if let Some(cost) = counted_unit_cost(ability) {
                    candidates.extend(cost.candidates.iter().copied());
                    cheapest = cheapest.min(cost.remaining);
                    for output in ability.outputs.iter() {
                        units.include_colors(output);
                    }
                } else {
                    incomplete_non_taps = true;
                }
            }
            if !keep_tap || !source.untapped {
                continue;
            }
            let supply = TapSupply::from_source(
                source,
                abilities,
                include_life,
                payment_pool.as_deref_mut(),
            );
            has_life_supply |= !supply.life_delta.is_empty();
            untapped.push((source.permanent, groups.add(supply)));
        }
        let classes = groups.into_classes();
        untapped.sort_by_key(|&(id, _)| id);
        // Every counted activation consumes at least the cheapest number of
        // distinct taps. Allow any output from any of those activations and
        // ignore competition with ordinary taps: this can only add supply.
        let capacity = candidates
            .iter()
            .filter(|&&id| untapped.binary_search_by_key(&id, |&(id, _)| id).is_ok())
            .count()
            / cheapest;
        units.normalize();
        Self {
            has_life_supply,
            has_graveyard_supply: classes.iter().any(|(s, _)| s.graveyard != Units::default()),
            classes,
            incomplete_non_taps,
            counted_mana: CountedMana {
                capacity: u32::try_from(capacity).unwrap_or(u32::MAX),
                units,
            },
            untapped,
        }
    }

    /// Unallocated units of a single mana combination share a color domain.
    /// They have no permanent identity and cannot be tapped for another cost.
    pub(super) fn add_split(&mut self, choices: &[Mana], remaining: u8) {
        let mut supply = TapSupply::default();
        for choice in choices {
            supply.free.include_colors(choice);
        }
        supply.free.normalize();
        self.classes.push((supply, u32::from(remaining)));
    }

    /// Remove one independent tap. Rebuild lazily if removing the first
    /// representative moves its class behind the next class in source order.
    pub(super) fn without_tap(&mut self, sources: &[ManaSource], permanent: PermanentId) -> bool {
        debug_assert_eq!(self.counted_mana.capacity, 0);
        let Ok(slot) = self
            .untapped
            .binary_search_by_key(&permanent, |&(id, _)| id)
        else {
            return false;
        };
        let (_, class) = self.untapped.remove(slot);
        self.classes[class].1 -= 1;
        if self.classes[class].1 == 0 {
            let (removed, _) = self.classes.remove(class);
            if !removed.life_delta.is_empty() {
                self.has_life_supply = self.classes.iter().any(|(s, _)| !s.life_delta.is_empty());
            }
            for (_, other) in &mut self.untapped {
                if *other > class {
                    *other -= 1;
                }
            }
            self.has_graveyard_supply = self
                .classes
                .iter()
                .any(|(s, _)| s.graveyard != Units::default());
        } else if class + 1 < self.classes.len() {
            for source in sources.iter().filter(|s| s.untapped) {
                match self.class_of(source.permanent) {
                    Some(i) if i == class => return true,
                    Some(i) if i == class + 1 => return false,
                    _ => {}
                }
            }
        }
        true
    }

    fn class_of(&self, id: PermanentId) -> Option<usize> {
        // The stable sort preserves projection order for repeated permanents.
        let end = self
            .untapped
            .partition_point(|&(permanent, _)| permanent <= id);
        let &(permanent, class) = self.untapped[..end].last()?;
        (permanent == id).then_some(class)
    }

    /// Reserved taps add no supply, indexed or otherwise. Abilities that
    /// do not consume their own tap might still be usable.
    pub(super) fn payable(
        &self,
        pool: &Mana,
        demand: &Demand<'_>,
        excluded: [Option<PermanentId>; 3],
        counted: Option<CountedTaps<'_>>,
    ) -> Option<bool> {
        if counted.is_none() && excluded == [None; 3] {
            return self.covers(pool, demand, [None; 4], &[], 0);
        }
        let excluded =
            std::array::from_fn(|i| excluded[i].filter(|id| !excluded[..i].contains(&Some(*id))));
        let mut eligible = Vec::new();
        let mut remaining_taps = 0;
        let mut pinned = None;
        if let Some(counted) = counted {
            let mut remaining = counted.count;
            if let Some(id) = counted.selected {
                if remaining == 0
                    || excluded.contains(&Some(id))
                    || !counted.candidates.contains(&id)
                {
                    return Some(false);
                }
                let Some(class) = self.class_of(id) else {
                    return Some(false);
                };
                remaining -= 1;
                pinned = Some(class);
            }
            if remaining > 0 {
                eligible = self.eligible_counts(counted.candidates, excluded);
                let available = eligible.iter().map(|&count| count as usize).sum::<usize>();
                if available < counted.count {
                    return Some(false);
                }
                remaining_taps = u32::try_from(remaining).ok()?;
            }
        }
        let [first, second, third] = excluded.map(|id| id.and_then(|id| self.class_of(id)));
        self.covers(
            pool,
            demand,
            [first, second, third, pinned],
            &eligible,
            remaining_taps,
        )
    }

    /// `payable` for a demand with no mana and no life: only the counted
    /// taps matter. Walks `candidates` lazily and stops once enough are
    /// eligible and any selected tap has been seen.
    pub(super) fn counted_taps_suffice(
        &self,
        candidates: impl Iterator<Item = PermanentId>,
        count: usize,
        selected: Option<PermanentId>,
        excluded: [Option<PermanentId>; 3],
    ) -> bool {
        if selected.is_some_and(|id| count == 0 || excluded.contains(&Some(id))) {
            return false;
        }
        // A lone selected tap is checked without counting the others.
        let needed = if selected.is_some() && count == 1 {
            0
        } else {
            count
        };
        let mut eligible = 0;
        let mut found = selected.is_none();
        for id in candidates {
            let usable = !excluded.contains(&Some(id)) && self.class_of(id).is_some();
            if Some(id) == selected {
                if !usable {
                    return false;
                }
                found = true;
            }
            eligible += usize::from(usable);
            if found && eligible >= needed {
                return true;
            }
        }
        found && eligible >= needed
    }

    /// Realize a single mana-only cost. No spending choices are needed in
    /// the witness: once the pool covers the cost, the engine chooses units.
    /// An uncovered cost is definitive only when no supply was omitted.
    pub(super) fn plan(
        &self,
        sources: &[ManaSource],
        pool: &Mana,
        demand: &Demand<'_>,
    ) -> Option<Option<Vec<PaymentStep>>> {
        // Auto payment exposes the chosen taps in replay state. Group sources
        // without life-changing modes so the ordered witness stays identical,
        // including when two lands differ only in their painland colors.
        if self.has_life_supply {
            // Regrouping cannot supply a missing color.
            if demand.pips.iter().any(|pip| {
                !pays_with(pool, pip)
                    && !self
                        .classes
                        .iter()
                        .any(|(tap, _)| tap.pays(pip, true) || tap.graveyard.pays(pip))
            }) {
                return None;
            }
            return Self::build(
                sources
                    .iter()
                    .map(|source| (source, true, source.abilities.iter())),
                None,
                false,
            )
            .plan(sources, pool, demand);
        }
        let incomplete =
            || self.counted_mana.capacity != 0 || self.incomplete(true, |_, count| count);
        let Some(budget) = demand.budget else {
            return (!incomplete()).then_some(None);
        };
        let mut flow = Flow::new(&demand.pips, |pip| pip.count, 0);
        for (color, restriction, count) in pooled_units(pool) {
            flow.supply(count.into(), false, |pip| pip.accepts(color, restriction));
        }
        // Make a maximum assignment from the pool first. The next pass can
        // reroute it through other pips, but never displaces a pooled unit.
        let remaining = flow.unpaid(demand.total);
        if remaining == 0 {
            return Some(Some(vec![PaymentStep::Spend]));
        }
        let graveyard =
            self.exile_capacity(&mut flow, budget.graveyard, true, |_, count| (count, 0))?;
        let mut nodes = vec![None; self.classes.len()];
        for (index, (supply, count)) in self.classes.iter().enumerate().rev() {
            nodes[index] = graveyard.supply(&mut flow, supply, true, *count, false);
        }
        if flow.unpaid(remaining) != 0 {
            return (!incomplete()).then_some(None);
        }
        // Any tap routed through the shared output can realize any of
        // its assigned pips. Deal those units back to the incoming classes.
        let shared = match graveyard {
            ExileCapacity::After { output, .. } => Some(output),
            _ => None,
        };
        let mut shared_pips = shared
            .into_iter()
            .flat_map(|node| flow.assigned(node))
            .flat_map(|(to, count)| std::iter::repeat_n(to - 2, count as usize));
        let mut assignments = Vec::with_capacity(nodes.len());
        for node in nodes {
            let mut pips = Vec::new();
            for (to, count) in node.into_iter().flat_map(|node| flow.assigned(node)) {
                if matches!(graveyard, ExileCapacity::After { input, .. } if input == to) {
                    for _ in 0..count {
                        pips.push((shared_pips.next()?, 1));
                    }
                } else {
                    pips.push((to - 2, count));
                }
            }
            assignments.push(pips);
        }
        let mut unpaid = remaining;
        let mut path = Vec::with_capacity(unpaid as usize + 1);
        for source in sources {
            let Some(class) = self.class_of(source.permanent) else {
                continue;
            };
            let assigned = &mut assignments[class];
            let Some((pip, count)) = assigned.last_mut() else {
                continue;
            };
            let pip = &demand.pips[*pip];

            if source
                .fixed
                .as_ref()
                .is_some_and(|out| out.total() == 1 && pays_with(out, pip))
            {
                path.push(PaymentStep::Fixed(source.permanent));
            } else {
                let exile =
                    u32::from(self.has_graveyard_supply && !self.classes[class].0.free.pays(pip));
                let activation = source
                    .abilities
                    .iter()
                    .filter(|ability| {
                        fixed_fee_unit_tap(ability)
                            && ability.cost.mana_value == 0
                            && ability.graveyard_exile == exile
                    })
                    .find_map(|ability| {
                        ability
                            .outputs
                            .iter()
                            .position(|out| pays_with(out, pip))
                            .map(|mode| (ability.kind, mode))
                    });
                debug_assert!(
                    activation.is_some(),
                    "matched tap cannot produce its assigned unit"
                );
                let (kind, mode) = activation?;
                path.extend([
                    kind.step(source.permanent),
                    PaymentStep::Spend,
                    PaymentStep::Output(mode),
                ]);
            }
            *count -= 1;
            if *count == 0 {
                assigned.pop();
            }
            unpaid -= 1;
            if unpaid == 0 {
                break;
            }
        }
        debug_assert_eq!(unpaid, 0);
        path.push(PaymentStep::Spend);
        Some(Some(path))
    }

    fn incomplete(&self, uses_life: bool, available: impl Fn(usize, u32) -> u32) -> bool {
        let uses_life = uses_life && self.has_life_supply;
        self.incomplete_non_taps
            || self
                .classes
                .iter()
                .enumerate()
                .any(|(class, (supply, count))| {
                    (supply.incomplete || (uses_life && !supply.life_delta.is_empty()))
                        && available(class, *count) != 0
                })
    }

    fn eligible_counts(
        &self,
        candidates: &[PermanentId],
        excluded: [Option<PermanentId>; 3],
    ) -> Vec<u32> {
        let mut eligible = vec![0; self.classes.len()];
        for &id in candidates {
            if !excluded.contains(&Some(id)) {
                if let Some(class) = self.class_of(id) {
                    eligible[class] += 1;
                }
            }
        }
        eligible
    }

    /// An eligible member of a class can stand in for any other member of
    /// that class in the matcher. Unknown results still need exact search
    /// for the actual member, not its class representative.
    pub(super) fn counted_choices(
        &self,
        pool: &Mana,
        demand: &Demand<'_>,
        candidates: &[PermanentId],
        count: usize,
    ) -> Vec<Option<bool>> {
        let eligible = self.eligible_counts(candidates, [None; 3]);
        let available = eligible.iter().map(|&count| count as usize).sum::<usize>();
        if count == 0 || available < count {
            return vec![Some(false); candidates.len()];
        }
        let Ok(remaining) = u32::try_from(count - 1) else {
            return vec![None; candidates.len()];
        };
        let mut by_class = vec![None; self.classes.len()];
        candidates
            .iter()
            .map(|id| {
                let Some(class) = self.class_of(*id) else {
                    return Some(false);
                };
                *by_class[class].get_or_insert_with(|| {
                    self.covers(
                        pool,
                        demand,
                        [None, None, None, Some(class)],
                        &eligible,
                        remaining,
                    )
                })
            })
            .collect()
    }

    fn covers(
        &self,
        pool: &Mana,
        demand: &Demand<'_>,
        excluded: [Option<usize>; 4],
        eligible: &[u32],
        remaining_taps: u32,
    ) -> Option<bool> {
        let Some(outputs) = demand.outputs else {
            return self.covers_mode(pool, demand, excluded, eligible, remaining_taps, None);
        };
        let mut exact = true;
        for output in outputs {
            match self.covers_mode(
                pool,
                demand,
                excluded,
                eligible,
                remaining_taps,
                Some(output),
            ) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => exact = false,
            }
        }
        exact.then_some(false)
    }

    fn covers_mode(
        &self,
        pool: &Mana,
        demand: &Demand<'_>,
        excluded: [Option<usize>; 4],
        eligible: &[u32],
        remaining_taps: u32,
        late_output: Option<&Mana>,
    ) -> Option<bool> {
        if demand.total == 0 {
            return Some(demand.budget.is_some());
        }
        let available =
            |class, count| count - excluded.iter().filter(|id| **id == Some(class)).count() as u32;
        let incomplete = || self.incomplete(demand.uses_life, available);
        let funds = |pip: &Pip<'_>| {
            pooled_units(pool).chain(
                late_output
                    .filter(|_| !pip.fee)
                    .into_iter()
                    .flat_map(pooled_units),
            )
        };
        let Some(budget) = demand.budget else {
            return (!incomplete()).then_some(false);
        };
        let life_capacity = demand.life_capacity;
        let graveyard = self.has_graveyard_supply && budget.graveyard > 0;
        if let [pip] = demand.pips.as_slice() {
            if remaining_taps == 0 && !graveyard {
                let available_pool = funds(pip)
                    .filter(|&(color, restriction, _)| pip.accepts(color, restriction))
                    .map(|(_, _, count)| u32::from(count))
                    .sum::<u32>();
                let life = if pip.life { life_capacity } else { 0 };
                let mut remaining = pip.count.saturating_sub(available_pool + life);
                for (class, (supply, count)) in self.classes.iter().enumerate() {
                    if remaining == 0 {
                        break;
                    }
                    if supply.pays(pip, demand.uses_life) {
                        remaining = remaining.saturating_sub(available(class, *count));
                    }
                }
                if remaining == 0 {
                    return Some(true);
                }
                let counted = &self.counted_mana;
                return (!incomplete()
                    && (remaining > counted.capacity || !counted.units.pays(pip)))
                .then_some(false);
            }
        }
        if let (false, 0, [a, b]) = (graveyard, remaining_taps, demand.pips.as_slice()) {
            // Hall's condition for two classes: each needs enough eligible
            // units and their union must cover both, counting flexible units once.
            let mut left = a.count;
            let mut right = b.count;
            let mut total = demand.total;
            let mut supply = |count: u32, pays_a: bool, pays_b: bool| {
                if pays_a {
                    left = left.saturating_sub(count);
                }
                if pays_b {
                    right = right.saturating_sub(count);
                }
                if pays_a || pays_b {
                    total = total.saturating_sub(count);
                }
                left == 0 && right == 0 && total == 0
            };
            if supply(life_capacity, a.life, b.life) {
                return Some(true);
            }
            for (index, (class, count)) in self.classes.iter().enumerate() {
                if supply(
                    available(index, *count),
                    class.pays(a, demand.uses_life),
                    class.pays(b, demand.uses_life),
                ) {
                    return Some(true);
                }
            }
            for (mana, late) in [(Some(pool), false), (late_output, true)] {
                let Some(mana) = mana else { continue };
                for (color, restriction, count) in pooled_units(mana) {
                    let pays =
                        |pip: &Pip<'_>| !(late && pip.fee) && pip.accepts(color, restriction);
                    if supply(count.into(), pays(a), pays(b)) {
                        return Some(true);
                    }
                }
            }
            let counted = &self.counted_mana;
            // Counted mana is an upper bound only, never a witness.
            return (!incomplete()
                && !supply(
                    counted.capacity,
                    counted.units.pays(a),
                    counted.units.pays(b),
                ))
            .then_some(false);
        }
        let mut flow = Flow::new(&demand.pips, |pip| pip.count, remaining_taps);
        flow.supply(life_capacity, false, |pip| pip.life);
        let counts = |index: usize, count| {
            let count = available(index, count);
            let eligible = if remaining_taps == 0 {
                0
            } else {
                eligible[index] - u32::from(excluded[3] == Some(index))
            };
            (count, eligible)
        };
        let graveyard =
            self.exile_capacity(&mut flow, budget.graveyard, demand.uses_life, counts)?;
        for (index, (supply, count)) in self.classes.iter().enumerate() {
            let (count, eligible) = counts(index, *count);
            // Within one supply class, only the eligible members have an
            // edge to the counted cost. Both groups keep their mana edges.
            graveyard.supply(&mut flow, supply, demand.uses_life, eligible, true);
            graveyard.supply(&mut flow, supply, demand.uses_life, count - eligible, false);
        }
        for (color, restriction, count) in pooled_units(pool) {
            flow.supply(count.into(), false, |pip| pip.accepts(color, restriction));
        }
        for (color, restriction, count) in late_output.into_iter().flat_map(pooled_units) {
            flow.supply(count.into(), false, |pip| {
                !pip.fee && pip.accepts(color, restriction)
            });
        }
        let unpaid = flow.unpaid(demand.total.checked_add(remaining_taps)?);
        if unpaid == 0 {
            return Some(true);
        }
        if incomplete() {
            return None;
        }
        // This extra supply is for rejection only. A match could be using
        // creatures twice, or assigning a color the actual taps cannot make.
        let counted = &self.counted_mana;
        if flow
            .supply(counted.capacity, false, |pip| counted.units.pays(pip))
            .is_some()
            && flow.unpaid(unpaid) == 0
        {
            return None;
        }
        Some(false)
    }
}

struct Pip<'a> {
    purpose: &'a SpendingContext,
    colors: ManaTypeSet,
    help: Taps,
    generic: bool,
    fee: bool,
    life: bool,
    count: u32,
}

impl Pip<'_> {
    fn accepts(&self, color: usize, restriction: Option<&ManaRestriction>) -> bool {
        self.colors.contains(color) && self.purpose.admits(restriction, self.generic)
    }
}

pub(super) struct Demand<'a> {
    outputs: Option<&'a [Mana]>,
    pips: Pips<'a>,
    total: u32,
    budget: Option<CostBudget>,
    // CR 119.4. Damage during production can change a later life payment.
    uses_life: bool,
    life_eligible: u32,
    life_capacity: u32,
}

impl<'a> Demand<'a> {
    pub(super) fn new(
        budget: CostBudget,
        obligations: &'a [Obligation],
        policy: SourcePolicy,
        life_colors: u8,
    ) -> Option<Self> {
        // AutomaticPrefix restricts only the prefix before the first Spend.
        // A fixed-only projection would miss later activations on saved callers.
        if policy == SourcePolicy::AutomaticPrefix
            && !matches!(obligations, [Obligation::Pay { taps: Taps::None, .. }, rest @ ..]
                if rest.iter().all(|owed| matches!(owed, Obligation::PayLife(_))))
        {
            return None;
        }
        let life_allowed = policy == SourcePolicy::All;
        let mut outputs: Option<&[Mana]> = None;
        let has_output = obligations
            .iter()
            .any(|owed| matches!(owed, Obligation::Output { .. }));
        let mut pips = Pips::new();
        let mut total = 0_u32;
        let mut payable = budget.most_payable();
        let mut budget = Some(budget);
        let mut uses_life = false;
        let mut life_eligible = 0;
        let mut include = |cost: &'a ManaCost, taps, fee| {
            if cost.monocolored_hybrid.is_some() {
                return None;
            }
            let before = total;
            let phyrexian = cost.has_phyrexian();
            // Fixed colors and generic mana are already distinct in a single
            // cost. Only alternate symbols or later costs can repeat a pip.
            let may_repeat = !pips.is_empty() || phyrexian || !cost.hybrid.is_empty();
            let mut push = |colors, help, count: u8, life: bool, generic: bool| {
                if count == 0 {
                    return;
                }
                let count = u32::from(count);
                total += count;
                if life {
                    life_eligible += count;
                }
                if may_repeat {
                    if let Some(prev) = pips.iter_mut().find(|prev| {
                        prev.colors == colors
                            && prev.help == help
                            && prev.generic == generic
                            && prev.purpose == &cost.purpose
                            && prev.fee == fee
                            && prev.life == life
                    }) {
                        prev.count += count;
                        return;
                    }
                }
                pips.push(Pip {
                    purpose: &cost.purpose,
                    colors,
                    help,
                    generic,
                    fee,
                    life,
                    count,
                });
            };
            for color in Color::MANA_TYPES {
                let help = if taps == Taps::Convoke && color != Color::Colorless {
                    Taps::Convoke
                } else {
                    Taps::None
                };
                let count = cost.cost[color as usize];
                if count != 0 {
                    push(
                        ManaTypeSet::of(color),
                        help,
                        count,
                        life_allowed && color != Color::Colorless && life_colors & color.bit() != 0,
                        false,
                    );
                }
                if phyrexian && color != Color::Colorless {
                    push(
                        ManaTypeSet::of(color),
                        help,
                        cost.phyrexian[color as usize],
                        life_allowed,
                        false,
                    );
                }
            }
            push(
                ManaTypeSet::ANY,
                if taps == Taps::Convoke {
                    Taps::None
                } else {
                    taps
                },
                cost.generic_requirement(),
                false,
                true,
            );
            if cost.any_mana != 0 {
                push(ManaTypeSet::ANY, Taps::None, cost.any_mana, false, false);
            }
            if cost.phyrexian_any != 0 {
                push(
                    ManaTypeSet::ANY,
                    Taps::None,
                    cost.phyrexian_any,
                    life_allowed,
                    false,
                );
            }
            for &pair in &cost.hybrid {
                push(
                    ManaTypeSet::hybrid(pair),
                    if taps == Taps::Convoke {
                        taps
                    } else {
                        Taps::None
                    },
                    1,
                    life_allowed && life_colors & (pair[0].bit() | pair[1].bit()) != 0,
                    false,
                );
            }
            let amount = total - before;
            // A concrete pool stores u8 counts per color and mana class.
            // Below that cap any matching can be executed without losing
            // one of its assigned units to saturation.
            if amount != u32::from(cost.mana_value) || total > u32::from(u8::MAX) {
                return None;
            }
            Some(())
        };
        for obligation in obligations {
            match obligation {
                Obligation::Pay { cost, taps } => include(
                    cost,
                    if policy == SourcePolicy::FixedOnly {
                        Taps::None
                    } else {
                        *taps
                    },
                    has_output && outputs.is_none(),
                )?,
                Obligation::Exile(count) => budget = budget.and_then(|b| b.exile(*count)),
                Obligation::PayLife(cost) => {
                    uses_life |= cost.amount > 0;
                    payable = payable.saturating_sub(cost.amount);
                    budget = budget
                        .filter(|_| cost.permits(life_colors))
                        .and_then(|b| b.pay(cost.amount));
                }
                Obligation::Output {
                    choices,
                    life_cost,
                    life_delta,
                } if outputs.is_none() && !choices.is_empty() => {
                    uses_life |= life_cost.amount > 0;
                    outputs = Some(choices);
                    budget = budget
                        .filter(|_| life_cost.permits(life_colors))
                        .and_then(|b| b.activate(life_cost.amount, *life_delta));
                }
                Obligation::Choose(ChosenObjects { remaining: 0, .. }) => {}
                _ => return None,
            }
        }
        // Fees and callers can sit on opposite sides of life gained or paid
        // by production. A single life node cannot enforce that order.
        if has_output && life_eligible != 0 {
            return None;
        }
        Some(Self {
            outputs,
            pips,
            total,
            budget,
            uses_life: uses_life || life_eligible > 0,
            life_eligible,
            // CR 601.2h: the combined payment must fit the life total
            // even when exile would leave that total unchanged.
            life_capacity: life_eligible.min(payable / LifePayment::LIFE),
        })
    }

    /// No mana may be activated to make an otherwise unpaid life-only cost
    /// affordable. For mana demands on mixed boards, an omitted source may
    /// have a life rider, so consult the index before giving up.
    pub(super) fn without_taps(&self, pool: &Mana) -> Option<bool> {
        if self.total == 0 {
            return Some(self.budget.is_some());
        }
        if let (Some(_), [pip]) = (self.budget, self.pips.as_slice()) {
            let pooled = pooled_units(pool)
                .filter(|&(color, restriction, _)| pip.accepts(color, restriction))
                .map(|(_, _, count)| u32::from(count))
                .sum::<u32>();
            let life = if pip.life { self.life_capacity } else { 0 };
            if pooled + life >= pip.count {
                return Some(true);
            }
        }
        None
    }

    /// A saved production can still fund its caller. Leave it and classed
    /// pools to the matcher so the shortfall check takes constant time.
    pub(super) fn exceeds_taps(&self, pool: &Mana, ceiling: u64) -> bool {
        // A source omitted by the matcher could increase the life budget.
        let owed = u64::from(self.total - self.life_eligible);
        self.outputs.is_none()
            && ceiling < owed
            && pool.classes.is_none()
            && ceiling + u64::from(pool.total()) < owed
    }
}

/// Capacitated bipartite max flow. The residual graph has a source, one node
/// per demand and supply class, and a sink. No nodes represent individual
/// permanents or individual units.
struct Flow<'a, P> {
    pips: &'a [P],
    heads: SmallVec<[usize; 16]>,
    edges: SmallVec<[Edge; 64]>,
    counted: Option<usize>,
}

#[derive(Clone, Copy)]
struct Edge {
    to: usize,
    next: usize,
    spare: u32,
}

impl<'a, P> Flow<'a, P> {
    const END: usize = usize::MAX;
    const SOURCE: usize = 0;
    const SINK: usize = 1;

    fn new(pips: &'a [P], amount: impl Fn(&P) -> u32, counted: u32) -> Self {
        let counted_node = (counted != 0).then_some(2 + pips.len());
        let mut flow = Self {
            pips,
            heads: smallvec::smallvec![Self::END; 2 + pips.len() + usize::from(counted_node.is_some())],
            edges: SmallVec::new(),
            counted: counted_node,
        };
        for (i, pip) in pips.iter().enumerate() {
            flow.connect(i + 2, Self::SINK, amount(pip));
        }
        if let Some(node) = counted_node {
            flow.connect(node, Self::SINK, counted);
        }
        flow
    }

    fn connect(&mut self, from: usize, to: usize, capacity: u32) {
        for (a, b, spare) in [(from, to, capacity), (to, from, 0)] {
            let edge = self.edges.len();
            self.edges.push(Edge {
                to: b,
                next: self.heads[a],
                spare,
            });
            self.heads[a] = edge;
        }
    }

    fn supply(&mut self, count: u32, counted: bool, accepts: impl Fn(&P) -> bool) -> Option<usize> {
        self.supply_from(Self::SOURCE, count, counted, accepts)
    }

    fn node(&mut self) -> usize {
        self.heads.push(Self::END);
        self.heads.len() - 1
    }

    fn supply_from(
        &mut self,
        from: usize,
        count: u32,
        counted: bool,
        accepts: impl Fn(&P) -> bool,
    ) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let node = self.heads.len();
        if let Some(cost) = self.counted.filter(|_| counted) {
            self.heads.push(Self::END);
            self.connect(from, node, count);
            self.connect(node, cost, count);
        }
        for (i, pip) in self.pips.iter().enumerate() {
            if accepts(pip) {
                if self.heads.len() == node {
                    self.heads.push(Self::END);
                    self.connect(from, node, count);
                }
                self.connect(node, i + 2, count);
            }
        }
        (self.heads.len() > node).then_some(node)
    }

    fn unfunded_pips(&self) -> impl Iterator<Item = &P> {
        // The first edge pair for each pip connects it to the sink.
        self.pips
            .iter()
            .zip(self.edges.chunks_exact(2))
            .filter_map(|(pip, edges)| (edges[0].spare != 0).then_some(pip))
    }

    fn assigned(&self, node: usize) -> impl Iterator<Item = (usize, u32)> + '_ {
        std::iter::successors(Some(self.heads[node]), |&edge| {
            let next = self.edges[edge].next;
            (next != Self::END).then_some(next)
        })
        .filter_map(|edge| {
            let to = self.edges[edge].to;
            let count = self.edges[edge ^ 1].spare;
            (edge % 2 == 0 && count > 0).then_some((to, count))
        })
    }

    fn unpaid(&mut self, mut remaining: u32) -> u32 {
        if self.heads[Self::SOURCE] == Self::END {
            return remaining;
        }
        let mut level: SmallVec<[usize; 16]> = smallvec::smallvec![usize::MAX; self.heads.len()];
        let mut queue: SmallVec<[usize; 16]> = SmallVec::with_capacity(self.heads.len());
        let mut next = self.heads.clone();
        while remaining > 0 {
            queue.clear();
            queue.push(Self::SOURCE);
            level.fill(usize::MAX);
            level[Self::SOURCE] = 0;
            let mut i = 0;
            while let Some(&node) = queue.get(i) {
                i += 1;
                let mut edge = self.heads[node];
                while edge != Self::END {
                    let step = self.edges[edge];
                    if step.spare > 0 && level[step.to] == usize::MAX {
                        level[step.to] = level[node] + 1;
                        queue.push(step.to);
                    }
                    edge = step.next;
                }
            }
            if level[Self::SINK] == usize::MAX {
                break;
            }
            next.copy_from_slice(&self.heads);
            while remaining > 0 {
                let paid = self.augment(Self::SOURCE, remaining, &level, &mut next);
                if paid == 0 {
                    break;
                }
                remaining -= paid;
            }
        }
        remaining
    }

    fn augment(&mut self, node: usize, limit: u32, level: &[usize], next: &mut [usize]) -> u32 {
        if node == Self::SINK {
            return limit;
        }
        while next[node] != Self::END {
            let edge = next[node];
            let step = self.edges[edge];
            if step.spare > 0 && level[step.to] == level[node] + 1 {
                let paid = self.augment(step.to, limit.min(step.spare), level, next);
                if paid > 0 {
                    self.edges[edge].spare -= paid;
                    self.edges[edge ^ 1].spare += paid;
                    return paid;
                }
            }
            next[node] = step.next;
        }
        0
    }
}

#[cfg(test)]
mod tests;
