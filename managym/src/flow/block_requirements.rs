//! Legal prefixes of a simultaneous block declaration (CR 509.1b–c).

use super::{game::Game, matching::augment, statics::LayerBoard};
use crate::state::{
    card::{Keyword, Restriction},
    game_object::PermanentId,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct BlockRequirements {
    first: usize,
    each: usize,
    /// Smallest legal blocker group once the attacker is blocked (0 = no minimum).
    min_blockers: usize,
    limited: bool,
}

impl BlockRequirements {
    fn capacity(self, committed: usize, able: usize) -> usize {
        if self.limited {
            1usize.saturating_sub(committed).min(able)
        } else {
            able
        }
    }

    fn next_reward(self, blockers: usize) -> usize {
        self.each + usize::from(blockers == 0) * self.first
    }
}

impl Game {
    fn block_requirements(&self, board: &LayerBoard, attacker: PermanentId) -> BlockRequirements {
        let menace = usize::from(board.view(attacker).keywords.has(Keyword::Menace)) * 2;
        BlockRequirements {
            min_blockers: self.min_blockers_on(board, attacker).max(menace),
            limited: self.has_restriction_on(
                board,
                attacker,
                Restriction::CantBeBlockedByMoreThanOne,
            ),
            first: self.restriction_count_on(board, attacker, Restriction::MustBeBlocked),
            each: self.restriction_count_on(board, attacker, Restriction::MustBeBlockedByAllAble),
        }
    }

    pub(crate) fn blocks_are_coupled(&self, attacker: PermanentId) -> bool {
        let board = self.layer_board();
        let r = self.block_requirements(&board, attacker);
        r.first + r.each > 0
            || r.min_blockers > 0
            || r.limited
            || self.has_blocking_requirements(&board)
            || self.state.effects.has_block_requirement()
    }

    /// `(attacker index, count)` for each attacker this blocker must block if able.
    fn pair_requirements(
        &self,
        attackers: &[PermanentId],
        blocker: PermanentId,
    ) -> Vec<(usize, usize)> {
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for object in self
            .effects_on(blocker)
            .filter_map(|effect| effect.modification.required_attacker())
        {
            let Some(index) = attackers
                .iter()
                .position(|&a| self.permanent_object(a) == Some(object))
            else {
                continue;
            };
            match pairs.iter_mut().find(|(i, _)| *i == index) {
                Some((_, count)) => *count += 1,
                None => pairs.push((index, 1)),
            }
        }
        pairs
    }

    pub(crate) fn block_actions(
        &self,
        player: crate::state::game_object::PlayerId,
        blocker: PermanentId,
    ) -> Vec<crate::agent::action::Action> {
        let remaining = &self
            .state
            .combat
            .as_ref()
            .expect("declaring blockers")
            .blockers_to_declare;
        self.block_options_with_declines(blocker, remaining, true)
            .into_iter()
            .map(|attacker| crate::agent::action::Action::DeclareBlocker {
                player,
                blocker,
                attacker,
            })
            .collect()
    }

    /// All choices for this blocker that extend to a legal declaration.
    /// Preview may ask about a later blocker first, with the others still free.
    pub(crate) fn block_options(
        &self,
        blocker: PermanentId,
        remaining: &[PermanentId],
    ) -> Vec<Option<PermanentId>> {
        self.block_options_with_declines(blocker, remaining, false)
    }

    /// Compute legal choices for `blocker`. When `respect_declines` is true
    /// (live sequential declaration), accounts for blocker decline-pruning:
    /// remaining blockers already suppressed by `combat.declined_blockers` are
    /// excluded from future capacity, declining `blocker` suppresses remaining
    /// copies interchangeable with `blocker`, and an already-suppressed
    /// `blocker` retains only `None` when declining is legal.
    fn block_options_with_declines(
        &self,
        blocker: PermanentId,
        remaining: &[PermanentId],
        respect_declines: bool,
    ) -> Vec<Option<PermanentId>> {
        let board = self.layer_board();
        let combat = self.state.combat.as_ref().expect("declaring blockers");
        // CR 509.1c: no requirement compels paying a cost to block, so a block
        // tax excuses every blocking requirement; restrictions still bind, and
        // the payable budget keeps a Menace group from starting unfinishable.
        let budget = self.block_budget(1 + remaining.len());
        if budget == Some(0) {
            return vec![None];
        }
        let attackers: Vec<_> = combat.attackers().collect();
        let mut rules: Vec<_> = attackers
            .iter()
            .map(|&id| self.block_requirements(&board, id))
            .collect();
        if budget.is_some() {
            for rule in &mut rules {
                rule.first = 0;
                rule.each = 0;
            }
        }
        let required = budget.is_none() && self.has_blocking_requirements(&board);
        let paired = budget.is_none() && self.state.effects.has_block_requirement();
        let needs_partner = |id| self.has_restriction_on(&board, id, Restriction::CantBlockAlone);
        let company = if self.may_have_restriction(Restriction::CantBlockAlone) {
            let mut declared = combat.attacker_to_blockers.values().flatten().copied();
            let first = declared.next();
            if declared.next().is_some() {
                None
            } else {
                let committed = first.is_some_and(needs_partner);
                let current = needs_partner(blocker);
                (committed || current || remaining.iter().copied().any(needs_partner))
                    .then_some((committed, current))
            }
        } else {
            None
        };
        let count = |a: &PermanentId| combat.attacker_to_blockers.get(a).map_or(0, Vec::len);
        let independent = company.is_none()
            && !required
            && !paired
            && rules
                .iter()
                .all(|r| r.min_blockers == 0 && r.first + r.each == 0);
        // CR 509.1b–c: with one paid block left and no outstanding
        // minimum, every later blocker can decline. Only the current
        // blocker can meet the minimum of a newly opened group.
        let last_paid = budget == Some(1)
            && company.is_none()
            && attackers.iter().zip(&rules).all(|(a, rule)| {
                let n = count(a);
                n == 0 || n >= rule.min_blockers
            });
        let direct = || {
            if respect_declines && self.declined_interchangeable_blocker(blocker) {
                return vec![None];
            }
            attackers
                .iter()
                .zip(&rules)
                .filter(|&(a, rule)| {
                    (rule.min_blockers <= 1 || count(a) > 0)
                        && self.blocker_can_block_attacker(&board, blocker, *a)
                })
                .map(|(&a, _)| Some(a))
                .chain([None])
                .collect()
        };
        let compare = cfg!(debug_assertions) && attackers.len() <= 8 && remaining.len() <= 16;
        if independent || (last_paid && !compare) {
            return direct();
        }
        let counts: Vec<_> = attackers.iter().map(count).collect();
        let options: Vec<_> = attackers
            .iter()
            .enumerate()
            .filter(|(_, &a)| self.blocker_can_block_attacker(&board, blocker, a))
            .map(|(i, _)| Some(i))
            .chain([None])
            .collect();
        let (blocker_suppressed, active_remaining) =
            if respect_declines && !combat.declined_blockers.is_empty() {
                let mut query = Vec::with_capacity(1 + remaining.len());
                query.push(blocker);
                query.extend_from_slice(remaining);
                let suppressed =
                    self.interchangeable_with_any_permanent(&combat.declined_blockers, &query);
                let active = remaining
                    .iter()
                    .copied()
                    .zip(suppressed[1..].iter().copied())
                    .filter_map(|(id, is_suppressed)| (!is_suppressed).then_some(id))
                    .collect();
                (suppressed[0], active)
            } else {
                (false, remaining.to_vec())
            };
        let edges: Vec<Vec<usize>> = attackers
            .iter()
            .map(|&a| {
                active_remaining
                    .iter()
                    .enumerate()
                    .filter(|(_, &b)| self.blocker_can_block_attacker(&board, b, a))
                    .map(|(i, _)| i)
                    .collect()
            })
            .collect();
        // When `blocker_suppressed` is already true, every remaining blocker in
        // `blocker`'s equivalence class was already filtered from `active_remaining`.
        let decline_edges: Option<Vec<Vec<usize>>> =
            if respect_declines && !blocker_suppressed && !active_remaining.is_empty() {
                let suppressed_on_decline =
                    self.interchangeable_with_any_permanent(&[blocker], &active_remaining);
                suppressed_on_decline
                    .iter()
                    .any(|&s| s)
                    .then(|| exclude_blockers(&edges, &suppressed_on_decline))
            } else {
                None
            };
        let company = company.map(|(committed, current)| Company {
            committed,
            current,
            remaining: active_remaining
                .iter()
                .copied()
                .map(needs_partner)
                .collect(),
        });
        let pair_requirements = paired
            .then(|| PairRequirements {
                remaining: active_remaining
                    .iter()
                    .map(|&b| self.pair_requirements(&attackers, b))
                    .collect(),
                current: self.pair_requirements(&attackers, blocker),
            })
            .filter(|p| !p.current.is_empty() || p.remaining.iter().any(|row| !row.is_empty()));
        let general = || {
            let reward = |id| {
                if required {
                    self.blocker_requirements(&board, id)
                } else {
                    0
                }
            };
            let remaining_rewards: Vec<_> = active_remaining.iter().copied().map(reward).collect();
            general_best_choices(
                &rules,
                &edges,
                decline_edges.as_deref(),
                &counts,
                &options,
                (&remaining_rewards, reward(blocker)),
                company.as_ref(),
                budget,
                pair_requirements.as_ref(),
            )
        };
        let budgeted = budget.is_some() && rules.iter().any(|r| r.min_blockers > 0);
        let mut chosen = if required || pair_requirements.is_some() || company.is_some() || budgeted
        {
            general()
        } else if rules.iter().all(|r| r.min_blockers == 0) {
            let fast = no_minimum_best_choices(
                &rules,
                &edges,
                decline_edges.as_deref(),
                active_remaining.len(),
                &counts,
                &options,
            );
            #[cfg(debug_assertions)]
            if attackers.len() <= 16 {
                let slow = general();
                debug_assert_eq!(
                    fast, slow,
                    "no-minimum residual solver diverged from general bound"
                );
            }
            fast
        } else if let Some(choices) =
            uniform_group_choices(&rules, &edges, decline_edges.as_deref(), &counts, &options)
        {
            #[cfg(debug_assertions)]
            if attackers.len() <= 8 && active_remaining.len() <= 16 {
                debug_assert_eq!(
                    choices,
                    general(),
                    "uniform blocker groups diverged from matching"
                );
            }
            choices
        } else {
            general()
        };
        if blocker_suppressed && chosen.len() > 1 && chosen.contains(&None) {
            chosen.retain(Option::is_none);
        }
        let choices: Vec<_> = chosen
            .into_iter()
            .map(|choice| choice.map(|i| attackers[i]))
            .collect();
        if last_paid {
            debug_assert_eq!(direct(), choices, "last paid block diverged from matching");
        }
        choices
    }
}

/// With identical eligibility, every group draws from the same supply.
fn uniform_group_choices(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    decline_edges: Option<&[Vec<usize>]>,
    counts: &[usize],
    options: &[Option<usize>],
) -> Option<Vec<Option<usize>>> {
    let first = rules.first()?.first;
    if first == 0
        || rules
            .iter()
            .any(|r| r.first != first || r.each != 0 || r.limited)
        || edges.iter().any(|eligible| eligible != &edges[0])
    {
        return None;
    }

    let mut unopened: Vec<_> = (0..rules.len()).filter(|&i| counts[i] == 0).collect();
    unopened.sort_unstable_by_key(|&i| rules[i].min_blockers.max(1));
    let started = rules.len() - unopened.len();
    let deficit: usize = rules
        .iter()
        .zip(counts)
        .filter(|(_, &count)| count > 0)
        .map(|(r, &count)| r.min_blockers.saturating_sub(count))
        .sum();
    // Declining removes the same blocker identities from every eligible list.
    let supply = edges[0].len();
    let on_decline = decline_edges.map_or(supply, |filtered| filtered[0].len());
    Some(maximizing_block_choices(options, |choice| {
        let (available, needed, mut groups) = match choice {
            Some(i) if counts[i] == 0 => (
                supply,
                deficit + rules[i].min_blockers.saturating_sub(1),
                started + 1,
            ),
            Some(i) => (
                supply,
                deficit - usize::from(counts[i] < rules[i].min_blockers),
                started,
            ),
            None => (on_decline, deficit, started),
        };
        // Finish every committed group first. Equal first-block rewards make
        // the cheapest unopened groups an optimal use of the remaining blockers.
        let mut left = available.checked_sub(needed)?;
        for &i in &unopened {
            if Some(i) == choice {
                continue;
            }
            let cost = rules[i].min_blockers.max(1);
            if cost > left {
                break;
            }
            left -= cost;
            groups += 1;
        }
        Some(groups)
    }))
}

fn exclude_blockers(edges: &[Vec<usize>], excluded: &[bool]) -> Vec<Vec<usize>> {
    edges
        .iter()
        .map(|list| list.iter().copied().filter(|&b| !excluded[b]).collect())
        .collect()
}

/// Which blockers need another creature in the declaration (CR 506.5).
struct Company {
    committed: bool,
    current: bool,
    remaining: Vec<bool>,
}

/// "Blocker B blocks attacker A if able" requirements (CR 509.1c), by index:
/// each entry is `(attacker, requirements on that pair)`.
struct PairRequirements {
    remaining: Vec<Vec<(usize, usize)>>,
    current: Vec<(usize, usize)>,
}

fn general_best_choices(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    decline_edges: Option<&[Vec<usize>]>,
    counts: &[usize],
    options: &[Option<usize>],
    (rewards, current_reward): (&[usize], usize),
    company: Option<&Company>,
    budget: Option<usize>,
    pairs: Option<&PairRequirements>,
) -> Vec<Option<usize>> {
    let mut counts = counts.to_vec();
    let committed = counts.iter().sum::<usize>();
    let mut blocked = vec![None; rules.len()];
    let remaining_pairs = pairs
        .map(|p| p.remaining.as_slice())
        .filter(|rows| rows.iter().any(|row| !row.is_empty()));
    let mut unrestricted = None;
    let mut remaining = |choice: Option<usize>| {
        let choice_edges = match choice {
            Some(i) => {
                counts[i] += 1;
                edges
            }
            None => decline_edges.unwrap_or(edges),
        };
        let mut solve = |edges: &[Vec<usize>], minimum| {
            let budget = budget.map(|paid| paid.saturating_sub(usize::from(choice.is_some())));
            block_requirement_bound(
                rules,
                edges,
                &counts,
                &mut blocked,
                rewards,
                remaining_pairs,
                minimum,
                budget,
            )
        };
        // Either at least two creatures block (possibly different attackers),
        // or every blocker with the restriction sits out.
        let bound = if let Some(company) = company {
            let minimum = 2usize.saturating_sub(committed + usize::from(choice.is_some()));
            let together = solve(choice_edges, minimum);
            if minimum == 0 || company.committed || (choice.is_some() && company.current) {
                together
            } else {
                // Only declining can suppress interchangeable blockers.
                let alone = if choice.is_none() && decline_edges.is_some() {
                    solve(&exclude_blockers(choice_edges, &company.remaining), 0)
                } else {
                    solve(
                        unrestricted
                            .get_or_insert_with(|| exclude_blockers(edges, &company.remaining)),
                        0,
                    )
                };
                together.max(alone)
            }
        } else {
            solve(choice_edges, 0)
        };
        if let Some(i) = choice {
            counts[i] -= 1;
        }
        bound
    };

    // For an unlimited, ungrouped attacker without rewards, another block
    // changes neither slots nor score. Only the current pair gain can differ.
    let mut shared_bound = None;
    maximizing_block_choices(options, |choice| {
        let bound = match choice {
            Some(i) if rules[i] == BlockRequirements::default() => {
                *shared_bound.get_or_insert_with(|| remaining(choice))
            }
            _ => remaining(choice),
        };
        bound.map(|score| {
            let gain = choice
                .zip(pairs)
                .map_or(0, |(i, pairs)| pair_count(&pairs.current, i));
            score + gain + usize::from(choice.is_some()) * current_reward
        })
    })
}

fn maximizing_block_choices(
    options: &[Option<usize>],
    mut bound: impl FnMut(Option<usize>) -> Option<usize>,
) -> Vec<Option<usize>> {
    let mut best = None;
    let mut legal = Vec::new();
    for &choice in options {
        let bound = bound(choice);
        if bound.is_some() && bound >= best {
            if bound > best {
                legal.clear();
                best = bound;
            }
            legal.push(choice);
        }
    }
    legal
}

fn no_minimum_matching(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    blockers: usize,
    counts: &[usize],
) -> (Vec<Option<usize>>, Vec<usize>, Vec<usize>, usize) {
    let mut slot_groups = Vec::with_capacity(rules.len() * 2);
    let mut capacity = Vec::with_capacity(rules.len());
    for (i, &r) in rules.iter().enumerate() {
        let cap = r.capacity(counts[i], edges[i].len());
        capacity.push(cap);
        if cap == 0 {
            continue;
        }
        if counts[i] == 0 && r.first > 0 {
            slot_groups.push((r.first + r.each, i, 1));
            if r.each > 0 && cap > 1 {
                slot_groups.push((r.each, i, cap - 1));
            }
        } else if r.each > 0 {
            slot_groups.push((r.each, i, cap));
        }
    }
    slot_groups.sort_unstable_by(|a, b| b.cmp(a));

    let mut assigned = vec![None; blockers];
    let mut matched = vec![0usize; rules.len()];
    let mut saturated = vec![false; rules.len()];
    let mut seen = vec![false; blockers];
    let mut score = 0usize;
    for (weight, attacker, count) in slot_groups {
        if saturated[attacker] {
            continue;
        }
        for _ in 0..count {
            seen.fill(false);
            if augment(
                attacker,
                &|i| edges[i].iter().copied(),
                &mut assigned,
                &mut seen,
            ) {
                matched[attacker] += 1;
                score += weight;
            } else {
                saturated[attacker] = true;
                break;
            }
        }
    }
    (assigned, matched, capacity, score)
}

/// Evaluate all candidate choices for the current blocker when no attacker has
/// menace. Solve one baseline transversal-matroid matching for `remaining`
/// blockers, evaluate every `Some(a)` via a single residual reachability pass,
/// and evaluate `None` against `decline_edges` when declining suppresses
/// interchangeable remaining blockers.
///
/// Assigning the current blocker to attacker `a` increases committed score by
/// `direct = r.each + [c == 0] * r.first` and decreases the weight of at most
/// one baseline slot on `a` (from `first + each` to `0` if `limited`, or to
/// `each` if unblocked with `first > 0`). By matroid sensitivity analysis,
/// lowering a matched slot's weight replaces it with the highest-weight
/// unmatched slot reachable to `a` in the residual graph (`u -> v` when some
/// `b in edges[u]` is assigned to `v`), or keeps the slot at its new weight.
fn no_minimum_best_choices(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    decline_edges: Option<&[Vec<usize>]>,
    blockers: usize,
    counts: &[usize],
    options: &[Option<usize>],
) -> Vec<Option<usize>> {
    let (assigned, matched, capacity, baseline_score) =
        no_minimum_matching(rules, edges, blockers, counts);
    let decline_score = decline_edges.map_or(baseline_score, |de| {
        no_minimum_matching(rules, de, blockers, counts).3
    });

    // Highest-weight unmatched slot on each attacker, then one descending-weight
    // traversal in the residual graph to find the best replacement for every
    // matched attacker simultaneously in O(A log A + E).
    let mut sources = Vec::new();
    for (j, &r) in rules.iter().enumerate() {
        if matched[j] < capacity[j] {
            let weight = r.next_reward(counts[j] + matched[j]);
            if weight > 0 {
                sources.push((weight, j));
            }
        }
    }
    sources.sort_unstable_by(|a, b| b.cmp(a));

    let mut best_repl = vec![0usize; rules.len()];
    let mut visited = vec![false; rules.len()];
    let mut stack = Vec::new();
    for (weight, start) in sources {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        best_repl[start] = weight;
        stack.push(start);
        while let Some(u) = stack.pop() {
            for &b in &edges[u] {
                if let Some(v) = assigned[b] {
                    if !visited[v] {
                        visited[v] = true;
                        best_repl[v] = weight;
                        stack.push(v);
                    }
                }
            }
        }
    }

    maximizing_block_choices(options, |choice| {
        let score = match choice {
            None => decline_score,
            Some(a) => {
                let r = rules[a];
                let c = counts[a];
                let delta = if c == 0 && (r.limited || r.first > 0) && matched[a] > 0 {
                    let new_weight = if r.limited { 0 } else { r.each };
                    best_repl[a].max(new_weight)
                } else {
                    r.next_reward(c)
                };
                baseline_score + delta
            }
        };
        Some(score)
    })
}

/// Identical blocking slots on one attacker.
struct SlotGroup {
    required: bool,
    reward: usize,
    attacker: usize,
    count: usize,
}

fn requirement_slots(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    counts: &[usize],
    blocked: &[Option<bool>],
    valued: bool,
    min_matched: usize,
) -> Option<(usize, usize, Vec<SlotGroup>)> {
    // Even zero-value slots can supply a required partner.
    let mut slot_groups = Vec::with_capacity(if valued { rules.len() } else { 0 });
    // Scores are scaled so a group of `min_blockers` earns the first-block
    // bonus in equal shares; a legal completion scores whole requirements.
    let scale = rules
        .iter()
        .filter(|r| r.min_blockers >= 2)
        .fold(2, |scale, r| lcm(scale, r.min_blockers));
    let mut score = 0;
    for (i, r) in rules.iter().enumerate() {
        let n = counts[i];
        score += scale * (usize::from(n > 0) * r.first + n * r.each);
        if blocked[i] == Some(false) {
            continue;
        }
        let grouped = r.min_blockers >= 2;
        let required = if grouped && (n > 0 || blocked[i] == Some(true)) {
            r.min_blockers.saturating_sub(n)
        } else {
            0
        };
        let capacity = r.capacity(n, edges[i].len());
        if required > capacity {
            return None;
        }
        if capacity == 0 || (grouped && n + capacity < r.min_blockers) {
            continue;
        }
        // Required slots and first-block bonuses are both prefixes. If both
        // apply, no blocker is committed yet and both span the full minimum.
        let first_slots = if n == 0 && r.first > 0 {
            r.min_blockers.max(1)
        } else {
            0
        };
        let head = required.max(first_slots);
        let each = scale * r.each;
        if head > 0 {
            let bonus = if first_slots > 0 {
                r.first * (scale / first_slots)
            } else {
                0
            };
            slot_groups.push(SlotGroup {
                required: required > 0,
                reward: each + bonus,
                attacker: i,
                count: head,
            });
        }
        if capacity > head && (valued || min_matched > 0 || each > 0) {
            slot_groups.push(SlotGroup {
                required: false,
                reward: each,
                attacker: i,
                count: capacity - head,
            });
        }
    }
    Some((scale, score, slot_groups))
}

/// Match remaining blockers to slots on attackers. The first slot earns all
/// "must be blocked" requirements and every slot earns all lure requirements.
/// Without pair requirements, slots matchable to distinct blockers form a transversal matroid: taking
/// the highest-value augmentable slot first maximizes total reward. Mandatory
/// slots (an attacker with a minimum group already committed to being blocked) go first.
///
/// A relaxed optimum with fewer blockers than the minimum on an undecided
/// attacker bounds both legal alternatives: leave it open, or insist on the
/// full group. Only those ambiguous attackers branch; ordinary declarations use one match.
fn block_requirement_bound(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    counts: &[usize],
    blocked: &mut [Option<bool>],
    rewards: &[usize],
    pairs: Option<&[Vec<(usize, usize)>]>,
    min_matched: usize,
    max_matched: Option<usize>,
) -> Option<usize> {
    let limit = max_matched.map_or(rewards.len(), |max| max.min(rewards.len()));
    if limit < min_matched {
        return None;
    }
    let rewards_blockers = rewards.iter().any(|&reward| reward > 0);
    let valued = rewards_blockers || pairs.is_some();
    let (scale, mut score, mut slot_groups) =
        requirement_slots(rules, edges, counts, blocked, valued, min_matched)?;
    if slot_groups.is_empty() {
        return (min_matched == 0).then_some(score / scale);
    }
    let mut total = counts.to_vec();
    if let Some(pairs) = pairs {
        score += pair_requirement_bound(
            rules,
            edges,
            rewards,
            pairs,
            &slot_groups,
            scale,
            min_matched,
            limit,
            &mut total,
        )?;
    } else {
        slot_groups.sort_unstable_by_key(|group| {
            std::cmp::Reverse((
                group.required,
                group.reward,
                group.reward == 0 && rules[group.attacker].min_blockers < 2,
                group.attacker,
                group.count,
            ))
        });
        let mut assigned = vec![None; rewards.len()];
        let mut seen = vec![false; rewards.len()];
        let mut matched = 0;
        let mut saturated = vec![false; rules.len()];
        'groups: for group in slot_groups {
            let attacker = group.attacker;
            if saturated[attacker] {
                continue;
            }
            for _ in 0..group.count {
                if !group.required
                    && group.reward == 0
                    && !rewards_blockers
                    && matched >= min_matched
                {
                    break 'groups;
                }
                // Required slots sort first, including any left in this group.
                if matched == limit {
                    if group.required {
                        return None;
                    }
                    break 'groups;
                }
                seen.fill(false);
                if augment(
                    attacker,
                    &|i| edges[i].iter().copied(),
                    &mut assigned,
                    &mut seen,
                ) {
                    matched += 1;
                    total[attacker] += 1;
                    score += group.reward;
                } else if group.required {
                    return None;
                } else {
                    // Later slots have the same neighbors and must preserve every
                    // slot already matched, so they cannot succeed either.
                    saturated[attacker] = true;
                    break;
                }
            }
        }
        if matched < min_matched {
            return None;
        }
        if rewards_blockers {
            score += scale * best_blocker_reward(edges, counts, &total, rewards);
        }
    }
    if let Some(i) = rules
        .iter()
        .enumerate()
        .position(|(i, r)| r.min_blockers >= 2 && total[i] > 0 && total[i] < r.min_blockers)
    {
        debug_assert_eq!(counts[i], 0);
        let mut best = None;
        for decided in [true, false] {
            blocked[i] = Some(decided);
            let branch = block_requirement_bound(
                rules,
                edges,
                counts,
                blocked,
                rewards,
                pairs,
                min_matched,
                max_matched,
            );
            best = best.max(branch);
            // The relaxed optimum bounds both branches.
            if best == Some(score / scale) {
                break;
            }
        }
        blocked[i] = None;
        best
    } else {
        Some(score / scale)
    }
}

