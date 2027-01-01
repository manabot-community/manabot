//! Tests for cards filed in `src/ice.rs`, in card order.

use crate::support::{
    game::{deck, deck_of, five_color_setup, force_lands, set_counters, Scenario},
    inspect::{counters_of, hand, permanent},
    play::{
        activate, cast, choose, choose_mode, offers_ability, pass_until, settle, spend_colorless,
        spend_named,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind, ActionType},
    flow::turn::StepKind,
    state::{
        game_object::PermanentId,
        mana::{Color, Mana, ManaTypeSet},
        permanent::CounterKind,
    },
};

/// Pyroclasm deals 2 damage to each creature on both sides; creatures with
/// toughness <= 2 die via state-based actions, tougher ones survive.
#[test]
fn pyroclasm_kills_small_creatures_on_both_sides() {
    let mut s = Scenario::new(
        deck(&[
            ("Mountain", 20),
            ("Pyroclasm", 8),
            ("Gray Ogre", 6),
            ("Wall of Stone", 6),
        ]),
        deck_of("Mountain", "Gray Ogre"),
        1213,
    );

    // Two mountains over two turns to afford 1R.
    s.advance_to_active_step(0, StepKind::Main);
    s.force_cards_in_hand(0, "Mountain", 2);
    assert!(s.take_action_by_type(ActionType::PriorityPlayLand));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(s.take_action_by_type(ActionType::PriorityPlayLand));

    // Board: 2/2 ogres on both sides, one 0/8 wall for player 0.
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Wall of Stone");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);

    s.force_card_in_hand(0, "Pyroclasm");
    assert!(s.take_action_by_type(ActionType::PriorityCastSpell));
    s.pass_priority();
    s.pass_priority();

    // Both ogres (toughness 2) die; the wall (toughness 8) survives.
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Wall of Stone").len(), 1);
}

/// The caster of a noncreature spell may pay {4}; unpaid, Remora's
/// controller may draw. A creature spell doesn't trigger it.
#[test]
fn mystic_remora_draws_unless_the_caster_pays_four() {
    for pay in [false, true] {
        let mut s = five_color_setup(&["Mystic Remora", "Pyroclasm", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Mystic Remora");
        let before = hand(&s, 1).len();
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), before);
        cast(&mut s, "Pyroclasm");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player.unwrap().0, 0, "the caster decides");
        let pool = s.game().state.players[0].mana_pool.total();
        if pay {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            spend_colorless(&mut s);
            assert_eq!(s.game().state.players[0].mana_pool.total(), pool - 4);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            assert_eq!(s.action_space().player.unwrap().0, 1);
            choose_mode(&mut s, 0);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), before + usize::from(!pay));
    }
}

/// Each upkeep adds an age counter and asks {1} per counter: paid once, then
/// declined, which sacrifices it.
#[test]
fn mystic_remora_cumulative_upkeep_grows_until_it_is_sacrificed() {
    let mut s = five_color_setup(&["Mystic Remora"]);
    let remora = s.force_permanent_on_battlefield(0, "Mystic Remora");
    force_lands(&mut s, 0, "Island", 2);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert_eq!(counters_of(&s, remora, CounterKind::Age), 1);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[remora].is_some());
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    assert_eq!(counters_of(&s, remora, CounterKind::Age), 2);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[remora].is_none());
}

/// Orcish Lumberjack taps and sacrifices a Forest for three mana in any mix
/// of {R} and {G}: all four mixes are offered, the Forest is gone, and
/// summoning sickness stops the tap.
#[test]
fn orcish_lumberjack_offers_every_red_green_combination() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::tap_for_mana,
    };
    const RED: usize = 3;
    const GREEN: usize = 4;
    let setup = |sick: bool| {
        let mut s = five_color_setup(&["Orcish Lumberjack", "Forest"]);
        let lumberjack = s.force_permanent_on_battlefield(0, "Orcish Lumberjack");
        if !sick {
            clear_summoning_sickness(&mut s, lumberjack);
        }
        s.force_permanent_on_battlefield(0, "Forest");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, lumberjack)
    };

    let (s, sick) = setup(true);
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateAbility { permanent, .. } | Action::TapForMana { permanent, .. }
            if *permanent == sick
    )));

    let mut mixes = Vec::new();
    for mode in 0..4 {
        let (mut s, lumberjack) = setup(false);
        tap_for_mana(&mut s, lumberjack);
        s.step_action(0);
        assert_eq!(s.action_space().actions.len(), 4);
        choose_mode(&mut s, mode);
        let pool = &s.game().state.players[0].mana_pool.mana;
        mixes.push((pool[RED], pool[GREEN]));
        assert!(s.battlefield_permanents_named(0, "Forest").is_empty());
    }
    mixes.sort();
    assert_eq!(mixes, [(0, 3), (1, 2), (2, 1), (3, 0)]);
}

/// Orcish Lumberjack's three mana plus the sacrificed Forest's own {G} pay a
/// four-mana cost: the Forest taps for mana before it is sacrificed.
#[test]
fn orcish_lumberjack_and_its_forest_pay_for_a_four_mana_spell() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, move_to_hand},
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Orcish Lumberjack", "Forest", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let lumberjack = s.force_permanent_on_battlefield(0, "Orcish Lumberjack");
    clear_summoning_sickness(&mut s, lumberjack);
    s.force_permanent_on_battlefield(0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    let giant = move_to_hand(&mut s, "Hill Giant");
    cast_card(&mut s, giant);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Forest").is_empty());
}

