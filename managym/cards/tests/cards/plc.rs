//! Planar Chaos card behavior.
use crate::support::game::{
    five_color_setup, force_new_card_in_hand, set_counters, until_end_of_turn, Scenario,
};
use crate::support::inspect::{card_of, zone_of};
use crate::support::play::{activate_card, cast, settle};
use managym::state::{
    card::{Keyword, Keywords, ReplacementEffect},
    effect::Modification,
    game_object::{ObjectId, PermanentId, Target},
    permanent::CounterKind,
    zone::ZoneType,
};

fn pongify(s: &mut Scenario, victim: PermanentId) -> ObjectId {
    let card = card_of(s, victim);
    cast(s, "Pongify");
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(s);
    card
}

fn facing_an_ogre() -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&["Pongify", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    (s, ogre)
}

fn apes(s: &Scenario, player: usize) -> usize {
    s.battlefield_permanents_named(player, "Ape Token").len()
}

#[test]
fn pongify_gives_the_destroyed_creatures_controller_a_three_three_ape() {
    let (mut s, ogre) = facing_an_ogre();
    let card = pongify(&mut s, ogre);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!((apes(&s, 0), apes(&s, 1)), (0, 1));
    let ape = s.battlefield_permanents_named(1, "Ape Token")[0];
    let view = s.game().characteristics(ape);
    assert_eq!((view.power, view.toughness), (3, 3));
}

#[test]
fn pongify_ignores_regeneration() {
    let (mut s, ogre) = facing_an_ogre();
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::Replacement(Box::new(ReplacementEffect::Regenerate)),
    );
    let card = pongify(&mut s, ogre);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn pongify_is_still_stopped_by_a_shield_counter() {
    let (mut s, ogre) = facing_an_ogre();
    set_counters(&mut s, ogre, CounterKind::Shield, 1);
    let card = pongify(&mut s, ogre);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

/// An illegal target stops the whole spell; a legal target that survives
/// still gets its controller an Ape.
#[test]
fn pongify_makes_an_ape_only_if_it_resolves() {
    let (mut s, ogre) = facing_an_ogre();
    cast(&mut s, "Pongify");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let card = card_of(&s, ogre);
    crate::support::game::move_card(&mut s, card, ZoneType::Hand);
    settle(&mut s);
    assert_eq!((apes(&s, 0), apes(&s, 1)), (0, 0));

    let (mut s, ogre) = facing_an_ogre();
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    let card = pongify(&mut s, ogre);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(apes(&s, 1), 1);
}

/// CR 702.63a, 603.6c. The last upkeep counter causes a sacrifice and a separate leave trigger.
#[test]
fn keldon_marauders_hits_on_entry_and_after_vanishing() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast, settle_targeting_opponent, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Keldon Marauders"]);
    let card = cast(&mut s, "Keldon Marauders");
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.life(1), 19);
    let id = permanent_named(&s, "Keldon Marauders");
    assert_eq!(counters_of(&s, id, CounterKind::Time), 2);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(counters_of(&s, id, CounterKind::Time), 1);
    s.advance_until(
        |s| offered_targets(s).contains(&Target::Player(PlayerId(1))),
        "missing leave trigger".into(),
    );
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    settle_targeting_opponent(&mut s);
    assert_eq!(s.life(1), 18);
}

#[test]
fn magus_of_the_library_draws_only_with_exactly_seven_cards_in_hand() {
    use crate::support::{game::clear_hand, game::force_new_card_in_hand, inspect::can_activate};
    let mut s = five_color_setup(&["Magus of the Library", "Gray Ogre", "Craw Wurm"]);
    let magus = s.force_permanent_on_battlefield(0, "Magus of the Library");
    crate::support::game::clear_summoning_sickness(&mut s, magus);
    clear_hand(&mut s, 0);
    for _ in 0..4 {
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    }
    for _ in 0..2 {
        force_new_card_in_hand(&mut s, 0, "Craw Wurm");
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let draw_offered = |s: &Scenario| {
        crate::support::inspect::offer_labels(s)
            .iter()
            .any(|label| label == "PriorityActivateAbility")
    };
    let _ = can_activate;
    assert!(!draw_offered(&s));
    force_new_card_in_hand(&mut s, 0, "Craw Wurm");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(draw_offered(&s));
}

fn dawn_charm_mode(s: &mut Scenario, wanted: usize) {
    use managym::agent::action::Action;
    crate::support::play::choose(
        s,
        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == wanted),
    );
}

