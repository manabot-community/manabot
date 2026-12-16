use crate::builds::{Labels, Submission};
use managym::{
    agent::{GameSnapshot, RestoreOptions},
    decision::{Command, Observation},
    pitfight::{submitted_slots, FightResult, Outcome},
    Env,
};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

type Check<T> = Result<T, &'static str>;
const REPLAY: &str = "invalid_replay";
const ILLEGAL: &str = "illegal_command";

#[wasm_bindgen]
pub struct Battle {
    env: Env,
    labels: [Labels; 2],
}

#[wasm_bindgen]
impl Battle {
    pub fn create(seed: u64, submission: &str) -> Check<Battle> {
        let data: Submission = serde_json::from_str(submission).map_err(|_| "invalid_build")?;
        let (fight, labels) = data.admit()?;
        let mut env = Env::new(seed, true, false);
        env.reset(fight.setup().map_err(|_| "invalid_build")?)
            .map_err(|_| "invalid_build")?;
        Ok(Self { env, labels })
    }

    pub fn restore(raw: &str, builds: &str, map: &str) -> Check<Battle> {
        let replay: Value = serde_json::from_str(raw).map_err(|_| REPLAY)?;
        let seed = replay["seed"].as_u64().ok_or(REPLAY)?;
        let stage = replay["format"]["max_hand_size"].as_u64().ok_or(REPLAY)?;
        let builds: Value = serde_json::from_str(builds).map_err(|_| REPLAY)?;
        let map: Value = serde_json::from_str(map).map_err(|_| REPLAY)?;
        let submission = json!({"stage":stage,"builds":builds,"printingMap":map});
        let mut battle = Self::create(seed, &submission.to_string()).map_err(|_| REPLAY)?;
        // Snapshot v1 splits the start across format and player_configs (including sideboards).
        let initial: Value = serde_json::from_str(&battle.replay_json()?).map_err(|_| REPLAY)?;
        for key in ["format", "player_configs"] {
            if initial[key] != replay[key] {
                return Err(REPLAY);
            }
        }
        battle.env = GameSnapshot::from_replay_json(raw)
            .and_then(|s| s.restore(RestoreOptions::exact(None)))
            .map_err(|_| REPLAY)?;
        Ok(battle)
    }

    pub fn replay_json(&self) -> Check<String> {
        self.env
            .snapshot()
            .and_then(|s| s.to_replay_json())
            .map_err(|_| REPLAY)
    }
    pub fn state_digest(&self) -> Check<String> {
        self.env.state_digest().map_err(|_| REPLAY)
    }
    pub fn revision(&self) -> Check<u64> {
        self.env.selected_revision().map_err(|_| ILLEGAL)
    }
    pub fn chooser(&self) -> Option<usize> {
        self.env.current_agent_index()
    }
    pub fn game_over(&self) -> bool {
        self.env.is_game_over()
    }

    pub fn view_json(&self, seat: usize) -> Check<String> {
        if seat > 1 {
            return Err("invalid_seat");
        }
        let obs = self.env.semantic_observation(seat).map_err(|_| ILLEGAL)?;
        Ok(self.view(seat, obs).to_string())
    }

    pub fn apply_json(&mut self, seat: usize, raw: &str) -> Check<String> {
        if seat > 1 {
            return Err("invalid_seat");
        }
        if self.game_over() {
            return Err("game_over");
        }
        if Some(seat) != self.chooser() {
            return Err("wrong_seat");
        }
        let command: Command = serde_json::from_str(raw).map_err(|_| "malformed_command")?;
        if command.command_id.trim().is_empty() {
            return Err("malformed_command");
        }
        if command.expected_revision != self.revision()? {
            return Err("stale_revision");
        }
        let frame = self.env.semantic_decision_frame().map_err(|_| ILLEGAL)?;
        if !frame.offers.iter().any(|o| o.id.0 == command.offer_id) {
            return Err("unknown_offer");
        }
        if !frame
            .object_candidates
            .iter()
            .filter(|c| c.offer_id == command.offer_id)
            .eq(&command.object_preconditions)
        {
            return Err(ILLEGAL);
        }
        let transition = self
            .env
            .execute_semantic_command(&command)
            .map_err(|_| ILLEGAL)?;
        Ok(json!({"receipt":transition.receipt,"viewerState":self.view(seat,transition.observation)}).to_string())
    }