#[test]
fn cr_208_2a_lost_order_counts_zero_outside_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{now, observed, permanent_of},
        play::{cast_card, choose_mode, resolve_top, settle, spend_colorless},
    };
    use managym::state::{game_object::PlayerId, permanent::ValueChoice, zone::ZoneType};

    let mut s = five_color_setup(&["Lost Order of Jarkeld", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let order = move_to_hand(&mut s, "Lost Order of Jarkeld");
    assert_eq!(s.game().object_pt(order), (1, 1));
    cast_card(&mut s, order);
    spend_colorless(&mut s);
    assert_eq!(s.game().object_pt(now(&s, order)), (1, 1));
    resolve_top(&mut s);
    assert_eq!(s.action_space().actions.len(), 1);
    choose_mode(&mut s, 0);
    settle(&mut s);

    let id = permanent_of(&s, order).unwrap();
    assert_eq!(
        observed(&s, id).chosen,
        Some(ValueChoice::Opponent(PlayerId(1)))
    );
    assert_eq!(s.game().object_pt(now(&s, order)), (3, 3));
    let giant = crate::support::inspect::card_of(&s, giant);
    s.game_mut().move_object(giant, ZoneType::Graveyard);
    assert_eq!(s.game().object_pt(now(&s, order)), (2, 2));
    let object = now(&s, order);
    let departed = s.game_mut().move_object(object, ZoneType::Graveyard);
    assert_eq!(s.game().object_pt(departed), (1, 1));
}

/// Draw three, then put two cards from hand on top in the chosen order.
#[test]
fn brainstorm_draws_three_then_puts_two_back_in_chosen_order() {
    use crate::support::{
        game::pin_top,
        inspect::{hand, library, now},
        play::{resolve_top, select_card},
    };
    let mut s = five_color_setup(&["Brainstorm"]);
    force_lands(&mut s, 0, "Island", 1);
    pin_top(&mut s, &["Plains", "Island", "Mountain"]);
    cast(&mut s, "Brainstorm");
    resolve_top(&mut s);
    let cards = hand(&s, 0);
    assert_eq!(cards.len(), 3);
    for (first, second) in [(cards[0], cards[1]), (cards[1], cards[0])] {
        let mut branch = s.clone();
        select_card(&mut branch, first);
        select_card(&mut branch, second);
        settle(&mut branch);
        let deck = library(&branch, 0);
        assert_eq!(
            &deck[deck.len() - 2..],
            &[now(&branch, first), now(&branch, second)]
        );
        assert_eq!(hand(&branch, 0), [cards[2]]);
    }
}

/// Urza's Bauble (CR 402.3): looking at one random card of the opponent's
/// hand teaches exactly that definition and nothing about the looker's own
/// hand; the draw waits for the next upkeep.
#[test]
fn urzas_bauble_looks_at_one_random_card_and_draws_at_the_next_upkeep() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::activate_first;
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Urza's Bauble", "Gray Ogre", "Wall of Stone"]);
    let bauble = s.force_permanent_on_battlefield(0, "Urza's Bauble");
    s.advance_to_active_step(0, StepKind::Main);
    let before = hand(&s, 0).len();
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Wall of Stone");
    activate_first(&mut s, bauble);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    let known: u32 = s.game().state.fixture_hand(1).values().sum();
    assert_eq!(known, 1);
    assert!(s.game().state.fixture_hand(0).is_empty());
    assert_eq!(hand(&s, 0).len(), before, "no draw yet");
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1, "drawn at the next upkeep");
}

/// Looking at a random card of your own hand reveals nothing to anyone, and an
/// empty target hand still schedules the draw (CR 701.20, 608.2c).
#[test]
fn urzas_bauble_leaks_nothing_for_own_or_empty_hands_but_still_draws() {
    use crate::support::play::activate_first;
    use managym::state::game_object::{PlayerId, Target};

    for target in [0, 1] {
        let mut s = five_color_setup(&["Urza's Bauble", "Gray Ogre"]);
        let bauble = s.force_permanent_on_battlefield(0, "Urza's Bauble");
        s.advance_to_active_step(0, StepKind::Main);
        let before = hand(&s, 0).len();
        activate_first(&mut s, bauble);
        assert!(s.choose_target(Target::Player(PlayerId(target))));
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        assert!(s.game().state.fixture_hand(0).is_empty(), "target {target}");
        assert!(s.game().state.fixture_hand(1).is_empty(), "target {target}");
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "target {target}");
    }
}

/// Fire Covenant: pay X life as an additional cost, then deal X damage
/// divided among any number of target creatures.
#[test]
fn fire_covenant_pays_x_life_and_divides_x_damage() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Fire Covenant", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "1BR");
    cast(&mut s, "Fire Covenant");
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    choose_mode(&mut s, 2);
    s.assert_life(0, 16);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Cast Fire Covenant for X = 4 at two Ogres, assigning `first` to the first.