/// Dawn Charm's third mode counters a spell that targets you (CR 115.1) and
/// is not offered against a spell aimed only at the opponent.
#[test]
fn dawn_charm_counters_only_a_spell_that_targets_you() {
    for (victim, countered) in [(0, true), (1, false)] {
        let mut s = five_color_setup(&["Dawn Charm", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "RWW");
        cast(&mut s, "Lightning Bolt");
        assert!(
            s.choose_target(Target::Player(managym::state::game_object::PlayerId(
                victim
            )))
        );
        let bolt = crate::support::inspect::top_spell(&s).object;
        cast(&mut s, "Dawn Charm");
        let modes: Vec<usize> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                managym::agent::action::Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect();
        assert_eq!(modes.contains(&2), countered, "victim {victim}: {modes:?}");
        if !countered {
            continue;
        }
        dawn_charm_mode(&mut s, 2);
        assert!(s.choose_target(Target::StackSpell(bolt)));
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
        assert_eq!(s.life(0), 20, "the countered Bolt dealt no damage");
    }
}

/// Dawn Charm's counter mode accepts a spell with several targets when at
/// least one of them is you; one aimed at a creature and the opponent is not.
#[test]
fn dawn_charm_counters_a_spell_with_you_among_several_targets() {
    use managym::state::game_object::PlayerId;
    for (second, countered) in [(PlayerId(0), true), (PlayerId(1), false)] {
        let mut s = five_color_setup(&["Dawn Charm", "Arc Trail", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Arc Trail");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Player(second)));
        let trail = crate::support::inspect::top_spell(&s).object;
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Dawn Charm");
        let modes: Vec<usize> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                managym::agent::action::Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect();
        assert_eq!(modes.contains(&2), countered, "{second:?}: {modes:?}");
        if !countered {
            continue;
        }
        dawn_charm_mode(&mut s, 2);
        assert!(s.choose_target(Target::StackSpell(trail)));
        settle(&mut s);
        assert_eq!(zone_of(&s, trail), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }
}

/// Dawn Charm's first mode prevents all combat damage this turn (CR 615.1).
#[test]
fn dawn_charm_prevents_combat_damage() {
    use managym::agent::action::ActionSpaceKind;
    for charmed in [false, true] {
        let mut s = five_color_setup(&["Dawn Charm", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::attack_with(&mut s, ogre);
        if charmed {
            s.set_player_mana_pool(0, "1W");
            cast(&mut s, "Dawn Charm");
            dawn_charm_mode(&mut s, 0);
            settle(&mut s);
        }
        s.advance_to_step(managym::flow::turn::StepKind::PostcombatMain);
        assert_eq!(s.life(1), if charmed { 20 } else { 18 });
    }
}

/// Dawn Charm's second mode regenerates a creature that would be destroyed
/// by combat damage (CR 701.19a): it survives, tapped and removed from combat.
#[test]
fn dawn_charm_regenerates_a_creature_in_combat() {
    use managym::agent::action::ActionSpaceKind;
    for charmed in [false, true] {
        let mut s = five_color_setup(&["Dawn Charm", "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::attack_with(&mut s, ogre);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        if charmed {
            s.set_player_mana_pool(0, "1W");
            cast(&mut s, "Dawn Charm");
            dawn_charm_mode(&mut s, 1);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
        }
        s.advance_to_step(managym::flow::turn::StepKind::PostcombatMain);
        assert_eq!(s.game().state.permanents[ogre].is_some(), charmed);
        assert_eq!(s.life(1), 20, "the blocked Ogre deals no player damage");
    }
}

/// Mana Tithe counters a spell unless its controller pays {1} (CR 118.12a):
/// declining counters it; paying lets it resolve; one short leaves only declining.
#[test]
fn mana_tithe_counters_unless_one_is_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::{stack_spell_card, zone_of},
        play::{cast, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        state::{game_object::Target, zone::ZoneType},
    };
    let against = |spare: usize| -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_unfunded_setup(&["Mana Tithe", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = stack_spell_card(&s, "Lightning Bolt");
        s.set_player_mana_pool(0, "W");
        cast(&mut s, "Mana Tithe");
        assert!(s.choose_target(Target::StackSpell(bolt)));
        s.set_player_mana_pool(0, &spare.to_string());
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        (s, bolt)
    };
    let (mut s, bolt) = against(1);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);

    let (mut s, bolt) = against(1);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);

    let (s, _) = against(0);
    assert_eq!(s.action_space().actions.len(), 1);
    assert_eq!(
        s.action_space().actions[0].action_type(),
        ActionType::DeclineChoice
    );
}

#[test]
fn damnation_destroys_every_creature_without_regeneration() {
    let mut s = five_color_setup(&["Damnation", "Gray Ogre", "Hill Giant"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    let victims = [card_of(&s, mine), card_of(&s, theirs)];
    cast(&mut s, "Damnation");
    settle(&mut s);
    for victim in victims {
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
    }
}

/// A regeneration shield does not save a creature from Damnation (CR 701.19c).
#[test]
fn damnation_destroys_a_creature_with_a_regeneration_shield() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{card::ReplacementEffect, effect::Modification};

    let mut s = five_color_setup(&["Damnation", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let victim = card_of(&s, ogre);
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::Replacement(Box::new(ReplacementEffect::Regenerate)),
    );
    cast(&mut s, "Damnation");
    settle(&mut s);
    assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
}

/// Dead deals 2 damage to a creature; Gone returns only a creature you don't
/// control.
#[test]
fn dead_gone_halves_damage_or_bounce_an_opposing_creature() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::hand,
        play::{cast_profile, resolve_top, spend_colorless},
    };
    use managym::state::{card::SpellProfile, game_object::Target};
    let mut s = five_color_setup(&["Dead // Gone", "Hill Giant", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Dead // Gone");
    assert_eq!(s.game().state[card].mana_value_with_x(0), 4);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);

    let mut s = five_color_setup(&["Dead // Gone", "Hill Giant", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Dead // Gone");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let before = hand(&s, 1).len();
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    assert!(!s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert_eq!(hand(&s, 1).len(), before + 1);
}

/// Urborg makes every land a Swamp in addition to its other types (both
/// players', and itself), keeping names; Yavimaya does the same for Forest,
/// and with both a land gets both types.
#[test]
fn urborg_and_yavimaya_add_a_land_type_to_every_land_on_the_battlefield() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&[
        "Urborg, Tomb of Yawgmoth",
        "Yavimaya, Cradle of Growth",
        "Island",
        "Plains",
    ]);
    let island = s.force_permanent_on_battlefield(0, "Island");
    let theirs = s.force_permanent_on_battlefield(1, "Plains");
    let urborg = s.force_permanent_on_battlefield(0, "Urborg, Tomb of Yawgmoth");
    for land in [island, theirs, urborg] {
        assert!(s.game().characteristics(land).has_subtype("Swamp"));
        assert!(!s.game().characteristics(land).has_subtype("Forest"));
    }
    assert_eq!(s.game().characteristics(island).name, "Island");
    assert!(s.game().characteristics(island).has_subtype("Island"));
    let yavimaya = s.force_permanent_on_battlefield(1, "Yavimaya, Cradle of Growth");
    for land in [island, theirs, urborg, yavimaya] {
        let c = s.game().characteristics(land);
        assert!(c.has_subtype("Swamp") && c.has_subtype("Forest"));
    }
}

/// Rulings 2021-03-19 / 2021-06-18: Urborg and Yavimaya type only lands on
/// the battlefield; land cards elsewhere, and the two cards themselves off
/// the battlefield, keep their printed types.
#[test]
fn urborg_and_yavimaya_type_only_lands_on_the_battlefield() {
    use crate::support::{game::five_color_setup, inspect::card_of};
    let mut s = five_color_setup(&[
        "Urborg, Tomb of Yawgmoth",
        "Yavimaya, Cradle of Growth",
        "Island",
    ]);
    let hand_island = crate::support::game::move_to_hand(&mut s, "Island");
    let urborg = s.force_permanent_on_battlefield(0, "Urborg, Tomb of Yawgmoth");
    let yavimaya = s.force_permanent_on_battlefield(0, "Yavimaya, Cradle of Growth");
    for card in [hand_island, card_of(&s, urborg), card_of(&s, yavimaya)] {
        let printed = &s.game().state[card];
        assert!(printed
            .subtypes
            .iter()
            .all(|t| t != "Swamp" && t != "Forest"));
    }
}

/// Ruling 2021-03-19: Magus of the Moon sets Urborg to a Mountain without
/// its abilities, so no land becomes a Swamp, whichever came first.
#[test]
fn urborg_loses_its_ability_under_magus_of_the_moon_in_either_order() {
    let land = "Urborg, Tomb of Yawgmoth";
    let magus = "Magus of the Moon";
    for order in [[magus, land], [land, magus]] {
        let mut s = five_color_setup(&[land, magus, "Island"]);
        let island = s.force_permanent_on_battlefield(1, "Island");
        for name in order {
            s.force_permanent_on_battlefield(0, name);
        }
        let urborg = crate::support::inspect::permanent_named(&s, land);
        assert!(
            !s.game().characteristics(island).has_subtype("Swamp"),
            "{order:?}"
        );
        assert_eq!(
            s.game().characteristics(urborg).subtypes.as_slice(),
            ["Mountain"],
            "{order:?}"
        );
    }
}

/// Cranial Insertion 3686#q6: Urborg does not make library lands Swamps, so
/// Farseek still finds only cards whose printed types include a listed type.
#[test]
fn farseek_ignores_urborg_when_searching_the_library() {
    use crate::support::{
        game::five_color_setup,
        inspect::{library_card, offered_cards_with_aliases},
        play::cast_owned,
    };
    let mut s = five_color_setup(&[
        "Farseek",
        "Urborg, Tomb of Yawgmoth",
        "Forest",
        "Overgrown Tomb",
    ]);
    s.force_permanent_on_battlefield(1, "Urborg, Tomb of Yawgmoth");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Farseek");
    for _ in 0..30 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::SelectCard { .. }))
        {
            break;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, managym::agent::action::Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    let offered = offered_cards_with_aliases(&s);
    assert!(offered.contains(&library_card(&s, 0, "Overgrown Tomb")));
    assert!(!offered.contains(&library_card(&s, 0, "Forest")));
    assert!(!offered.contains(&library_card(&s, 0, "Urborg, Tomb of Yawgmoth")));
}

/// Rulings 2021-03-19 / 2021-06-18: Urborg and Yavimaya give every land
/// "{T}: Add {B}" / "{T}: Add {G}" as separate choices, never an additive
/// {B}{G}. An Island that also kept its own {U} ability pays one color only.
#[test]
fn urborg_and_yavimaya_grant_separate_mana_choices_not_additive_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::castable,
    };
    for (yavimaya, two_lands, castable_decay) in [
        (true, false, false),
        (true, true, true),
        (false, true, false),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Urborg, Tomb of Yawgmoth",
            "Yavimaya, Cradle of Growth",
            "Island",
            "Plains",
            "Abrupt Decay",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let urborg = s.force_permanent_on_battlefield(0, "Urborg, Tomb of Yawgmoth");
        s.game_mut().state.permanents[urborg]
            .as_mut()
            .unwrap()
            .tapped = true;
        if yavimaya {
            let y = s.force_permanent_on_battlefield(0, "Yavimaya, Cradle of Growth");
            s.game_mut().state.permanents[y].as_mut().unwrap().tapped = true;
        }
        s.force_permanent_on_battlefield(0, "Island");
        if two_lands {
            s.force_permanent_on_battlefield(0, "Plains");
        }
        let decay = move_to_hand(&mut s, "Abrupt Decay");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        assert_eq!(
            castable(&mut s, decay),
            castable_decay,
            "yavimaya {yavimaya}, two lands {two_lands}"
        );
    }
}

#[test]
fn simian_spirit_guide_mana_pays_for_a_spell_without_lands() {
    use crate::support::play::{choose, target_opponent};
    use managym::agent::action::Action;
    use managym::state::player::{ManaFloats, ManaPayment};
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Simian Spirit Guide",
            "Lightning Bolt",
        ]);
        s.game_mut().mana_floats[0] = ManaFloats::Off;
        s.game_mut().mana_payment[0] = mode;
        s.game_mut().skip_trivial = false;
        let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
        s.game_mut().scenario_refresh_priority().unwrap();
        let activate = |a: &Action| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide);
        assert!(!s.action_space().actions.iter().any(activate));
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        if mode == ManaPayment::Manual {
            choose(&mut s, activate);
        }
        assert_eq!(zone_of(&s, guide), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 0);
        assert_eq!(s.game().state.stack_objects.len(), 1);
    }
}

