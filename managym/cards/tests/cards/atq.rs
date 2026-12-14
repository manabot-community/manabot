//! Tests for cards filed in `src/atq.rs`, in card order.

use crate::support::{
    game::{five_color_unfunded_setup, plant_in_graveyard},
    inspect::{card_of, top_activation, zone_of},
    play::{activate, settle},
};
use managym::state::{
    payment::{How, Toward},
    zone::ZoneType,
};

/// Feldon's Cane is exiled, not sacrificed, as its ability is activated: the
/// receipt says so, it is not in the graveyard its ability then shuffles into
/// the library, and it stays exiled.
#[test]
fn feldons_cane_is_exiled_as_a_cost_and_shuffles_the_graveyard_into_the_library() {
    let mut s = five_color_unfunded_setup(&["Feldon's Cane", "Gray Ogre", "Hill Giant"]);
    let cane = s.force_permanent_on_battlefield(0, "Feldon's Cane");
    let cane_card = card_of(&s, cane);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    let library = s.zone_size(0, ZoneType::Library);
    activate(&mut s, cane, 0);
    assert_eq!(zone_of(&s, cane_card), Some(ZoneType::Exile));
    let paid = &top_activation(&s).paid;
    assert_eq!(paid.contributed(How::Exiled, Toward::Printed).count(), 1);
    assert_eq!(paid.contributed(How::Tapped, Toward::Printed).count(), 1);
    assert_eq!(paid.paid_as(How::Sacrificed).count(), 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Library, library + 2);
    assert_eq!(zone_of(&s, cane_card), Some(ZoneType::Exile));
}

#[test]
fn strip_mine_destroys_any_land() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Strip Mine"]);
    let mine = s.force_permanent_on_battlefield(0, "Strip Mine");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    activate(&mut s, mine, 0);
    assert!(s.choose_target(Target::Permanent(forest)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    assert!(s.battlefield_permanents_named(0, "Strip Mine").is_empty());
}

/// The Rack's trigger belongs to the chosen player's upkeep (CR 607.2d, 503.1):
/// X is 3 minus their hand, and nothing happens at three or more cards.
#[test]
fn the_rack_damages_the_chosen_player_by_three_minus_their_hand() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::ValueChoice},
    };

    for (hand, damage) in [(0, 3), (1, 2), (2, 1), (3, 0), (4, 0)] {
        let mut s = five_color_setup(&["The Rack", "Gray Ogre"]);
        let rack = s.force_permanent_on_battlefield(0, "The Rack");
        s.game_mut().state.permanents[rack]
            .as_mut()
            .unwrap()
            .chosen = Some(ValueChoice::Opponent(PlayerId(1)).into());
        s.game_mut().scenario_clear_hand(PlayerId(1));
        for _ in 0..hand {
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let life = s.life(1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        s.assert_life(1, life - damage);
        
    }
}

/// The controller's own upkeep never triggers it, and a new controller's
/// upkeep is the chosen player's when the choice names them (2004-10-04).
#[test]
fn the_rack_keeps_its_chosen_player_when_control_changes() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::ValueChoice},
    };

    let mut s = five_color_setup(&["The Rack"]);
    let rack = s.force_permanent_on_battlefield(0, "The Rack");
    s.game_mut().state.permanents[rack]
        .as_mut()
        .unwrap()
        .chosen = Some(ValueChoice::Opponent(PlayerId(1)).into());
    s.game_mut().scenario_clear_hand(PlayerId(0));
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let (mine, theirs) = (s.life(0), s.life(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(1, theirs - 3);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(0, mine);
    s.assert_life(1, theirs - 3);

    s.game_mut().state.permanents[rack]
        .as_mut()
        .unwrap()
        .controller = PlayerId(1);
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(1, theirs - 6);
    s.assert_life(0, mine);
}
