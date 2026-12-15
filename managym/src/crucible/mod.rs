//! One closed-decklist Fight. The host supplies seats in play order.
mod pool;

use std::collections::{BTreeMap, HashSet};

use crate::{
    agent::action::AgentError,
    state::{
        game_object::{ObjectKind, PlayerId},
        permanent::CounterKind,
        player::{DecklistMode, FormatRules, GameSetup, SeatStart},
    },
    Env, PlayerConfig,
};

#[derive(Clone, Copy, Debug)]
pub enum BasicLand {
    Plains,
    Island,
    Swamp,
    Mountain,
    Forest,
}

impl BasicLand {
    fn name(self) -> &'static str {
        match self {
            Self::Plains => "Plains",
            Self::Island => "Island",
            Self::Swamp => "Swamp",
            Self::Mountain => "Mountain",
            Self::Forest => "Forest",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CrucibleSeatBuild {
    pub hand: Vec<String>,
    pub basics: [BasicLand; 3],
    pub sideboard: Vec<String>,
    pub treasures: u8,
    pub poison: u8,
}

pub struct CrucibleFight {
    pub stage: u8,
    pub builds: [CrucibleSeatBuild; 2],
}

impl CrucibleSeatBuild {
    fn admit(&self, seat: usize, stage: u8) -> Result<(PlayerConfig, SeatStart), AgentError> {
        if self.hand.len() != usize::from(stage) {
            return Err(AgentError(format!(
                "seat {seat} needs {stage} cards in hand"
            )));
        }
        if self.poison >= 10 {
            return Err(AgentError(format!("seat {seat} already has lethal poison")));
        }
        let mut seen = HashSet::new();
        let mut section = |entries: &[String]| {
            entries
                .iter()
                .map(|entry| {
                    let name = pool::resolve(entry)
                        .ok_or_else(|| AgentError(format!("unknown Crucible card: {entry}")))?;
                    if !seen.insert(name) {
                        return Err(AgentError(format!(
                            "duplicate card for seat {seat}: {name}"
                        )));
                    }
                    Ok((name.to_owned(), 1))
                })
                .collect::<Result<BTreeMap<_, usize>, AgentError>>()
        };
        let mut main = section(&self.hand)?;
        let sideboard = section(&self.sideboard)?;
        let battlefield = self.basics.map(|land| land.name().to_owned());
        for name in &battlefield {
            *main.entry(name.clone()).or_default() += 1;
        }
        let player = PlayerConfig::new(format!("Seat {seat}"), main).with_sideboard(sideboard);
        Ok((
            player,
            SeatStart {
                battlefield: battlefield.into(),
                tokens: vec!["token.treasure".into(); usize::from(self.treasures)],
                counters: vec![(CounterKind::Poison, self.poison)],
            },
        ))
    }
}

impl CrucibleFight {
    pub fn setup(&self) -> Result<GameSetup, AgentError> {
        if !(3..=7).contains(&self.stage) {
            return Err(AgentError("Crucible stage must be 3 through 7".into()));
        }
        let (first, a) = self.builds[0].admit(0, self.stage)?;
        let (second, b) = self.builds[1].admit(1, self.stage)?;
        Ok(GameSetup {
            decklists: DecklistMode::Closed,
            format: Some(
                FormatRules {
                    starting_life: 10,
                    max_hand_size: self.stage,
                    empty_library_loss: false,
                    seats: [a, b],
                }
                .into(),
            ),
            ..GameSetup::from(vec![first, second])
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CrucibleOutcome {
    Winner(usize),
    Draw { mandatory_loop: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub struct CrucibleFightResult {
    pub outcome: CrucibleOutcome,
    pub loss_reasons: [Option<&'static str>; 2],
    pub surviving_treasures: [usize; 2],
    pub final_poison: [u32; 2],
}

impl CrucibleFightResult {
    pub fn read(env: &Env) -> Option<Self> {
        let game = env.game.as_ref()?;
        if !game.is_game_over() || game.state.format.is_none() {
            return None;
        }
        let outcome = game.winner_index().map_or_else(
            || CrucibleOutcome::Draw {
                mandatory_loop: game.state.mandatory_loop_draw(),
            },
            CrucibleOutcome::Winner,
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
        Some(Self {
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
