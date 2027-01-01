use super::*;
use crate::state::permanent::Permanent;
use std::hash::{Hash, Hasher};

/// Between native transitions, rules can read these payment resources. Keep
/// the full continuation for equality, but hash only rules identities so
/// fork ids and event order never enter the memo hash.
struct CoupledMemoKey {
    permanents: Vec<Option<Permanent>>,
    /// Once-each-turn abilities already used this turn.
    ability_uses: crate::flow::turn::TurnAbilityCounts,
    life: [i32; 2],
    history: [crate::flow::turn::PlayerTurnHistory; 2],
    arrivals: Vec<(ObjectId, GraveyardArrival)>,
    damage: crate::flow::turn::DamageHistory,
    effects: crate::state::effect::EffectRecords,
    zones: [[Vec<ObjectId>; 2]; 3],
    pool: Mana,
    obligations: Vec<Obligation>,
    continuation: Option<Box<SuspendedResolution>>,
    prefix_taps: Option<usize>,
}

#[derive(Default)]
struct MemoScratch {
    zones: [[Vec<ObjectId>; 2]; 3],
    arrivals: Vec<(ObjectId, GraveyardArrival)>,
}

struct Probe<'a> {
    game: &'a Game,
    pool: &'a Mana,
    obligations: &'a [Obligation],
    prefix_taps: Option<usize>,
    zones: &'a [[Vec<ObjectId>; 2]; 3],
    arrivals: &'a [(ObjectId, GraveyardArrival)],
}

impl MemoScratch {
    fn probe<'a>(
        &'a mut self,
        game: &'a Game,
        player: PlayerId,
        obligations: &'a [Obligation],
        prefix_taps: Option<usize>,
        track_hand: bool,
    ) -> Probe<'a> {
        let state = &game.state;
        let tracked = if track_hand {
            &[ZoneType::Graveyard, ZoneType::Exile, ZoneType::Hand][..]
        } else {
            for objects in &mut self.zones[2] {
                objects.clear();
            }
            &[ZoneType::Graveyard, ZoneType::Exile][..]
        };
        for (seats, &zone) in self.zones.iter_mut().zip(tracked) {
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

#[cfg(test)]
thread_local! {
    pub(super) static FREEZES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Probe<'_> {
    fn freeze(&self) -> CoupledMemoKey {
        #[cfg(test)]
        FREEZES.with(|count| count.set(count.get() + 1));
        let state = &self.game.state;
        CoupledMemoKey {
            permanents: state.permanents.0.clone(),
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

    fn matches(&self, key: &CoupledMemoKey) -> bool {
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
                .iter()
                .zip(&state.permanents.0)
                .all(|(stored, live)| stored == live)
    }

    fn hash(&self) -> u64 {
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
            p.ability_history.hash(hash);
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
        // Nested mana fees can reserve different sources in different orders
        // without changing the board or pool until the innermost fee is paid.
        if let Some(saved) = &state.suspended_decision {
            let mut decision = &saved.decision;
            loop {
                std::mem::discriminant(decision).hash(hash);
                let caller = match decision {
                    Decision::ManaUpfront {
                        permanent,
                        ability_index,
                        activation,
                        resume,
                        ..
                    } => {
                        (permanent, ability_index, activation.announced_x).hash(hash);
                        if activation.forage {
                            activation.forage.hash(hash);
                            for object in activation.graveyard_cards() {
                                object.hash(hash);
                            }
                        }
                        resume
                    }
                    Decision::ManaChoice {
                        production, resume, ..
                    } => {
                        match production {
                            ManaProduction::Output { source, .. } => source.hash(hash),
                            ManaProduction::Split { source, split, .. } => {
                                (source, split.remaining, split.selected).hash(hash);
                            }
                            ManaProduction::Bonus { source, .. } => source.hash(hash),
                        }
                        resume
                    }
                    _ => break,
                };
                let Some(parent) = caller.as_deref() else {
                    break;
                };
                decision = parent;
            }
        }
        hasher.finish()
    }
}

#[derive(Default)]
pub(super) struct CoupledMemoTable {
    scratch: MemoScratch,
    failures: Failures,
    track_hand: bool,
}

#[derive(Default)]
struct Failures {
    heads: FastHashMap<u64, usize>,
    records: Vec<(CoupledMemoKey, Option<usize>)>,
}

impl CoupledMemoTable {
    pub(super) fn with_hand(track_hand: bool) -> Self {
        Self {
            track_hand,
            ..Self::default()
        }
    }

    pub(super) fn miss(
        &mut self,
        game: &Game,
        player: PlayerId,
        obligations: &[Obligation],
        prefix: Option<usize>,
    ) -> Option<u64> {
        let probe = self
            .scratch
            .probe(game, player, obligations, prefix, self.track_hand);
        let hash = probe.hash();
        (!self.failures.contains(hash, &probe)).then_some(hash)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.failures.records.len()
    }

    pub(super) fn record(
        &mut self,
        hash: u64,
        game: &Game,
        player: PlayerId,
        obligations: &[Obligation],
        prefix: Option<usize>,
    ) {
        let probe = self
            .scratch
            .probe(game, player, obligations, prefix, self.track_hand);
        debug_assert_eq!(hash, probe.hash());
        let failures = &mut self.failures;
        if !failures.contains(hash, &probe) {
            failures.insert(hash, probe.freeze());
        }
    }
}

impl Failures {
    fn insert(&mut self, hash: u64, key: CoupledMemoKey) {
        let index = self.records.len();
        let previous = self.heads.insert(hash, index);
        self.records.push((key, previous));
    }

    fn contains(&self, hash: u64, probe: &Probe<'_>) -> bool {
        let mut next = self.heads.get(&hash).copied();
        while let Some(index) = next {
            let (key, previous) = &self.records[index];
            if probe.matches(key) {
                return true;
            }
            next = *previous;
        }
        false
    }
}