fn fire_covenant_dividing(
    first: usize,
) -> (
    crate::support::game::Scenario,
    [managym::state::game_object::PermanentId; 2],
) {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, choose_mode},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Fire Covenant", "Gray Ogre"]);
    let ogres = [
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    s.set_player_mana_pool(0, "1BR");
    cast(&mut s, "Fire Covenant");
    choose_mode(&mut s, 4);
    for ogre in ogres {
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    let offered: Vec<usize> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            managym::agent::action::Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [1, 2, 3], "each target takes at least 1 of the 4");
    choose_mode(&mut s, first);
    (s, ogres)
}

/// The division is fixed as the spell is cast: when one target goes illegal
/// the other keeps its assigned share and nothing is redistributed.
#[test]
fn fire_covenant_does_not_redistribute_damage_when_a_target_becomes_illegal() {
    use crate::support::{game::move_card, inspect::card_of, play::settle};
    use managym::state::zone::ZoneType;
    let (mut s, ogres) = fire_covenant_dividing(1);
    let gone = card_of(&s, ogres[1]);
    move_card(&mut s, gone, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// With X = 0 the spell has no targets and no life is paid.
#[test]
fn fire_covenant_with_x_zero_takes_no_targets() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_unfunded_setup(&["Fire Covenant", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "1BR");
    cast(&mut s, "Fire Covenant");
    choose_mode(&mut s, 0);
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    settle(&mut s);
    s.assert_life(0, 20);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[allow(unused_imports)]
mod natures_lore_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn natures_lore_finds_a_nonbasic_land_with_the_forest_type() {
        let mut s = five_color_setup(&["Nature's Lore", "Breeding Pool"]);
        let card = force_new_card_in_hand(&mut s, 0, "Nature's Lore");
        s.set_player_mana_pool(0, "1G");
        cast_card(&mut s, card);
        crate::support::play::resolve_top(&mut s);
        let pool = crate::support::inspect::library_card(&s, 0, "Breeding Pool");
        crate::support::play::select_card(&mut s, pool);
        resolve_everything(&mut s);
        let now = s.battlefield_permanents_named(0, "Breeding Pool");
        assert_eq!(now.len(), 1);
    }

    #[test]
    fn natures_lore_fetches_a_forest_untapped() {
        let mut s = five_color_setup(&["Nature's Lore", "Forest"]);
        let card = force_new_card_in_hand(&mut s, 0, "Nature's Lore");
        let forests = s.battlefield_permanents_named(0, "Forest").len();
        s.set_player_mana_pool(0, "1G");
        cast_card(&mut s, card);
        crate::support::play::resolve_top(&mut s);
        let forest = crate::support::inspect::library_card(&s, 0, "Forest");
        crate::support::play::select_card(&mut s, forest);
        resolve_everything(&mut s);
        let now = s.battlefield_permanents_named(0, "Forest");
        assert_eq!(now.len(), forests + 1);
        assert!(now.iter().any(|f| !crate::support::inspect::tapped(&s, *f)));
    }
}

/// Fyndhorn Elves taps for {G} once it has been under control since the turn
/// began (CR 302.6).
#[test]
fn fyndhorn_elves_tap_for_green_after_summoning_sickness() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{can_activate, permanent_of},
        play::{enter_and_settle, tap_for_mana},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Fyndhorn Elves"]);
    s.allow_priority_floats();
    let card = enter_and_settle(&mut s, "Fyndhorn Elves");
    let elves = permanent_of(&s, card).unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, elves));
    clear_summoning_sickness(&mut s, elves);
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, elves);
    assert_eq!(
        *s.game().state.players[0].mana_pool.mana(),
        Mana::parse("G")
    );
}

/// Zuran Orb: sacrificing a land as the cost gains exactly 2 life per
/// activation (CR 602.2b); a land is gone from the battlefield each time.
#[test]
fn zuran_orb_sacrifices_a_land_to_gain_two_life() {
    use crate::support::play::activate_first;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Zuran Orb", "Forest"]);
    force_lands(&mut s, 0, "Forest", 2);
    let orb = s.force_permanent_on_battlefield(0, "Zuran Orb");
    s.advance_to_active_step(0, StepKind::Main);
    let lands_before = s.zone_size(0, ZoneType::Battlefield);
    let life = s.life(0);
    activate_first(&mut s, orb);
    crate::support::play::choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.life(0), life + 2);
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), lands_before - 1);
}

/// Demonic Consultation exiles the top six cards before it reveals, so a card
/// of the chosen name within those six is exiled unseen and the reveal runs on
/// (a miss exiles the whole library), while a card behind them is put into
/// the hand with every card revealed on the way exiled.
#[test]
fn demonic_consultation_exiles_six_unrevealed_then_reveals_to_the_named_card() {
    use crate::support::{
        game::pin_top,
        inspect::{now, zone_of},
        play::{choose_entry_value, resolve_top},
    };
    use managym::state::zone::ZoneType::{Exile, Hand, Library};

    let top = [
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
        "Gray Ogre",
        "Forest",
        "Forest",
        "Hill Giant",
        "Island",
    ];
    let mut s = five_color_setup(&["Demonic Consultation", "Gray Ogre", "Hill Giant"]);
    let cards = pin_top(&mut s, &top);
    let mut miss = s.clone();
    cast(&mut s, "Demonic Consultation");
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Island");
    settle(&mut s);
    for (i, card) in cards.iter().enumerate() {
        let expected = if top[i] == "Island" { Hand } else { Exile };
        assert_eq!(
            zone_of(&s, now(&s, *card)),
            Some(expected),
            "{} #{i}",
            top[i]
        );
    }

    // Every Gray Ogre is among the six exiled unrevealed, so none is found.
    cast(&mut miss, "Demonic Consultation");
    resolve_top(&mut miss);
    choose_entry_value(&mut miss, "Gray Ogre");
    settle(&mut miss);
    assert_eq!(miss.zone_size(0, Library), 0);
    assert_eq!(hand(&miss, 0).len(), 0);
}

