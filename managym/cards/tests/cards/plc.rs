//! Planar Chaos card behavior.
use crate::support::game::{five_color_setup, set_counters, until_end_of_turn, Scenario};
use crate::support::inspect::{card_of, zone_of};
use crate::support::play::{cast, settle};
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
