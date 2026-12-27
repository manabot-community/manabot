//! Tests for cards filed in `src/mh1.rs`, in card order.

use crate::support::game::{five_color_unfunded_setup, force_new_card_in_hand};
use crate::support::inspect::now;
use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, put_onto_battlefield, set_counters, Scenario,
    },
    inspect::{find_owned_card, has_action, offered_cards, offered_targets, zone_of},
    play::{activate, cast, choose, choose_mode, settle, target_opponent},
};
use crate::support::{
    inspect::{library, tapped},
    play::{cast_card, cast_profile, pass_until, search_select, select_card},
};
use managym::state::card::{SpellProfile, TextSwap};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        game_object::{PermanentId, PlayerId, Target},
        mana::Mana,
        permanent::CounterKind,
        zone::ZoneType,
    },
};

fn casts(object: managym::state::game_object::ObjectId) -> impl Fn(&Action) -> bool {
    move |action| matches!(action, Action::CastSpell { object: c, .. } if *c == object)
}

/// Collector Ouphe stops every activated ability of artifacts, mana
/// abilities and Equip included, while triggered abilities and cards in other
/// zones are untouched (CR 602.5, CR 605.1a).
#[test]
fn collector_ouphe_blocks_artifact_activated_and_mana_abilities() {
    use crate::support::inspect::{can_activate, can_cast};
    let mut s = five_color_unfunded_setup(&[
        "Collector Ouphe",
        "Talisman of Creativity",
        "Swiftfoot Boots",
        "Gray Ogre",
        "Sol Ring",
    ]);
    s.force_permanent_on_battlefield(0, "Talisman of Creativity");
    let boots = s.force_permanent_on_battlefield(0, "Swiftfoot Boots");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, boots));
    assert!(can_cast(&s, ring), "the Talisman pays for Sol Ring");
    let ouphe = s.force_permanent_on_battlefield(1, "Collector Ouphe");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, boots));
    assert!(!can_cast(&s, ring), "no artifact mana while Ouphe is out");
    let ouphe_card = crate::support::inspect::card_of(&s, ouphe);
    crate::support::game::move_card(&mut s, ouphe_card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ring));
}

/// Soul-Guide Lantern still exiles on entry, but cannot sacrifice itself.
#[test]
fn collector_ouphe_blocks_artifact_ability_that_would_sacrifice_it() {
    use crate::support::{game::plant_in_graveyard, inspect::can_activate};
    let mut s = five_color_unfunded_setup(&["Collector Ouphe", "Soul-Guide Lantern", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Collector Ouphe");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let lantern = crate::support::play::enter_until_target(&mut s, "Soul-Guide Lantern");
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    settle(&mut s);
    // The enters trigger ran: it exiled the Ogre from the graveyard.
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    let lantern = crate::support::inspect::permanent_of(&s, lantern).unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, lantern));
}

/// Ruling `538000d30633`: with Collector Ouphe as the only creature, Witch's
/// Oven cannot be activated by sacrificing the Ouphe to its own cost.
#[test]
fn collector_ouphe_blocks_oven_even_when_sacrificing_ouphe_would_pay() {
    use crate::support::inspect::can_activate;
    let mut s = five_color_unfunded_setup(&["Collector Ouphe", "Witch's Oven", "Gray Ogre"]);
    let oven = s.force_permanent_on_battlefield(0, "Witch's Oven");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, oven), "baseline: Ogre can be sacrificed");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    crate::support::game::move_card(&mut s, ogre_card, ZoneType::Graveyard);
    s.force_permanent_on_battlefield(0, "Collector Ouphe");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, oven));
}

/// Ruling `e06a5f90db0d`: only artifacts on the battlefield are stopped, so
/// an artifact card in hand still cycles.
#[test]
fn collector_ouphe_allows_off_battlefield_artifact_cycling() {
    use crate::support::inspect::can_activate_card;
    let mut s = five_color_setup(&["Collector Ouphe", "Kree Sentinel"]);
    let sentinel = force_new_card_in_hand(&mut s, 0, "Kree Sentinel");
    s.force_permanent_on_battlefield(1, "Collector Ouphe");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, sentinel));
}

/// Outside its caster's turn and without mana, Force of Negation is cast by
/// exiling another blue card; the countered noncreature spell is exiled.
/// A creature spell is never a legal target.
#[test]
fn force_of_negation_exiles_a_blue_card_and_the_countered_spell() {
    let mut s = five_color_setup(&[
        "Force of Negation",
        "Counterspell",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    s.set_player_mana_pool(1, "");
    s.force_card_in_hand(1, "Force of Negation");
    s.force_card_in_hand(1, "Counterspell");
    s.force_card_in_hand(1, "Lightning Bolt");
    let force = find_owned_card(&s, 1, "Force of Negation");
    let counterspell = find_owned_card(&s, 1, "Counterspell");
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    s.pass_priority();
    choose(&mut s, casts(force));
    // The exile alternative is not an optional additional cost.
    assert!(!crate::support::inspect::top_spell(&s)
        .announced_costs
        .has_optional_additional_cost());
    // Unpayable mana: the alternative is used without asking.
    assert_eq!(offered_targets(&s), vec![Target::StackSpell(now(&s, bolt))]);
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    // Lightning Bolt is red: only Counterspell can be exiled, so the single
    // choice is skipped.
    settle(&mut s);
    assert_eq!(zone_of(&s, counterspell), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, force), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);

    // A creature spell can't be its target.
    let mut s = five_color_setup(&["Force of Negation", "Counterspell", "Gray Ogre"]);
    s.force_card_in_hand(1, "Force of Negation");
    let force = find_owned_card(&s, 1, "Force of Negation");
    cast(&mut s, "Gray Ogre");
    assert!(!has_action(&s, casts(force)));
}

/// With both costs payable the caster chooses; paying the cost uses the
/// alternative, and the exiled card is chosen among blue cards in hand. On
/// the caster's own turn only the mana cost is offered.
#[test]
fn force_of_negation_offers_its_alternative_only_outside_your_turn() {
    let mut s = five_color_setup(&[
        "Force of Negation",
        "Counterspell",
        "Island",
        "Visions of Beyond",
    ]);
    s.force_card_in_hand(1, "Force of Negation");
    s.force_card_in_hand(1, "Counterspell");
    s.force_card_in_hand(1, "Visions of Beyond");
    s.force_card_in_hand(1, "Island");
    let force = find_owned_card(&s, 1, "Force of Negation");
    let visions = find_owned_card(&s, 1, "Visions of Beyond");
    let theirs = cast(&mut s, "Visions of Beyond");
    s.pass_priority();
    choose(&mut s, casts(force));
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    assert!(s.choose_target(Target::StackSpell(now(&s, theirs))));
    let mut exiled = offered_cards(&s);
    exiled.sort();
    let mut blue = vec![find_owned_card(&s, 1, "Counterspell"), visions];
    blue.sort();
    assert_eq!(exiled, blue);
    choose(
        &mut s,
        |action| matches!(action, Action::SelectCard { object, .. } if *object == visions),
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, visions), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
    assert_eq!(s.game().state.players[1].mana_pool.total(), 40);

    // Its own turn, no mana: not castable even with a blue card in hand.
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "");
    s.force_card_in_hand(1, "Force of Negation");
    let force = find_owned_card(&s, 1, "Force of Negation");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!has_action(&s, casts(force)));
}

#[test]
fn sunbaked_canyon_pays_life_for_red_or_white_and_cycles_itself() {
    let mut s = five_color_setup(&["Sunbaked Canyon"]);
    s.allow_priority_floats();
    let canyon = s.force_permanent_on_battlefield(0, "Sunbaked Canyon");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, canyon, 0);
    choose_mode(&mut s, 1);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("W"));
    s.assert_life(0, 19);

    let mut s = five_color_setup(&["Sunbaked Canyon"]);
    s.allow_priority_floats();
    let canyon = s.force_permanent_on_battlefield(0, "Sunbaked Canyon");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, canyon, 1);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
    assert!(s.game().state.permanents[canyon].is_none());
    s.assert_life(0, 20);
}

#[test]
fn foundations_permanent_good_fortune_unicorn() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{counters, permanent_named};
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Good-Fortune Unicorn", "Gray Ogre", "Serra Angel"]);
    enter_and_settle(&mut s, "Good-Fortune Unicorn");
    let source = permanent_named(&s, "Good-Fortune Unicorn");
    assert_eq!(counters(&s, source), 0);
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 1);
    assert_eq!(counters(&s, source), 0);
    enter_and_settle(&mut s, "Serra Angel");
    assert_eq!(counters(&s, permanent_named(&s, "Serra Angel")), 1);
}

/// "At the beginning of your upkeep, this creature deals 1 damage to you":
/// only its controller's upkeep.
#[test]
fn foundations_5f_ravenous_giant() {
    use crate::support::game::five_color_setup;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Ravenous Giant"]);
    s.force_permanent_on_battlefield(0, "Ravenous Giant");
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!((s.life(0), s.life(1)), (20, 20));
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!((s.life(0), s.life(1)), (19, 20));
}

/// "Attacking creatures you control get +1/+0": only while attacking, and
/// never for the opponent's attackers.
#[test]
fn foundations_5f_goblin_oriflamme() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Goblin Oriflamme", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Goblin Oriflamme");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let idle = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, attacker);
    assert_eq!(s.game().characteristics(attacker).pt(), (2, 2));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    assert_eq!(s.game().characteristics(attacker).pt(), (3, 2));
    assert_eq!(s.game().characteristics(idle).pt(), (2, 2));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.game().characteristics(attacker).pt(), (2, 2));

    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, theirs);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, theirs);
    assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
}

#[test]
fn springbloom_druid_optional_land_sacrifice_fetches_two_tapped_basics() {
    use crate::support::{
        inspect::{card_of, library_card, permanent_of, tapped},
        play::{pass_until, select_card},
    };
    use managym::state::player::ManaPayment;

    // Declining sacrifice skips the search.
    let mut s = five_color_setup(&["Springbloom Druid"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let land = s.force_permanent_on_battlefield(0, "Forest");
    let land_card = card_of(&s, land);
    cast(&mut s, "Springbloom Druid");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, land_card), Some(ZoneType::Battlefield));

    // With a choice of lands, paying once immediately starts the two-card search.
    let mut s = five_color_setup(&["Springbloom Druid"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let land = s.force_permanent_on_battlefield(0, "Forest");
    let preserved = s.force_permanent_on_battlefield(0, "Mountain");
    let land_card = card_of(&s, land);
    let preserved = card_of(&s, preserved);
    cast(&mut s, "Springbloom Druid");
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, land_card);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let first = library_card(&s, 0, "Island");
    let second = library_card(&s, 0, "Plains");
    select_card(&mut s, first);
    select_card(&mut s, second);
    settle(&mut s);
    assert_eq!(zone_of(&s, land_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, preserved), Some(ZoneType::Battlefield));
    s.assert_zone_size(0, ZoneType::Battlefield, 4);
    assert!(tapped(&s, permanent_of(&s, first).unwrap()));
    assert!(tapped(&s, permanent_of(&s, second).unwrap()));
}

/// Fists of Flame draws a card and gives +1/+0 per card its controller has
/// drawn this turn, counting its own draw, plus trample.
#[test]
fn fists_of_flame_counts_every_card_drawn_this_turn() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Fists of Flame", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = s.game().characteristics(ogre).pt();
    let mut power = base.0;
    for drawn_total in [1, 2] {
        cast(&mut s, "Fists of Flame");
        let hand = s.zone_size(0, ZoneType::Hand);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        power += drawn_total;
        assert_eq!(s.game().characteristics(ogre).pt(), (power, base.1));
        assert!(keywords(&s, ogre).has(Keyword::Trample));
    }
}

