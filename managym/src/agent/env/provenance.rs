//! Private inputs for replaying the external calls to one scalar game.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum RecordedAction {
    Index(i64),
    Command(String),
}

impl RecordedAction {
    fn replay(&self, env: &mut Env) -> Result<(), AgentError> {
        match self {
            Self::Index(i) => env.step(*i).map(|_| ()),
            Self::Command(raw) => {
                let command = serde_json::from_str(raw).map_err(|e| AgentError(e.to_string()))?;
                env.execute_semantic_command(&command).map(|_| ())
            }
        }
    }
}

/// Isolated vector recovery from a loaded or unjournaled position. Kept private
/// to its slot; the scalar snapshot export still requires a replayable deal.
#[derive(Debug)]
pub(super) struct SlotReplay {
    snapshot: Arc<GameSnapshot>,
    options: RestoreOptions,
    // Imported games can already have a journal. Reuse its suffix after the restore.
    first_action: usize,
    pub(super) local_actions: Vec<RecordedAction>,
}

impl SlotReplay {
    fn suffix<'a>(&'a self, trace: Option<&'a GameProvenance>) -> &'a [RecordedAction] {
        match trace {
            Some(trace) => &trace.actions[self.first_action..],
            None => &self.local_actions,
        }
    }
}

impl Env {
    pub(in crate::agent) fn retain_slot_root(
        &mut self,
        snapshot: Arc<GameSnapshot>,
        options: RestoreOptions,
    ) {
        self.slot_replay = Some(Box::new(SlotReplay {
            snapshot,
            options,
            first_action: self
                .provenance
                .as_ref()
                .map_or(0, |trace| trace.actions.len()),
            local_actions: Vec::new(),
        }));
    }

    /// Keep only a length so marking a step never forks the copy-on-write journal.
    pub(in crate::agent) fn isolated_step_boundary(&mut self) -> Result<usize, AgentError> {
        if let Some(root) = &self.slot_replay {
            return Ok(root.suffix(self.provenance.as_ref()).len());
        }
        if let Some(trace) = &self.provenance {
            return Ok(trace.actions.len());
        }
        self.retain_slot_root(Arc::new(self.snapshot()?), RestoreOptions::default());
        Ok(0)
    }

    pub(in crate::agent) fn replay_before_step(&self, boundary: usize) -> Result<Env, AgentError> {
        if let Some(root) = &self.slot_replay {
            let mut env = root.snapshot.restore(root.options.clone())?;
            for action in &root.suffix(self.provenance.as_ref())[..boundary] {
                action.replay(&mut env)?;
            }
            Ok(env)
        } else {
            self.provenance.as_ref().expect("dealt game").replay_prefix(
                self.reset_seed,
                boundary,
                BTreeSet::new(),
            )
        }
    }
}

fn yes() -> bool {
    true
}
fn is_true(value: &bool) -> bool {
    *value
}
fn agents() -> [PlayerPolicy; 2] {
    [PlayerPolicy::Agent; 2]
}
fn both_agents(policies: &[PlayerPolicy; 2]) -> bool {
    *policies == agents()
}

