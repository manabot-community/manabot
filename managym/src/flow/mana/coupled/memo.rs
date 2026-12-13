use super::*;
use crate::state::ability::{AbilitySet, AbilitySlot};
use crate::state::permanent::Permanent;
use std::hash::{Hash, Hasher};

/// Between native transitions, rules can read these payment resources. Keep
/// the continuation for equality, but hash the structural board and pool so
/// fork ids and event order never enter the memo hash.
#[derive(Clone)]
pub(super) struct CoupledMemoKey {
    permanents: Vec<Option<Permanent>>,
    /// Once-each-turn abilities already used this turn.
    ability_uses: crate::flow::turn::TurnAbilityCounts,
    life: [i32; 2],
    history: [crate::flow::turn::PlayerTurnHistory; 2],
    arrivals: Vec<(ObjectId, GraveyardArrival)>,
    damage: crate::flow::turn::DamageHistory,
    effects: crate::state::effect::EffectRecords,
    zones: [[Vec<ObjectId>; 2]; 2],
    pool: Mana,
    obligations: Vec<Obligation>,
    continuation: Option<Box<SuspendedResolution>>,
    prefix_taps: Option<usize>,
}

#[derive(Default)]
struct MemoScratch {
    zones: [[Vec<ObjectId>; 2]; 2],
    arrivals: Vec<(ObjectId, GraveyardArrival)>,
}

struct Probe<'a> {
    game: &'a Game,
    pool: &'a Mana,
    obligations: &'a [Obligation],
    prefix_taps: Option<usize>,
    zones: &'a [[Vec<ObjectId>; 2]; 2],
    arrivals: &'a [(ObjectId, GraveyardArrival)],
}

impl MemoScratch {
    fn probe<'a>(
        &'a mut self,
        game: &'a Game,
        player: PlayerId,
        obligations: &'a [Obligation],
        prefix_taps: Option<usize>,
    ) -> Probe<'a> {
        let state = &game.state;
        for (seats, zone) in self
            .zones
            .iter_mut()
            .zip([ZoneType::Graveyard, ZoneType::Exile])
        {
            for (seat, objects) in seats.iter_mut().enumerate() {
                objects.clear();
                objects.extend(
                    state
                        .zones
                        .zone_objects(zone, PlayerId(seat))
                        .iter()
                        .copied(),
                );
                objects.sort_unstable();
            }
        }
        let arrivals = &state.turn.graveyard_arrivals[..];
        let arrivals = if arrivals.is_sorted() {
            arrivals
        } else {
            self.arrivals.clear();
            self.arrivals.extend_from_slice(arrivals);
            self.arrivals.sort_unstable();
            &self.arrivals
        };
        Probe {
            game,
            pool: state.players[player.0].mana_pool.mana(),
            obligations,
            prefix_taps,
            zones: &self.zones,
            arrivals,
        }
    }
}

impl Probe<'_> {
    fn freeze(&self) -> CoupledMemoKey {
        let state = &self.game.state;
        let mut permanents = state.permanents.0.clone();
        for permanent in permanents.iter_mut().flatten() {
            permanent.spent_abilities.sort_unstable();
        }
        CoupledMemoKey {
            permanents,
            ability_uses: state.turn.ability_uses_this_turn.clone(),
            life: [state.players[0].life, state.players[1].life],
            history: state.turn.history,
            arrivals: self.arrivals.to_vec(),
            damage: state.turn.damage_pairs.clone(),
            effects: state.effects.clone(),
            zones: self.zones.clone(),
            pool: self.pool.clone(),
            obligations: self.obligations.to_vec(),
            continuation: state.suspended_decision.clone().map(Box::new),
            prefix_taps: self.prefix_taps,
        }
    }

    fn matches(&self, key: &mut CoupledMemoKey, spent: &mut Vec<Spent>) -> bool {
        let state = &self.game.state;
        key.prefix_taps == self.prefix_taps
            && key.obligations == self.obligations
            && &key.pool == self.pool
            && key.life == [state.players[0].life, state.players[1].life]
            && key.history == state.turn.history
            && key.ability_uses == state.turn.ability_uses_this_turn
            && key.damage == state.turn.damage_pairs
            && key.arrivals == self.arrivals
            && &key.zones == self.zones
            && key.effects == state.effects
            && key.continuation.as_deref() == state.suspended_decision.as_ref()
            && key.permanents.len() == state.permanents.0.len()
            && key
                .permanents
                .iter_mut()
                .zip(&state.permanents.0)
                .all(|(stored, live)| match (stored, live) {
                    (None, None) => true,
                    (Some(a), Some(b)) => same_permanent(a, b, spent),
                    _ => false,
                })
    }

    fn hash(&self, spent: &mut Vec<Spent>) -> u64 {
        let state = &self.game.state;
        let mut hasher = FastHasher::default();
        let hash = &mut hasher;
        state.permanents.0.len().hash(hash);
        for p in state.permanents.0.iter().flatten() {
            p.object.hash(hash);
            p.tapped.hash(hash);
            for counter in p.counters.iter() {
                counter.hash(hash);
            }
            sorted_spent(p, spent).hash(hash);
        }
        for (key, count) in state.turn.ability_uses_this_turn.iter() {
            (key, count).hash(hash);
        }
        [state.players[0].life, state.players[1].life].hash(hash);
        state.turn.history.hash(hash);
        self.arrivals.hash(hash);
        state.turn.damage_pairs.hash(hash);
        self.zones.hash(hash);
        self.pool.hash(hash);
        self.obligations.hash(hash);
        self.prefix_taps.hash(hash);
        hasher.finish()
    }
}