/// Times `blocker`-style `(attacker, count)` requirements name `attacker`.
fn pair_count(pairs: &[(usize, usize)], attacker: usize) -> usize {
    pairs
        .iter()
        .find_map(|&(a, count)| (a == attacker).then_some(count))
        .unwrap_or(0)
}

/// Gain added to every slot that must fill, so maximum gain fills them first.
const REQUIRED_SLOT: i64 = 1 << 40;

/// `block_requirement_bound` when a blocker also earns for blocking a
/// specific attacker (CR 509.1c "blocks that creature if able"). Slot rewards
/// and per-pair rewards no longer separate, so the remaining blockers are an
/// assignment problem: successive max-gain augmenting paths give the best total
/// for every number of blockers, and its gains only shrink, so stopping when
/// the next gain is not positive (and the minimum is met) is optimal.
fn pair_requirement_bound(
    rules: &[BlockRequirements],
    edges: &[Vec<usize>],
    rewards: &[usize],
    pairs: &[Vec<(usize, usize)>],
    slot_groups: &[SlotGroup],
    scale: usize,
    min_matched: usize,
    limit: usize,
    blocks: &mut [usize],
) -> Option<usize> {
    let blockers = rewards.len();
    let (source, sink) = (0, 1 + blockers + edges.len());
    // With no minimum, an unrewarded block on a default attacker can
    // always be dropped. Reserve only for potential scoring edges there.
    let optional = |i: usize| min_matched == 0 && rules[i] == BlockRequirements::default();
    let rewarded = rewards.iter().filter(|&&r| r > 0).count();
    let edge_bound = edges
        .iter()
        .enumerate()
        .map(|(i, list)| {
            if optional(i) {
                list.len().min(rewarded)
            } else {
                list.len()
            }
        })
        .sum::<usize>()
        + if min_matched == 0 {
            pairs.iter().map(Vec::len).sum()
        } else {
            0
        };
    let mut flow = MaxGainFlow::new(sink + 1, blockers + edge_bound + slot_groups.len());
    for blocker in 0..blockers {
        flow.arc(source, 1 + blocker, 1, 0);
    }
    for (attacker, list) in edges.iter().enumerate() {
        for &blocker in list {
            let gain = scale * (rewards[blocker] + pair_count(&pairs[blocker], attacker));
            if gain == 0 && optional(attacker) {
                continue;
            }
            flow.arc(1 + blocker, 1 + blockers + attacker, 1, gain as i64);
        }
    }
    let slots = slot_groups
        .iter()
        .map(|group| {
            let bonus = if group.required { REQUIRED_SLOT } else { 0 };
            flow.arc(
                1 + blockers + group.attacker,
                sink,
                group.count,
                group.reward as i64 + bonus,
            )
        })
        .collect::<Vec<_>>();
    let mut matched = 0;
    let mut total = 0i64;
    while matched < limit {
        let Some(gain) = flow.best_path(source, sink) else {
            break;
        };
        if gain <= 0 && matched >= min_matched {
            break;
        }
        flow.push(source, sink);
        matched += 1;
        total += gain;
    }
    if matched < min_matched {
        return None;
    }
    for (arc, group) in slots.into_iter().zip(slot_groups) {
        let filled = flow.flow(arc);
        if group.required {
            if filled < group.count {
                return None;
            }
            total -= REQUIRED_SLOT * group.count as i64;
        }
        blocks[group.attacker] += filled;
    }
    usize::try_from(total).ok()
}

