//! Fifth Dawn card behavior.

/// Steelshaper's Gift finds only an Equipment card (not another artifact or a
/// creature), reveals it to hand, and shuffles; hand draw triggers are not
/// involved because the card is searched, not drawn.
#[test]
fn steelshaper_s_gift_fetches_only_an_equipment() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, offered_cards, zone_of},
        play::{cast, pass_until, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Steelshaper's Gift", "Sword of Fire and Ice", "Sol Ring"]);
    cast(&mut s, "Steelshaper's Gift");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let sword = library_card(&s, 0, "Sword of Fire and Ice");
    assert!(offered_cards(&s).contains(&sword));
    assert!(!offered_cards(&s).contains(&library_card(&s, 0, "Sol Ring")));
    select_card(&mut s, sword);
    settle(&mut s);
    assert_eq!(zone_of(&s, sword), Some(ZoneType::Hand));
}

/// Eternal Witness returns any card type from your graveyard, and the
/// "may" can be declined.
#[test]
fn eternal_witness_returns_a_graveyard_card() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{enter_until_target, resolve_everything},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Eternal Witness", "Lightning Bolt"]);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    enter_until_target(&mut s, "Eternal Witness");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
}

/// Declining Eternal Witness's "may" leaves the card in the graveyard.
#[test]
fn eternal_witness_may_be_declined() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{command, enter_until_target, resolve_everything},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Eternal Witness", "Lightning Bolt"]);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    enter_until_target(&mut s, "Eternal Witness");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, bolt))));
    s.pass_priority();
    s.pass_priority();
    command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
}