#[test]
fn simian_spirit_guide_can_pay_for_another_copy_but_not_itself() {
    use crate::support::play::{cast_card, castable};
    let mut s = crate::support::game::five_color_unfunded_setup(&["Simian Spirit Guide"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Forest");
    }
    let first = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    assert!(!castable(&mut s, first));
    let second = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    cast_card(&mut s, first);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Stack));
    assert_eq!(zone_of(&s, second), Some(ZoneType::Exile));
}

#[test]
fn simian_spirit_guide_cannot_pay_both_the_discard_and_the_red_pip() {
    use crate::support::play::{cast_card, castable};
    use managym::agent::action::Action;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Simian Spirit Guide",
        "Thrill of Possibility",
    ]);
    s.game_mut().skip_trivial = false;
    s.force_permanent_on_battlefield(0, "Forest");
    let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
    force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    assert!(!castable(&mut s, spell));
    let discard = force_new_card_in_hand(&mut s, 0, "Island");
    cast_card(&mut s, spell);
    assert!(
        matches!(s.action_space().actions.as_slice(), [Action::SelectCard { object, .. }] if *object == discard)
    );
}

#[test]
fn simian_spirit_guide_cannot_pay_both_the_pitch_and_thalias_tax() {
    use crate::support::play::castable;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Simian Spirit Guide",
        "Pyrokinesis",
        "Lightning Bolt",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let spell = force_new_card_in_hand(&mut s, 0, "Pyrokinesis");
    force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    assert!(!castable(&mut s, spell));
    force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(castable(&mut s, spell));
}