/// With fewer than six cards the whole library is exiled, and naming a card
/// that is not in the deck finds nothing: the hand stays empty.
#[test]
fn demonic_consultation_with_a_short_library_or_an_absent_name_exiles_everything() {
    use crate::support::{
        game::move_card,
        inspect::library,
        play::{choose_entry_value, resolve_top},
    };
    use managym::state::zone::ZoneType::{Exile, Library};

    let mut s = five_color_setup(&["Demonic Consultation", "Gray Ogre"]);
    let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Demonic Consultation");
    let all = library(&s, 0);
    for &card in &all[..all.len() - 3] {
        move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
    }
    let before = hand(&s, 0).len();
    let exiled = s.zone_size(0, Exile);
    crate::support::play::cast_card(&mut s, spell);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Lightning Bolt");
    settle(&mut s);
    assert_eq!(s.zone_size(0, Library), 0);
    assert_eq!(s.zone_size(0, Exile), exiled + 3);
    assert_eq!(
        hand(&s, 0).len(),
        before - 1,
        "only the spell left the hand"
    );
}

/// Only names of cards that exist are offered.
#[test]
fn demonic_consultation_offers_only_names_of_real_cards() {
    use crate::support::play::{choose_entry_value, resolve_top};

    let mut s = five_color_setup(&["Demonic Consultation"]);
    cast(&mut s, "Demonic Consultation");
    resolve_top(&mut s);
    let bogus = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        choose_entry_value(&mut s, "Zzz Not A Card")
    }));
    assert!(bogus.is_err(), "a nonexistent name is not an option");
}

/// CR 504.1 / 614.10: Necropotence skips the draw step; paying 1 life exiles
/// the top card face down and returns it to hand at your next end step.
#[test]
fn necropotence_pays_life_for_a_hidden_card_returned_at_end_step() {
    use crate::support::{
        game::pin_top,
        inspect::{now, zone_of},
        play::activate_named,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Necropotence", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Necropotence");
    let top = pin_top(&mut s, &["Gray Ogre"]);
    let life = s.life(0);
    activate_named(&mut s, "Necropotence", 0);
    settle(&mut s);
    assert_eq!(s.life(0), life - 1);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
}

/// CR 504.1, 614.10: With Necropotence the controller draws nothing in the
/// draw step, while the same turn without it draws a card.
#[test]
fn necropotence_skips_the_controllers_draw_step() {
    use crate::support::inspect::hand;
    let draw_gain = |with_necropotence: bool| {
        let mut s = five_color_setup(&["Necropotence", "Gray Ogre"]);
        if with_necropotence {
            s.force_permanent_on_battlefield(1, "Necropotence");
        }
        s.advance_to_active_step(0, StepKind::End);
        let before = hand(&s, 1).len();
        s.advance_to_active_step(1, StepKind::Main);
        hand(&s, 1).len() - before
    };
    assert_eq!(draw_gain(false), 1);
    assert_eq!(draw_gain(true), 0);
}

/// Ruling 2017-11-17: the delayed trigger still returns the exiled card when
/// Necropotence leaves the battlefield before the end step.
#[test]
fn necropotence_delayed_trigger_survives_necropotence_leaving() {
    use crate::support::{
        game::pin_top,
        inspect::{now, zone_of},
        play::activate_named,
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Necropotence", "Gray Ogre", "Disenchant"]);
    let necro = s.force_permanent_on_battlefield(0, "Necropotence");
    let top = pin_top(&mut s, &["Gray Ogre"]);
    activate_named(&mut s, "Necropotence", 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(necro)));
    settle(&mut s);
    assert!(s.game().state.permanents[necro].is_none());
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
}

/// CR 406.3, 400.2 hidden information: the opponent never sees the identity
/// of a card exiled face down by Necropotence.
#[test]
fn necropotence_hides_the_exiled_card_from_the_opponent() {
    use crate::support::{
        game::pin_top,
        inspect::{now, zone_of},
        play::activate_named,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Necropotence", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Necropotence");
    let top = pin_top(&mut s, &["Gray Ogre"]);
    activate_named(&mut s, "Necropotence", 0);
    settle(&mut s);
    let card = now(&s, top[0]);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let opponent = format!(
        "{:?}",
        managym::agent::observation::Observation::for_player(
            s.game(),
            managym::state::game_object::PlayerId(1)
        )
    );
    assert!(
        !opponent.contains("Gray Ogre"),
        "the face-down exiled card's name must not reach the opponent"
    );
    let controller = format!(
        "{:?}",
        managym::agent::observation::Observation::for_player(
            s.game(),
            managym::state::game_object::PlayerId(0)
        )
    );
    assert!(
        !controller.contains("Gray Ogre"),
        "the face-down exiled card's name must not reach its controller"
    );
}