/// A fork shares its origin and committed prefix until its first write.
/// An unjournaled mutation drops the prefix while retaining the reset setup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct GameProvenance {
    #[serde(rename = "player_configs", with = "seats")]
    pub setup: Arc<GameSetup>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub skip_trivial: bool,
    #[serde(default = "agents", skip_serializing_if = "both_agents")]
    pub player_policies: [PlayerPolicy; 2],
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub decision_memory: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decision_memory_include_own: bool,
    pub actions: Arc<Vec<RecordedAction>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interventions: Arc<Vec<BoundaryIntervention>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BoundaryIntervention {
    pub at_action: usize,
    #[serde(flatten)]
    pub op: Intervention,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Intervention {
    Reseed { seed: u64 },
    ShuffleLibraries { seed: u64 },
    Determinize { viewer: usize, seed: u64 },
    SetDecisionMemory { enabled: bool },
    ForceAction { action: usize },
    GameStateEdits { edits: Arc<[GameStateEdit]> },
}

impl GameProvenance {
    /// Rebuild through the interventions at the requested external action boundary.
    pub(super) fn replay_prefix(
        &self,
        seed: u64,
        prefix_len: usize,
        mut remaining_frames: BTreeSet<String>,
    ) -> Result<Env, AgentError> {
        let mut env = Env::new(seed, self.skip_trivial, false)
            .with_player_policies(self.player_policies)
            .with_decision_memory(self.decision_memory)
            .with_decision_memory_include_own(self.decision_memory_include_own);
        env.reset((*self.setup).clone())?;
        let mut interventions = self.interventions.iter().peekable();
        let actions = &self.actions[..prefix_len];
        for action_index in 0..=actions.len() {
            loop {
                if !remaining_frames.is_empty() {
                    env.restore_frame_candidates(|key| Ok(remaining_frames.remove(key)))
                        .map_err(|e| {
                            AgentError(format!("snapshot frame at action {action_index}: {e}"))
                        })?;
                }
                let Some(item) = interventions.next_if(|item| item.at_action == action_index)
                else {
                    break;
                };
                env.apply_intervention(item.op.clone()).map_err(|error| {
                    AgentError(format!(
                        "snapshot intervention at action {action_index}: {error}"
                    ))
                })?;
            }
            if let Some(action) = actions.get(action_index) {
                action
                    .replay(&mut env)
                    .map_err(|e| AgentError(format!("snapshot action {action_index}: {e}")))?;
            }
        }
        if !remaining_frames.is_empty() {
            return Err(AgentError("snapshot object candidate frame missing".into()));
        }
        Ok(env)
    }

    pub fn record_intervention(&mut self, op: Intervention) {
        Arc::make_mut(&mut self.interventions).push(BoundaryIntervention {
            at_action: self.actions.len(),
            op,
        });
    }

    pub fn push(&mut self, action: RecordedAction) {
        Arc::make_mut(&mut self.actions).push(action);
    }
}

// Retained evidence spells game-level settings on each seat.
mod seats {
    use super::*;
    use serde::{de::Error, Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Seat<P> {
        #[serde(flatten)]
        player: P,
        #[serde(default, skip_serializing_if = "ManaFloats::is_off")]
        mana_floats: ManaFloats,
        #[serde(default, skip_serializing_if = "ManaPayment::is_manual")]
        mana_payment: ManaPayment,
        #[serde(default, skip_serializing_if = "DecklistDisclosure::is_open")]
        disclosure: DecklistDisclosure,
        #[serde(
            default = "constructed_minimum",
            skip_serializing_if = "is_constructed_minimum"
        )]
        minimum_deck_size: u16,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed_graveyard_order: bool,
    }

    fn constructed_minimum() -> u16 {
        crate::format::constructed::CONSTRUCTED_MIN_CARDS as u16
    }

    fn is_constructed_minimum(size: &u16) -> bool {
        *size == constructed_minimum()
    }

    pub(super) fn serialize<S: Serializer>(setup: &GameSetup, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(setup.players.iter().enumerate().map(|(i, player)| Seat {
            player,
            mana_floats: setup.mana_floats[i],
            mana_payment: setup.mana_payment[i],
            disclosure: setup.decklists.resolve(0), // resolved at reset
            minimum_deck_size: setup.minimum_deck_size,
            closed_graveyard_order: setup.closed_graveyard_order
                && !setup.decklists.resolve(0).is_open(),
        }))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<GameSetup>, D::Error> {
        let seats = <[Seat<PlayerConfig>; 2]>::deserialize(d)?;
        if seats[0].disclosure != seats[1].disclosure {
            return Err(D::Error::custom("inconsistent seat disclosure"));
        }
        if seats[0].minimum_deck_size != seats[1].minimum_deck_size {
            return Err(D::Error::custom("inconsistent seat minimum deck size"));
        }
        if seats[0].closed_graveyard_order != seats[1].closed_graveyard_order {
            return Err(D::Error::custom("inconsistent seat graveyard ordering"));
        }
        Ok(Arc::new(GameSetup {
            closed_graveyard_order: !seats[0].disclosure.is_open()
                && seats[0].closed_graveyard_order,
            sealed_packs: None,
            format: None,
            decklists: seats[0].disclosure.into(),
            mana_floats: seats.each_ref().map(|s| s.mana_floats),
            mana_payment: seats.each_ref().map(|s| s.mana_payment),
            minimum_deck_size: seats[0].minimum_deck_size,
            players: seats.into_iter().map(|s| s.player).collect(),
        }))
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;

    fn provenance(minimum: u16) -> GameProvenance {
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("a", [("Forest".to_string(), 40)].into()),
            PlayerConfig::new("b", [("Forest".to_string(), 40)].into()),
        ]);
        setup.minimum_deck_size = minimum;
        GameProvenance {
            setup: Arc::new(setup),
            skip_trivial: true,
            player_policies: agents(),
            decision_memory: true,
            decision_memory_include_own: false,
            actions: Arc::new(Vec::new()),
            interventions: Arc::new(Vec::new()),
        }
    }

    #[test]
    fn closed_graveyard_order_replays_the_recorded_rule() {
        use crate::flow::history_reads::HistoryReads;

        let mut trace = provenance(40);
        Arc::make_mut(&mut trace.setup).decklists = DecklistDisclosure::Closed.into();
        let default_closed = serde_json::to_value(&trace).unwrap();
        for seat in default_closed["player_configs"].as_array().unwrap() {
            assert!(seat.get("closed_graveyard_order").is_none());
        }
        let off: GameProvenance = serde_json::from_value(default_closed.clone()).unwrap();
        assert!(!off.setup.closed_graveyard_order);
        assert_eq!(serde_json::to_value(&off).unwrap(), default_closed);

        Arc::make_mut(&mut trace.setup).closed_graveyard_order = true;
        let mut wire = serde_json::to_value(&trace).unwrap();
        let enabled: GameProvenance = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(enabled.setup, trace.setup);
        wire["player_configs"][0]
            .as_object_mut()
            .unwrap()
            .remove("closed_graveyard_order");
        assert!(serde_json::from_value::<GameProvenance>(wire).is_err());

        for recording in [off, enabled] {
            let env = recording.replay_prefix(419, 0, BTreeSet::new()).unwrap();
            let expected = HistoryReads::closed(recording.setup.closed_graveyard_order);
            assert_eq!(env.game.as_ref().unwrap().history_reads(), expected);
            let raw = env.snapshot().unwrap().to_replay_json().unwrap();
            let restored = GameSnapshot::from_replay_json(&raw)
                .unwrap()
                .restore(RestoreOptions::default())
                .unwrap();
            assert_eq!(
                restored.state_digest().unwrap(),
                env.state_digest().unwrap()
            );
            assert_eq!(restored.game.unwrap().history_reads(), expected);
        }
    }

    #[test]
    fn minimum_deck_size_round_trips_and_is_omitted_at_the_default() {
        let limited = serde_json::to_value(provenance(40)).unwrap();
        assert_eq!(limited["player_configs"][0]["minimum_deck_size"], 40);
        let back: GameProvenance = serde_json::from_value(limited).unwrap();
        assert_eq!(back.setup.minimum_deck_size, 40);

        let constructed = serde_json::to_value(provenance(60)).unwrap();
        assert!(constructed["player_configs"][0]
            .get("minimum_deck_size")
            .is_none());
        let back: GameProvenance = serde_json::from_value(constructed).unwrap();
        assert_eq!(back.setup.minimum_deck_size, 60);
    }
}