#[test]
fn simian_spirit_guide_auto_prefers_a_mountain() {
    let mut s =
        crate::support::game::five_color_unfunded_setup(&["Simian Spirit Guide", "Lightning Bolt"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let mountain = s.force_permanent_on_battlefield(0, "Mountain");
    let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    assert_eq!(zone_of(&s, guide), Some(ZoneType::Hand));
    assert!(s.game().state.permanents[mountain].as_ref().unwrap().tapped);
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

/// Oracle ruling: Simian Spirit Guide's mana cannot pay a cost that begins by
/// returning the Simian (ninjutsu) to hand — hand mana is not available while
/// costs are paid, so {2}{U}{B} stays unaffordable with only three other mana.
#[test]
fn simian_spirit_guide_cannot_pay_for_the_ninjutsu_that_returns_it() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;

    let mut s = combat_priority_setup(&["Fallen Shinobi", "Simian Spirit Guide"]);
    let guide = s.force_permanent_on_battlefield(0, "Simian Spirit Guide");
    clear_summoning_sickness(&mut s, guide);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, guide);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    let shinobi = force_new_card_in_hand(&mut s, 0, "Fallen Shinobi");
    // The fixture's untapped Mountain makes this three mana; counting the
    // returned Simian's own hand mana would make the {2}{U}{B} cost four.
    s.set_player_mana_pool(0, "UB");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, managym::agent::action::Action::ActivateCardAbility { object, .. } if *object == shinobi)));
}