/// Necropotence's trigger exiles the card only from the graveyard: a discard
/// that Library of Leng put on top of the library stays there.
#[test]
fn necropotence_does_not_exile_a_discard_that_never_reached_the_graveyard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, zone_of},
        play::{select_card, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    for keep in [true, false] {
        let mut s =
            five_color_setup(&["Necropotence", "Library of Leng", "Mind Roots", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Necropotence");
        s.force_permanent_on_battlefield(0, "Library of Leng");
        let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Mind Roots");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Discard,
            "no discard".into(),
        );
        select_card(&mut s, card);
        choose(&mut s, |a| match a {
            Action::ChooseMode { .. } => keep,
            Action::Decline { .. } => !keep,
            _ => false,
        });
        settle(&mut s);
        let expected = if keep {
            ZoneType::Library
        } else {
            ZoneType::Exile
        };
        assert_eq!(zone_of(&s, now(&s, card)), Some(expected));
    }
}

/// CR 702.35a: a madness card discarded with Necropotence in play can still be
/// cast; the cast spell is not on the graveyard, so Necropotence cannot exile it.
#[test]
fn necropotence_does_not_exile_a_madness_card_that_is_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::select_card,
    };
    use managym::state::zone::ZoneType;
    let mut s =
        five_color_unfunded_setup(&["Necropotence", "Fiery Temper", "Thrill of Possibility"]);
    s.force_permanent_on_battlefield(0, "Necropotence");
    let card = force_new_card_in_hand(&mut s, 0, "Fiery Temper");
    s.set_player_mana_pool(0, "3RR");
    cast(&mut s, "Thrill of Possibility");
    select_card(&mut s, card);
    spend_colorless(&mut s);
    // Necropotence's trigger goes on the stack first, so madness resolves first.
    let order = crate::support::inspect::offer_labels(&s);
    let necro = order
        .iter()
        .position(|l| l.contains("Necropotence"))
        .unwrap();
    let n = std::cell::Cell::new(0);
    choose(&mut s, |_| {
        n.set(n.get() + 1);
        n.get() == necro + 1
    });
    settle_to_madness(&mut s);
    select_card(&mut s, card);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    crate::support::play::settle(&mut s);
    assert_eq!(s.life(1), 17, "the madness-cast Fiery Temper resolved");
    assert_ne!(zone_of(&s, card), Some(ZoneType::Exile));
}

fn settle_to_madness(s: &mut crate::support::game::Scenario) {
    for _ in 0..8 {
        if crate::support::inspect::offer_labels(s)
            .iter()
            .any(|l| l.contains("Fiery Temper"))
        {
            return;
        }
        s.take_action_by_type(ActionType::PriorityPassPriority);
    }
}

/// CR 700.2, 601.2b–c, 608.2b. Oracle permits nonred targets in either mode and checks color at resolution.
#[test]
fn hydroblast_selects_mode_before_target_and_checks_red_on_resolution() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::{card_of, now, zone_of},
        play::{cast, choose_mode, settle, spend_colorless},
    };
    use managym::state::{effect::Modification, game_object::Target, mana::Color, zone::ZoneType};
    for (name, expected) in [
        ("Gray Ogre", ZoneType::Graveyard),
        ("Llanowar Elves", ZoneType::Battlefield),
    ] {
        for mode in [0, 1] {
            let mut s = five_color_setup(&["Hydroblast", name]);
            let (card, target) = if mode == 0 {
                let spell = cast(&mut s, name);
                spend_colorless(&mut s);
                (spell, Target::StackSpell(now(&s, spell)))
            } else {
                let id = s.force_permanent_on_battlefield(1, name);
                (card_of(&s, id), Target::Permanent(id))
            };
            cast(&mut s, "Hydroblast");
            choose_mode(&mut s, mode);
            assert!(s.choose_target(target));
            if let Target::Permanent(id) = target {
                let mut changed = s.clone();
                let (color, zone) = if name == "Gray Ogre" {
                    (Color::Blue, ZoneType::Battlefield)
                } else {
                    (Color::Red, ZoneType::Graveyard)
                };
                until_end_of_turn(&mut changed, id, Modification::SetColors([color].into()));
                settle(&mut changed);
                assert_eq!(zone_of(&changed, card), Some(zone));
            }
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(expected));
        }
    }
}

fn put_blue_charge_on_stack(s: &mut Scenario, amulet: PermanentId) {
    s.allow_priority_floats();
    activate(s, amulet, 0);
    spend_named(s, |l| l.starts_with("Spend {U}"));
}

fn untap(s: &mut Scenario, id: PermanentId) {
    s.game_mut().state.permanents[id].as_mut().unwrap().tapped = false;
}