/// Max-gain augmenting paths on a unit-capacity source (SPFA; the residual
/// graph of successive best paths has no positive cycle).
struct MaxGainFlow {
    head: Vec<usize>,
    arcs: Vec<FlowArc>,
    best: Vec<i64>,
    via: Vec<usize>,
    queued: Vec<bool>,
    queue: std::collections::VecDeque<usize>,
}

struct FlowArc {
    next: usize,
    to: usize,
    capacity: usize,
    gain: i64,
}

impl MaxGainFlow {
    const END: usize = usize::MAX;

    fn new(nodes: usize, arcs: usize) -> Self {
        Self {
            head: vec![Self::END; nodes],
            arcs: Vec::with_capacity(2 * arcs),
            best: vec![i64::MIN; nodes],
            via: vec![Self::END; nodes],
            queued: vec![false; nodes],
            queue: std::collections::VecDeque::with_capacity(nodes),
        }
    }

    /// Add an arc and its residual twin; returns the arc id.
    fn arc(&mut self, from: usize, to: usize, capacity: usize, gain: i64) -> usize {
        let id = self.arcs.len();
        self.arcs.push(FlowArc {
            next: self.head[from],
            to,
            capacity,
            gain,
        });
        self.head[from] = id;
        self.arcs.push(FlowArc {
            next: self.head[to],
            to: from,
            capacity: 0,
            gain: -gain,
        });
        self.head[to] = id + 1;
        id
    }