#[test]
fn fists_of_flame_counts_draws_not_other_moves_and_locks_in_the_bonus() {
    use crate::support::{
        game::move_from_library,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = crate::support::game::five_color_setup(&["Fists of Flame", "Gray Ogre", "Opt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    move_from_library(&mut s, 0, "Forest", ZoneType::Hand);
    let fists = cast(&mut s, "Fists of Flame");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);

    let mut illegal = s.clone();
    let ogre_card = crate::support::inspect::card_of(&illegal, ogre);
    crate::support::game::move_card(&mut illegal, ogre_card, ZoneType::Exile);
    let before = illegal.zone_size(0, ZoneType::Hand);
    settle(&mut illegal);
    illegal.assert_zone_size(0, ZoneType::Hand, before);
    assert_eq!(
        crate::support::inspect::zone_of(&illegal, fists),
        Some(ZoneType::Graveyard)
    );

    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    cast(&mut s, "Opt");
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
}

/// Prismatic Vista taps, costs 1 life and is sacrificed to put a basic land
/// onto the battlefield untapped.
#[test]
fn prismatic_vista_fetches_an_untapped_basic_for_a_life() {
    use crate::support::{
        inspect::{library_card, offered_cards, permanent_of, tapped},
        play::{activate, pass_until, select_card},
    };
    let mut s = five_color_setup(&["Prismatic Vista"]);
    let vista = s.force_permanent_on_battlefield(0, "Prismatic Vista");
    let vista_card = crate::support::inspect::card_of(&s, vista);
    activate(&mut s, vista, 0);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let island = library_card(&s, 0, "Island");
    assert!(offered_cards(&s).contains(&island));
    select_card(&mut s, island);
    settle(&mut s);
    assert_eq!(s.life(0), 19);
    assert_eq!(zone_of(&s, vista_card), Some(ZoneType::Graveyard));
    let land = permanent_of(&s, island).expect("fetched land entered");
    assert!(!tapped(&s, land));
}

/// Yawgmoth pays life and another creature to shrink a creature and draw, still
/// draws with no target, never sacrifices itself, and its discard proliferates
/// only the objects and players chosen (CR 701.34a).
#[test]
fn yawgmoth_sacrifices_for_counters_and_proliferates_chosen_objects() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, set_counters},
        inspect::{counters_of, hand},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Yawgmoth, Thran Physician", "Gray Ogre", "Craw Wurm"]);
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    clear_summoning_sickness(&mut s, yawgmoth);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let fodder_opp = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let (life, cards) = (s.life(0), hand(&s, 0).len());

    activate(&mut s, yawgmoth, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    s.assert_life(0, life - 1);
    assert_eq!(counters_of(&s, wurm, CounterKind::MinusOneMinusOne), 1);
    assert_eq!(hand(&s, 0).len(), cards + 1);
    assert!(s.game().state.permanents[fodder].is_none());
    assert!(s.game().state.permanents[yawgmoth].is_some());

    // {B}{B}, discard: proliferate. Only the chosen permanent grows, not the
    // other stunned one.
    set_counters(&mut s, fodder_opp, CounterKind::Stun, 1);
    s.set_player_mana_pool(0, "BB");
    activate(&mut s, yawgmoth, 1);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(wurm)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(counters_of(&s, wurm, CounterKind::MinusOneMinusOne), 2);
    assert_eq!(counters_of(&s, fodder_opp, CounterKind::Stun), 1);
    assert_eq!(hand(&s, 0).len(), cards);
}

/// Protection from Humans keeps Humans' abilities off Yawgmoth: Bruse Tarl's
/// entry trigger may target Bruse but not Yawgmoth (CR 702.16b).
#[test]
fn yawgmoth_cannot_be_targeted_by_a_human() {
    use crate::support::play::{pass_until, spend_colorless};
    let mut s = five_color_setup(&["Yawgmoth, Thran Physician", "Bruse Tarl, Boorish Herder"]);
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    cast(&mut s, "Bruse Tarl, Boorish Herder");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let targets = offered_targets(&s);
    assert!(!targets.contains(&Target::Permanent(yawgmoth)));
    assert!(!targets.is_empty(), "Bruse can still target itself");
}

/// When Yawgmoth's only target becomes illegal, the ability does nothing:
/// no counter, and no card drawn (CR 608.2b); the costs stay paid.
#[test]
fn yawgmoth_draws_nothing_when_its_sole_target_becomes_illegal() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, until_end_of_turn},
        inspect::{counters_of, hand},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        permanent::CounterKind,
    };
    let mut s = five_color_unfunded_setup(&["Yawgmoth, Thran Physician", "Gray Ogre", "Craw Wurm"]);
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    clear_summoning_sickness(&mut s, yawgmoth);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let cards = hand(&s, 0).len();
    activate(&mut s, yawgmoth, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    until_end_of_turn(
        &mut s,
        wurm,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    settle(&mut s);
    assert!(
        s.game().state.permanents[fodder].is_none(),
        "cost stays paid"
    );
    assert_eq!(counters_of(&s, wurm, CounterKind::MinusOneMinusOne), 0);
    assert_eq!(hand(&s, 0).len(), cards);
}

/// "Up to one target" may be zero: Yawgmoth's cost is paid, no counter is
/// placed, and the card is still drawn (CR 601.2c, 115.1d).
#[test]
fn yawgmoth_activates_with_zero_targets_and_still_draws() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{counters_of, hand},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Yawgmoth, Thran Physician", "Gray Ogre", "Craw Wurm"]);
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    clear_summoning_sickness(&mut s, yawgmoth);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let (life, cards) = (s.life(0), hand(&s, 0).len());
    activate(&mut s, yawgmoth, 0);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    s.assert_life(0, life - 1);
    assert!(s.game().state.permanents[fodder].is_none());
    assert_eq!(counters_of(&s, wurm, CounterKind::MinusOneMinusOne), 0);
    assert_eq!(hand(&s, 0).len(), cards + 1);
}

/// Protection from Humans names only the creature type: a spell cast by a
/// player (not a Human creature) still targets Yawgmoth.
#[test]
fn yawgmoth_can_be_targeted_by_a_player_spell() {
    let mut s = five_color_setup(&["Yawgmoth, Thran Physician", "Lightning Bolt"]);
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    crate::support::play::bolt(&mut s, yawgmoth);
    settle(&mut s);
    assert_eq!(crate::support::inspect::permanent(&s, yawgmoth).damage, 3);
}

/// Graveshifter returns up to one creature card from the graveyard, or nothing.
#[test]
fn graveshifter_returns_a_creature_card_or_nothing() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        play::{enter_and_settle, enter_until_target, resolve_everything},
    };
    let mut s = five_color_unfunded_setup(&["Graveshifter", "Gray Ogre"]);
    enter_and_settle(&mut s, "Graveshifter");
    assert_eq!(s.battlefield_permanents_named(0, "Graveshifter").len(), 1);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    enter_until_target(&mut s, "Graveshifter");
    s.step_action(0);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::select_card(&mut s, ogre);
    resolve_everything(&mut s);
    assert!(s.game().state.zones.contains(
        crate::support::inspect::now(&s, ogre),
        ZoneType::Hand,
        PlayerId(0)
    ));
}

/// "You may return target creature card": the target is mandatory when one exists, but
/// the return itself is declined on resolution and the card stays in the graveyard.
#[test]
fn graveshifter_may_decline_the_return_it_targeted() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{choose, enter_until_target, resolve_everything, resolve_top},
    };
    let mut s = five_color_unfunded_setup(&["Graveshifter", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    enter_until_target(&mut s, "Graveshifter");
    s.step_action(0);
    resolve_top(&mut s);
    choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::Decline { .. })
    });
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Sword of Sinew and Steel: +2/+2, and a connecting equipped creature may
/// destroy one planeswalker and one artifact (either controller's).
#[test]
fn sword_of_sinew_and_steel_destroys_a_planeswalker_and_an_artifact_on_connect() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, permanent_of},
        play::{activate, attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Sword of Sinew and Steel",
        "Gray Ogre",
        "Chandra, Torch of Defiance",
        "Sol Ring",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let sword = s.force_permanent_on_battlefield(0, "Sword of Sinew and Steel");
    let walker = s.force_permanent_on_battlefield(1, "Chandra, Torch of Defiance");
    crate::support::game::set_counters(
        &mut s,
        walker,
        managym::state::permanent::CounterKind::Loyalty,
        4,
    );
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let (walker_c, ring_c, sword_c) = (card_of(&s, walker), card_of(&s, ring), card_of(&s, sword));
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(walker)));
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert!(
        permanent_of(&s, walker_c).is_none(),
        "planeswalker destroyed"
    );
    assert!(permanent_of(&s, ring_c).is_none(), "artifact destroyed");
    assert!(permanent_of(&s, sword_c).is_some());
}

/// Protection from black and red stops damage, enchanting/equipping, blocking
/// and targeting only (CR 702.16b): a nontargeting black spell still shrinks
/// the equipped creature, while a targeted red spell cannot choose it.
#[test]
fn sword_of_sinew_and_steel_protection_only_stops_targeting_by_its_colors() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_to_hand},
        inspect::counters_of,
        play::{activate, cast, cast_card, choose_mode, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[
        "Sword of Sinew and Steel",
        "Gray Ogre",
        "Lightning Bolt",
        "Black Sun's Zenith",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let sword = s.force_permanent_on_battlefield(0, "Sword of Sinew and Steel");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));

    s.set_player_mana_pool(0, "R");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(
        !s.choose_target(Target::Permanent(ogre)),
        "a red spell cannot target the equipped creature"
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);

    s.set_player_mana_pool(0, "BB2");
    cast(&mut s, "Black Sun's Zenith");
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::MinusOneMinusOne), 2);
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
}

/// Goatnap takes a creature, untaps it and gives it haste. Only a Goat, which
/// every changeling is, gets +3/+0, read once as the spell resolves.
#[test]
fn goatnap_steals_untaps_and_pumps_only_a_goat() {
    for (name, goat) in [("Gray Ogre", false), ("Chomping Changeling", true)] {
        let mut s = five_color_setup(&["Goatnap", name]);
        let theirs = s.force_permanent_on_battlefield(1, name);
        s.game_mut().state.permanents[theirs]
            .as_mut()
            .unwrap()
            .tapped = true;
        let before = s.game().characteristics(theirs).pt();
        cast(&mut s, "Goatnap");
        s.choose_target(Target::Permanent(theirs));
        settle(&mut s);
        let permanent = s.game().state.permanents[theirs].as_ref().unwrap();
        assert_eq!(permanent.controller, PlayerId(0));
        assert!(!permanent.tapped);
        let bonus = if goat { 3 } else { 0 };
        assert_eq!(
            s.game().characteristics(theirs).pt(),
            (before.0 + bonus, before.1),
            "{name}"
        );
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(
            s.game().state.permanents[theirs]
                .as_ref()
                .unwrap()
                .controller,
            PlayerId(1)
        );
        assert_eq!(s.game().characteristics(theirs).pt(), before);
    }
}