type Spent = (AbilitySet, AbilitySlot);

fn sorted_spent<'a>(p: &'a Permanent, scratch: &'a mut Vec<Spent>) -> &'a [Spent] {
    if p.spent_abilities.is_sorted() {
        return &p.spent_abilities;
    }
    scratch.clear();
    scratch.extend_from_slice(&p.spent_abilities);
    scratch.sort_unstable();
    scratch
}

fn same_permanent(stored: &mut Permanent, live: &Permanent, scratch: &mut Vec<Spent>) -> bool {
    if stored == live {
        return true;
    }
    if live.spent_abilities.is_sorted() || &*stored.spent_abilities != sorted_spent(live, scratch) {
        return false;
    }
    // Compare all fields with derived Eq, even for noncanonical input. Only
    // reorder the private record, restoring it from scratch before returning.
    stored
        .spent_abilities
        .copy_from_slice(&live.spent_abilities);
    let equal = stored == live;
    stored.spent_abilities.copy_from_slice(scratch);
    equal
}

#[derive(Default)]
pub(super) struct CoupledMemoTable {
    scratch: MemoScratch,
    failures: Failures,
}

#[derive(Default)]
struct Failures {
    spent: Vec<Spent>,
    heads: FastHashMap<u64, usize>,
    records: Vec<(CoupledMemoKey, Option<usize>)>,
}

impl CoupledMemoTable {
    pub(super) fn miss(
        &mut self,
        game: &Game,
        player: PlayerId,
        obligations: &[Obligation],
        prefix: Option<usize>,
    ) -> Option<u64> {
        let probe = self.scratch.probe(game, player, obligations, prefix);
        let hash = probe.hash(&mut self.failures.spent);
        (!self.failures.contains(hash, &probe)).then_some(hash)
    }

    pub(super) fn snapshot(
        &mut self,
        game: &Game,
        player: PlayerId,
        obligations: &[Obligation],
        prefix: Option<usize>,
    ) -> CoupledMemoKey {
        self.scratch
            .probe(game, player, obligations, prefix)
            .freeze()
    }

    pub(super) fn insert(&mut self, hash: u64, key: CoupledMemoKey) -> usize {
        self.failures.insert(hash, key)
    }

    pub(super) fn record_tail_parent(
        &mut self,
        hash: u64,
        index: usize,
        obligations: &[Obligation],
    ) {
        let child = &self.failures.records[index].0;
        if child.obligations.len() < obligations.len() {
            let mut parent = child.clone();
            parent.obligations = obligations.to_vec();
            self.failures.insert(hash, parent);
        }
    }

    pub(super) fn record(
        &mut self,
        hash: u64,
        game: &Game,
        player: PlayerId,
        obligations: &[Obligation],
        prefix: Option<usize>,
    ) {
        let probe = self.scratch.probe(game, player, obligations, prefix);
        let failures = &mut self.failures;
        if !failures.contains(hash, &probe) {
            failures.insert(hash, probe.freeze());
        }
    }
}

impl Failures {
    fn insert(&mut self, hash: u64, key: CoupledMemoKey) -> usize {
        let index = self.records.len();
        let previous = self.heads.insert(hash, index);
        self.records.push((key, previous));
        index
    }

    fn contains(&mut self, hash: u64, probe: &Probe<'_>) -> bool {
        let mut next = self.heads.get(&hash).copied();
        while let Some(index) = next {
            let (key, previous) = &mut self.records[index];
            if probe.matches(key, &mut self.spent) {
                return true;
            }
            next = *previous;
        }
        false
    }
}