/// CR 605.1a: the hand activation is marked as a mana ability for viewers, and
/// the opponent sees the card only after it is exiled (CR 406.3).
#[test]
fn simian_spirit_guide_activation_is_a_mana_ability_and_the_hand_stays_private() {
    use managym::agent::observation::Observation;
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Simian Spirit Guide"]);
    s.game_mut().mana_floats = [managym::state::player::ManaFloats::All; 2];
    let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
    s.game_mut().scenario_refresh_priority().unwrap();
    let mine = Observation::for_player(s.game(), PlayerId(0));
    assert!(mine.action_space.actions.iter().any(|a| a.is_mana_ability
        && a.action_type == managym::agent::action::ActionType::PriorityActivateAbility));
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    assert!(
        !theirs.to_json().contains("Simian Spirit Guide"),
        "the opponent never sees the hand card"
    );
    activate_card(&mut s, guide, 0);
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    assert!(theirs.to_json().contains("Simian Spirit Guide"));
}

/// CR 605.1a: a lock on nonmana activations leaves the hand mana ability, a
/// lock on every activation removes it.
#[test]
fn simian_spirit_guide_hand_mana_obeys_activation_locks() {
    use managym::agent::action::Action;
    use managym::state::effect::EffectDuration;
    for (lock, offered) in [
        (Modification::CantCastOrActivateNonmana, true),
        (Modification::CantCastOrActivate, false),
    ] {
        let mut s = five_color_setup(&["Simian Spirit Guide"]);
        s.game_mut().mana_floats = [managym::state::player::ManaFloats::All; 2];
        let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
        crate::support::game::player_effect(&mut s, 0, lock.clone(), EffectDuration::EndOfTurn);
        s.game_mut().scenario_refresh_priority().unwrap();
        let listed =
            s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide),
            );
        assert_eq!(listed, offered, "{lock:?}");
    }
}