/// Goatnap can target an untapped creature its caster already controls.
#[test]
fn goatnap_may_target_your_own_untapped_creature() {
    let mut s = five_color_setup(&["Goatnap", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Goatnap");
    s.choose_target(Target::Permanent(mine));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    assert_eq!(
        s.game().state.permanents[mine].as_ref().unwrap().controller,
        PlayerId(0)
    );
}

/// Whether it's a Goat is read once, as Goatnap resolves.
#[test]
fn goatnap_checks_for_a_goat_only_as_it_resolves() {
    let mut s = five_color_setup(&["Goatnap", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Goatnap");
    s.choose_target(Target::Permanent(ogre));
    settle(&mut s);
    crate::support::game::until_end_of_turn(
        &mut s,
        ogre,
        managym::state::effect::Modification::AllCreatureTypes,
    );
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
}

/// Each creature exiled this way lets its controller search for one basic
/// land, which enters tapped (CR 702.96a for the overloaded text).
#[test]
fn winds_of_abandon_overload_trades_each_creature_for_a_land() {
    for (profile, exiled) in [
        (SpellProfile::Front, 1),
        (SpellProfile::Swapped(TextSwap::Overload), 2),
    ] {
        let mut s =
            five_color_unfunded_setup(&["Winds of Abandon", "Bear Cub", "Forest", "Hexdrinker"]);
        let first = s.force_permanent_on_battlefield(1, "Bear Cub");
        let snake = s.force_permanent_on_battlefield(1, "Hexdrinker");
        set_counters(&mut s, snake, CounterKind::Level, 8);
        let own = s.force_permanent_on_battlefield(0, "Bear Cub");
        let winds = force_new_card_in_hand(&mut s, 0, "Winds of Abandon");
        s.set_player_mana_pool(0, "4WW");
        cast_profile(&mut s, winds, profile);
        if profile.is_front() {
            assert!(s.choose_target(Target::Permanent(first)));
        }
        // Pass priority, and take a land at every search offer.
        for _ in 0..20 {
            if s.game().state.stack_objects.is_empty() {
                break;
            }
            let index = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
                .unwrap_or(0);
            s.step_action(index);
        }
        settle(&mut s);
        assert!(s.game().state.permanents[first].is_none());
        assert_eq!(
            s.game().state.permanents[snake].is_some(),
            profile.is_front()
        );
        assert!(s.game().state.permanents[own].is_some());
        let lands = s.battlefield_permanents_named(1, "Forest");
        assert_eq!(lands.len(), exiled);
        assert!(lands.iter().all(|&land| tapped(&s, land)));
    }
}

/// With no creature exiled, no one searches or shuffles.
#[test]
fn winds_of_abandon_overload_with_no_creatures_searches_nothing() {
    let mut s = five_color_unfunded_setup(&["Winds of Abandon", "Forest"]);
    let winds = force_new_card_in_hand(&mut s, 0, "Winds of Abandon");
    s.set_player_mana_pool(0, "4WW");
    let library = library(&s, 1);
    cast_profile(&mut s, winds, SpellProfile::Swapped(TextSwap::Overload));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    assert_eq!(self::library(&s, 1), library);
}

/// CR 702.88a, 608.2g: Ephemerate cast from hand is exiled as it resolves;
/// at its owner's next upkeep the trigger casts it free, and the copy cast
/// from exile goes to the graveyard instead of rebounding again.
#[test]
fn ephemerate_rebounds_once_then_goes_to_the_graveyard() {
    let mut s = five_color_setup(&["Ephemerate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "W");
    let ephemerate = cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Graveyard));
}

/// Rebound checks the spell's abilities after its instructions finish. A
/// spell returning the source of its own grant loses rebound before that check.
#[test]
fn granted_rebound_depends_on_the_source_still_functioning_at_resolution() {
    use managym::state::card::{Keyword, Keywords, StaticAbility, StaticKeywordGrant, StaticScope};

    for return_source in [false, true] {
        let mut s = five_color_setup(&["Unsummon", "Gray Ogre", "Craw Wurm"]);
        let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let other = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let object = crate::support::inspect::permanent(&s, source).object;
        s.game_mut().state[object]
            .statics
            .push(StaticAbility::KeywordGrant(StaticKeywordGrant {
                scope: StaticScope::SpellsYouControl(Default::default()),
                condition: None,
                keywords: Keywords::of(&[Keyword::Rebound]),
            }));
        s.set_player_mana_pool(0, "U");
        let spell = cast(&mut s, "Unsummon");
        assert!(s.choose_target(Target::Permanent(if return_source {
            source
        } else {
            other
        })));
        settle(&mut s);
        let expected = if return_source {
            ZoneType::Graveyard
        } else {
            ZoneType::Exile
        };
        assert_eq!(zone_of(&s, spell), Some(expected));
    }
}

#[test]
fn rebound_granted_to_the_spell_by_spent_mana_or_a_continuous_effect() {
    use managym::state::{
        card::{Keyword, Keywords},
        effect::{Affected, EffectDuration, Modification},
        mana::{ManaClass, SpendEffect},
    };

    for from_mana in [false, true] {
        let mut s = five_color_setup(&["Lightning Bolt"]);
        if from_mana {
            let class = ManaClass {
                effect: Some(SpendEffect::SpellGainsKeyword {
                    spell: Default::default(),
                    keyword: Keyword::Rebound,
                }),
                ..Default::default()
            };
            s.game_mut().state.players[0].mana_pool =
                Mana::of_class(class, [0, 0, 0, 1, 0, 0]).into();
        } else {
            s.set_player_mana_pool(0, "R");
        }
        let bolt = cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        if !from_mana {
            let object = now(&s, bolt);
            s.game_mut().apply_continuous(
                None,
                PlayerId(0),
                [Affected::Object(object)],
                Modification::AddKeywords(Keywords::of(&[Keyword::Rebound])),
                EffectDuration::EndOfTurn,
            );
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    }
}

/// CR 702.88a, 608.2g: the rebound cast is optional; declining leaves the
/// card in exile and nothing triggers at later upkeeps.
#[test]
fn ephemerate_rebound_decline_leaves_it_exiled() {
    let mut s = five_color_setup(&["Ephemerate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "W");
    let ephemerate = cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Exile));
}

/// CR 608.2b, 702.88a: Ephemerate whose only target is gone does not
/// resolve; it goes to the graveyard and never rebounds (XMage ReboundTest).
#[test]
fn ephemerate_with_its_target_removed_fizzles_without_rebounding() {
    let mut s = five_color_setup(&["Ephemerate", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "W");
    s.force_card_in_hand(1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    let bolt = find_owned_card(&s, 1, "Lightning Bolt");
    let ephemerate = cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    choose(&mut s, casts(bolt));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Graveyard));
}

/// CR 702.88a, 608.2g: a countered Ephemerate never resolves, so it does
/// not rebound; it goes to the graveyard and nothing triggers at upkeep.
#[test]
fn countered_ephemerate_goes_to_the_graveyard_without_rebounding() {
    let mut s = five_color_setup(&["Ephemerate", "Counterspell", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "W");
    s.force_card_in_hand(1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    let counterspell = find_owned_card(&s, 1, "Counterspell");
    let ephemerate = cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    choose(&mut s, casts(counterspell));
    assert!(s.choose_target(Target::StackSpell(now(&s, ephemerate))));
    settle(&mut s);
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::Upkeep);
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(zone_of(&s, ephemerate), Some(ZoneType::Graveyard));
}

/// CR 702.88a: rebound only applies to a spell cast from its owner's hand.
/// Ephemerate exiled by an opponent's Dauthi Voidwalker and then cast from
/// exile resolves to the graveyard and arms no upkeep trigger.
#[test]
fn ephemerate_cast_from_exile_does_not_rebound() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{cast_card, castable},
    };
    let mut s = five_color_setup(&["Ephemerate", "Gray Ogre", "Dauthi Voidwalker"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Dauthi Voidwalker");
    clear_summoning_sickness(&mut s, walker);
    s.set_player_mana_pool(0, "W");
    let ephemerate = cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    // Mode 1 is the replacement that leaves a void counter (asserted below).
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    settle(&mut s);
    let card = now(&s, ephemerate);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(
        s.game()
            .state
            .object_counters
            .get(&card)
            .map_or(0, |c| c.get(managym::state::permanent::CounterKind::Void)),
        1
    );
    let their_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "B");
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(their_ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ephemerate)), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
}

/// CR 616.1, 702.88a: an opponent's Dauthi Voidwalker and rebound both
/// replace Ephemerate leaving the stack; the owner picks which applies.
/// Choosing Dauthi's exile (void counter, no rebound) arms no upkeep trigger.
#[test]
fn ephemerate_with_competing_dauthi_replacement_follows_the_chosen_one() {
    use managym::state::permanent::CounterKind;
    let run = |mode: usize| {
        let mut s = five_color_setup(&["Ephemerate", "Gray Ogre", "Dauthi Voidwalker"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Dauthi Voidwalker");
        s.set_player_mana_pool(0, "W");
        let ephemerate = cast(&mut s, "Ephemerate");
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
        settle(&mut s);
        let voids = s
            .game()
            .state
            .object_counters
            .get(&now(&s, ephemerate))
            .map_or(0, |c| c.get(CounterKind::Void));
        let zone = zone_of(&s, ephemerate);
        s.advance_to_active_step(0, StepKind::Upkeep);
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        let rebound_offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. }));
        (zone, voids, rebound_offered)
    };
    let outcomes = [run(0), run(1)];
    let dauthi = outcomes
        .iter()
        .find(|o| o.1 == 1)
        .expect("one mode is Dauthi's");
    let rebound = outcomes
        .iter()
        .find(|o| o.1 == 0)
        .expect("one mode is rebound");
    assert_eq!(dauthi.0, Some(ZoneType::Exile));
    assert!(!dauthi.2, "Dauthi's exile arms no rebound: {outcomes:?}");
    assert_eq!(rebound.0, Some(ZoneType::Exile));
    assert!(
        rebound.2,
        "rebound's exile offers the upkeep cast: {outcomes:?}"
    );
}

/// Force of Vigor: free by exiling a green card only on an opponent's turn;
/// destroys up to two artifacts and/or enchantments.
#[test]
fn force_of_vigor_pitches_a_green_card_on_the_opponents_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{choose, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_unfunded_setup(&[
        "Force of Vigor",
        "Llanowar Elves",
        "Sol Ring",
        "Privileged Position",
    ]);
    let vigor = force_new_card_in_hand(&mut s, 0, "Force of Vigor");
    force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(1, "Privileged Position");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !crate::support::inspect::can_cast(&s, vigor),
        "not free on your own turn"
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.pass_priority();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(crate::support::inspect::can_cast(&s, vigor));
    crate::support::play::cast_card(&mut s, vigor);
    let artifact = s.battlefield_permanents_named(1, "Privileged Position")[0];
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(artifact)));
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "the pitched green card");
    assert!(s
        .battlefield_permanents_named(1, "Privileged Position")
        .is_empty());
}

/// Ranger-Captain tutors a creature with mana value 1 or less; sacrificing it
/// stops opponents casting noncreature spells this turn.
#[test]
fn ranger_captain_tutors_a_cheap_creature_and_sacrifice_locks_noncreature_spells() {
    use crate::support::{
        game::{five_color_setup, put_onto_battlefield},
        inspect::{offered_cards, zone_of},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Ranger-Captain of Eos",
        "Delver of Secrets",
        "Lightning Bolt",
    ]);
    let captain = put_onto_battlefield(&mut s, 0, "Ranger-Captain of Eos");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let offered = offered_cards(&s);
    assert!(offered
        .iter()
        .all(|c| s.game().state[*c].name == "Delver of Secrets"));
    select_card(&mut s, offered[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, offered[0]), Some(ZoneType::Hand));
    crate::support::play::activate_first(&mut s, captain);
    settle(&mut s);
    assert!(s
        .game()
        .state
        .permanents
        .iter()
        .flatten()
        .all(|p| s.game().state[p.object].name != "Ranger-Captain of Eos"));
}

/// Urza creates a Construct that is +1/+1 per artifact (itself included), and
/// tapping an untapped artifact makes {U}.
#[test]
fn urza_makes_a_construct_and_taps_artifacts_for_blue() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, settle};
    let mut s = five_color_setup(&["Urza, Lord High Artificer", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let urza = force_new_card_in_hand(&mut s, 0, "Urza, Lord High Artificer");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, urza);
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Construct Token");
    assert_eq!(tokens.len(), 1);
    // Sol Ring and the Construct itself are artifacts.
    let c = s.game().characteristics(tokens[0]);
    assert_eq!((c.power, c.toughness), (2, 2));
}

/// Urza's `{5}` ability exiles the top card of the library and lets you play
/// it this turn without paying its mana cost.
#[test]
fn urza_five_exiles_the_top_card_and_plays_it_free() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::can_play_land;
    use crate::support::play::{activate_first, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Urza, Lord High Artificer", "Forest"]);
    let urza = s.force_permanent_on_battlefield(0, "Urza, Lord High Artificer");
    clear_summoning_sickness(&mut s, urza);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "5");
    activate_first(&mut s, urza);
    settle(&mut s);
    let exiled = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, managym::state::game_object::PlayerId(0))
        .to_vec();
    assert_eq!(exiled.len(), 1, "the shuffled library's top card is exiled");
    let card = exiled[0];
    assert!(
        s.game().state[card].types.is_land() == can_play_land(&s, card),
        "a land may be played from exile; a spell is cast instead"
    );
}

/// Urza's mana ability taps an artifact as a cost without {T}, so an artifact
/// creature that arrived this turn can pay for a {U} spell.
#[test]
fn urza_taps_a_summoning_sick_artifact_creature_for_blue() {
    use crate::support::game::{five_color_unfunded_setup, force_new_card_in_hand};
    use crate::support::play::{cast_card, tap_for_mana};
    let mut s = five_color_unfunded_setup(&["Urza, Lord High Artificer", "Opt", "Juggernaut"]);
    let urza = s.force_permanent_on_battlefield(0, "Urza, Lord High Artificer");
    let bird = s.force_permanent_on_battlefield(0, "Juggernaut");
    let opt = force_new_card_in_hand(&mut s, 0, "Opt");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    assert!(
        s.game().state.permanents[bird]
            .as_ref()
            .unwrap()
            .without_continuous_control,
        "Juggernaut has not been controlled since the turn began"
    );
    cast_card(&mut s, opt);
    tap_for_mana(&mut s, urza);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            managym::agent::action::Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect();
    let bird_object = s.game().state.permanents[bird].as_ref().unwrap().object;
    assert!(
        offered.contains(&bird_object),
        "the arrived Juggernaut is offered as the artifact to tap"
    );
    crate::support::play::select_card(&mut s, bird_object);
    assert!(s.game().state.permanents[bird].as_ref().unwrap().tapped);
}

/// Urza's `{5}` grant keeps the normal timing rules (a land still needs a land
/// drop) and the card stays in exile once the turn ends unplayed.
#[test]
fn urza_five_grant_keeps_timing_and_leaves_an_unplayed_card_in_exile() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::{can_play_land, zone_of};
    use crate::support::play::{activate_first, play_land, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Urza, Lord High Artificer", "Forest"]);
    let urza = s.force_permanent_on_battlefield(0, "Urza, Lord High Artificer");
    clear_summoning_sickness(&mut s, urza);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    play_land(&mut s, "Forest");
    s.set_player_mana_pool(0, "5");
    activate_first(&mut s, urza);
    settle(&mut s);
    let exiled = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, managym::state::game_object::PlayerId(0))
        .to_vec();
    assert_eq!(exiled.len(), 1);
    let card = exiled[0];
    assert!(
        s.game().state[card].types.is_land(),
        "the deck is all Forests"
    );
    assert!(
        !can_play_land(&s, card),
        "the land drop is already used; the grant does not add one"
    );
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(!can_play_land(&s, card), "the grant lasted only this turn");
}

/// 2019-06-14: opponents may cast spells in response to Ranger-Captain's
/// sacrifice ability, and are locked out once it has resolved.
#[test]
fn ranger_captain_sacrifice_lets_opponents_respond_before_the_lock_applies() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, put_onto_battlefield},
        play::{activate_first, castable, settle},
    };
    let mut s = five_color_setup(&[
        "Ranger-Captain of Eos",
        "Lightning Bolt",
        "Delver of Secrets",
    ]);
    s.game_mut().skip_trivial = false;
    let captain = put_onto_battlefield(&mut s, 0, "Ranger-Captain of Eos");
    settle(&mut s);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    activate_first(&mut s, captain);
    s.pass_priority();
    s.set_player_mana_pool(1, "R");
    assert!(
        castable(&mut s, bolt),
        "the opponent holds priority with the ability on the stack and may respond"
    );
    s.pass_priority();
    settle(&mut s);
    s.set_player_mana_pool(1, "R");
    assert!(
        !castable(&mut s, bolt),
        "after resolution noncreature spells are locked out"
    );
}

/// Sisay, Weatherlight Captain rulings [2019-06-14]: +1/+1 per distinct color
/// among other legendary permanents you control; Sisay itself does not count.
#[test]
fn sisay_counts_distinct_colors_of_other_legendary_permanents() {
    let mut s = five_color_setup(&[
        "Sisay, Weatherlight Captain",
        "Torbran, Thane of Red Fell",
        "Bruvac the Grandiloquent",
    ]);
    let sisay = s.force_permanent_on_battlefield(0, "Sisay, Weatherlight Captain");
    assert_eq!(s.game().characteristics(sisay).pt(), (2, 2));
    s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    s.force_permanent_on_battlefield(0, "Bruvac the Grandiloquent");
    assert_eq!(s.game().characteristics(sisay).pt(), (4, 4));
}

/// Sisay, Weatherlight Captain [2019-06-14]: a library card with {X} in its
/// mana cost is treated as X = 0, so power 2 (bound 1) finds Mikaeus
/// ({X}{W}) but not the two-mana Mutagen Man ({X}{G}{G}).
#[test]
fn sisay_treats_x_in_a_library_cards_mana_cost_as_zero() {
    use crate::support::play::{activate, resolve_top, select_card, settle};
    let mut s = five_color_setup(&[
        "Sisay, Weatherlight Captain",
        "Mikaeus, the Lunarch",
        "Mutagen Man, Living Ooze",
    ]);
    let sisay = s.force_permanent_on_battlefield(0, "Sisay, Weatherlight Captain");
    let pinned = crate::support::game::pin_top(
        &mut s,
        &["Mikaeus, the Lunarch", "Mutagen Man, Living Ooze"],
    );
    let (mikaeus, ooze) = (pinned[0], pinned[1]);
    s.set_player_mana_pool(0, "WUBRG");
    activate(&mut s, sisay, 0);
    resolve_top(&mut s);
    let offered = crate::support::inspect::offered_cards(&s);
    assert!(offered.contains(&now(&s, mikaeus)), "{offered:?}");
    assert!(
        !offered.contains(&now(&s, ooze)),
        "Mutagen Man's mana value 2 is too high"
    );
    select_card(&mut s, mikaeus);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, mikaeus),
        Some(managym::state::zone::ZoneType::Graveyard),
        "found, then a 0/0 with no counters dies"
    );
}