/// CR 607.2a: the first ability notes the type of mana spent on it, the
/// second removes the charge counter and adds one mana of the last noted
/// type. It cannot be charged twice, and a later note replaces an earlier
/// one.
#[test]
fn jeweled_amulet_adds_the_last_noted_type_and_renotes() {
    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    s.allow_priority_floats();
    for color in [Color::Blue, Color::Colorless, Color::Red] {
        let symbol = color.symbol();
        assert!(offers_ability(&mut s, amulet, 0));
        activate(&mut s, amulet, 0);
        let (noted_before, charged_before) = (
            permanent(&s, amulet).noted_mana_types,
            counters_of(&s, amulet, CounterKind::Charge),
        );
        spend_named(&mut s, |l| l.starts_with(&format!("Spend {{{symbol}}}")));
        // On the stack the old note stands (CR 607.2).
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(permanent(&s, amulet).noted_mana_types, noted_before);
        assert_eq!(counters_of(&s, amulet, CounterKind::Charge), charged_before);
        settle(&mut s);
        assert_eq!(counters_of(&s, amulet, CounterKind::Charge), 1);
        assert_eq!(
            permanent(&s, amulet).noted_mana_types,
            ManaTypeSet::of(color)
        );
        untap(&mut s, amulet);
        assert!(!offers_ability(&mut s, amulet, 0), "charged");
        s.set_player_mana_pool(0, "");
        activate(&mut s, amulet, 1);
        settle(&mut s);
        assert_eq!(counters_of(&s, amulet, CounterKind::Charge), 0);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(symbol));
        untap(&mut s, amulet);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    }
}

/// The second ability is legal before any type is noted and adds nothing
/// (CR 605.1a, 106.5), even with a counter put on by other means.
#[test]
fn jeweled_amulet_with_no_noted_type_adds_no_mana() {
    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    s.allow_priority_floats();
    set_counters(&mut s, amulet, CounterKind::Charge, 1);
    s.set_player_mana_pool(0, "");
    activate(&mut s, amulet, 1);
    settle(&mut s);
    assert_eq!(counters_of(&s, amulet, CounterKind::Charge), 0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// Jeweled Amulet ruling 2008-10-01: a charge counter put on by another
/// effect is spent by the second ability, which still reads the type noted
/// by the first.
#[test]
fn jeweled_amulet_spends_an_externally_added_charge_counter_with_the_noted_type() {
    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    put_blue_charge_on_stack(&mut s, amulet);
    settle(&mut s);
    for external in [false, true] {
        if external {
            set_counters(&mut s, amulet, CounterKind::Charge, 1);
        }
        untap(&mut s, amulet);
        s.set_player_mana_pool(0, "");
        activate(&mut s, amulet, 1);
        settle(&mut s);
        assert_eq!(counters_of(&s, amulet, CounterKind::Charge), 0);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
    }
}

/// Forge #8457: a charged Jeweled Amulet's mana ability pays for a spell in
/// both payment modes, producing the noted type (CR 605.1a, 106.1a).
#[test]
fn jeweled_amulet_funds_a_spell_with_the_noted_type_in_both_payment_modes() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, castable, pay_rest},
    };
    use managym::state::player::ManaPayment;
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&["Jeweled Amulet", "Lightning Bolt"]);
        let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
        s.game_mut().mana_payment = [payment; 2];
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "1R");
        activate(&mut s, amulet, 0);
        spend_named(&mut s, |l| l.starts_with("Spend {R}"));
        settle(&mut s);
        s.set_player_mana_pool(0, "");
        untap(&mut s, amulet);
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        assert!(castable(&mut s, bolt), "{payment:?}: the Amulet pays {{R}}");
        cast_card(&mut s, bolt);
        pay_rest(&mut s);
        assert_eq!(
            counters_of(&s, amulet, CounterKind::Charge),
            0,
            "{payment:?}"
        );
    }
}

/// CR 400.7: a blinked Jeweled Amulet is a new object with no noted type
/// and no counters.
#[test]
fn a_blinked_jeweled_amulet_forgets_its_noted_type() {
    use crate::support::inspect::{now, permanent_of};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Jeweled Amulet", "Teleportation Circle"]);
    s.force_permanent_on_battlefield(0, "Teleportation Circle");
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    put_blue_charge_on_stack(&mut s, amulet);
    settle(&mut s);
    let before = permanent(&s, amulet).object;
    assert_eq!(permanent(&s, amulet).noted_mana_types.len(), 1);
    s.advance_to_step(StepKind::End);
    assert!(s.choose_target(Target::Permanent(amulet)));
    settle(&mut s);
    let returned = permanent_of(&s, now(&s, before)).unwrap();
    assert_ne!(now(&s, before), before);
    assert!(permanent(&s, returned).noted_mana_types.is_empty());
    assert_eq!(counters_of(&s, returned, CounterKind::Charge), 0);
}

/// Automatic payment preserves the choice of spent type, including colorless.
#[test]
fn jeweled_amulet_offers_each_type_of_a_mixed_pool_under_automatic_payment() {
    for (pool, spent, label) in [
        ("WU", "{U}", "blue"),
        ("WC", "{W}", "white"),
        ("WC", "{C}", "colorless"),
    ] {
        let mut s = five_color_setup(&["Jeweled Amulet"]);
        let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        s.allow_priority_floats();
        s.set_player_mana_pool(0, pool);
        activate(&mut s, amulet, 0);
        spend_named(&mut s, |l| l.starts_with(&format!("Spend {spent}")));
        settle(&mut s);
        assert_eq!(
            permanent(&s, amulet)
                .noted_mana_types
                .names()
                .collect::<Vec<_>>(),
            [label]
        );
    }
}

