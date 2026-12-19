//! Private replay encoding, execution and verification for a saved game boundary.
use super::*;
use serde::{Deserialize, Serialize};

impl GameSnapshot {
    /// Export private replay inputs, or fail if a mutation broke the prefix.
    pub fn to_replay_json(&self) -> Result<String, AgentError> {
        let provenance = self.provenance.as_ref().ok_or_else(|| {
            AgentError("snapshot has no replayable prefix after an unjournaled mutation".into())
        })?;
        SnapshotReplay {
            replay_digest: String::new(),
            schema: Schema::Snapshot,
            object_candidate_frames: self
                .candidates
                .keys()
                .map(|addr| addr.decision_fingerprint.clone())
                .collect(),
            terminal: self.state.is_game_over(),
            managym_version: env!("CARGO_PKG_VERSION").into(),
            card_digest: default_content_pack().content_digest(),
            seed: self.reset_seed,
            state_digest: self.state_digest().into(),
            sealed_packs: provenance.setup.sealed_packs.clone(),
            format: provenance.setup.format.clone(),
            provenance: provenance.clone(),
        }
        .into_json()
    }

    /// Rebuild the position from private inputs and verify its rules digest.
    pub fn from_replay_json(raw: &str) -> Result<Self, AgentError> {
        let mut replay = SnapshotReplay::from_json(raw)?;
        // The seat array predates game-wide starts. Rejoin the two wire
        // fields before constructing the game from its private inputs.
        let setup = std::sync::Arc::make_mut(&mut replay.provenance.setup);
        setup.format = replay.format;
        setup.sealed_packs = replay.sealed_packs;
        let env = replay.provenance.replay_prefix(
            replay.seed,
            replay.provenance.actions.len(),
            replay.object_candidate_frames,
        );
        env.and_then(|env| {
            if env.is_game_over() != replay.terminal {
                return Err(AgentError("snapshot terminal status mismatch".into()));
            }
            let snapshot = env.snapshot()?;
            if snapshot.state_digest() != replay.state_digest {
                return Err(AgentError("snapshot state_digest mismatch".into()));
            }
            Ok(snapshot)
        })
        .map_err(|error| {
            if replay.card_digest == default_content_pack().content_digest() {
                return error;
            }
            AgentError(format!(
                "{error}; snapshot cards differ: written by managym {} cards {}",
                replay.managym_version, replay.card_digest
            ))
        })
    }

    #[cfg(feature = "python")]
    pub fn check_replay(raw: &str) -> Result<(), AgentError> {
        SnapshotReplay::from_json(raw).map(|_| ())
    }
}

#[derive(Serialize, Deserialize)]
enum Schema {
    #[serde(rename = "managym-snapshot-v1")]
    Snapshot,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SnapshotReplay {
    replay_digest: String,
    schema: Schema,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    object_candidate_frames: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    terminal: bool,
    managym_version: String,
    seed: u64,
    card_digest: String,
    state_digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_packs: Option<std::sync::Arc<crate::state::player::SealedPacks>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<std::sync::Arc<crate::state::player::FormatRules>>,
    #[serde(flatten)]
    provenance: GameProvenance,
}

/// The rules digest intentionally excludes chooser policies and memory capture.
/// Bind all replay fields as well so editing those cannot silently change the
/// next step. Canonical object key order makes this independent of formatting.
impl SnapshotReplay {
    fn into_json(mut self) -> Result<String, AgentError> {
        self.replay_digest = self.digest()?;
        serde_json::to_string(&self).map_err(|e| AgentError(e.to_string()))
    }

    fn from_json(raw: &str) -> Result<Self, AgentError> {
        let replay: Self = serde_json::from_str(raw)
            .map_err(|e| AgentError(format!("invalid snapshot replay: {e}")))?;
        if replay.digest()? != replay.replay_digest {
            return Err(AgentError("snapshot replay_digest mismatch".into()));
        }
        let provenance = &replay.provenance;
        if provenance.decision_memory_include_own && !provenance.decision_memory {
            return Err(AgentError(
                "invalid initial decision memory settings".into(),
            ));
        }
        if provenance
            .interventions
            .last()
            .is_some_and(|item| item.at_action > provenance.actions.len())
            || provenance
                .interventions
                .windows(2)
                .any(|pair| pair[0].at_action > pair[1].at_action)
        {
            return Err(AgentError("invalid snapshot intervention offset".into()));
        }
        Ok(replay)
    }