/// Sisay, Weatherlight Captain [2019-06-14]: if Sisay leaves the battlefield
/// before its ability resolves, its last known power bounds the search.
#[test]
fn sisay_uses_last_known_power_when_it_leaves_in_response() {
    use crate::support::play::{activate, resolve_top, select_card, settle};
    let mut s = five_color_setup(&[
        "Sisay, Weatherlight Captain",
        "Torbran, Thane of Red Fell",
        "Mutagen Man, Living Ooze",
    ]);
    let sisay = s.force_permanent_on_battlefield(0, "Sisay, Weatherlight Captain");
    s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
    assert_eq!(s.game().characteristics(sisay).pt(), (3, 3));
    let ooze = crate::support::game::pin_top(&mut s, &["Mutagen Man, Living Ooze"])[0];
    s.set_player_mana_pool(0, "WUBRG");
    activate(&mut s, sisay, 0);
    let object = s.game().state.permanents[sisay].as_ref().unwrap().object;
    crate::support::game::move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
    resolve_top(&mut s);
    select_card(&mut s, ooze);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Mutagen Man, Living Ooze")
            .len(),
        1
    );
}

/// CR 700.2 and 702.42: choose different bullets or entwine every bullet.
/// Sacrifices resolve before the graveyard exile, and death triggers wait until the spell is finished.
#[test]
fn kayas_guile_modes_and_entwine_resolve_in_printed_order() {
    use crate::support::{
        inspect::{card_of, top_spell},
        play::{cast_card, resolve_top},
    };
    use managym::state::player::ManaPayment;

    for entwine in [false, true] {
        let mut s = five_color_unfunded_setup(&["Kaya's Guile", "Infestation Sage"]);
        let ogre = s.force_permanent_on_battlefield(1, "Infestation Sage");
        let ogre = card_of(&s, ogre);
        let guile = force_new_card_in_hand(&mut s, 0, "Kaya's Guile");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "4WB");
        let life = s.life(0);
        cast_card(&mut s, guile);
        s.assert_exact_restore(|line| {
            if entwine {
                choose(line, |action| matches!(action, Action::PayCost { .. }));
                assert_eq!(
                    top_spell(line).bound.chosen_modes().as_slice(),
                    [0, 1, 2, 3]
                );
            } else {
                choose(line, |action| matches!(action, Action::Decline { .. }));
                choose_mode(line, 0);
                assert!(!has_action(line, |action| matches!(
                    action,
                    Action::ChooseMode { mode: 0, .. }
                )));
                choose_mode(line, 1);
                assert_eq!(top_spell(line).bound.chosen_modes().as_slice(), [0, 1]);
            }
            resolve_top(line);
            assert_eq!(zone_of(line, ogre), Some(ZoneType::Exile));
            assert_eq!(line.life(0), life + if entwine { 4 } else { 0 });
            assert_eq!(line.game().state.stack_objects.len(), 1);
            settle(line);
        });
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + if entwine { 4 } else { 0 });
        assert_eq!(
            s.untapped_permanents_named(0, "Spirit Token"),
            usize::from(entwine)
        );
    }
}

/// CR 118.9d and 601.2f: entwine is added to the alternative price before
/// cost increases and reductions.
#[test]
fn kayas_guile_adds_entwine_before_adjusting_the_free_cast_price() {
    use crate::support::inspect::top_spell;
    use managym::{flow::cast_permission::PlayRoute, state::player::ManaPayment};

    for (modifier, controller, price) in [
        ("Mocking Sprite", 0, 2),
        ("Thalia, Guardian of Thraben", 1, 4),
    ] {
        let mut s = five_color_unfunded_setup(&["Kaya's Guile", "Omniscience", modifier]);
        s.force_permanent_on_battlefield(0, "Omniscience");
        s.force_permanent_on_battlefield(controller, modifier);
        let card = force_new_card_in_hand(&mut s, 0, "Kaya's Guile");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, &price.to_string());
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |action| {
            matches!(action, Action::CastSpell {
                object, route: Some(PlayRoute::Static { kind: None, .. }), ..
            } if *object == card)
        });
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), price);
        assert_eq!(spell.bound.chosen_modes().as_slice(), [0, 1, 2, 3]);
        assert_eq!(s.game().state[spell.object].mana_value_with_x(0), 3);
    }
}

#[test]
fn force_of_despair_exiles_a_black_card_only_off_turn_and_destroys_recent_creatures() {
    use crate::support::{
        game::put_onto_battlefield,
        inspect::card_of,
        play::{cast_card, castable, select_card},
    };
    let mut s =
        five_color_unfunded_setup(&["Force of Despair", "Dark Ritual", "Gray Ogre", "Mutavault"]);
    let old = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let force = force_new_card_in_hand(&mut s, 0, "Force of Despair");
    let ritual = force_new_card_in_hand(&mut s, 0, "Dark Ritual");
    assert!(!castable(&mut s, force));
    s.advance_to_active_step(1, StepKind::Upkeep);
    let new = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    let recent = card_of(&s, new);
    let land = put_onto_battlefield(&mut s, 1, "Mutavault");
    let animated = card_of(&s, land);
    s.set_player_mana_pool(1, "1");
    activate(&mut s, land, 0);
    settle(&mut s);
    s.pass_priority();
    cast_card(&mut s, force);
    if s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }))
    {
        select_card(&mut s, ritual);
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ritual)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, recent), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, animated), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[old].is_some());
}

#[test]
fn crucible_lesser_masticore_persists_after_its_first_death() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, permanent_of, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Lesser Masticore", "Pyroclasm"]);
    let masticore = s.force_permanent_on_battlefield(0, "Lesser Masticore");
    let card = card_of(&s, masticore);
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert_eq!(
        s.game()
            .characteristics(permanent_of(&s, card).unwrap())
            .pt(),
        (1, 1)
    );
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn crucible_lesser_masticore_requires_a_card_to_discard_before_casting() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{permanent_of, zone_of};
    use crate::support::play::{cast_card, castable, pay_rest, select_card, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Lesser Masticore", "Hill Giant", "Gray Ogre"]);
    let masticore = move_to_hand(&mut s, "Lesser Masticore");
    assert!(!castable(&mut s, masticore));
    let giant = move_to_hand(&mut s, "Hill Giant");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, masticore);
    select_card(&mut s, giant);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, masticore).is_some());
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

/// Unsettled Mariner counters an opponent's spell that targets it, a permanent
/// its controller owns, or its controller, unless its controller pays {1}
/// (2019-06-14 rulings); the trigger is per opponent's targeting.
#[test]
fn unsettled_mariner_counters_an_opponents_spell_aimed_at_you_or_your_permanents() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        play::cast_only,
    };
    use managym::agent::action::ActionType;
    for aim_at_player in [false, true] {
        for pay in [false, true] {
            let mut s =
                five_color_unfunded_setup(&["Unsettled Mariner", "Gray Ogre", "Lightning Strike"]);
            let mariner = s.force_permanent_on_battlefield(0, "Unsettled Mariner");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            force_lands(&mut s, 1, "Mountain", 4);
            clear_hand(&mut s, 0);
            clear_hand(&mut s, 1);
            s.force_card_in_hand(1, "Lightning Strike");
            s.advance_to_active_step(1, StepKind::Main);
            cast_only(&mut s);
            let life = s.life(0);
            if aim_at_player {
                assert!(s.choose_target(Target::Player(PlayerId(0))));
            } else {
                assert!(s.choose_target(Target::Permanent(ogre)));
            }
            s.pass_priority();
            s.pass_priority();
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            assert!(s.take_action_by_type(if pay {
                ActionType::PayCost
            } else {
                ActionType::DeclineChoice
            }));
            s.pass_priority();
            s.pass_priority();
            if aim_at_player {
                assert_eq!(s.life(0), if pay { life - 3 } else { life });
            } else {
                assert_eq!(s.game().state.permanents[ogre].is_some(), !pay);
            }
            assert!(s.game().state.permanents[mariner].is_some());
        }
    }
}

/// Unsettled Mariner [2019-06-14]: a spell that targets both you and a
/// permanent you control triggers it once per target, so the opponent is asked
/// to pay twice.
#[test]
fn unsettled_mariner_triggers_twice_for_a_spell_targeting_you_and_your_permanent() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        play::cast_only,
    };
    use managym::agent::action::ActionType;
    let mut s = five_color_unfunded_setup(&["Unsettled Mariner", "Gray Ogre", "Arc Trail"]);
    s.force_permanent_on_battlefield(0, "Unsettled Mariner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    force_lands(&mut s, 1, "Mountain", 4);
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(1, "Arc Trail");
    s.advance_to_active_step(1, StepKind::Main);
    cast_only(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    let mut prompts = 0;
    for _ in 0..8 {
        if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.action_space().kind == ActionSpaceKind::PayOrNot {
            prompts += 1;
            assert!(s.take_action_by_type(ActionType::PayCost));
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(prompts, 2);
}

/// Unsettled Mariner [2019-06-14]: a spell aimed at only you (or only one
/// permanent you control) triggers it exactly once, not once per pass of the
/// targeting.
#[test]
fn unsettled_mariner_triggers_once_for_a_spell_targeting_only_one_thing_of_yours() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        play::cast_only,
    };
    use managym::agent::action::ActionType;
    for aim_at_player in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Unsettled Mariner", "Gray Ogre", "Lightning Strike"]);
        s.force_permanent_on_battlefield(0, "Unsettled Mariner");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        force_lands(&mut s, 1, "Mountain", 4);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Lightning Strike");
        s.advance_to_active_step(1, StepKind::Main);
        cast_only(&mut s);
        if aim_at_player {
            assert!(s.choose_target(Target::Player(PlayerId(0))));
        } else {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        let mut prompts = 0;
        for _ in 0..8 {
            if s.action_space().kind == ActionSpaceKind::OrderTriggers {
                s.step_action(0);
            } else if s.action_space().kind == ActionSpaceKind::PayOrNot {
                prompts += 1;
                assert!(s.take_action_by_type(ActionType::PayCost));
            } else {
                s.pass_priority();
            }
        }
        assert_eq!(prompts, 1, "aim_at_player = {aim_at_player}");
    }
}

/// 2019-06-14 ruling: a spell targeting you twice (here two modes of Kolaghan's
/// Command naming the same player, or the same permanent) triggers once.
#[test]
fn unsettled_mariner_triggers_once_for_a_spell_targeting_the_same_thing_twice() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        play::{cast_only, choose_mode, pay_rest},
    };
    use managym::agent::action::ActionType;
    // Modes are 0-indexed: 1 = discard, 2 = destroy artifact, 3 = 2 damage.
    for (modes, aim_at_player) in [([1, 3], true), ([2, 3], false)] {
        let mut s = five_color_unfunded_setup(&[
            "Unsettled Mariner",
            "Wurmcoil Engine",
            "Kolaghan's Command",
        ]);
        s.force_permanent_on_battlefield(0, "Unsettled Mariner");
        let engine = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
        force_lands(&mut s, 1, "Mountain", 3);
        force_lands(&mut s, 1, "Swamp", 3);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Kolaghan's Command");
        s.advance_to_active_step(1, StepKind::Main);
        let life = s.life(0);
        cast_only(&mut s);
        for mode in modes {
            choose_mode(&mut s, mode);
        }
        let aim = if aim_at_player {
            Target::Player(PlayerId(0))
        } else {
            Target::Permanent(engine)
        };
        let mut picks = 0;
        while s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(aim.clone()));
            picks += 1;
        }
        assert_eq!(picks, 2, "modes {modes:?} name the same target twice");
        pay_rest(&mut s);
        assert_eq!(
            s.game().state.stack_objects.len(),
            2,
            "modes {modes:?}: Kolaghan's Command plus exactly one Mariner trigger"
        );
        let mut prompts = 0;
        for _ in 0..12 {
            if s.action_space().kind == ActionSpaceKind::OrderTriggers {
                s.step_action(0);
            } else if s.action_space().kind == ActionSpaceKind::PayOrNot {
                prompts += 1;
                assert!(s.take_action_by_type(ActionType::PayCost));
            } else {
                s.pass_priority();
            }
        }
        assert_eq!(prompts, 1, "modes {modes:?}: one trigger");
        if aim_at_player {
            assert_eq!(s.life(0), life - 2, "2 damage resolved");
        } else {
            assert!(
                s.battlefield_permanents_named(0, "Wurmcoil Engine")
                    .is_empty(),
                "Wurmcoil Engine destroyed"
            );
        }
    }
}

/// An opponent's own targets and the Mariner's controller's own spells never
/// trigger it.
#[test]
fn unsettled_mariner_ignores_the_opponents_own_targets_and_your_own_spells() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        play::cast_only,
    };
    let mut s = five_color_unfunded_setup(&["Unsettled Mariner", "Lightning Strike"]);
    s.force_permanent_on_battlefield(0, "Unsettled Mariner");
    force_lands(&mut s, 1, "Mountain", 4);
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    s.force_card_in_hand(1, "Lightning Strike");
    s.advance_to_active_step(1, StepKind::Main);
    cast_only(&mut s);
    let life = s.life(1);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(s.life(1), life - 3);
}