/// CR 106.1a, Forge #9167: with an empty pool, an untapped any-color source
/// pays for the Amulet's noting ability and the seat chooses its color even
/// under automatic payment; exactly the chosen type is noted.
#[test]
fn jeweled_amulet_notes_the_color_chosen_for_an_automatic_any_color_source() {
    use managym::flow::decision::Decision;
    for (label, noted) in [("{U}", "blue"), ("{R}", "red")] {
        use crate::support::game::{clear_summoning_sickness, five_color_unfunded_setup};
        let mut s = five_color_unfunded_setup(&["Jeweled Amulet", "Birds of Paradise"]);
        let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
        let birds = s.force_permanent_on_battlefield(0, "Birds of Paradise");
        clear_summoning_sickness(&mut s, birds);
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        activate(&mut s, amulet, 0);
        activate(&mut s, birds, 0);
        assert!(matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|frame| &frame.decision),
            Some(Decision::ManaChoice { choices, .. }) if choices.len() == 5
        ));
        let offers = s.game().semantic_decision_frame().unwrap().offers;
        let index = offers
            .iter()
            .position(|offer| offer.label.contains(label))
            .unwrap_or_else(|| panic!("no {label} offer in {offers:?}"));
        choose_mode(&mut s, index);
        settle(&mut s);
        assert_eq!(
            permanent(&s, amulet)
                .noted_mana_types
                .names()
                .collect::<Vec<_>>(),
            [noted]
        );
    }
}

/// A pending charge cannot write to a new Amulet (CR 400.7).
#[test]
fn jeweled_amulet_removed_before_its_ability_resolves_notes_nothing() {
    use crate::support::game::move_card;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    put_blue_charge_on_stack(&mut s, amulet);
    let object = permanent(&s, amulet).object;
    move_card(&mut s, object, ZoneType::Hand);
    settle(&mut s);
    let again = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    assert!(permanent(&s, again).noted_mana_types.is_empty());
    assert_eq!(counters_of(&s, again, CounterKind::Charge), 0);
}

/// CR 607.5 / 707.2: a copy of a noting Jeweled Amulet copies no note; the
/// two Amulets note independently.
#[test]
fn a_copy_of_a_noting_jeweled_amulet_keeps_its_own_note() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Jeweled Amulet", "Copy Artifact"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    put_blue_charge_on_stack(&mut s, amulet);
    settle(&mut s);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Copy Artifact");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(amulet)));
    settle(&mut s);
    let copy = s.battlefield_permanents_named(0, "Jeweled Amulet")[1];
    assert!(permanent(&s, copy).noted_mana_types.is_empty());
    activate(&mut s, copy, 0);
    spend_named(&mut s, |l| l.starts_with("Spend {R}"));
    settle(&mut s);
    assert_eq!(
        permanent(&s, copy).noted_mana_types,
        ManaTypeSet::of(Color::Red)
    );
    assert_eq!(
        permanent(&s, amulet).noted_mana_types,
        ManaTypeSet::of(Color::Blue)
    );
}