    fn digest(&self) -> Result<String, AgentError> {
        let mut canonical = serde_json::to_value(self).map_err(|e| AgentError(e.to_string()))?;
        canonical
            .as_object_mut()
            .expect("snapshot replay is an object")
            .remove("replay_digest");
        let bytes = serde_json::to_vec(&canonical).map_err(|e| AgentError(e.to_string()))?;
        Ok(blake3::hash(&bytes).to_hex().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved_replay() -> serde_json::Value {
        let mut source = Env::new(42, true, false);
        source
            .reset(
                ["a", "b"]
                    .map(|name| PlayerConfig::new(name, BTreeMap::from([("Forest".into(), 20)])))
                    .to_vec(),
            )
            .unwrap();
        let raw = source.snapshot().unwrap().to_replay_json().unwrap();
        serde_json::from_str(&raw).unwrap()
    }

    fn restore(fields: serde_json::Value) -> Result<GameSnapshot, AgentError> {
        let replay: SnapshotReplay = serde_json::from_value(fields).unwrap();
        GameSnapshot::from_replay_json(&replay.into_json().unwrap())
    }

    #[test]
    fn sealed_packs_are_private_replay_inputs_and_gate_sampling_for_both_seats() {
        use crate::state::player::SealedPacks;
        let setup = GameSetup::from(
            ["a", "b"]
                .map(|name| PlayerConfig::new(name, BTreeMap::from([("Forest".into(), 20)])))
                .to_vec(),
        );
        let mut env = Env::new(42, true, false);
        let plain = saved_replay();
        assert!(plain.get("sealed_packs").is_none());
        for source in [
            SealedPacks::Cube { pool: vec![] },
            SealedPacks::Packs {
                seats: [vec![], vec![vec![]]],
            },
            SealedPacks::Packs {
                seats: [vec![vec!["unknown card".into()]], vec![]],
            },
        ] {
            assert!(env.reset(setup.clone().with_sealed_packs(source)).is_err());
        }
        for source in [
            SealedPacks::Packs {
                seats: [vec![], vec![vec!["Island".into()]]],
            },
            SealedPacks::Cube {
                pool: vec!["Island".into()],
            },
        ] {
            env.reset(setup.clone().with_sealed_packs(source.clone()))
                .unwrap();
            let snapshot = env.snapshot().unwrap();
            assert_ne!(plain["state_digest"], snapshot.state_digest());
            let raw = snapshot.to_replay_json().unwrap();
            let restored = GameSnapshot::from_replay_json(&raw).unwrap();
            assert_eq!(restored.state_digest(), snapshot.state_digest());
            assert_eq!(restored.to_replay_json().unwrap(), raw);
            let mut fields: serde_json::Value = serde_json::from_str(&raw).unwrap();
            fields.as_object_mut().unwrap().remove("sealed_packs");
            assert!(restore(fields).err().unwrap().0.contains("state_digest"));
            for seat in 0..2 {
                let mut fork = restored.restore(RestoreOptions::exact(None)).unwrap();
                let obs = fork.observation_for_player(seat).unwrap();
                assert!(obs.agent_sideboard.is_empty());
                assert!(!obs.to_json_with_history().contains("Island"));
                let result = fork.determinize(seat, 123);
                match source {
                    SealedPacks::Cube { .. } => result.unwrap(),
                    SealedPacks::Packs { .. } => {
                        assert!(result.unwrap_err().0.contains("unopened"))
                    }
                }
            }
        }
    }

    #[test]
    fn checked_replay_reports_the_first_divergent_boundary() {
        let fields = saved_replay();
        for (key, bad, reason) in [
            ("actions", serde_json::json!([0, 999]), "action 1"),
            (
                "interventions",
                serde_json::json!([{"at_action": 1, "op":"reseed", "seed":9}]),
                "offset",
            ),
            ("state_digest", serde_json::json!("bad"), "state_digest"),
        ] {
            let mut invalid = fields.clone();
            invalid[key] = bad;
            let error = restore(invalid).err().expect("invalid replay");
            assert!(error.to_string().contains(reason), "{error}");
        }
    }

    #[test]
    fn replay_admission_uses_state_digest_across_catalogs() {
        let mut fields = saved_replay();
        fields["managym_version"] = "0.0.1".into();
        let mut players = fields["player_configs"].clone();
        players[0]["sideboard"] = serde_json::json!({"Unknown card": 1});
        for (catalog, suffix) in [
            (fields["card_digest"].clone(), ""),
            (
                "other-catalog".into(),
                "; snapshot cards differ: written by managym 0.0.1 cards other-catalog",
            ),
        ] {
            fields["card_digest"] = catalog;
            assert_eq!(
                restore(fields.clone()).unwrap().state_digest(),
                fields["state_digest"]
            );
            for (key, value, reason) in [
                (
                    "player_configs",
                    players.clone(),
                    "invalid sideboard card: Unknown card",
                ),
                ("terminal", true.into(), "snapshot terminal status mismatch"),
                (
                    "state_digest",
                    "bad".into(),
                    "snapshot state_digest mismatch",
                ),
            ] {
                let mut invalid = fields.clone();
                invalid[key] = value;
                let error = restore(invalid).err().expect("invalid replay");
                assert_eq!(error.0, format!("{reason}{suffix}"));
            }
        }
    }
}