/// CR 613.4b + CR 613.1d/e: Scale Up sets color, type and base P/T; the
/// single-target face changes one creature, Overload (CR 702.96a) every
/// creature its controller controls, and later counters/pumps still apply.
#[test]
fn scale_up_sets_one_creature_or_all_when_overloaded() {
    for (profile, pool, big) in [
        (SpellProfile::Front, "G", 1),
        (SpellProfile::Swapped(TextSwap::Overload), "4GG", 2),
    ] {
        let mut s = five_color_unfunded_setup(&["Scale Up", "Gray Ogre", "Bear Cub"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Scale Up");
        s.set_player_mana_pool(0, pool);
        cast_profile(&mut s, card, profile);
        if profile.is_front() {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        settle(&mut s);
        let sized: usize = [ogre, cub]
            .into_iter()
            .filter(|&p| s.game().characteristics(p).pt() == (6, 4))
            .count();
        assert_eq!(sized, big, "{profile:?}");
        assert_eq!(s.game().characteristics(foe).pt(), (2, 2));
        assert_eq!(s.game().characteristics(ogre).pt(), (6, 4));
    }
}

/// CR 613.4: a +1/+1 counter (layer 7d) lands on top of Scale Up's 6/4 base
/// (layer 7b) whether the counter arrived before or after.
#[test]
fn scale_up_base_power_toughness_sits_under_counters() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Scale Up", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    let card = force_new_card_in_hand(&mut s, 0, "Scale Up");
    s.set_player_mana_pool(0, "G");
    cast_profile(&mut s, card, SpellProfile::Front);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (8, 6));
}

/// Scale Up's base-characteristic change (CR 613.4b) leaves the creature's
/// abilities alone.
#[test]
fn scale_up_keeps_the_abilities_of_the_creature_it_resizes() {
    let mut s = five_color_unfunded_setup(&["Scale Up", "Serra Angel"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    let card = force_new_card_in_hand(&mut s, 0, "Scale Up");
    s.set_player_mana_pool(0, "G");
    cast_profile(&mut s, card, SpellProfile::Front);
    assert!(s.choose_target(Target::Permanent(angel)));
    settle(&mut s);
    let chars = s.game().characteristics(angel);
    assert_eq!(chars.pt(), (6, 4));
    assert!(chars.keywords.has(managym::state::card::Keyword::Flying));
    assert!(chars.keywords.has(managym::state::card::Keyword::Vigilance));
}

/// CR 613.7: effects that set base power and toughness apply in timestamp
/// order, so Scale Up overwrites an earlier setter and a later one overwrites it.
#[test]
fn scale_up_overwrites_earlier_base_power_toughness_and_is_overwritten_by_later() {
    let mut s = five_color_unfunded_setup(&["Scale Up", "Diminish", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let diminish = force_new_card_in_hand(&mut s, 0, "Diminish");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, diminish);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (1, 1));
    let scale = force_new_card_in_hand(&mut s, 0, "Scale Up");
    s.set_player_mana_pool(0, "G");
    cast_profile(&mut s, scale, SpellProfile::Front);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (6, 4));
    let diminish = force_new_card_in_hand(&mut s, 0, "Diminish");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, diminish);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (1, 1));
}

/// Deep Forest Hermit enters with three time counters and four Squirrels
/// that the anthem makes 2/2 at once.
#[test]
fn deep_forest_hermit_makes_four_buffed_squirrels_and_vanishes() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Deep Forest Hermit"]);
    cast(&mut s, "Deep Forest Hermit");
    settle(&mut s);
    let hermit = s.battlefield_permanents_named(0, "Deep Forest Hermit")[0];
    assert_eq!(counters_of(&s, hermit, CounterKind::Time), 3);
    let squirrels = s.battlefield_permanents_named(0, "Squirrel Token");
    assert_eq!(squirrels.len(), 4);
    assert!(squirrels
        .iter()
        .all(|q| s.game().characteristics(*q).power == 2));
}

/// Giver of Runes (CR 105.1, 702.16): colorless is offered beside the five
/// colors, and protection from the chosen color keeps its target safe.
#[test]
fn giver_of_runes_offers_colorless_and_each_color_for_another_creature() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::inspect::offer_labels;
    use crate::support::play::{activate_first, choose_entry_value};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Giver of Runes", "Gray Ogre", "Lightning Bolt"]);
    let giver = s.force_permanent_on_battlefield(0, "Giver of Runes");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, giver);
    activate_first(&mut s, giver);
    assert!(
        !s.choose_target(Target::Permanent(giver)),
        "another creature"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    let labels = offer_labels(&s);
    assert_eq!(labels.len(), 6);
    assert_eq!(labels[5], "Choose Colorless");
    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(!s.choose_target(Target::Permanent(ogre)));
}

/// Giver of Runes ruling: protection gained in response makes the spell's only
/// target illegal, so Lightning Bolt does not resolve and the creature survives.
#[test]
fn giver_of_runes_protection_in_response_fizzles_a_spell_targeting_the_creature() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::play::{activate_first, choose_entry_value};

    let mut s = five_color_setup(&["Giver of Runes", "Gray Ogre", "Lightning Bolt"]);
    let giver = s.force_permanent_on_battlefield(0, "Giver of Runes");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, giver);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    activate_first(&mut s, giver);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(crate::support::inspect::permanent(&s, ogre).damage, 0);
}

/// Echo of Eons: each player shuffles hand and graveyard into the library and
/// draws seven; flashback {2}{U} casts it again and exiles it.
#[test]
fn echo_of_eons_resets_both_players_and_flashes_back() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::now,
        play::{cast_card, resolve_top},
    };
    let mut s = five_color_unfunded_setup(&["Echo of Eons", "Gray Ogre", "Hill Giant"]);
    s.force_card_in_hand(1, "Gray Ogre");
    s.force_card_in_hand(1, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Hill Giant");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "4UU");
    let echo = cast(&mut s, "Echo of Eons");
    resolve_top(&mut s);
    settle(&mut s);
    for player in [0, 1] {
        s.assert_zone_size(player, ZoneType::Hand, 7);
    }
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
    assert_eq!(zone_of(&s, echo), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "2U");
    let echo_now = now(&s, echo);
    cast_card(&mut s, echo_now);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, echo), Some(ZoneType::Exile));
    for player in [0, 1] {
        s.assert_zone_size(player, ZoneType::Hand, 7);
    }
}

/// Seasoned Pyromancer: discard two then draw two, an Elemental per nonland
/// discard, and the graveyard ability.
mod seasoned_pyromancer {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{activate_card, cast_card, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn makes_an_elemental_for_each_nonland_card_discarded() {
        let mut s = five_color_setup(&["Seasoned Pyromancer", "Gray Ogre", "Forest"]);
        clear_hand(&mut s, 0);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        force_new_card_in_hand(&mut s, 0, "Forest");
        let pyromancer = force_new_card_in_hand(&mut s, 0, "Seasoned Pyromancer");
        s.set_player_mana_pool(0, "1RR");
        cast_card(&mut s, pyromancer);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Elemental Token").len(),
            1
        );
        s.assert_zone_size(0, ZoneType::Graveyard, 2);
        s.assert_zone_size(0, ZoneType::Hand, 2);
    }

    #[test]
    fn redrawing_a_hidden_discard_does_not_reveal_its_characteristics() {
        use super::{choose, Action};

        let mut s = five_color_setup(&["Seasoned Pyromancer", "Gray Ogre", "Library of Leng"]);
        clear_hand(&mut s, 0);
        s.force_permanent_on_battlefield(0, "Library of Leng");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let pyromancer = force_new_card_in_hand(&mut s, 0, "Seasoned Pyromancer");
        s.set_player_mana_pool(0, "1RR");
        cast_card(&mut s, pyromancer);
        s.advance_until(
            |s| {
                s.action_space()
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::Decline { .. }))
            },
            "no Library of Leng offer".into(),
        );
        choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
        settle(&mut s);
        s.assert_zone_size(0, ZoneType::Hand, 2);
        s.assert_zone_size(0, ZoneType::Graveyard, 0);
        assert!(s
            .battlefield_permanents_named(0, "Elemental Token")
            .is_empty());
    }

    /// CR 701.8c: the Elementals count cards discarded this way, so cards
    /// Rest in Peace exiles instead still count.
    #[test]
    fn counts_discards_exiled_by_rest_in_peace() {
        let mut s = five_color_setup(&["Seasoned Pyromancer", "Gray Ogre", "Rest in Peace"]);
        clear_hand(&mut s, 0);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let pyromancer = force_new_card_in_hand(&mut s, 0, "Seasoned Pyromancer");
        s.set_player_mana_pool(0, "1RR");
        cast_card(&mut s, pyromancer);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Elemental Token").len(),
            2
        );
        s.assert_zone_size(0, ZoneType::Graveyard, 0);
    }

    /// Ruling ef6da10835fe: with fewer than two cards in hand, discard the
    /// hand and still draw two (CR 701.9).
    #[test]
    fn discards_a_short_hand_and_still_draws_two() {
        let mut s = five_color_setup(&["Seasoned Pyromancer", "Forest"]);
        clear_hand(&mut s, 0);
        force_new_card_in_hand(&mut s, 0, "Forest");
        let pyromancer = force_new_card_in_hand(&mut s, 0, "Seasoned Pyromancer");
        s.set_player_mana_pool(0, "1RR");
        cast_card(&mut s, pyromancer);
        settle(&mut s);
        s.assert_zone_size(0, ZoneType::Graveyard, 1);
        s.assert_zone_size(0, ZoneType::Hand, 2);
        assert!(s
            .battlefield_permanents_named(0, "Elemental Token")
            .is_empty());
    }

    #[test]
    fn exiles_itself_from_the_graveyard_for_two_elementals() {
        let mut s = five_color_setup(&["Seasoned Pyromancer"]);
        let card = plant_in_graveyard(&mut s, 0, "Seasoned Pyromancer");
        s.set_player_mana_pool(0, "3RR");
        activate_card(&mut s, card, 0);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Elemental Token").len(),
            2
        );
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
}

mod wrenn_and_six {
    use super::*;
    use crate::support::game::{
        clear_hand, plant_in_graveyard, put_onto_battlefield, set_counters,
    };
    use crate::support::play::resolve_everything;
    use managym::state::permanent::CounterKind;

    fn emblem_board() -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Wrenn and Six", "Lightning Bolt", "Forest", "Mountain"]);
        clear_hand(&mut s, 0);
        let wrenn = put_onto_battlefield(&mut s, 0, "Wrenn and Six");
        set_counters(&mut s, wrenn, CounterKind::Loyalty, 7);
        activate(&mut s, wrenn, 2);
        resolve_everything(&mut s);
        s
    }

    fn bolt_offered(
        s: &mut crate::support::game::Scenario,
        bolt: managym::state::game_object::ObjectId,
    ) -> bool {
        crate::support::play::castable(s, bolt)
    }

    /// CR 702.81a: retrace is an additional cost, so the spell returns to the
    /// graveyard after resolving and can be cast again with another land.
    #[test]
    fn emblem_retraces_an_instant_by_discarding_a_land_again_and_again() {
        let mut s = emblem_board();
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        assert!(
            !bolt_offered(&mut s, bolt),
            "no land card in hand: no retrace"
        );
        force_new_card_in_hand(&mut s, 0, "Forest");
        force_new_card_in_hand(&mut s, 0, "Mountain");
        s.set_player_mana_pool(0, "R");
        assert!(bolt_offered(&mut s, bolt));
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 17);
        s.assert_zone_size(0, ZoneType::Hand, 1);
        // Wrenn and Six (spent loyalty), the discarded land, and the Bolt.
        s.assert_zone_size(0, ZoneType::Graveyard, 3);
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        let retraced = s.action_space().actions.iter().any(|action| {
            matches!(action, Action::CastSpell { object, .. }
                if zone_of(&s, *object) == Some(ZoneType::Graveyard))
        });
        assert!(retraced, "the resolved spell can be retraced again");
    }

    #[test]
    fn emblem_does_not_retrace_a_permanent_card() {
        let mut s = emblem_board();
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        force_new_card_in_hand(&mut s, 0, "Mountain");
        s.set_player_mana_pool(0, "R");
        assert!(!bolt_offered(&mut s, forest));
    }

    #[test]
    fn plus_returns_a_land_and_minus_pings_any_target() {
        let mut s = five_color_setup(&["Wrenn and Six", "Forest"]);
        clear_hand(&mut s, 0);
        let wrenn = put_onto_battlefield(&mut s, 0, "Wrenn and Six");
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        crate::support::play::activate(&mut s, wrenn, 0);
        assert!(s.choose_target(Target::GraveyardCard(forest)));
        resolve_everything(&mut s);
        s.assert_zone_size(0, ZoneType::Hand, 1);
        // One loyalty ability per turn: the minus is a fresh board.
        let mut s = five_color_setup(&["Wrenn and Six"]);
        let wrenn = put_onto_battlefield(&mut s, 0, "Wrenn and Six");
        crate::support::play::activate(&mut s, wrenn, 1);
        target_opponent(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 19);
    }
}

/// Fallen Shinobi's combat damage exiles two cards from the damaged player's
/// library, which its controller may then cast without paying their costs.
#[test]
fn fallen_shinobi_exiles_two_and_lets_you_cast_them_free() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup, pin_library_top};
    use crate::support::inspect::{can_cast, zone_of};
    use crate::support::play::{attack_with, pass_until};

    let mut s = combat_priority_setup(&["Fallen Shinobi", "Gray Ogre", "Lightning Bolt"]);
    let shinobi = s.force_permanent_on_battlefield(0, "Fallen Shinobi");
    clear_summoning_sickness(&mut s, shinobi);
    let top = pin_library_top(
        &mut s,
        1,
        &["Lightning Bolt", "Lightning Bolt", "Gray Ogre"],
    );
    s.set_player_mana_pool(0, "");
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, shinobi);
    for _ in 0..30 {
        if zone_of(&s, top[0]) == Some(ZoneType::Exile) {
            break;
        }
        if s.action_space().kind == ActionSpaceKind::Priority {
            s.pass_priority();
        } else {
            break;
        }
    }
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Library));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, now(&s, top[0])) || can_cast(&s, now(&s, top[1])));
}

/// CR 702.49a: Fallen Shinobi's ninjutsu costs {2}{U}{B} and enters tapped
/// and attacking in place of an unblocked attacker.
#[test]
fn fallen_shinobi_ninjutsu_replaces_an_unblocked_attacker() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup};
    use crate::support::inspect::tapped;
    use crate::support::play::{activate_card, attack_with};

    let mut s = combat_priority_setup(&["Fallen Shinobi", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let shinobi = force_new_card_in_hand(&mut s, 0, "Fallen Shinobi");
    s.set_player_mana_pool(0, "UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == shinobi)),
        "{{2}}{{U}}{{B}} is not affordable with UB"
    );
    s.set_player_mana_pool(0, "2UB");
    s.set_player_mana_pool(0, "UUBB");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, shinobi, 0);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    let [on_field] = s.battlefield_permanents_named(0, "Fallen Shinobi")[..] else {
        panic!("Shinobi did not enter");
    };
    assert!(tapped(&s, on_field));
    assert!(s.game().state.permanents[ogre].is_none(), "Ogre returned");
}

