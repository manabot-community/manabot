//! Player designations earned from the board: the enduring story (CR 702.195)
//! and the city's blessing (CR 702.131).
//!
//! Storied is a static ability: whenever its controller controls three or
//! more artifacts, legendaries and/or Sagas, they have an enduring story for
//! the rest of the game (CR 702.195a). Like daybound, it is reconciled
//! wherever the board may have changed: after each event batch, before each
//! instruction of a resolution, and at every stabilization, before
//! state-based actions and trigger placement. A storied permanent entering
//! as the third such permanent therefore grants the designation before the
//! legend rule can remove it and before its own entry triggers are matched.
//!
//! Ascend (CR 702.131a) works the same way with ten permanents of any kind,
//! tokens and lands included: the tenth entering permanent grants the
//! blessing before state-based actions and mid-resolution.

use super::statics::BoardFeature;
use crate::{
    flow::{game::Game, statics::Characteristics},
    state::game_object::PlayerId,
};

/// How many artifacts, legendaries and/or Sagas complete a story (CR 702.195a).
const STORY_PERMANENTS: usize = 3;

/// How many permanents earn the city's blessing (CR 702.131a).
const BLESSING_PERMANENTS: usize = 10;

fn tells_story(view: &Characteristics) -> bool {
    view.types.is_artifact() || view.is_legendary || view.has_subtype("Saga")
}

impl Game {
    /// Grant each designation to every controller that now qualifies.
    pub(crate) fn sync_player_designations(&mut self) {
        self.sync_enduring_story();
        self.sync_citys_blessing();
    }

    fn sync_enduring_story(&mut self) {
        if !self.may_have_board_feature(BoardFeature::Storied) {
            return;
        }
        let earned = self.with_layer_board(|board| {
            if board.storied == [false; 2] {
                return [false; 2];
            }
            std::array::from_fn(|seat| {
                board.storied[seat]
                    && !self.state.players[seat].enduring_story
                    && self
                        .iter_battlefield_permanents(PlayerId(seat))
                        .filter(|&id| tells_story(board.view(id)))
                        .nth(STORY_PERMANENTS - 1)
                        .is_some()
            })
        });
        for (seat, qualifies) in earned.into_iter().enumerate() {
            if qualifies {
                self.state.players[seat].enduring_story = true;
            }
        }
    }

    fn sync_citys_blessing(&mut self) {
        if !self.may_have_board_feature(BoardFeature::Ascend) {
            return;
        }
        let earned: [bool; 2] = self.with_layer_board(|board| {
            std::array::from_fn(|seat| {
                board.ascend[seat]
                    && !self.state.players[seat].citys_blessing
                    && self
                        .iter_battlefield_permanents(PlayerId(seat))
                        .nth(BLESSING_PERMANENTS - 1)
                        .is_some()
            })
        });
        for (seat, qualifies) in earned.into_iter().enumerate() {
            if qualifies {
                self.state.players[seat].citys_blessing = true;
            }
        }
    }
}
