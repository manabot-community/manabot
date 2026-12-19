use crate::builds::{Labels, Submission};
use managym::{
    agent::{GameSnapshot, RestoreOptions},
    decision::{Command, Observation},
    pitfight::{build_list, submitted_slots, CardPool, DecklistDisclosure, FightResult, Outcome},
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
        Self::start(seed, data.admit()?)
    }

    fn start(
        seed: u64,
        (setup, labels): (managym::state::player::GameSetup, [Labels; 2]),
    ) -> Check<Battle> {
        let mut env = Env::new(seed, true, false);
        env.reset(setup).map_err(|_| "invalid_build")?;
        Ok(Self { env, labels })
    }

    pub fn restore(raw: &str, builds: &str, map: &str) -> Check<Battle> {
        let mut replay: Value = serde_json::from_str(raw).map_err(|_| REPLAY)?;
        let seed = replay["seed"].as_u64().ok_or(REPLAY)?;
        let stage = replay["format"]["max_hand_size"].as_u64().ok_or(REPLAY)?;
        // Canonical snapshots omit open disclosure. Normalize explicit open
        // before comparing both seats against the admitted start.
        let configs = replay["player_configs"].as_array_mut().ok_or(REPLAY)?;
        for config in configs.iter_mut() {
            if config["disclosure"] == "open" {
                config.as_object_mut().ok_or(REPLAY)?.remove("disclosure");
            }
        }
        let disclosure = match configs.first().ok_or(REPLAY)?.get("disclosure") {
            None => DecklistDisclosure::Open,
            Some(value) if value == "closed" => DecklistDisclosure::Closed,
            _ => return Err(REPLAY),
        };
        // Closed snapshots predating graveyard ordering omit the flag. The
        // full comparison below checks both seats against this same rule.
        let closed_graveyard_order = match disclosure {
            DecklistDisclosure::Open => false,
            DecklistDisclosure::Closed => match configs[0].get("closed_graveyard_order") {
                None => false,
                Some(value) => value.as_bool().ok_or(REPLAY)?,
            },
        };
        // A cube can contain cards neither seat submitted. Its order also
        // determines which cards the recorded random draws select.
        let pool = match replay.get("sealed_packs") {
            None => CardPool::catalog(),
            Some(source) => {
                let managym::state::player::SealedPacks::Cube { pool } =
                    serde_json::from_value(source.clone()).map_err(|_| REPLAY)?
                else {
                    return Err(REPLAY);
                };
                CardPool::new(pool).map_err(|_| REPLAY)?
            }
        };
        let (mut setup, labels) = Submission::replay(
            stage.try_into().map_err(|_| REPLAY)?,
            builds,
            map,
            disclosure,
            pool,
        )
        .map_err(|_| REPLAY)?;
        setup.closed_graveyard_order = closed_graveyard_order;
        let mut battle = Self::start(seed, (setup, labels)).map_err(|_| REPLAY)?;
        // Snapshot v1 splits the start across format and player_configs (including sideboards).
        let initial: Value = serde_json::from_str(&battle.replay_json()?).map_err(|_| REPLAY)?;
        for key in ["format", "player_configs", "sealed_packs"] {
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
        let mut view = json!({"board":obs.viewer_state,"decision":obs.decision,"currentChooser":self.chooser(),"revision":obs.identity.revision,"visibleInstances":visible});
        if let Some(opponent) = build_list(&self.env, 1 - seat, seat) {
            view["buildLists"] =
                json!({"agent":build_list(&self.env, seat, seat),"opponent":opponent});
        }
        view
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

    const DELVER: &str = "11bf83bb-c95b-4b4f-9a56-ce7a1816307a";
    const REGENT: &str = "00000000-0000-0000-0000-000000000003";

    fn custom() -> Value {
        let mut data = submission();
        data["cardPool"] = json!([
            "Bonecrusher Giant",
            "Lightning Bolt",
            "Captain Lannery Storm",
            "Delver of Secrets // Insectile Aberration",
            "da1e019c-2ffb-412d-90d7-f2e5e5c44c4b"
        ]);
        data["printingMap"] = json!({(DELVER):"edd531b9-f615-4399-8c8c-1c5e18c4acbf",
            (REGENT):"da1e019c-2ffb-412d-90d7-f2e5e5c44c4b"});
        data["builds"][1]["hand"][0]["scryfallId"] = json!(DELVER);
        data["builds"][1]["sideboard"] = json!([{"instanceId":"private-side","scryfallId":REGENT}]);
        data
    }

    #[test]
    fn pool_and_printing_errors_are_distinct() {
        let error = |data: &Value| Battle::create(7, &data.to_string()).err();
        let mut data = custom();
        for pool in [
            Value::Null,
            json!([]),
            json!([42]),
            json!([DELVER]),
            json!(["Insectile Aberration"]),
        ] {
            data["cardPool"] = pool;
            assert_eq!(error(&data), Some("invalid_pool"));
        }
        for i in [0, 3, 4] {
            let mut data = custom();
            data["cardPool"].as_array_mut().unwrap().remove(i);
            assert_eq!(error(&data), Some("invalid_build"));
        }
        let mut data = custom();
        data["buildVisibility"] = json!("public");
        assert_eq!(error(&data), Some("invalid_build"));
        for invalid in ["Delver of Secrets", "00000000-0000-0000-0000-000000000000"] {
            let mut data = custom();
            data["printingMap"][DELVER] = json!(invalid);
            assert_eq!(error(&data), Some("unmapped_scryfall_id"));
            assert_eq!(
                crate::printings::resolve_json(DELVER, &data["printingMap"].to_string()),
                "null"
            );
        }
    }

    #[test]
    fn restore_preserves_the_recorded_graveyard_rule_after_an_action() {
        for (visibility, cube_with_order, ordered) in [
            ("closed", false, false),
            ("closed", true, true),
            ("open", true, false),
        ] {
            let mut data = submission();
            data["buildVisibility"] = json!(visibility);
            if cube_with_order {
                data["cardPool"] = json!([
                    "Bonecrusher Giant",
                    "Lightning Bolt",
                    "Captain Lannery Storm",
                    "Corpse Dance",
                ]);
            }
            let builds = data["builds"].to_string();
            let mut game = Battle::create(7, &data.to_string()).unwrap();
            game.env.step(0).unwrap();
            let raw = game.replay_json().unwrap();
            let replay: Value = serde_json::from_str(&raw).unwrap();
            for seat in replay["player_configs"].as_array().unwrap() {
                assert_eq!(
                    seat.get("closed_graveyard_order").cloned(),
                    ordered.then_some(json!(true))
                );
            }
            let restored = Battle::restore(&raw, &builds, "{}").unwrap();
            assert_eq!(
                restored.state_digest().unwrap(),
                game.state_digest().unwrap()
            );
            assert_eq!(restored.replay_json().unwrap(), raw);
        }
    }

    #[test]
    fn restores_frozen_legacy_closed_snapshot() {
        let raw = include_str!("../../managym/tests/fixtures/pitfight_legacy.jsonl")
            .lines()
            .next()
            .unwrap();
        let saved: Value = serde_json::from_str(raw).unwrap();
        let cards = |seat: usize, section: &str, ids: &[&str]| {
            ids.iter()
                .enumerate()
                .map(|(i, id)| json!({"instanceId": format!("{seat}-{section}-{i}"), "scryfallId": id}))
                .collect::<Vec<_>>()
        };
        let basics = |seat: usize, lands: [&str; 3]| {
            lands
                .into_iter()
                .enumerate()
                .map(|(i, land)| json!({"instanceId": format!("{seat}-basic-{i}"), "land": land}))
                .collect::<Vec<_>>()
        };
        let builds = json!([
            {
                "hand": cards(0, "hand", &[
                    GIANT,
                    "d573ef03-4730-45aa-93dd-e45ac1dbaf4a",
                    "d4ddf9cc-40a7-4b4f-bb51-b08171453c9a",
                ]),
                "basics": basics(0, ["Mountain", "Mountain", "Plains"]),
                "sideboard": cards(0, "side", &["2478a8d2-ca44-4c42-8d75-dd9cb1b59f61"]),
                "upgrades": [],
                "treasures": 2,
                "poison": 3,
            },
            {
                "hand": cards(1, "hand", &[
                    "82d5ce46-7118-4ede-ba1d-c387e7ce16e7",
                    "73f24785-c7b3-46ab-833e-666af3d86c63",
                    "0b1a46ab-95cb-4c24-924f-fc2afd4fcac7",
                ]),
                "basics": basics(1, ["Plains", "Island", "Mountain"]),
                "sideboard": cards(1, "side", &["02da8709-4228-4fed-9d2d-781e686661df"]),
                "upgrades": [],
                "treasures": 0,
                "poison": 0,
            },
        ]);
        let restored = Battle::restore(raw, &builds.to_string(), "{}").unwrap();
        assert_eq!(
            restored.state_digest().unwrap(),
            saved["state_digest"].as_str().unwrap()
        );
        let reexported: Value = serde_json::from_str(&restored.replay_json().unwrap()).unwrap();
        assert_eq!(reexported["player_configs"], saved["player_configs"]);
    }

    #[test]
    fn visibility_round_trips_without_resubmitting_pool() {
        for (mut data, target, face) in [
            (submission(), GIANT, "Stomp"),
            (custom(), DELVER, "Insectile Aberration"),
            (custom(), REGENT, "Claim Territory"),
        ] {
            // Keep the named face out of the viewer's own cast offers.
            data["builds"][0]["hand"][0]["scryfallId"] =
                json!("d4ddf9cc-40a7-4b4f-bb51-b08171453c9a");
            if let Some(pool) = data.get_mut("cardPool") {
                pool.as_array_mut().unwrap().push(json!("Boros Charm"));
            }
            data["builds"][1]["upgrades"] = json!([{"instanceId":"private-upgrade","kind":"immediate_action","targetScryfallId":target,"targetFaceIndex":1,"revealed":false}]);
            let map = data
                .get("printingMap")
                .cloned()
                .unwrap_or(json!({}))
                .to_string();
            let info: Value =
                serde_json::from_str(&crate::printings::resolve_json(target, &map)).unwrap();
            assert_eq!(info["faces"][1], face);
            let builds = data["builds"].to_string();
            for policy in ["closed", "open"] {
                data["buildVisibility"] = json!(policy);
                let game = Battle::create(7, &data.to_string()).unwrap();
                let view = game.view_json(0).unwrap();
                assert!(
                    !view.contains("private-") && !view.contains("1-hand-") && !view.contains(face)
                );
                let v: Value = serde_json::from_str(&view).unwrap();
                assert_eq!(v.get("buildLists").is_some(), policy == "open");
                if policy == "open" && target != GIANT {
                    assert_eq!(
                        v["buildLists"]["opponent"]["sideboard"],
                        json!([{"oracleId":"da1e019c-2ffb-412d-90d7-f2e5e5c44c4b","name":"Bloomvine Regent","count":1}])
                    );
                }
                let raw = game.replay_json().unwrap();
                assert!(raw.contains(face));
                let restored = Battle::restore(&raw, &builds, &map).unwrap();
                for seat in 0..2 {
                    assert_eq!(
                        game.view_json(seat).unwrap(),
                        restored.view_json(seat).unwrap()
                    );
                }
                let mut replay: Value = serde_json::from_str(&raw).unwrap();
                for seat in 0..2 {
                    let config = replay["player_configs"][seat].as_object_mut().unwrap();
                    if policy == "closed" {
                        config.remove("disclosure");
                    } else {
                        config.insert("disclosure".into(), json!("closed"));
                    }
                    assert_eq!(
                        Battle::restore(&replay.to_string(), &builds, &map).err(),
                        Some(REPLAY)
                    );
                }
            }
        }
    }

    #[test]
    fn booster_tutor_restores_the_custom_pool_before_and_after_picking() {
        use managym::agent::decision_surface::{DecisionVerb, PublicCommitment};
        let mut data = submission();
        let tutor = "cae082e5-f757-4e7e-9d8c-7d916adf3308";
        data["printingMap"] = json!({(tutor): "a6eab631-77d8-4fc2-9305-a299ecf33e46"});
        data["cardPool"] = json!([
            "Opt",
            "Booster Tutor",
            "Bonecrusher Giant",
            "Lightning Bolt",
            "Captain Lannery Storm",
            "Dark Ritual"
        ]);
        data["builds"][0]["hand"][0]["scryfallId"] = json!(tutor);
        for basic in data["builds"][0]["basics"].as_array_mut().unwrap() {
            basic["land"] = json!("Swamp");
        }
        let mut game = Battle::create(7, &data.to_string()).unwrap();
        let restore = |game: &Battle| {
            let raw = game.replay_json().unwrap();
            let restored = Battle::restore(
                &raw,
                &data["builds"].to_string(),
                &data["printingMap"].to_string(),
            )
            .unwrap();
            let snapshot: Value = serde_json::from_str(&restored.replay_json().unwrap()).unwrap();
            assert_eq!(snapshot["sealed_packs"]["pool"], data["cardPool"]);
            assert_eq!(
                game.state_digest().unwrap(),
                restored.state_digest().unwrap()
            );
            for seat in 0..2 {
                assert_eq!(
                    game.view_json(seat).unwrap(),
                    restored.view_json(seat).unwrap()
                );
            }
            restored
        };
        for _ in 0..12 {
            let frame = game.env.semantic_decision_frame().unwrap();
            let pick = frame
                .offers
                .iter()
                .find(|o| o.verb == DecisionVerb::SelectCard && o.label.contains("Dark Ritual"));
            if pick.is_some() {
                game = restore(&game);
            }
            let offer = pick.or_else(|| frame.offers.iter().find(|o| matches!(&o.public_commitment, Some(PublicCommitment::Cast {card}) if card == "Booster Tutor")))
                .or_else(|| frame.offers.iter().find(|o| o.verb == DecisionVerb::PassPriority))
                .unwrap_or(&frame.offers[0]);
            let command = Command {
                command_id: format!("play-{}", frame.revision),
                expected_revision: frame.revision,
                offer_id: offer.id.0,
                object_preconditions: frame
                    .object_candidates
                    .into_iter()
                    .filter(|c| c.offer_id == offer.id.0)
                    .collect(),
            };
            game.apply_json(
                frame.actor.into(),
                &serde_json::to_string(&command).unwrap(),
            )
            .unwrap();
            if pick.is_some() {
                let restored = restore(&game);
                let view = restored.env.decision_view(0).unwrap();
                let ritual = view
                    .board
                    .agent_cards
                    .iter()
                    .find(|c| c.name == "Dark Ritual")
                    .expect("picked Dark Ritual in hand");
                assert!(!submitted_slots(&restored.env, 0).contains_key(&ritual.id));
                let submitted = build_list(&restored.env, 0, 0).unwrap();
                assert!(!submitted.main.iter().any(|e| e.name == "Dark Ritual"));
                return;
            }
        }
        panic!("no pack choice");
    }

    #[test]
    fn bound_command_and_replay() {
        let mut data = submission();
        data["builds"][1]["upgrades"] = json!([{"instanceId":"private","kind":"immediate_action","targetScryfallId":GIANT,"targetFaceIndex":1,"revealed":false}]);
        let mut game = Battle::create(u64::MAX, &data.to_string()).unwrap();
        let view = game.view_json(0).unwrap();
        assert!(!view.contains("buildLists"));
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