/// Player 0's `attacker` is attacking player 1 and the game waits at `step`
/// with Fallen Shinobi in hand and {2}{U}{B} floating.
fn ninjutsu_at(
    attacker: &str,
    opposing: &[&str],
    step: StepKind,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
    managym::state::game_object::ObjectId,
) {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup};
    use crate::support::play::attack_with;
    let mut names = vec!["Fallen Shinobi", attacker];
    names.extend_from_slice(opposing);
    let mut s = combat_priority_setup(&names);
    let creature = s.force_permanent_on_battlefield(0, attacker);
    clear_summoning_sickness(&mut s, creature);
    for name in opposing {
        s.force_permanent_on_battlefield(1, name);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, creature);
    s.advance_to_active_step(0, step);
    let shinobi = force_new_card_in_hand(&mut s, 0, "Fallen Shinobi");
    s.set_player_mana_pool(0, "UUBB");
    if s.action_space().kind == ActionSpaceKind::Priority {
        s.game_mut().scenario_refresh_priority().unwrap();
    }
    (s, creature, shinobi)
}

fn ninjutsu_offered(
    s: &crate::support::game::Scenario,
    shinobi: managym::state::game_object::ObjectId,
) -> bool {
    s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == shinobi))
}

fn ninjutsu(
    s: &mut crate::support::game::Scenario,
    shinobi: managym::state::game_object::ObjectId,
) {
    crate::support::play::activate_card(s, shinobi, 0);
    choose(s, |a| matches!(a, Action::PayCost { .. }));
}

/// CR 702.49a: ninjutsu is activated only once blockers are declared; before
/// that the attacker is neither blocked nor unblocked, and a blocked
/// attacker cannot be returned.
#[test]
fn ninjutsu_waits_for_blockers_and_needs_an_unblocked_attacker() {
    let (s, _, shinobi) = ninjutsu_at("Gray Ogre", &[], StepKind::DeclareAttackers);
    assert!(!ninjutsu_offered(&s, shinobi));
    let (s, _, shinobi) = ninjutsu_at("Gray Ogre", &[], StepKind::DeclareBlockers);
    assert!(ninjutsu_offered(&s, shinobi));
    let (mut s, _, shinobi) = ninjutsu_at("Gray Ogre", &["Gray Ogre"], StepKind::DeclareBlockers);
    choose(&mut s, |a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    crate::support::play::pass_until(&mut s, ActionSpaceKind::Priority);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !ninjutsu_offered(&s, shinobi),
        "a blocked attacker cannot be returned"
    );
}

/// Ruling: the Ninja stays in hand until the ability resolves; if it leaves
/// first, it never enters the battlefield.
#[test]
fn ninjutsu_ninja_that_left_hand_in_response_does_not_enter() {
    let (mut s, ogre, shinobi) = ninjutsu_at("Gray Ogre", &[], StepKind::DeclareBlockers);
    ninjutsu(&mut s, shinobi);
    assert_eq!(zone_of(&s, shinobi), Some(ZoneType::Hand));
    crate::support::game::move_card(&mut s, shinobi, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Fallen Shinobi")
        .is_empty());
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "the cost still returned the Ogre"
    );
}

/// Ruling: ninjutsu may wait for the end-of-combat step, but then all combat
/// damage is already dealt and the Ninja deals none.
#[test]
fn ninjutsu_after_combat_damage_deals_no_damage() {
    let (mut s, _, shinobi) = ninjutsu_at("Gray Ogre", &[], StepKind::EndOfCombat);
    assert_eq!(s.life(1), 18);
    assert!(ninjutsu_offered(&s, shinobi));
    ninjutsu(&mut s, shinobi);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Fallen Shinobi").len(), 1);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 18);
}

/// Ruling: ninjutsu activated in the first-strike damage step puts the Ninja
/// in for the regular damage step, even though it has no first strike.
#[test]
fn ninjutsu_in_the_first_strike_step_hits_in_the_regular_step() {
    let (mut s, _, shinobi) = ninjutsu_at("Fencing Ace", &[], StepKind::CombatDamage);
    assert_eq!(s.life(1), 19, "the double striker's first hit landed");
    ninjutsu(&mut s, shinobi);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(
        s.life(1),
        14,
        "Fencing Ace left before its regular hit; the Ninja deals 5"
    );
}

/// Ruling: the Ninja enters attacking the same player but was never declared
/// as an attacker, so "whenever a creature attacks" abilities don't see it.
#[test]
fn ninjutsu_ninja_attacks_the_same_player_without_being_declared() {
    use crate::support::inspect::observed;
    let (mut s, _, shinobi) = ninjutsu_at(
        "Gray Ogre",
        &["Sabotage Strategist"],
        StepKind::DeclareBlockers,
    );
    // Sabotage Strategist's attack trigger shrank only the declared Ogre.
    s.set_player_mana_pool(0, "UUBB");
    while s.action_space().kind != ActionSpaceKind::Priority {
        choose(&mut s, |a| {
            matches!(a, Action::DeclareBlocker { attacker: None, .. })
        });
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    if !ninjutsu_offered(&s, shinobi) {
        panic!("{:?}", s.action_space().kind);
    }
    ninjutsu(&mut s, shinobi);
    settle(&mut s);
    let [ninja] = s.battlefield_permanents_named(0, "Fallen Shinobi")[..] else {
        panic!("Shinobi entered");
    };
    assert_eq!(
        observed(&s, ninja).power,
        5,
        "no attack trigger shrank the Ninja"
    );
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(
        s.life(1),
        20 - 5,
        "it attacked the same player the Ogre did"
    );
}

fn shinobi_exiling(
    top: &[&str],
) -> (
    crate::support::game::Scenario,
    Vec<managym::state::game_object::ObjectId>,
) {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup, pin_library_top};
    use crate::support::play::{attack_with, pass_until};
    let mut names = vec!["Fallen Shinobi"];
    names.extend_from_slice(top);
    let mut s = combat_priority_setup(&names);
    let shinobi = s.force_permanent_on_battlefield(0, "Fallen Shinobi");
    clear_summoning_sickness(&mut s, shinobi);
    let cards = pin_library_top(&mut s, 1, top);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, shinobi);
    for _ in 0..30 {
        if zone_of(&s, cards[0]) == Some(ZoneType::Exile) {
            break;
        }
        s.pass_priority();
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, cards)
}

/// Ruling: Fallen Shinobi's permission doesn't change timing: the exiled
/// sorcery and land wait for a main phase, and uncast cards stay in exile.
#[test]
fn fallen_shinobi_exiled_cards_keep_their_timing_and_stay_exiled() {
    use crate::support::inspect::{can_cast, can_play_land};
    let (mut s, cards) = shinobi_exiling(&["Divination", "Forest", "Gray Ogre"]);
    let [divination, forest, _] = cards[..] else {
        panic!("three pinned cards");
    };
    assert_eq!(zone_of(&s, divination), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    assert!(
        !can_cast(&s, divination),
        "a sorcery waits for a main phase"
    );
    assert!(!can_play_land(&s, forest), "a land waits for a main phase");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, divination));
    assert!(can_play_land(&s, forest));
    s.advance_to_active_step(1, StepKind::Upkeep);
    for card in [divination, forest] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
}

#[test]
fn fiery_islet_pays_life_for_mana_and_sacrifices_to_draw() {
    crate::support::play::check_horizon_land("Fiery Islet", "UR");
}

#[test]
fn nurturing_peatland_pays_life_for_mana_and_sacrifices_to_draw() {
    crate::support::play::check_horizon_land("Nurturing Peatland", "BG");
}

#[test]
fn silent_clearing_pays_life_for_mana_and_sacrifices_to_draw() {
    crate::support::play::check_horizon_land("Silent Clearing", "WB");
}

#[test]
fn red_talismans_ping_only_for_colored_mana() {
    use crate::support::cards::talisman_pings_only_for_colored_mana;
    talisman_pings_only_for_colored_mana("Talisman of Conviction", ["R", "W"]);
    talisman_pings_only_for_colored_mana("Talisman of Creativity", ["U", "R"]);
}

#[test]
fn waterlogged_grove_pays_life_for_mana_and_sacrifices_to_draw() {
    crate::support::play::check_horizon_land("Waterlogged Grove", "GU");
}

#[test]
fn hexdrinker_levels_only_as_a_sorcery_even_past_the_last_symbol() {
    use crate::support::inspect::{counters_of, observed};

    let mut s = five_color_setup(&["Hexdrinker"]);
    let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
    let level_up =
        |a: &Action| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == snake);
    s.set_player_mana_pool(0, "10");
    for level in 0..=9 {
        let (pt, protection) = match level {
            0..=2 => ((2, 1), vec![]),
            3..=7 => ((4, 4), vec!["instant"]),
            _ => ((6, 6), vec!["everything"]),
        };
        assert_eq!(counters_of(&s, snake, CounterKind::Level), level);
        assert_eq!(s.game().characteristics(snake).pt(), pt);
        assert_eq!(observed(&s, snake).protection_from, protection);
        if level < 9 {
            activate(&mut s, snake, 0);
            crate::support::play::spend_colorless(&mut s);
            assert!(!has_action(&s, level_up));
            settle(&mut s);
        }
    }
    assert!(has_action(&s, level_up));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(&s, level_up));
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(0, "1");
    s.pass_priority();
    assert!(!has_action(&s, level_up));
}

#[test]
fn hexdrinker_level_symbol_keeps_its_entry_timestamp_after_scale_up() {
    let mut s = five_color_setup(&["Hexdrinker", "Scale Up"]);
    let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
    set_counters(&mut s, snake, CounterKind::Level, 7);
    let scale = force_new_card_in_hand(&mut s, 0, "Scale Up");
    s.set_player_mana_pool(0, "1G");
    cast_profile(&mut s, scale, SpellProfile::Front);
    assert!(s.choose_target(Target::Permanent(snake)));
    settle(&mut s);
    activate(&mut s, snake, 0);
    settle(&mut s);
    assert_eq!(s.game().characteristics(snake).pt(), (6, 4));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(s.game().characteristics(snake).pt(), (6, 6));
}

#[test]
fn hexdrinker_proliferates_both_counter_kinds_through_protection_but_not_class_levels() {
    use crate::support::{
        inspect::{card_of, counters, counters_of},
        play::resolve_top,
    };

    let mut s = five_color_setup(&["Hexdrinker", "Ranger Class", "Yawgmoth, Thran Physician"]);
    let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
    let class = s.force_permanent_on_battlefield(0, "Ranger Class");
    let yawgmoth = s.force_permanent_on_battlefield(0, "Yawgmoth, Thran Physician");
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, class, 0);
    settle(&mut s);
    set_counters(&mut s, snake, CounterKind::Level, 7);
    set_counters(&mut s, snake, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, yawgmoth, CounterKind::Stun, 1);
    assert_eq!(s.game().characteristics(snake).pt(), (5, 5));
    for (level, plus_ones) in [(8, 2), (9, 3)] {
        force_new_card_in_hand(&mut s, 0, "Forest");
        force_new_card_in_hand(&mut s, 0, "Island");
        s.set_player_mana_pool(0, "BB");
        activate(&mut s, yawgmoth, 1);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(snake)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(counters_of(&s, snake, CounterKind::Level), level);
        assert_eq!(counters(&s, snake), plus_ones);
        assert_eq!(
            s.game().characteristics(snake).pt(),
            (6 + plus_ones, 6 + plus_ones)
        );
        assert_eq!(s.game().class_level(card_of(&s, class)), 2);
    }
}

#[test]
fn hexdrinker_protection_stops_instant_targets_and_untargeted_damage() {
    use crate::support::inspect::permanent;

    for level in [3, 8] {
        let mut s = five_color_setup(&[
            "Hexdrinker",
            "Craw Wurm",
            "Fuel the Flames",
            "Lightning Bolt",
            "Giant Growth",
        ]);
        let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        set_counters(&mut s, snake, CounterKind::Level, level);
        for spell in ["Lightning Bolt", "Giant Growth"] {
            let mut attempt = s.clone();
            cast(&mut attempt, spell);
            let targets = offered_targets(&attempt);
            assert!(targets.contains(&Target::Permanent(wurm)));
            assert!(!targets.contains(&Target::Permanent(snake)));
        }
        cast(&mut s, "Fuel the Flames");
        settle(&mut s);
        assert_eq!(permanent(&s, wurm).damage, 2);
        assert_eq!(permanent(&s, snake).damage, 0);
    }
}

#[test]
fn hexdrinker_moves_a_level_across_both_thresholds_and_clone_starts_at_zero() {
    use crate::support::{
        inspect::{counters_of, observed, permanent_of},
        play::{cast_clone_as, resolve_top},
    };
    let mut s = five_color_setup(&["Hexdrinker", "Nesting Grounds", "Clone"]);
    let from = s.force_permanent_on_battlefield(0, "Hexdrinker");
    let to = s.force_permanent_on_battlefield(1, "Hexdrinker");
    let land = s.force_permanent_on_battlefield(0, "Nesting Grounds");
    set_counters(&mut s, from, CounterKind::Level, 3);
    set_counters(&mut s, to, CounterKind::Level, 7);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, land, 0);
    for target in [from, to] {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(target)));
        }
    }
    resolve_top(&mut s);
    assert_eq!(counters_of(&s, from, CounterKind::Level), 2);
    assert_eq!(s.game().characteristics(from).pt(), (2, 1));
    assert!(observed(&s, from).protection_from.is_empty());
    assert_eq!(counters_of(&s, to, CounterKind::Level), 8);
    assert_eq!(s.game().characteristics(to).pt(), (6, 6));
    assert_eq!(observed(&s, to).protection_from, ["everything"]);
    s.set_player_mana_pool(0, "4U");
    let clone = cast_clone_as(&mut s, to);
    let copy = permanent_of(&s, clone).unwrap();
    assert_eq!(counters_of(&s, copy, CounterKind::Level), 0);
    assert_eq!(s.game().characteristics(copy).pt(), (2, 1));
    activate(&mut s, copy, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, copy, CounterKind::Level), 1);
}