/// CR 106.1a, 607.2a: a tax on the activation (Skyseer's Chariot naming
/// Jeweled Amulet) makes three mana pay for it, so every type spent is
/// noted and the second ability's one mana is a choice among them.
#[test]
fn jeweled_amulet_notes_every_type_spent_on_a_taxed_activation() {
    use managym::flow::decision::Decision;
    let mut s = five_color_setup(&["Jeweled Amulet", "Skyseer's Chariot"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    cast(&mut s, "Skyseer's Chariot");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::choose_entry_value(&mut s, "Jeweled Amulet");
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "WUB");
    activate(&mut s, amulet, 0);
    settle(&mut s);
    assert_eq!(permanent(&s, amulet).noted_mana_types.len(), 3);
    untap(&mut s, amulet);
    s.set_player_mana_pool(0, "WW");
    activate(&mut s, amulet, 1);
    let Some(Decision::ManaChoice { choices, .. }) = s
        .game()
        .state
        .suspended_decision
        .as_ref()
        .map(|frame| &frame.decision)
    else {
        panic!("a three-type note asks which mana to add");
    };
    assert_eq!(choices.len(), 3);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

#[test]
fn jeweled_amulet_round_trips_public_mana_notes_in_type_order() {
    use managym::{agent::observation::Observation, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    let observe = |s: &Scenario| Observation::for_player(s.game(), PlayerId(1)).to_json();
    let empty = observe(&s);
    assert!(!empty.contains("\"noted_mana_types\""));
    let restored: Observation = serde_json::from_str(&empty).unwrap();
    assert_eq!(restored.to_json(), empty);

    let mut notes = ManaTypeSet::of(Color::Colorless);
    notes.insert(ManaTypeSet::of(Color::White));
    s.game_mut().state.permanents[amulet]
        .as_mut()
        .unwrap()
        .noted_mana_types = notes;
    let json = observe(&s);
    assert!(json.contains(r#""noted_mana_types":["white","colorless"]"#));
    let restored: Observation = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.to_json(), json);
    let row = restored
        .opponent_permanents
        .iter()
        .find(|p| p.id == permanent(&s, amulet).id.0 as i32)
        .unwrap();
    assert_eq!(row.noted_mana_types, notes);
}

/// The noted type survives snapshot restore and an in-memory fork.
#[test]
fn jeweled_amulet_keeps_its_noted_type_across_cold_restore_and_fork() {
    let mut s = five_color_setup(&["Jeweled Amulet"]);
    let amulet = s.force_permanent_on_battlefield(0, "Jeweled Amulet");
    put_blue_charge_on_stack(&mut s, amulet);
    settle(&mut s);
    let snapshot = s.snapshot();
    let restored = snapshot.restore(Default::default()).unwrap();
    assert_eq!(snapshot.state_digest(), restored.state_digest().unwrap());
    let fork = restored.fork().unwrap();
    assert_eq!(fork.state_digest().unwrap(), snapshot.state_digest());
    s.restore(&snapshot);
    assert_eq!(
        permanent(&s, amulet).noted_mana_types,
        ManaTypeSet::of(Color::Blue)
    );
}

/// Player 1 attacks with a Gray Ogre; player 0's Tinder Wall blocks it when
/// `block`. Returns the scenario at player 0's declare-blockers priority.
fn tinder_wall_combat(block: bool) -> (Scenario, PermanentId, PermanentId) {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::play::attack_with;
    let mut s = five_color_setup(&["Tinder Wall", "Gray Ogre"]);
    s.game_mut().skip_trivial = true;
    s.allow_priority_floats();
    let wall = s.force_permanent_on_battlefield(0, "Tinder Wall");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    if block {
        s.declare_block();
    } else {
        s.decline_block();
    }
    pass_until(&mut s, ActionSpaceKind::Priority);
    if s.action_space().player != Some(managym::state::game_object::PlayerId(0)) {
        s.pass_priority();
    }
    s.set_player_mana_pool(0, "RR");
    (s, wall, ogre)
}

/// Tinder Wall's "Sacrifice: It deals 2 damage to target creature blocked by
/// Tinder Wall" still resolves after the Wall is sacrificed as a cost; the
/// damage uses the Wall as its last-known source (CR 608.2h).
#[test]
fn tinder_wall_damages_the_attacker_it_blocked_after_being_sacrificed() {
    let (mut s, wall, _) = tinder_wall_combat(true);
    assert!(offers_ability(&mut s, wall, 1));
    activate(&mut s, wall, 1);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Tinder Wall").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// A Tinder Wall that is not blocking has no legal target for the damage
/// ability (CR 602.2b), though its mana ability stays usable.
#[test]
fn tinder_wall_cannot_damage_an_attacker_it_did_not_block() {
    let (mut s, wall, _) = tinder_wall_combat(false);
    assert!(!offers_ability(&mut s, wall, 1));
    assert!(offers_ability(&mut s, wall, 0));
}

/// Outside combat there is nothing the Wall blocked.
#[test]
fn tinder_wall_damage_needs_a_blocked_creature() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["Tinder Wall", "Gray Ogre"]);
    let wall = s.force_permanent_on_battlefield(0, "Tinder Wall");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(!offers_ability(&mut s, wall, 1));
}

/// Pyroblast: the color is read as it resolves, not when it is targeted
/// (CR 608.2b), so any spell or permanent is a legal target.
mod pyroblast {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::{cast_card, choose_mode, settle, spend_colorless},
    };
    use managym::state::game_object::Target;

    fn destroy_mode_against(creature: &str) -> bool {
        let mut s = five_color_setup(&["Pyroblast", creature]);
        let id = s.force_permanent_on_battlefield(1, creature);
        let card = move_to_hand(&mut s, "Pyroblast");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        assert!(
            s.choose_target(Target::Permanent(id)),
            "any permanent is targetable"
        );
        spend_colorless(&mut s);
        settle(&mut s);
        s.game().state.permanents[id].is_none()
    }

    #[test]
    fn destroys_a_blue_permanent_but_not_a_red_one() {
        assert!(destroy_mode_against("Lord of Atlantis"));
        assert!(!destroy_mode_against("Gray Ogre"));
    }

    /// Whether `spell`, cast first, survives a counter-mode Pyroblast.
    fn counter_mode_against(spell: &str) -> bool {
        let mut s = five_color_setup(&["Pyroblast", spell]);
        let target = crate::support::play::cast_owned(&mut s, spell);
        spend_colorless(&mut s);
        let card = move_to_hand(&mut s, "Pyroblast");
        cast_card(&mut s, card);
        choose_mode(&mut s, 0);
        assert!(
            s.choose_target(Target::StackSpell(target)),
            "any spell is targetable"
        );
        spend_colorless(&mut s);
        settle(&mut s);
        {
            let _ = target;
            !s.battlefield_permanents_named(0, spell).is_empty()
        }
    }

    #[test]
    fn counters_a_blue_spell_but_not_a_red_one() {
        assert!(!counter_mode_against("Lord of Atlantis"));
        assert!(counter_mode_against("Gray Ogre"));
    }

    #[test]
    fn each_mode_needs_its_own_kind_of_target() {
        let mut s = five_color_setup(&["Pyroblast", "Gray Ogre"]);
        let card = move_to_hand(&mut s, "Pyroblast");
        assert!(
            !crate::support::play::castable(&mut s, card),
            "no spell and no permanent"
        );
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_card(&mut s, card);
        // Only the permanent mode has a legal target on an empty stack.
        assert!(s.action_space().actions.iter().all(|a| !matches!(
            a,
            managym::agent::action::Action::ChooseMode { mode: 0, .. }
        )));
    }
}