    pub fn result_json(&self) -> String {
        let Some(result) = FightResult::read(&self.env) else {
            return "null".into();
        };
        let outcome = match result.outcome {
            Outcome::Winner(seat) => json!({"kind":"winner","seat":seat}),
            Outcome::Draw { mandatory_loop } => {
                json!({"kind":"draw","mandatoryLoop":mandatory_loop})
            }
        };
        let revealed = result.revealed_upgrades.map(|list| {
            list.into_iter()
                .map(|u| {
                    let mut entry = self.labels[u.slot.seat].get(u.slot).clone();
                    entry["kind"] = json!(u.kind.as_ref());
                    entry["chosenName"] = json!(u.chosen_name);
                    entry
                })
                .collect::<Vec<_>>()
        });
        json!({"outcome":outcome,"lossReasons":result.loss_reasons,"survivingTreasures":result.surviving_treasures,"finalPoison":result.final_poison,"revealedUpgrades":revealed}).to_string()
    }
}

impl Battle {
    fn view(&self, seat: usize, obs: Observation) -> Value {
        let mut visible = json!({});
        for (id, slot) in submitted_slots(&self.env, seat) {
            visible[id.to_string()] = self.labels[slot.seat].get(slot).clone();
        }
        json!({"board":obs.viewer_state,"decision":obs.decision,"currentChooser":self.chooser(),"revision":obs.identity.revision,"visibleInstances":visible})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GIANT: &str = "09fd2d9c-1793-4beb-a3fb-7a869f660cd4";
    fn submission() -> Value {
        let builds = [0, 1].map(|seat| {
            let hand = [
                GIANT,
                "d573ef03-4730-45aa-93dd-e45ac1dbaf4a",
                "5ab86a8a-7a0a-473e-9a97-da2fe0ab866c",
            ].into_iter().enumerate()
                .map(|(i,id)| json!({"instanceId":format!("{seat}-hand-{i}"),"scryfallId":id}))
                .collect::<Vec<_>>();
            let basics = [0,1,2].map(|i| json!({"instanceId":format!("{seat}-basic-{i}"),"land":"Mountain"}));
            json!({"hand":hand,"basics":basics,"sideboard":[],"upgrades":[],"treasures":0,"poison":0})
        });
        json!({"stage":3,"builds":builds})
    }

    #[test]
    fn sideboard_labels_keep_submission_indices_in_catalog_order() {
        let mut data = submission();
        data["builds"][0]["sideboard"] = json!([
            {"instanceId":"Mantis Rider","scryfallId":"82d5ce46-7118-4ede-ba1d-c387e7ce16e7"},
            {"instanceId":"Boros Charm","scryfallId":"d4ddf9cc-40a7-4b4f-bb51-b08171453c9a"},
            {"instanceId":"Living Wish","scryfallId":"2478a8d2-ca44-4c42-8d75-dd9cb1b59f61"},
            {"instanceId":"Dovin's Veto","scryfallId":"5d6b5054-2224-4f68-9d82-3ed17c5dacc4"}
        ]);
        let game = Battle::create(7, &data.to_string()).unwrap();
        let view: Value = serde_json::from_str(&game.view_json(0).unwrap()).unwrap();
        let rows = view["board"]["agent_sideboard"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let label = &view["visibleInstances"][row["candidate_id"].to_string()];
            assert_eq!(label["instanceId"], row["name"]);
            let index = label["index"].as_u64().unwrap() as usize;
            assert_eq!(
                label["scryfallId"],
                data["builds"][0]["sideboard"][index]["scryfallId"]
            );
        }
    }

    #[test]
    fn admission_checks_identity_before_reset() {
        let mut data = submission();
        let future = "00000000-0000-0000-0000-000000000001";
        data["builds"][0]["hand"][0]["scryfallId"] = json!(future);
        let create = |data: &Value| Battle::create(7, &data.to_string()).err();
        assert_eq!(create(&data), Some("unmapped_scryfall_id"));
        data["printingMap"] = json!({(future):"d6d72f5f-8f5d-4180-b514-f22ff5482902"});
        assert_eq!(create(&data), None);
        data["builds"][0]["basics"][1] =
            json!({"instanceId":"1-basic-0","scryfallId":"eace2c85-976c-425e-9800-5a6ccbd91b56"});
        assert_eq!(create(&data), Some("duplicate_instance_id"));
        data["builds"][0]["hand"][0]["scryfallId"] = json!("Bonecrusher Giant");
        data["printingMap"]["bonecrusher giant"] = json!("d6d72f5f-8f5d-4180-b514-f22ff5482902");
        assert_eq!(create(&data), Some("unmapped_scryfall_id"));
    }

    #[test]
    fn bound_command_and_replay() {
        let mut data = submission();
        data["builds"][1]["upgrades"] = json!([{"instanceId":"private","kind":"immediate_action","targetScryfallId":GIANT,"targetFaceIndex":1,"revealed":false}]);
        let mut game = Battle::create(u64::MAX, &data.to_string()).unwrap();
        let view = game.view_json(0).unwrap();
        assert!(!view.contains("private") && !view.contains("1-hand-"));
        for i in 0..3 {
            assert!(view.contains(&format!("0-basic-{i}")));
        }
        let v: Value = serde_json::from_str(&view).unwrap();
        let frame = &v["decision"];
        let id = &frame["offers"][0]["id"];
        let candidates = frame["object_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["offer_id"] == *id)
            .collect::<Vec<_>>();
        let command = json!({"command_id":"test","expected_revision":frame["revision"],"offer_id":id,"answers":[],"object_preconditions":candidates});
        let state = |b: &Battle| {
            (
                b.state_digest().unwrap(),
                b.revision().unwrap(),
                b.env.semantic_event_cursor().unwrap(),
            )
        };
        let initial = state(&game);
        assert_eq!(game.apply_json(1, "{}").unwrap_err(), "wrong_seat");
        assert_eq!(game.apply_json(0, "{}").unwrap_err(), "malformed_command");
        let mut invalid = command.clone();
        invalid["offer_id"] = json!(999);
        assert_eq!(
            game.apply_json(0, &invalid.to_string()).unwrap_err(),
            "unknown_offer"
        );
        invalid = command.clone();
        invalid["object_preconditions"] =
            json!([{"decision_fingerprint":"bad","offer_id":id,"role":0,"candidate_id":1}]);
        assert_eq!(
            game.apply_json(0, &invalid.to_string()).unwrap_err(),
            ILLEGAL
        );
        assert_eq!(state(&game), initial);
        game.apply_json(0, &command.to_string()).unwrap();
        let after = state(&game);
        assert_ne!(initial, after);
        assert_eq!(
            game.apply_json(game.chooser().unwrap(), &command.to_string())
                .unwrap_err(),
            "stale_revision"
        );
        assert_eq!(after, state(&game));
        let raw = game.replay_json().unwrap();
        assert!(raw.contains(&u64::MAX.to_string()));
        let restored = Battle::restore(&raw, &data["builds"].to_string(), "{}").unwrap();
        for seat in 0..2 {
            assert_eq!(
                game.view_json(seat).unwrap(),
                restored.view_json(seat).unwrap()
            );
        }
        data["builds"][0]["sideboard"] =
            json!([{"instanceId":"added","scryfallId":"d4ddf9cc-40a7-4b4f-bb51-b08171453c9a"}]);
        assert_eq!(
            Battle::restore(&raw, &data["builds"].to_string(), "{}").err(),
            Some(REPLAY)
        );
    }
}