#[test]
fn hexdrinker_combat_only_protection_from_everything_stops_blocks_and_damage() {
    use crate::support::{
        cards::blocks_against, game::clear_summoning_sickness, inspect::permanent,
        play::attack_with,
    };
    for level in [7, 8] {
        let mut s = five_color_setup(&["Hexdrinker", "Gray Ogre"]);
        let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        set_counters(&mut s, snake, CounterKind::Level, level);
        let legal = if level == 7 { vec![snake] } else { vec![] };
        assert_eq!(blocks_against(&mut s.clone(), snake), [(ogre, legal)]);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareBlockers);
        s.declare_block();
        s.advance_to_active_step(1, StepKind::PostcombatMain);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(permanent(&s, snake).damage, if level == 7 { 2 } else { 0 });
    }
}

#[test]
fn hexdrinker_attachments_fall_off_at_level_eight() {
    use crate::support::inspect::{card_of, permanent, permanent_of};
    let mut s = five_color_setup(&["Hexdrinker", "Gray Ogre", "Pacifism", "Dwarven Shortsword"]);
    let snake = s.force_permanent_on_battlefield(0, "Hexdrinker");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sword = s.force_permanent_on_battlefield(0, "Dwarven Shortsword");
    set_counters(&mut s, snake, CounterKind::Level, 7);
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(snake)));
    settle(&mut s);
    let aura = cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(snake)));
    settle(&mut s);
    for id in [sword, permanent_of(&s, aura).unwrap()] {
        assert_eq!(
            permanent(&s, id).attached_object(),
            Some(card_of(&s, snake))
        );
    }
    s.set_player_mana_pool(0, "1");
    activate(&mut s, snake, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    assert_eq!(permanent(&s, sword).attached_object(), None);
}

#[allow(unused_imports)]
mod archmages_charm_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    use crate::support::{
        inspect::top_spell,
        play::{choose_mode, settle},
    };

    #[test]
    fn archmages_charm_counters_a_spell() {
        let mut s = five_color_setup(&["Archmage's Charm", "Gray Ogre"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let charm = force_new_card_in_hand(&mut s, 1, "Archmage's Charm");
        s.set_player_mana_pool(0, "2R");
        s.set_player_mana_pool(1, "UUU");
        cast_card(&mut s, ogre);
        let spell = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, charm);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::StackSpell(spell)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    }

    #[test]
    fn archmages_charm_draws_two() {
        let mut s = five_color_setup(&["Archmage's Charm"]);
        let card = force_new_card_in_hand(&mut s, 0, "Archmage's Charm");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "UUU");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn archmages_charm_steals_only_nonland_permanents_with_mana_value_one_or_less() {
        let mut s = five_color_setup(&["Archmage's Charm", "Mox Diamond", "Gray Ogre"]);
        let mox = s.force_permanent_on_battlefield(1, "Mox Diamond");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let card = force_new_card_in_hand(&mut s, 0, "Archmage's Charm");
        s.set_player_mana_pool(0, "UUU");
        cast_card(&mut s, card);
        choose_mode(&mut s, 2);
        let targets = offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(mox)));
        assert!(!targets.contains(&Target::Permanent(ogre)));
        assert!(!targets.contains(&Target::Permanent(forest)));
        assert!(s.choose_target(Target::Permanent(mox)));
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Mox Diamond").len(), 1);
    }
}

#[test]
fn talisman_of_curiosity_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana(
        "Talisman of Curiosity",
        ["G", "U"],
    );
}

#[test]
fn goblin_engineer_enter_trigger_puts_a_chosen_artifact_in_the_graveyard_or_skips_search() {
    let mut s = five_color_setup(&["Goblin Engineer", "Sol Ring", "Dolmen Gate"]);
    put_onto_battlefield(&mut s, 0, "Goblin Engineer");
    pass_until(&mut s, ActionSpaceKind::Modal);
    let before = library(&s, 0);
    let mut skip = s.clone();
    choose_mode(&mut skip, 1);
    settle(&mut skip);
    assert_eq!(library(&skip, 0), before);
    skip.assert_zone_size(0, ZoneType::Graveyard, 0);

    choose_mode(&mut s, 0);
    let mut decline = s.clone();
    search_select(&mut decline, |_| false);
    decline.assert_zone_size(0, ZoneType::Graveyard, 0);
    let offered = search_select(&mut s, |name| name == "Dolmen Gate");
    assert!(offered
        .iter()
        .all(|name| name == "Sol Ring" || name == "Dolmen Gate"));
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
    let gate = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(0))[0];
    assert_eq!(s.game().state[gate].name, "Dolmen Gate");
    assert_eq!(library(&s, 0).len(), before.len() - 1);
}

fn goblin_engineer_ready(extra: &[&str]) -> (Scenario, PermanentId) {
    let mut names = vec!["Goblin Engineer"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let engineer = s.force_permanent_on_battlefield(0, "Goblin Engineer");
    clear_summoning_sickness(&mut s, engineer);
    (s, engineer)
}

/// Sacrificing an artifact returns an artifact card with mana value 3 or
/// less from the graveyard to the battlefield; mana value 4 stays put.
#[test]
fn goblin_engineer_returns_only_cheap_artifacts_from_the_graveyard() {
    use crate::support::{game::move_card, inspect::library_card};
    let (mut s, engineer) =
        goblin_engineer_ready(&["Dolmen Gate", "Hedron Archive", "Expedition Map"]);
    let map = s.force_permanent_on_battlefield(0, "Expedition Map");
    let gate = library_card(&s, 0, "Dolmen Gate");
    move_card(&mut s, gate, ZoneType::Graveyard);
    let archive = library_card(&s, 0, "Hedron Archive");
    move_card(&mut s, archive, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, engineer, 0);
    let offered = crate::support::inspect::offered_targets(&s);
    assert_eq!(
        offered.len(),
        1,
        "Hedron Archive (mana value 4) is not a target"
    );
    assert!(
        s.choose_target(offered[0]),
        "Dolmen Gate (mana value 2) is offered"
    );
    crate::support::play::select_cost_cards(&mut s);
    settle(&mut s);
    assert!(
        s.game().state.permanents[map].is_none(),
        "Expedition Map was sacrificed"
    );
    assert_eq!(zone_of(&s, gate), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, archive), Some(ZoneType::Graveyard));
}

/// An {X} artifact in the graveyard has mana value 0 (CR 202.3e) and returns.
/// The sacrificed artifact is not a legal target (it is paid for after
/// targeting, CR 601.2c/601.2h), and nothing is offered with an empty graveyard.
#[test]
fn goblin_engineer_returns_an_x_artifact_and_cannot_target_its_own_sacrifice() {
    use crate::support::{
        game::move_card,
        inspect::{can_activate, card_of, library_card},
    };
    let (mut s, engineer) = goblin_engineer_ready(&["Engineered Explosives", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, engineer), "empty graveyard: no target");

    let explosives = library_card(&s, 0, "Engineered Explosives");
    move_card(&mut s, explosives, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&s, engineer));
    activate(&mut s, engineer, 0);
    let offered = offered_targets(&s);
    assert_eq!(offered.len(), 1, "only the graveyard card is offered");
    assert!(s.choose_target(offered[0]));
    let ring_object = card_of(&s, ring);
    select_card(&mut s, ring_object);
    settle(&mut s);
    assert_eq!(zone_of(&s, explosives), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ring_object), Some(ZoneType::Graveyard));
}

/// Summoning sickness, missing {R} and no artifact to sacrifice each block it.
#[test]
fn goblin_engineer_activation_gates() {
    use crate::support::{game::move_card, inspect::library_card, play::offers_ability};
    let (mut s, engineer) = goblin_engineer_ready(&["Dolmen Gate", "Sol Ring"]);
    let gate = library_card(&s, 0, "Dolmen Gate");
    move_card(&mut s, gate, ZoneType::Graveyard);
    assert!(
        !offers_ability(&mut s, engineer, 0),
        "no artifact to sacrifice"
    );
    let sick = s.force_permanent_on_battlefield(0, "Goblin Engineer");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    assert!(!offers_ability(&mut s, sick, 0), "summoning sickness");
    assert!(offers_ability(&mut s, engineer, 0));
    s.set_player_mana_pool(0, "WWUUBBGG");
    assert!(!offers_ability(&mut s, engineer, 0), "{{R}} is required");
}

use crate::support::{
    game::plant_in_graveyard,
    inspect::{keywords, offer_labels, permanent_named, top_spell},
    play::castable,
};
use managym::state::{
    card::Keyword,
    game_object::ObjectId,
    mana::ManaRestriction,
    payment::{How, Toward},
    player::ManaPayment,
};

const HOGAAK: &str = "Hogaak, Arisen Necropolis";

fn hogaak_graveyard(s: &mut Scenario, count: usize) -> Vec<ObjectId> {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"][..count]
        .iter()
        .map(|name| plant_in_graveyard(s, 0, name))
        .collect()
}

fn convoke(s: &mut Scenario, creature: PermanentId) {
    choose(
        s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == creature),
    );
}

fn assert_hogaak_preview(s: &mut Scenario, card: ObjectId, expected: &str) {
    assert!(castable(s, card));
    let index = s
        .action_space()
        .actions
        .iter()
        .position(casts(now(s, card)))
        .unwrap();
    let frame = s.game().semantic_decision_frame().unwrap();
    let preview = s
        .game()
        .payment_preview(PlayerId(0), frame.revision, &frame.fingerprint, index)
        .unwrap();
    assert!(preview.sources.is_empty());
    assert_eq!(serde_json::to_value(preview.state).unwrap(), expected);
}

#[test]
fn hogaak_from_hand_and_graveyard_leaves_mana_unspent() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        for from_graveyard in [false, true] {
            let mut s = five_color_unfunded_setup(&[HOGAAK, "Llanowar Elves", "Infernal Vessel"]);
            s.game_mut().mana_payment[0] = mode;
            let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
            clear_summoning_sickness(&mut s, elves);
            let vessel = s.force_permanent_on_battlefield(0, "Infernal Vessel");
            let land = s.force_permanent_on_battlefield(0, "Swamp");
            let fuel = hogaak_graveyard(&mut s, 5);
            let card = if from_graveyard {
                plant_in_graveyard(&mut s, 0, HOGAAK)
            } else {
                force_new_card_in_hand(&mut s, 0, HOGAAK)
            };
            s.set_player_mana_pool(0, "5BG");
            assert_hogaak_preview(&mut s, card, "needs_choice");
            cast_card(&mut s, card);
            let context = s.game().decision_context(PlayerId(0)).unwrap();
            assert_eq!(context.mana_progress.unwrap().remaining, "{5}{B/G}{B/G}");
            let view = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
            assert!(view.continuation.iter().any(|frame| frame
                .mana_remaining
                .as_ref()
                .is_some_and(|cost| cost.cost[6] == 5 && cost.hybrid.len() == 2)));
            assert!(!has_action(&s, |a| matches!(
                a,
                Action::PayCost { .. } | Action::TapForMana { .. }
            )));
            for &id in &fuel {
                select_card(&mut s, id);
            }
            for id in [elves, vessel] {
                convoke(&mut s, id);
                assert!(tapped(&s, id));
            }
            let spell = top_spell(&s);
            assert!(spell.spent.mana().is_empty());
            assert_eq!(
                spell
                    .spent
                    .contributed(How::Tapped, Toward::Convoke)
                    .count(),
                2
            );
            assert_eq!(
                spell.spent.contributed(How::Exiled, Toward::Delve).count(),
                5
            );
            assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 7);
            assert_eq!(
                s.game().state.players[0].mana_pool.mana(),
                &Mana::parse("5BG")
            );
            assert!(!tapped(&s, land));
            for id in fuel {
                assert_eq!(zone_of(&s, id), Some(ZoneType::Exile));
            }
            settle(&mut s);
            let id = permanent_named(&s, HOGAAK);
            assert_eq!(s.game().characteristics(id).pt(), (8, 8));
            assert!(keywords(&s, id).has(Keyword::Trample));
        }
    }
}

#[test]
fn hogaak_rejects_mana_for_each_missing_pip() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&[
            "Hogaak, Arisen Necropolis",
            "Channel",
            "Llanowar Elves",
            "Gray Ogre",
            "Infernal Vessel",
        ]);
        s.game_mut().mana_payment[0] = mode;
        s.set_player_mana_pool(0, "GG");
        cast(&mut s, "Channel");
        settle(&mut s);
        let card = plant_in_graveyard(&mut s, 0, HOGAAK);
        // Channel itself is the fourth card available for delve.
        hogaak_graveyard(&mut s, 3);
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        clear_summoning_sickness(&mut s, elves);
        s.force_permanent_on_battlefield(0, "Infernal Vessel");
        s.force_permanent_on_battlefield(0, "Forest");
        s.set_player_mana_pool(0, "5BG");
        s.game_mut().state.players[0].mana_pool.add(
            &Mana::restricted_to(ManaRestriction::spell(["Avatar"]), [0, 0, 2, 0, 0, 0]),
            None,
        );
        assert!(!castable(&mut s, card), "cannot delve Hogaak itself");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(castable(&mut s, card), "red can convoke generic");
        let mut paid = s.clone();
        cast_card(&mut paid, card);
        convoke(&mut paid, ogre);
        assert!(tapped(&paid, ogre));
        s.allow_priority_floats();
        crate::support::play::tap_for_mana(&mut s, elves);
        assert!(tapped(&s, elves));
        plant_in_graveyard(&mut s, 0, "Mountain");
        plant_in_graveyard(&mut s, 0, "Forest");
        assert!(
            !castable(&mut s, card),
            "red, delve and mana cannot pay the second hybrid"
        );
    }
}