    /// Units pushed through arc `id`.
    fn flow(&self, id: usize) -> usize {
        self.arcs[id ^ 1].capacity
    }

    fn best_path(&mut self, source: usize, sink: usize) -> Option<i64> {
        // Each search drains the queue and overwrites via for all reached nodes.
        self.best.fill(i64::MIN);
        self.best[source] = 0;
        self.queue.push_back(source);
        self.queued[source] = true;
        while let Some(node) = self.queue.pop_front() {
            self.queued[node] = false;
            let mut id = self.head[node];
            while id != Self::END {
                let arc = &self.arcs[id];
                let next = arc.to;
                if arc.capacity > 0 && self.best[node] + arc.gain > self.best[next] {
                    self.best[next] = self.best[node] + arc.gain;
                    self.via[next] = id;
                    if !std::mem::replace(&mut self.queued[next], true) {
                        self.queue.push_back(next);
                    }
                }
                id = arc.next;
            }
        }
        (self.best[sink] != i64::MIN).then_some(self.best[sink])
    }

    fn push(&mut self, source: usize, mut node: usize) {
        while node != source {
            let id = self.via[node];
            self.arcs[id].capacity -= 1;
            self.arcs[id ^ 1].capacity += 1;
            node = self.arcs[id ^ 1].to;
        }
    }
}