/// CR 117.3c, 605.3b. After the active player passes, the opponent
/// can activate a mana ability and keep priority.
#[test]
fn simian_spirit_guide_activation_keeps_priority_with_the_activator() {
    let mut s = five_color_setup(&["Simian Spirit Guide"]);
    s.game_mut().mana_floats = [managym::state::player::ManaFloats::All; 2];
    let guide = force_new_card_in_hand(&mut s, 1, "Simian Spirit Guide");
    s.game_mut().scenario_refresh_priority().unwrap();
    let step = s.current_step();
    s.pass_priority();
    let opponent = Some(managym::state::game_object::PlayerId(1));
    assert_eq!(s.action_space().player, opponent);
    activate_card(&mut s, guide, 0);
    assert_eq!(s.action_space().player, opponent);
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority
    );
    s.pass_priority();
    assert_eq!(s.current_step(), step, "activation resets the earlier pass");
    assert_eq!(
        s.action_space().player,
        Some(managym::state::game_object::PlayerId(0))
    );
}

#[test]
fn simian_spirit_guide_pays_cascading_cataracts_upfront_fee() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{choose, pay_rest},
    };
    use managym::{agent::action::Action, flow::decision::Decision, state::player::ManaPayment};
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&[
            "Cascading Cataracts",
            "Sliver Overlord",
            "Simian Spirit Guide",
        ]);
        s.game_mut().mana_payment[0] = mode;
        s.game_mut().skip_trivial = false;
        let land = s.force_permanent_on_battlefield(0, "Cascading Cataracts");
        let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
        s.set_player_mana_pool(0, "4");
        let spell = cast(&mut s, "Sliver Overlord");
        if mode == ManaPayment::Manual {
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == land),
            );
            assert!(matches!(
                s.game().state.suspended_decision.as_ref().unwrap().decision,
                Decision::ManaUpfront { .. }
            ));
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide),
            );
            pay_rest(&mut s);
        }
        assert_eq!(zone_of(&s, guide), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Stack));
        assert_eq!(s.game().state.players[0].mana_pool.mana().total(), 0);
    }
}

#[test]
fn simian_spirit_guide_obeys_activation_locks_while_mana_tithe_resolves() {
    use crate::support::{
        game::{five_color_unfunded_setup, player_effect},
        inspect::stack_spell_card,
        play::{choose, target_opponent},
    };
    use managym::{
        agent::action::Action,
        state::{effect::EffectDuration, game_object::PlayerId, player::ManaPayment},
    };
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        for (lock, allowed) in [
            (Modification::CantCastOrActivateNonmana, true),
            (Modification::CantCastOrActivate, false),
        ] {
            let mut s =
                five_color_unfunded_setup(&["Lightning Bolt", "Mana Tithe", "Simian Spirit Guide"]);
            s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
            s.pass_priority();
            s.game_mut().mana_payment[0] = mode;
            s.game_mut().skip_trivial = false;
            s.set_player_mana_pool(0, "R");
            cast(&mut s, "Lightning Bolt");
            target_opponent(&mut s);
            let bolt = stack_spell_card(&s, "Lightning Bolt");
            s.set_player_mana_pool(0, "W");
            cast(&mut s, "Mana Tithe");
            assert!(s.choose_target(Target::StackSpell(bolt)));
            let guide = force_new_card_in_hand(&mut s, 0, "Simian Spirit Guide");
            player_effect(&mut s, 0, lock, EffectDuration::EndOfTurn);
            s.pass_priority();
            s.pass_priority();
            assert_eq!(s.action_space().player, Some(PlayerId(0)));
            assert_ne!(s.game().state.priority.holder, PlayerId(0));
            let activate = |a: &Action| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide);
            assert_eq!(s.action_space().actions.iter().any(activate), allowed);
            if allowed {
                choose(&mut s, activate);
                if s.action_space()
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::PayCost { .. }))
                {
                    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
                }
                assert_eq!(zone_of(&s, guide), Some(ZoneType::Exile));
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                assert_eq!(zone_of(&s, guide), Some(ZoneType::Hand));
            }
            settle(&mut s);
            s.assert_life(1, if allowed { 17 } else { 20 });
        }
    }
}