#[test]
fn hogaak_pays_the_modified_total_and_keeps_mana_value_seven() {
    use managym::state::{
        card::StaticAbility,
        cost_modification::{CostModification, CostSubject},
    };
    for generic in [3, 6] {
        let mut s = five_color_unfunded_setup(&[
            HOGAAK,
            "Runeclaw Bear",
            "Hill Giant",
            "Heartless Summoning",
        ]);
        let card = force_new_card_in_hand(&mut s, 0, HOGAAK);
        if generic == 3 {
            s.force_permanent_on_battlefield(0, "Heartless Summoning");
        } else {
            s.game_mut().state[card]
                .statics
                .push(StaticAbility::CostModification(
                    CostModification::increase(CostSubject::This, 1).into(),
                ));
        }
        let bears = [0, 1].map(|_| s.force_permanent_on_battlefield(0, "Runeclaw Bear"));
        s.set_player_mana_pool(0, "6BG");
        let mut fuel = hogaak_graveyard(&mut s, generic - 1);
        assert!(!castable(&mut s, card));
        fuel.push(plant_in_graveyard(&mut s, 0, "Hill Giant"));
        cast_card(&mut s, card);
        assert_eq!(
            s.game()
                .decision_context(PlayerId(0))
                .unwrap()
                .mana_progress
                .unwrap()
                .remaining,
            format!("{{{generic}}}{{B/G}}{{B/G}}")
        );
        for id in fuel {
            select_card(&mut s, id);
        }
        for bear in bears {
            convoke(&mut s, bear);
        }
        let spell = top_spell(&s);
        assert!(spell.spent.mana().is_empty());
        assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 7);
    }

    let mut s = five_color_unfunded_setup(&[HOGAAK, "Omniscience"]);
    s.force_permanent_on_battlefield(0, "Omniscience");
    let card = force_new_card_in_hand(&mut s, 0, HOGAAK);
    assert_hogaak_preview(&mut s, card, "exact");
    cast_card(&mut s, card);
    let spell = top_spell(&s);
    assert!(spell.spent.mana().is_empty());
    assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 7);
}

#[test]
fn hogaak_alternative_mana_cost_still_requires_convoke() {
    use managym::state::{ability::PaymentCost, card::AlternativeCost, mana::ManaCost};
    let creatures = [
        "Savannah Lions",
        "Wind Drake",
        "Infernal Vessel",
        "Gray Ogre",
        "Runeclaw Bear",
    ];
    let mut deck = creatures.to_vec();
    deck.push(HOGAAK);
    let mut s = five_color_unfunded_setup(&deck);
    let card = force_new_card_in_hand(&mut s, 0, HOGAAK);
    s.game_mut().state[card]
        .alternative_costs
        .push(AlternativeCost::Pay {
            cost: PaymentCost::Mana(ManaCost::parse("{W}{U}{B}{R}{G}")).into(),
            condition: None,
            cast_with: None,
        });
    s.set_player_mana_pool(0, "WUBRG");
    let mut taps = Vec::new();
    for name in creatures {
        assert!(!castable(&mut s, card));
        taps.push(s.force_permanent_on_battlefield(0, name));
    }
    cast_card(&mut s, card);
    for id in taps {
        convoke(&mut s, id);
    }
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("WUBRG")
    );
    assert!(top_spell(&s).spent.mana().is_empty());
}

#[test]
fn hogaak_spending_permission_preserves_hybrid_and_life_options() {
    let krrik = "K'rrik, Son of Yawgmoth";
    let vizier = "Vizier of the Menagerie";
    let mut s = five_color_unfunded_setup(&[HOGAAK, krrik, vizier]);
    let green = s.force_permanent_on_battlefield(0, vizier);
    let fuel = hogaak_graveyard(&mut s, 5);
    let card = force_new_card_in_hand(&mut s, 0, HOGAAK);
    s.set_player_mana_pool(0, "5UU");
    assert!(!castable(&mut s, card));
    s.force_permanent_on_battlefield(0, krrik);
    cast_card(&mut s, card);
    for id in fuel {
        select_card(&mut s, id);
    }
    convoke(&mut s, green);
    let labels = offer_labels(&s);
    let index = labels
        .iter()
        .position(|label| label.contains("Pay 2 life for {B/G}"))
        .unwrap_or_else(|| panic!("{labels:?}"));
    s.step_action(index);
    assert_eq!(s.life(0), 18);
    assert_eq!(top_spell(&s).spent.life(), 2);
    assert!(top_spell(&s).spent.mana().is_empty());
}

#[test]
fn hogaak_tower_sacrifice_feeds_delve_without_spending_the_mana() {
    use crate::support::inspect::card_of;
    let mut s =
        five_color_unfunded_setup(&[HOGAAK, "Phyrexian Tower", "Gray Ogre", "Runeclaw Bear"]);
    let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    let sacrifice = card_of(&s, ogre);
    let bears = [0, 1].map(|_| s.force_permanent_on_battlefield(0, "Runeclaw Bear"));
    let fuel = hogaak_graveyard(&mut s, 4);
    cast(&mut s, HOGAAK);
    activate(&mut s, tower, 0);
    if zone_of(&s, sacrifice) == Some(ZoneType::Battlefield) {
        select_card(&mut s, sacrifice);
    }
    choose_mode(&mut s, 0);
    for id in fuel.into_iter().chain([sacrifice]) {
        select_card(&mut s, id);
    }
    for bear in bears {
        convoke(&mut s, bear);
    }
    assert_eq!(zone_of(&s, sacrifice), Some(ZoneType::Exile));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("BB")
    );
    assert!(top_spell(&s).spent.mana().is_empty());
}

#[test]
fn hogaak_does_not_change_other_casts_or_their_payment_order() {
    use crate::support::play::pay_rest;
    for (name, pool, mana) in [("Siege Wurm", "5GG", 7), ("Treasure Cruise", "7U", 8)] {
        let mut s = five_color_unfunded_setup(&[HOGAAK, name, "Runeclaw Bear"]);
        s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        plant_in_graveyard(&mut s, 0, "Island");
        s.set_player_mana_pool(0, pool);
        let spell = force_new_card_in_hand(&mut s, 0, name);
        let mut other = s.clone();
        force_new_card_in_hand(&mut other, 0, HOGAAK);
        for mode in [ManaPayment::Auto, ManaPayment::Manual] {
            let mut s = s.clone();
            let mut other = other.clone();
            for game in [&mut s, &mut other] {
                game.game_mut().mana_payment[0] = mode;
                game.game_mut().scenario_refresh_priority().unwrap();
            }
            assert_eq!(s.action_space().actions, other.action_space().actions);
            assert_eq!(offer_labels(&s), offer_labels(&other));
            cast_card(&mut s, spell);
            cast_card(&mut other, spell);
            assert_eq!(s.action_space().actions, other.action_space().actions);
            assert_eq!(offer_labels(&s), offer_labels(&other));
            pay_rest(&mut other);
            assert_eq!(top_spell(&other).spent.mana().len(), mana);
        }
    }
}

#[test]
fn granted_convoke_hybrid_pips_mix_with_mana() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&[
            "Eirdu, Carrier of Dawn",
            "Eclipsed Elf",
            "Runeclaw Bear",
            "Infernal Vessel",
        ]);
        s.game_mut().mana_payment[0] = mode;
        s.force_permanent_on_battlefield(0, "Eirdu, Carrier of Dawn");
        let green = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let black = s.force_permanent_on_battlefield(0, "Infernal Vessel");
        s.set_player_mana_pool(0, "G");
        cast(&mut s, "Eclipsed Elf");
        convoke(&mut s, green);
        convoke(&mut s, black);
        let spent = &top_spell(&s).spent;
        assert_eq!(spent.mana().len(), 1);
        assert_eq!(spent.contributed(How::Tapped, Toward::Convoke).count(), 2);
    }
}

mod plague_engineer {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, choose_entry_value, pay_rest, resolve_top, select_card},
    };
    use managym::state::permanent::ValueChoice;

    fn pt(
        s: &crate::support::game::Scenario,
        id: managym::state::game_object::PermanentId,
    ) -> (i32, i32) {
        s.game().characteristics(id).pt()
    }

    /// The type is chosen as it enters, and only the opponents' creatures of
    /// that type shrink.
    #[test]
    fn shrinks_only_opposing_creatures_of_the_chosen_type() {
        let mut s = five_color_setup(&["Plague Engineer", "Hill Giant", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Plague Engineer");
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Giant");
        assert_eq!(pt(&s, mine), (3, 3));
        assert_eq!(pt(&s, theirs), (2, 2));
        assert_eq!(pt(&s, ogre), (2, 2));
    }

    #[test]
    fn opposing_one_toughness_creatures_die_together() {
        let mut s = five_color_setup(&["Plague Engineer", "Llanowar Elves"]);
        for player in 0..2 {
            for _ in 0..2 {
                s.force_permanent_on_battlefield(player, "Llanowar Elves");
            }
        }
        cast(&mut s, "Plague Engineer");
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Elf");
        crate::support::play::settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 2);
        assert_eq!(s.zone_size(1, managym::state::zone::ZoneType::Graveyard), 2);
    }

    fn monks_after_two_spells(chosen: &str) -> usize {
        use crate::support::play::settle;
        let mut s = five_color_setup(&["Plague Engineer", "Cori-Steel Cutter", "Raging Goblin"]);
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        let engineer = s.force_permanent_on_battlefield(1, "Plague Engineer");
        s.game_mut().state.permanents[engineer]
            .as_mut()
            .unwrap()
            .chosen = Some(ValueChoice::CreatureType(chosen.into()).into());
        s.force_permanent_on_battlefield(0, "Cori-Steel Cutter");
        cast(&mut s, "Raging Goblin");
        settle(&mut s);
        cast(&mut s, "Raging Goblin");
        resolve_top(&mut s);
        let monk = s.battlefield_permanents_named(0, "Monk Token")[0];
        let monk_card = card_of(&s, monk);
        select_card(&mut s, monk_card);
        settle(&mut s);
        s.battlefield_permanents_named(0, "Monk Token").len()
    }

    /// Cranial Insertion #4389 q16: with Monk chosen, Cori-Steel Cutter's Monk
    /// enters as 0/0 but nobody checks state-based actions before the trigger
    /// attaches the Equipment (CR 704.3), so +1/+1 keeps it alive.
    #[test]
    fn cori_steel_cutters_monk_survives_under_the_engineer() {
        assert_eq!(monks_after_two_spells("Elf"), 1);
        assert_eq!(monks_after_two_spells("Monk"), 1);
    }
}

#[test]
fn white_black_and_black_green_talismans_ping_only_for_colored_mana() {
    use crate::support::cards::talisman_pings_only_for_colored_mana;
    talisman_pings_only_for_colored_mana("Talisman of Hierarchy", ["W", "B"]);
    talisman_pings_only_for_colored_mana("Talisman of Resilience", ["B", "G"]);
}

/// Soulherder: a creature exiled from the battlefield grows it, and its
/// end-step flicker (which exiles) therefore triggers itself.
#[test]
fn soulherder_flickers_another_creature_at_end_step_and_counts_the_exile() {
    let mut s = five_color_setup(&["Soulherder", "Gray Ogre"]);
    let herder = s.force_permanent_on_battlefield(0, "Soulherder");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = crate::support::inspect::card_of(&s, ogre);
    s.advance_to_step(StepKind::End);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(crate::support::inspect::counters(&s, herder), 1);
    assert_eq!(
        zone_of(&s, now(&s, card)),
        Some(managym::state::zone::ZoneType::Battlefield)
    );
}

/// Oracle ruling: targets for every end-step trigger are chosen as they go on
/// the stack, so Soulherder can exile a creature that unearth would exile.
#[test]
fn soulherder_can_flicker_an_unearthed_creature_before_unearth_exiles_it() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{activate_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Soulherder", "Scrapwork Mutt"]);
    s.force_permanent_on_battlefield(0, "Soulherder");
    let mutt = plant_in_graveyard(&mut s, 0, "Scrapwork Mutt");
    s.set_player_mana_pool(0, "1R");
    activate_card(&mut s, mutt, 0);
    settle(&mut s);
    s.advance_to_step(StepKind::End);
    for _ in 0..4 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            break;
        }
        if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
            continue;
        }
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::Priority,
            "{:?}",
            s.action_space().actions
        );
        s.pass_priority();
    }
    let _ = spend_colorless;
    let offered = offered_targets(&s);
    let target = s.battlefield_permanents_named(0, "Scrapwork Mutt")[0];
    assert!(offered.contains(&Target::Permanent(target)), "{offered:?}");
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Scrapwork Mutt").len(), 1);
}

/// Magmatic Sinkhole: delve pays the generic part only.
mod magmatic_sinkhole {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        play::castable,
    };

    #[test]
    fn delve_makes_it_castable_for_one_red_mana() {
        let mut s = five_color_unfunded_setup(&[
            "Magmatic Sinkhole",
            "Gray Ogre",
            "Bear Cub",
            "Llanowar Elves",
        ]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Magmatic Sinkhole");
        s.set_player_mana_pool(0, "R");
        assert!(!castable(&mut s, spell));
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Bear Cub");
        }
        plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        s.set_player_mana_pool(0, "R");
        assert!(castable(&mut s, spell));
    }

    /// Delve pays the generic mana and the spell deals 5 damage to the target creature.
    #[test]
    fn delved_cast_deals_five_damage() {
        use crate::support::play::{cast_card, pay_rest, settle};
        use managym::state::game_object::Target;
        let mut s = five_color_unfunded_setup(&[
            "Magmatic Sinkhole",
            "Craw Wurm",
            "Bear Cub",
            "Llanowar Elves",
        ]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Bear Cub");
        }
        plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        let spell = force_new_card_in_hand(&mut s, 0, "Magmatic Sinkhole");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(wurm)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    }
}