fn lcm(a: usize, b: usize) -> usize {
    fn gcd(a: usize, b: usize) -> usize {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    a / gcd(a, b) * b
}

/// Every matched attacker slot can stay matched while optimizing which
/// blockers fill those slots. The matched slots form a full-rank basis
/// because the first matching also considers slots with zero reward.
fn best_blocker_reward(
    edges: &[Vec<usize>],
    counts: &[usize],
    total: &[usize],
    rewards: &[usize],
) -> usize {
    let mut choices = vec![Vec::new(); rewards.len()];
    let mut slot = 0;
    for (attacker, edges) in edges.iter().enumerate() {
        let added = total[attacker] - counts[attacker];
        if added == 0 {
            continue;
        }
        for &blocker in edges {
            if rewards[blocker] > 0 {
                choices[blocker].extend(slot..slot + added);
            }
        }
        slot += added;
    }
    let mut required: Vec<_> = rewards
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, reward)| reward > 0)
        .collect();
    required.sort_unstable_by_key(|&(_, reward)| std::cmp::Reverse(reward));
    let mut assigned = vec![None; slot];
    let mut seen = vec![false; slot];
    let mut score = 0;
    for (blocker, reward) in required {
        seen.fill(false);
        if augment(
            blocker,
            &|i| choices[i].iter().copied(),
            &mut assigned,
            &mut seen,
        ) {
            score += reward;
        }
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enumerate(
        rules: &[BlockRequirements],
        edges: &[Vec<usize>],
        counts: &mut [usize],
        rewards: &[usize],
        needs_partner: &[bool],
        restricted: bool,
        pairs: &[Vec<(usize, usize)>],
    ) -> Option<usize> {
        let Some((&reward, remaining)) = rewards.split_last() else {
            if restricted && counts.iter().sum::<usize>() < 2 {
                return None;
            }
            return rules.iter().zip(counts.iter()).try_fold(0, |sum, (r, &n)| {
                (!(r.min_blockers > 0 && n > 0 && n < r.min_blockers || r.limited && n > 1))
                    .then_some(sum + usize::from(n > 0) * r.first + n * r.each)
            });
        };
        let blocker = remaining.len();
        let recurse = |counts: &mut [usize], restricted| {
            enumerate(
                rules,
                edges,
                counts,
                remaining,
                needs_partner,
                restricted,
                pairs,
            )
        };
        let mut best = recurse(counts, restricted);
        for (i, eligible) in edges.iter().enumerate() {
            if eligible.contains(&blocker) {
                counts[i] += 1;
                let score = recurse(counts, restricted || needs_partner[blocker]);
                let gain = pair_count(&pairs[blocker], i);
                best = best.max(score.map(|score| score + reward + gain));
                counts[i] -= 1;
            }
        }
        best
    }

    #[test]
    fn cant_block_alone_agrees_with_all_small_block_declarations() {
        // Two attackers, current blocker and two more. On decline the first
        // remaining blocker is suppressed as an interchangeable copy.
        for mask in 0..16 {
            let edges: Vec<Vec<_>> = (0..2)
                .map(|i| (0..2).filter(|b| mask & (1 << (2 * i + b)) != 0).collect())
                .collect();
            let decline: Vec<Vec<_>> = edges
                .iter()
                .map(|e| e.iter().copied().filter(|&b| b != 0).collect())
                .collect();
            for flags in 0..36 {
                let rules = [0, 1].map(|i| BlockRequirements {
                    first: if i == 0 { flags % 2 } else { 0 },
                    each: i,
                    min_blockers: [0, 2, 3][(flags / [1, 3][i]) % 3],
                    limited: flags / 9 & (1 << i) != 0,
                });
                for counts in [[0, 0], [1, 0], [0, 1], [1, 1]] {
                    let options: Vec<_> = (0..2)
                        .filter(|&i| !rules[i].limited || counts[i] == 0)
                        .map(Some)
                        .chain([None])
                        .collect();
                    for alone in 0..16 {
                        let company = Company {
                            committed: counts != [0, 0] && alone & 8 != 0,
                            current: alone & 4 != 0,
                            remaining: vec![alone & 1 != 0, alone & 2 != 0],
                        };
                        for rewards in [[0, 0, 0], [1, 2, 1]] {
                            let expected = maximizing_block_choices(&options, |choice| {
                                let mut total = counts;
                                let lists = if let Some(i) = choice {
                                    total[i] += 1;
                                    &edges
                                } else {
                                    &decline
                                };
                                let restricted =
                                    company.committed || choice.is_some() && company.current;
                                enumerate(
                                    &rules,
                                    lists,
                                    &mut total,
                                    &rewards[..2],
                                    &company.remaining,
                                    restricted,
                                    &[vec![], vec![]],
                                )
                                .map(|score| score + if choice.is_some() { rewards[2] } else { 0 })
                            });
                            let actual = general_best_choices(
                                &rules,
                                &edges,
                                Some(&decline),
                                &counts,
                                &options,
                                (&rewards[..2], rewards[2]),
                                Some(&company),
                                None,
                                None,
                            );
                            assert_eq!(
                                actual, expected,
                                "mask={mask} flags={flags} counts={counts:?} alone={alone} rewards={rewards:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn block_budget_bounds_cant_block_alone_partner_in_menace_group() {
        let mut rules = [BlockRequirements::default(); 2];
        rules[0].min_blockers = 2;
        // The only partner can block just the Menace attacker.
        let edges = vec![vec![0], vec![]];
        let company = Company {
            committed: false,
            current: true,
            remaining: vec![true],
        };
        let options = [Some(0), Some(1), None];
        let choices = |budget| {
            general_best_choices(
                &rules,
                &edges,
                None,
                &[0; 2],
                &options,
                (&[0], 0),
                Some(&company),
                Some(budget),
                None,
            )
        };
        // Two payable blocks finish the Menace group.
        assert_eq!(choices(2), [Some(0), None]);
        // One payable block can neither finish it nor satisfy CantBlockAlone.
        assert_eq!(choices(1), [None]);
    }

    #[test]
    fn cant_block_alone_wide_board_beyond_enumeration_cap() {
        let mut rules = [BlockRequirements::default(); 5];
        rules[0].first = 1;
        let edges = vec![(0..9).collect::<Vec<_>>(); 5];
        let company = Company {
            committed: false,
            current: true,
            remaining: vec![true; 9],
        };
        let options = [Some(0), Some(1), Some(2), Some(3), Some(4), None];
        // A required blocker can choose any attacker, even when all other
        // copies would be suppressed on decline.
        assert_eq!(
            general_best_choices(
                &rules,
                &edges,
                Some(&vec![vec![]; 5]),
                &[0; 5],
                &options,
                (&[0; 9], 1),
                Some(&company),
                None,
                None,
            ),
            options[..5]
        );
        // No eligible partner, despite nine remaining creatures.
        assert_eq!(
            general_best_choices(
                &rules,
                &vec![vec![]; 5],
                None,
                &[0; 5],
                &options,
                (&[0; 9], 1),
                Some(&company),
                None,
                None,
            ),
            [None]
        );
    }

    #[test]
    fn cant_block_alone_combined_exigent_requirements() {
        let rules = [
            BlockRequirements {
                min_blockers: 2,
                first: 1,
                ..Default::default()
            },
            BlockRequirements {
                limited: true,
                each: 1,
                ..Default::default()
            },
        ];
        let company = Company {
            committed: false,
            current: true,
            remaining: vec![false, false],
        };
        // Only the current blocker can join the first to satisfy Menace
        // while leaving the second for the single-blocker lure.
        assert_eq!(
            general_best_choices(
                &rules,
                &[vec![0], vec![0, 1]],
                None,
                &[0, 0],
                &[Some(0), Some(1), None],
                (&[0, 0], 1),
                Some(&company),
                None,
                None,
            ),
            [Some(0)]
        );
    }

    /// Exhaust all two-attacker / four-blocker edge sets and declarations,
    /// including fixed prefixes. Count each overlapping requirement separately.
    #[test]
    fn matching_agrees_with_all_small_block_declarations() {
        for mask in 0..256 {
            let edges: Vec<Vec<_>> = (0..2)
                .map(|i| (0..4).filter(|b| mask & (1 << (4 * i + b)) != 0).collect())
                .collect();
            // Per attacker: no minimum, menace (2), or "three or more".
            for flags in 0..36 {
                let rules: Vec<_> = (0..2)
                    .map(|i| BlockRequirements {
                        first: 2 - i,
                        each: i,
                        min_blockers: [0, 2, 3][(flags / [1, 3][i]) % 3],
                        limited: flags / 9 & (1 << i) != 0,
                    })
                    .collect();
                for mut counts in [[0, 0], [1, 0], [0, 1], [1, 1]] {
                    for rewards in [[0, 0, 0, 0], [1, 0, 0, 0], [2, 1, 3, 1]] {
                        let expected = enumerate(
                            &rules,
                            &edges,
                            &mut counts,
                            &rewards,
                            &[false; 4],
                            false,
                            &vec![vec![]; 4],
                        );
                        assert_eq!(
                            block_requirement_bound(
                                &rules,
                                &edges,
                                &counts,
                                &mut [None; 2],
                                &rewards,
                                None,
                                0,
                                None,
                            ),
                            expected,
                            "edges={mask}, rules={flags}, counts={counts:?}, rewards={rewards:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn last_rewarded_blocker_cannot_complete_two_menace_groups() {
        let menace = BlockRequirements {
            min_blockers: 2,
            ..Default::default()
        };
        // The first group already has one blocker. Starting the second
        // would require the last blocker to complete both groups.
        assert_eq!(
            general_best_choices(
                &[menace, menace, BlockRequirements::default()],
                &[vec![0], vec![0], vec![0]],
                None,
                &[1, 0, 0],
                &[Some(2), Some(1), None, Some(0)],
                (&[1], 0),
                None,
                None,
                None,
            ),
            [Some(2), None, Some(0)]
        );
    }

    #[test]
    fn committed_minimum_without_bonus_still_reserves_blockers() {
        let rules = [
            BlockRequirements {
                min_blockers: 3,
                ..Default::default()
            },
            BlockRequirements {
                each: 2,
                ..Default::default()
            },
        ];
        // Only the third blocker can earn the other attacker's reward.
        assert_eq!(
            block_requirement_bound(
                &rules,
                &[vec![0, 1], vec![0, 1, 2]],
                &[1, 0],
                &mut [None; 2],
                &[0, 1, 0],
                None,
                0,
                None,
            ),
            Some(3)
        );
    }

    #[test]
    fn saturated_attackers_leave_other_blockers_available() {
        let lure = |each| BlockRequirements {
            each,
            ..Default::default()
        };
        // The first attacker takes both neighbors of the second. The
        // third still earns its lure and the remaining blocker's reward.
        assert_eq!(
            block_requirement_bound(
                &[lure(3), lure(2), lure(1)],
                &[vec![0, 1], vec![0, 1], vec![2]],
                &[0; 3],
                &mut [None; 3],
                &[0, 0, 1],
                None,
                0,
                None,
            ),
            Some(8)
        );
    }

    #[test]
    fn uniform_groups_preserve_all_maximizing_prefixes() {
        let rules = [3, 0, 2].map(|min_blockers| BlockRequirements {
            first: 2,
            min_blockers,
            ..Default::default()
        });
        let options = [Some(2), Some(0), Some(1), None];
        for supply in 0..=6 {
            // A common subset can contain holes after filtering blocker identities.
            let edges = vec![(0..supply).map(|i| 2 * i).collect::<Vec<_>>(); 3];
            let rewards = vec![0; supply * 2];
            for on_decline in 0..=supply {
                let decline = vec![edges[0][..on_decline].to_vec(); 3];
                for counts in [[0, 0, 0], [1, 0, 1], [2, 0, 0], [3, 1, 2], [4, 0, 1]] {
                    let expected = general_best_choices(
                        &rules,
                        &edges,
                        Some(&decline),
                        &counts,
                        &options,
                        (&rewards, 0),
                        None,
                        None,
                        None,
                    );
                    assert_eq!(
                        uniform_group_choices(&rules, &edges, Some(&decline), &counts, &options),
                        Some(expected),
                        "supply={supply}, on_decline={on_decline}, counts={counts:?}",
                    );
                }
            }
        }
        // Equal numbers of eligible blockers need not mean the same blockers.
        let different_edges = [vec![0], vec![1], vec![0]];
        assert!(uniform_group_choices(&rules, &different_edges, None, &[0; 3], &options).is_none());
    }

    /// Exhaust three-attacker / three-blocker no-minimum declarations across
    /// mixed first/each weights, limited flags, prefixes, and current-blocker
    /// option subsets to verify the residual solver against general re-solving.
    #[test]
    fn no_minimum_residual_solver_agrees_with_general_bound() {
        let rule_profiles = [
            BlockRequirements {
                first: 0,
                each: 0,
                min_blockers: 0,
                limited: false,
            },
            BlockRequirements {
                first: 1,
                each: 0,
                min_blockers: 0,
                limited: false,
            },
            BlockRequirements {
                first: 2,
                each: 0,
                min_blockers: 0,
                limited: true,
            },
            BlockRequirements {
                first: 0,
                each: 1,
                min_blockers: 0,
                limited: false,
            },
            BlockRequirements {
                first: 1,
                each: 1,
                min_blockers: 0,
                limited: false,
            },
            BlockRequirements {
                first: 2,
                each: 1,
                min_blockers: 0,
                limited: true,
            },
        ];
        // Test all 2^9 = 512 bipartite edge graphs on 3 attackers x 3 remaining blockers.
        for mask in 0..512usize {
            let edges: Vec<Vec<_>> = (0..3)
                .map(|i| (0..3).filter(|b| mask & (1 << (3 * i + b)) != 0).collect())
                .collect();
            for &(r0, r1, r2) in &[
                (1, 1, 1),
                (1, 2, 3),
                (2, 4, 5),
                (0, 4, 5),
                (3, 4, 2),
                (5, 5, 1),
            ] {
                let rules = [rule_profiles[r0], rule_profiles[r1], rule_profiles[r2]];
                for counts in [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 0, 1], [2, 0, 0]] {
                    if rules.iter().zip(counts).any(|(r, c)| r.limited && c > 1) {
                        continue;
                    }
                    let options: Vec<_> = (0..3)
                        .filter(|&i| !(rules[i].limited && counts[i] >= 1))
                        .map(Some)
                        .chain([None])
                        .collect();
                    let fast = no_minimum_best_choices(&rules, &edges, None, 3, &counts, &options);
                    let slow = general_best_choices(
                        &rules,
                        &edges,
                        None,
                        &counts,
                        &options,
                        (&[0; 3], 0),
                        None,
                        None,
                        None,
                    );
                    assert_eq!(
                        fast, slow,
                        "mask={mask}, rules=({r0},{r1},{r2}), counts={counts:?}, options={options:?}"
                    );
                    // Also verify when declining suppresses blocker 0 (and blocker 1).
                    let decline_edges: Vec<Vec<usize>> = edges
                        .iter()
                        .map(|list| list.iter().copied().filter(|&b| b == 2).collect())
                        .collect();
                    let fast_d = no_minimum_best_choices(
                        &rules,
                        &edges,
                        Some(&decline_edges),
                        3,
                        &counts,
                        &options,
                    );
                    let slow_d = general_best_choices(
                        &rules,
                        &edges,
                        Some(&decline_edges),
                        &counts,
                        &options,
                        (&[0; 3], 0),
                        None,
                        None,
                        None,
                    );
                    assert_eq!(
                        fast_d, slow_d,
                        "decline mask={mask}, rules=({r0},{r1},{r2}), counts={counts:?}"
                    );
                }
            }
        }
    }

    /// Every blocker assignment on small boards, scored directly: slot rewards,
    /// menace/limited groups, "can't block alone" companions, per-blocker
    /// rewards, and blocker-attacker pair requirements.
    #[test]
    fn pair_requirements_agree_with_all_small_block_declarations() {
        let profiles = [
            BlockRequirements::default(),
            BlockRequirements {
                first: 1,
                each: 1,
                ..Default::default()
            },
            BlockRequirements {
                each: 1,
                min_blockers: 2,
                ..Default::default()
            },
            BlockRequirements {
                first: 2,
                limited: true,
                ..Default::default()
            },
        ];
        let pair_sets: [[Vec<(usize, usize)>; 3]; 5] = [
            [vec![], vec![], vec![]],
            [vec![(0, 1)], vec![(1, 1)], vec![]],
            [vec![(0, 1)], vec![(0, 2)], vec![(1, 1)]],
            [vec![(1, 1)], vec![(1, 1)], vec![(0, 1), (1, 1)]],
            [vec![(0, 1), (1, 1)], vec![], vec![(0, 1)]],
        ];
        for mask in 0..16usize {
            let edges: Vec<Vec<_>> = (0..2)
                .map(|i| (0..2).filter(|b| mask & (1 << (2 * i + b)) != 0).collect())
                .collect();
            let decline: Vec<Vec<_>> = edges
                .iter()
                .map(|e| e.iter().copied().filter(|&b| b != 0).collect())
                .collect();
            for (r0, r1) in [(0, 0), (1, 0), (2, 1), (2, 2), (3, 2), (1, 3), (0, 2)] {
                let rules = [profiles[r0], profiles[r1]];
                for counts in [[0, 0], [1, 0], [0, 1]] {
                    let options: Vec<_> = (0..2)
                        .filter(|&i| !rules[i].limited || counts[i] == 0)
                        .map(Some)
                        .chain([None])
                        .collect();
                    for pairs in &pair_sets {
                        for current in [vec![], vec![(0, 1)], vec![(1, 2)], vec![(0, 1), (1, 2)]] {
                            for alone in [0, 1, 3, 4 | 1, 8 | 2] {
                                let company = (alone != 0).then(|| Company {
                                    committed: counts != [0, 0] && alone & 8 != 0,
                                    current: alone & 4 != 0,
                                    remaining: vec![alone & 1 != 0, alone & 2 != 0],
                                });
                                for rewards in [[0, 0, 0], [1, 0, 1]] {
                                    let blocker_pairs = PairRequirements {
                                        remaining: pairs[..2].to_vec(),
                                        current: current.clone(),
                                    };
                                    let expected = maximizing_block_choices(&options, |choice| {
                                        let mut total = counts;
                                        let lists = if let Some(i) = choice {
                                            total[i] += 1;
                                            &edges
                                        } else {
                                            &decline
                                        };
                                        let restricted = company.as_ref().is_some_and(|c| {
                                            c.committed || choice.is_some() && c.current
                                        });
                                        let needs = company
                                            .as_ref()
                                            .map_or(vec![false; 2], |c| c.remaining.clone());
                                        enumerate(
                                            &rules,
                                            lists,
                                            &mut total,
                                            &rewards[..2],
                                            &needs,
                                            restricted,
                                            &blocker_pairs.remaining,
                                        )
                                        .map(|score| {
                                            score
                                                + choice.map_or(0, |i| {
                                                    rewards[2] + pair_count(&current, i)
                                                })
                                        })
                                    });
                                    let actual = general_best_choices(
                                        &rules,
                                        &edges,
                                        Some(&decline),
                                        &counts,
                                        &options,
                                        (&rewards[..2], rewards[2]),
                                        company.as_ref(),
                                        None,
                                        Some(&blocker_pairs),
                                    );
                                    assert_eq!(
                                        actual, expected,
                                        "mask={mask} rules=({r0},{r1}) counts={counts:?} \
                                         pairs={pairs:?} current={current:?} alone={alone} \
                                         rewards={rewards:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pair_requirements_on_a_wide_board_stay_polynomial() {
        // Eight attackers, sixteen remaining blockers: blocker b must block
        // attacker b % 8 and can block any attacker.
        let rules = [BlockRequirements::default(); 8];
        let edges: Vec<Vec<usize>> = (0..8).map(|_| (0..16).collect()).collect();
        let pairs = PairRequirements {
            remaining: (0..16).map(|b| vec![(b % 8, 1)]).collect(),
            current: vec![(3, 1)],
        };
        let options: Vec<_> = (0..8).map(Some).chain([None]).collect();
        let choices = general_best_choices(
            &rules,
            &edges,
            None,
            &[0; 8],
            &options,
            (&[0; 16], 0),
            None,
            None,
            Some(&pairs),
        );
        // Every pair can be met by the other blockers, so only the current
        // blocker's own requirement decides: block attacker 3.
        assert_eq!(choices, vec![Some(3)]);
    }
}
