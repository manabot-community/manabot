use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, move_card},
    inspect::card_of,
    play::{attack_with, pass_until, settle},
};
use managym::{
    agent::action::{ActionSpaceKind, ActionType},
    state::{card::Keyword, zone::ZoneType},
};

#[test]
fn crossway_troublemakers_grants_attacking_vampires_keywords_and_offers_life_for_a_card() {
    let mut s = five_color_setup(&["Crossway Troublemakers", "Taurean Mauler"]);
    let source = s.force_permanent_on_battlefield(0, "Crossway Troublemakers");
    let mauler = s.force_permanent_on_battlefield(0, "Taurean Mauler");
    clear_summoning_sickness(&mut s, mauler);
    assert!(!s
        .game()
        .characteristics(mauler)
        .keywords
        .has(Keyword::Deathtouch));
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, mauler);
    for kw in [Keyword::Deathtouch, Keyword::Lifelink] {
        assert!(s.game().characteristics(mauler).keywords.has(kw));
        assert!(!s.game().characteristics(source).keywords.has(kw));
    }
    let card = card_of(&s, mauler);
    move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    let hand = s.zone_size(0, ZoneType::Hand);
    let life = s.life(0);
    assert!(s.take_action_by_type(ActionType::PayCost));
    settle(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.life(0), life - 2);
}

#[test]
fn wedding_ring_copies_only_a_cast_ring_for_the_opponent() {
    use crate::support::play::{cast, enter_and_settle, settle_targeting_opponent};

    let mut s = five_color_setup(&["Wedding Ring"]);
    enter_and_settle(&mut s, "Wedding Ring");
    assert!(s.battlefield_permanents_named(1, "Wedding Ring").is_empty());

    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Wedding Ring");
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Wedding Ring").len(), 2);
    let copies = s.battlefield_permanents_named(1, "Wedding Ring");
    assert_eq!(copies.len(), 1);
    let object = card_of(&s, copies[0]);
    assert_eq!(
        s.game().state[object].owner,
        managym::state::game_object::PlayerId(1)
    );
    assert!(s.game().characteristics(copies[0]).types.is_artifact());
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(
        s.game().state.objects.provenance(object).unwrap().2,
        managym::state::game_object::ObjectKind::Token
    );
}

#[test]
fn wedding_ring_uses_any_opposing_ring_and_checks_the_draw_when_it_happens() {
    use crate::support::{game::move_from_library, play::enter_and_settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Wedding Ring", "Sol Ring"]);
    enter_and_settle(&mut s, "Wedding Ring");
    let other = move_from_library(&mut s, 1, "Wedding Ring", ZoneType::Battlefield);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.game_mut().draw_cards(PlayerId(1), 1);
    assert!(s.game().state.pending_triggers.is_empty());
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);

    s.advance_to_active_step(1, StepKind::Upkeep);
    let opponent_hand = s.zone_size(1, ZoneType::Hand);
    s.game_mut().draw_cards(PlayerId(1), 2);
    assert_eq!(s.game().state.pending_triggers.len(), 2);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    move_card(&mut s, other, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    assert_eq!(s.zone_size(1, ZoneType::Hand), opponent_hand + 2);

    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.game_mut().draw_cards(PlayerId(1), 1);
    assert!(s.game().state.pending_triggers.is_empty());
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

#[test]
fn wedding_ring_mirrors_actual_life_gain_only_during_that_players_turn() {
    use crate::support::{
        game::{force_new_card_in_hand, move_from_library},
        inspect::library_card,
        play::{cast_card, enter_and_settle, move_and_settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Wedding Ring", "Blossoming Sands", "Rapid Rescue"]);
    enter_and_settle(&mut s, "Wedding Ring");
    let ring = move_from_library(&mut s, 1, "Wedding Ring", ZoneType::Battlefield);
    let life = [s.life(0), s.life(1)];
    let land = library_card(&s, 1, "Blossoming Sands");
    move_and_settle(&mut s, land, ZoneType::Battlefield);
    assert_eq!([s.life(0), s.life(1)], [life[0], life[1] + 1]);

    s.advance_to_active_step(1, StepKind::Main);
    let rescue = force_new_card_in_hand(&mut s, 1, "Rapid Rescue");
    s.set_player_mana_pool(1, "G");
    cast_card(&mut s, rescue);
    settle(&mut s);
    assert_eq!([s.life(0), s.life(1)], [life[0] + 2, life[1] + 3]);

    move_card(&mut s, ring, ZoneType::Graveyard);
    let land = library_card(&s, 1, "Blossoming Sands");
    move_and_settle(&mut s, land, ZoneType::Battlefield);
    assert_eq!([s.life(0), s.life(1)], [life[0] + 2, life[1] + 4]);
}

#[test]
fn occult_epiphany_makes_a_spirit_per_card_type_among_the_discarded_cards() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        play::{cast, choose_mode, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    // Card types only (CR 205.2a): a Legendary Artifact Creature is two types,
    // a Basic Land one, so X = 2 discards three types; X = 0 makes no Spirit.
    for (x, spirits) in [(2usize, 3usize), (0, 0)] {
        let mut s = five_color_setup(&["Occult Epiphany", "Island", "Traxos, Scourge of Kroog"]);
        s.set_player_mana_pool(0, "2U");
        let top = pin_top(&mut s, &["Island", "Traxos, Scourge of Kroog"]);
        cast(&mut s, "Occult Epiphany");
        choose_mode(&mut s, x);
        resolve_top(&mut s);
        if x > 0 {
            for card in top {
                select_card(&mut s, card);
            }
            s.assert_zone_size(0, ZoneType::Graveyard, 3);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Spirit Token").len(),
            spirits,
            "X = {x}"
        );
    }
}
