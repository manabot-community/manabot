//! One Pitfight game. The host supplies seats in play order.
mod pool;
mod presets;
mod slots;

pub use crate::state::player::DecklistDisclosure;
pub use pool::{catalog_card, names as pool_names, pool, CardPool, PoolCard};
pub use presets::{preset, PRESETS};
pub use slots::{submitted_slots, Section, Slot};

use std::collections::{BTreeMap, HashSet};

use crate::{
    agent::action::AgentError,
    state::{
        game_object::{ObjectKind, PlayerId},
        permanent::{CounterKind, ValueChoice},
        player::{FormatRules, GameSetup, SeatStart, StartingCommandCard},
    },
    Env, PlayerConfig,
};

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    strum::EnumString,
    strum::AsRefStr,
)]
pub enum BasicLand {
    Plains,
    Island,
    Swamp,
    Mountain,
    Forest,
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    strum::EnumString,
    strum::AsRefStr,
    strum::VariantArray,
    serde::Serialize,
    serde::Deserialize,
)]
#[strum(serialize_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum UpgradeKind {
    BragosFavor,
    ImmediateAction,
    MuzziosPreparations,
    UnexpectedPotential,
}

impl UpgradeKind {
    fn card_name(self) -> &'static str {
        match self {
            Self::BragosFavor => "Brago's Favor",
            Self::ImmediateAction => "Immediate Action",
            Self::MuzziosPreparations => "Muzzio's Preparations",
            Self::UnexpectedPotential => "Unexpected Potential",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upgrade {
    pub kind: UpgradeKind,
    pub chosen_name: String,
    pub revealed: bool,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct RevealedUpgrade {
    #[serde(skip_serializing)]
    pub slot: Slot,
    pub kind: UpgradeKind,
    pub chosen_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatBuild {
    pub hand: Vec<String>,
    pub basics: [BasicLand; 3],
    pub sideboard: Vec<String>,
    pub treasures: u8,
    pub poison: u8,
    pub upgrades: Vec<Upgrade>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fight {
    pub stage: u8,
    pub builds: [SeatBuild; 2],
}

fn check_stage(stage: u8) -> Result<(), AgentError> {
    if (3..=7).contains(&stage) {
        Ok(())
    } else {
        Err(AgentError("Pitfight stage must be 3 through 7".into()))
    }
}

impl SeatBuild {
    /// Check one build alone for a stage. Errors name no seat, so a host can
    /// validate a person's own build without the other one.
    pub fn admit(&self, stage: u8) -> Result<(), AgentError> {
        self.admit_with(stage, &CardPool::crucible())
    }

    pub fn admit_with(&self, stage: u8, pool: &CardPool) -> Result<(), AgentError> {
        check_stage(stage)?;
        self.start("Pitfight", stage, pool).map(drop)
    }

    fn start(
        &self,
        name: &str,
        stage: u8,
        pool: &CardPool,
    ) -> Result<(PlayerConfig, SeatStart), AgentError> {
        if self.hand.len() != usize::from(stage) {
            return Err(AgentError(format!("needs {stage} cards in hand")));
        }
        if self.poison >= 10 {
            return Err(AgentError("already has lethal poison".into()));
        }
        let mut seen = HashSet::new();
        let mut section = |entries: &[String]| {
            entries
                .iter()
                .map(|entry| {
                    let name = pool
                        .resolve(entry)
                        .map(|card| card.name)
                        .ok_or_else(|| AgentError(format!("unknown Pitfight card: {entry}")))?;
                    if !seen.insert(name) {
                        return Err(AgentError(format!("duplicate card: {name}")));
                    }
                    Ok(name.to_owned())
                })
                .collect::<Result<Vec<_>, AgentError>>()
        };
        let hand_order = section(&self.hand)?;
        let mut main: BTreeMap<_, _> = hand_order.iter().cloned().map(|name| (name, 1)).collect();
        let sideboard = section(&self.sideboard)?
            .into_iter()
            .map(|name| (name, 1))
            .collect();
        let battlefield = self.basics.map(|land| land.as_ref().to_owned());
        for name in &battlefield {
            *main.entry(name.clone()).or_default() += 1;
        }
        let mut command = Vec::new();
        for upgrade in &self.upgrades {
            if !pool.is_face_name(&upgrade.chosen_name) {
                return Err(AgentError(format!(
                    "invalid upgrade name: {}",
                    upgrade.chosen_name
                )));
            }
            command.push(StartingCommandCard {
                name: upgrade.kind.card_name().into(),
                chosen_name: Some(upgrade.chosen_name.clone()),
                face_down: !upgrade.revealed,
            });
        }
        let player = PlayerConfig::new(name, main)
            .with_sideboard(sideboard)
            .with_command(command);
        Ok((
            player,
            SeatStart {
                hand_order,
                battlefield: battlefield.into(),
                tokens: vec!["token.treasure".into(); usize::from(self.treasures)],
                counters: vec![(CounterKind::Poison, self.poison)],
            },
        ))
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildListEntry {
    pub oracle_id: &'static str,
    pub name: &'static str,
    pub count: usize,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct BuildList {
    pub main: Vec<BuildListEntry>,
    pub sideboard: Vec<BuildListEntry>,
}

/// Submitted card counts only. Command cards and physical slots stay private.
pub fn build_list(env: &Env, owner: usize, viewer: usize) -> Option<BuildList> {
    use crate::{cards::content_pack::default_content_pack, state::game_object::CardId};
    let game = env.game.as_ref()?;
    let format = game.state.format.as_ref()?;
    if !game
        .view(PlayerId(viewer))
        .ok()?
        .decklist_known(PlayerId(owner))
    {
        return None;
    }
    let player = game.state.players.get(owner)?;
    let pack = default_content_pack();
    let submitted_main =
        format.seats[owner].battlefield.len() + format.seats[owner].hand_order.len();
    let section = |cards: &[CardId]| {
        let mut entries = BTreeMap::new();
        for &id in cards {
            let definition = pack.definition(game.state.cards[id].definition)?;
            let card = catalog_card(&definition.name)?;
            entries
                .entry(card.name)
                .or_insert(BuildListEntry {
                    oracle_id: card.oracle_id,
                    name: card.name,
                    count: 0,
                })
                .count += 1;
        }
        Some(entries.into_values().collect())
    };
    Some(BuildList {
        main: section(&player.deck[..submitted_main.min(player.deck.len())])?,
        sideboard: section(&player.sideboard)?,
    })
}

#[derive(Clone, Debug)]
pub struct FightOptions {
    pub pool: CardPool,
    pub decklists: DecklistDisclosure,
}

impl Default for FightOptions {
    fn default() -> Self {
        Self {
            pool: CardPool::crucible(),
            decklists: DecklistDisclosure::Closed,
        }
    }
}

impl Fight {
    pub fn setup(&self) -> Result<GameSetup, AgentError> {
        self.setup_with(&FightOptions::default())
    }

    pub fn setup_with(&self, options: &FightOptions) -> Result<GameSetup, AgentError> {
        check_stage(self.stage)?;
        let seat = |seat: usize| {
            self.builds[seat]
                .start(&format!("Seat {seat}"), self.stage, &options.pool)
                .map_err(|AgentError(error)| AgentError(format!("seat {seat}: {error}")))
        };
        let (first, a) = seat(0)?;
        let (second, b) = seat(1)?;
        Ok(GameSetup {
            decklists: options.decklists.into(),
            closed_graveyard_order: options.decklists == DecklistDisclosure::Closed
                && options.pool.reads_graveyard_order(),
            sealed_packs: (opens_pack(&first) || opens_pack(&second)).then(|| {
                crate::state::player::SealedPacks::Cube {
                    pool: options
                        .pool
                        .cards()
                        .iter()
                        .map(|card| card.name.to_owned())
                        .collect(),
                }
                .into()
            }),
            format: Some(
                FormatRules {
                    starting_life: 10,
                    max_hand_size: self.stage,
                    empty_library_loss: false,
                    reveal_command_at_end: false,
                    seats: [a, b],
                }
                .into(),
            ),
            ..GameSetup::from(vec![first, second])
        })
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Winner(usize),
    Draw { mandatory_loop: bool },
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct FightResult {
    pub outcome: Outcome,
    pub loss_reasons: [Option<&'static str>; 2],
    pub surviving_treasures: [usize; 2],
    pub revealed_upgrades: [Vec<RevealedUpgrade>; 2],
    pub final_poison: [u32; 2],
}

impl FightResult {
    pub fn read(env: &Env) -> Option<Self> {
        let game = env.game.as_ref()?;
        if !game.is_game_over() || game.state.format.is_none() {
            return None;
        }
        let outcome = game.winner_index().map_or_else(
            || Outcome::Draw {
                mandatory_loop: game.state.mandatory_loop_draw(),
            },
            Outcome::Winner,
        );
        let surviving_treasures = [0, 1].map(|seat| {
            game.iter_battlefield_permanents(PlayerId(seat))
                .filter(|&id| {
                    game.state.permanents[id].as_ref().is_some_and(|p| {
                        game.state[p.object].kind() == ObjectKind::Token
                            && game.characteristics(id).has_subtype("Treasure")
                    })
                })
                .count()
        });
        let mut revealed_upgrades: [Vec<RevealedUpgrade>; 2] = Default::default();
        let upgrades = slots::upgrade_slots(game);
        for (seat, id) in game.functioning_command_objects(None) {
            let object = &game.state[id];
            let Some(ValueChoice::CardName(name)) = object.chosen_value() else {
                continue;
            };
            use strum::VariantArray;
            let Some(kind) = UpgradeKind::VARIANTS
                .iter()
                .copied()
                .find(|kind| object.name == kind.card_name())
            else {
                continue;
            };
            revealed_upgrades[seat.0].push(RevealedUpgrade {
                slot: *upgrades.get(&id)?,
                kind,
                chosen_name: name.clone(),
            });
        }
        Some(Self {
            revealed_upgrades,
            outcome,
            surviving_treasures,
            loss_reasons: [0, 1].map(|seat| game.state.loss(seat)?.reason()),
            final_poison: game
                .state
                .players
                .each_ref()
                .map(|player| player.counters.get(CounterKind::Poison) as u32),
        })
    }
}

#[test]
fn hidden_agenda_scene_stays_private_through_terminal() {
    for decklists in [DecklistDisclosure::Closed, DecklistDisclosure::Open] {
        check_hidden_agenda(decklists);
    }
}

#[cfg(test)]
fn check_hidden_agenda(decklists: DecklistDisclosure) {
    use crate::{agent::heuristic::Heuristic, policy_input::project_for_player};
    let options = FightOptions {
        decklists,
        ..Default::default()
    };
    let start = |change: Option<usize>| {
        let build = SeatBuild {
            // The replacement sorts across both Lightning Bolt (later cast)
            // and Mountain (public at reset).
            hand: ["Bonecrusher Giant", "Lightning Bolt", "Carnage Tyrant"]
                .map(String::from)
                .into(),
            basics: [BasicLand::Mountain; 3],
            sideboard: vec!["Living Wish".into()],
            treasures: 0,
            poison: 0,
            upgrades: vec![Upgrade {
                kind: UpgradeKind::ImmediateAction,
                chosen_name: "Stomp".into(),
                revealed: false,
            }],
        };
        let mut fight = Fight {
            stage: 3,
            builds: [build.clone(), build],
        };
        fight.builds[1].hand = ["Bring the Ending", "Boros Charm", "Living Conundrum"]
            .map(String::from)
            .into();
        if let Some(owner) = change {
            let build = &mut fight.builds[owner];
            // Neither creature can be cast with the starting Mountains.
            if !decklists.is_open() {
                build.hand[2] = "Platinum Angel".into();
                build.sideboard[0] = "Cunning Wish".into();
            }
            build.upgrades[0].kind = UpgradeKind::BragosFavor;
            build.upgrades[0].chosen_name = "Oblivion".into();
        }
        let mut env = Env::new(7, true, false);
        env.reset(fight.setup_with(&options).unwrap()).unwrap();
        env
    };
    let mut first = start(None);
    let mut variants = [start(Some(1)), start(Some(0))];
    let mut bots = [Heuristic::default(), Heuristic::default()];
    for step in 0..128 {
        for (seat, other) in variants.iter().enumerate() {
            assert_eq!(
                build_list(&first, 1 - seat, seat),
                build_list(other, 1 - seat, seat)
            );
            assert_eq!(submitted_slots(&first, seat), submitted_slots(other, seat));
            let json = |env: &Env| {
                env.observation_for_player(seat)
                    .unwrap()
                    .to_json_with_history()
            };
            assert!(json(&first) == json(other), "observation {seat} at {step}");
            let view = |env: &Env| format!("{:?}", env.decision_view(seat).unwrap());
            assert!(view(&first) == view(other), "decision {seat} at {step}");
            for frames in [false, true] {
                let input = |env: &Env| {
                    project_for_player(env.game.as_ref().unwrap(), PlayerId(seat), 64, frames)
                        .unwrap()
                        .admit()
                        .unwrap()
                };
                let baseline = input(&first);
                assert!(
                    baseline == input(other),
                    "scene {seat} at {step}, frames={frames}"
                );
                assert!(baseline != input(&variants[1 - seat]));
            }
        }
        if first.is_game_over() {
            let result = FightResult::read(&first).unwrap();
            assert!(result.revealed_upgrades.iter().all(Vec::is_empty));
            for other in &variants {
                assert_eq!(FightResult::read(other).as_ref(), Some(&result));
            }
            return;
        }
        let seat = first.current_agent_index().unwrap();
        let index = bots[seat]
            .select_action(&first.decision_view(seat).unwrap(), None)
            .unwrap();
        first.step(index as i64).unwrap();
        for other in &mut variants {
            other.step(index as i64).unwrap();
        }
    }
    panic!("no terminal result in 128 decisions");
}

#[test]
fn presets_round_trip_through_json_and_set_up() {
    assert_eq!(pool_names().len(), 250);
    assert!(pool_names().windows(2).all(|pair| pair[0] < pair[1]));
    for name in PRESETS {
        let fight = preset(name).unwrap();
        let json = serde_json::to_string(&fight).unwrap();
        let back: Fight = serde_json::from_str(&json).unwrap();
        assert_eq!(back, fight);
        assert!(back.setup().is_ok(), "{name}");
        for build in &fight.builds {
            build.admit(fight.stage).unwrap();
        }
    }
    assert!(preset("round2").is_none());
    let carry = serde_json::to_value(preset("carryover").unwrap()).unwrap();
    assert_eq!(
        carry["builds"][1]["upgrades"][0]["kind"],
        "immediate_action"
    );
    assert_eq!(carry["builds"][1]["basics"][0], "Forest");
}

#[test]
fn one_build_admits_without_naming_a_seat() {
    let mut fight = preset("round1").unwrap();
    let error = |build: &SeatBuild, stage| build.admit(stage).unwrap_err().0;
    fight.builds[1].hand[0] = "Boros Charm".into();
    fight.builds[1].sideboard[0] = "Boros Charm".into();
    assert_eq!(error(&fight.builds[1], 3), "duplicate card: Boros Charm");
    assert_eq!(
        fight.setup().unwrap_err().0,
        "seat 1: duplicate card: Boros Charm"
    );
    fight.builds[0].hand[0] = "Black Lotus".into();
    assert_eq!(
        error(&fight.builds[0], 3),
        "unknown Pitfight card: Black Lotus"
    );
    assert_eq!(error(&fight.builds[0], 4), "needs 4 cards in hand");
    assert_eq!(
        error(&fight.builds[0], 8),
        "Pitfight stage must be 3 through 7"
    );
    let mut poisoned = preset("round1").unwrap().builds[0].clone();
    poisoned.poison = 10;
    assert_eq!(error(&poisoned, 3), "already has lethal poison");
}

fn opens_pack(player: &PlayerConfig) -> bool {
    use crate::state::{
        ability::Effect,
        walk::{Visitor, Walk},
    };
    struct OpensPack(bool);
    impl Visitor for OpensPack {
        fn node(&mut self, node: &dyn std::any::Any) {
            self.0 |= matches!(node.downcast_ref::<Effect>(), Some(Effect::OpenSealedPack));
        }
    }
    let catalog = crate::cards::content_pack::default_content_pack();
    player
        .deck
        .main
        .keys()
        .chain(player.deck.sideboard.keys())
        .any(|name| {
            let mut reads = OpensPack(false);
            if let Some(definition) = catalog
                .definition_id(name)
                .and_then(|id| catalog.definition(id))
            {
                definition.walk(&mut reads);
            }
            reads.0
        })
}
