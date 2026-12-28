//! Tests for cards filed in `src/m14.rs`, in card order.
use crate::support::game::{five_color_setup, force_new_card_in_hand, Scenario};
use crate::support::inspect::{counters, offered_targets, permanent_named, permanent_of, zone_of};
use crate::support::play::{
    cast_card, cast_owned, enter_and_settle, pass_until, play_and_settle, settle, spend_colorless,
};
use managym::agent::action::ActionSpaceKind;
use managym::flow::turn::StepKind;
use managym::state::game_object::{PlayerId, Target};
use managym::state::player::ManaPayment;
use managym::state::zone::ZoneType;

/// Mindsparker deals 2 damage to an opponent who casts a white or blue
/// instant or sorcery; a red instant, a blue creature and its controller's
/// own spells do nothing.
#[test]
fn mindsparker_burns_opponents_casting_white_or_blue_instants_and_sorceries() {
    let cast_by = |s: &mut Scenario, player: usize, name: &str, target: Option<Target>| {
        let card = force_new_card_in_hand(s, player, name);
        cast_card(s, card);
        if let Some(target) = target {
            assert!(s.choose_target(target));
        }
        settle(s);
    };
    let mut s = five_color_setup(&[
        "Mindsparker",
        "Consider",
        "Scout's Warning",
        "Lightning Bolt",
        "Spectral Sailor",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Mindsparker");
    cast_by(&mut s, 0, "Consider", None);
    s.assert_life(0, 20);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
    cast_by(&mut s, 1, "Consider", None);
    s.assert_life(1, 18);
    cast_by(&mut s, 1, "Scout's Warning", None);
    s.assert_life(1, 16);
    cast_by(
        &mut s,
        1,
        "Lightning Bolt",
        Some(Target::Player(PlayerId(0))),
    );
    cast_by(&mut s, 1, "Spectral Sailor", None);
    s.assert_life(1, 16);
    s.assert_life(0, 17);
}

#[test]
fn mindsparker_triggers_once_for_a_white_blue_spell_and_survives_its_countering() {
    use crate::support::play::{cast, choose_mode, resolve_top};

    let mut s = five_color_setup(&["Mindsparker", "Fatehold Charm", "Counterspell"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(1, "Mindsparker");
    s.set_player_mana_pool(1, "UU");
    let spell = cast(&mut s, "Fatehold Charm");
    choose_mode(&mut s, 0);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    let mut countered = s.clone();
    crate::counter_pending_spell(&mut countered, spell, 1);
    resolve_top(&mut countered);
    countered.assert_life(0, 18);
    assert!(countered.game().state.stack_objects.is_empty());

    resolve_top(&mut s);
    s.assert_life(0, 18);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Stack));
}

#[test]
fn token_producer_primeval_bounty() {
    let mut s = five_color_setup(&["Primeval Bounty", "Gray Ogre", "Sol Ring"]);
    enter_and_settle(&mut s, "Primeval Bounty");
    play_and_settle(&mut s, "Gray Ogre");
    let beast = permanent_named(&s, "Beast Token");
    assert_eq!(s.game().characteristics(beast).pt(), (3, 3));
    let ogre = permanent_named(&s, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_owned(&mut s, "Sol Ring");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 2);
    assert!(targets.contains(&Target::Permanent(beast)));
    assert!(targets.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(beast)));
    settle(&mut s);
    assert_eq!(counters(&s, beast), 3);
    enter_and_settle(&mut s, "Forest");
    s.assert_life(0, 23);
    assert_eq!(s.battlefield_permanents_named(0, "Beast Token"), [beast]);
}

#[test]
fn primeval_bounty_resolves_each_cast_trigger_independently_of_its_spell() {
    use crate::support::play::resolve_top;
    for creature in [true, false] {
        let mut s = five_color_setup(&["Primeval Bounty", "Gray Ogre", "Sol Ring", "Counterspell"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.set_player_mana_pool(1, "UU");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Primeval Bounty");
        let spell = cast_owned(&mut s, if creature { "Gray Ogre" } else { "Sol Ring" });
        if !creature {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        assert_eq!(s.game().state.stack_objects.len(), 2);
        let mut countered = s.clone();
        crate::counter_pending_spell(&mut countered, spell, 1);
        for branch in [&mut s, &mut countered] {
            resolve_top(branch);
            assert_eq!(
                branch.battlefield_permanents_named(0, "Beast Token").len(),
                usize::from(creature)
            );
            assert_eq!(counters(branch, ogre), if creature { 0 } else { 3 });
        }
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Stack));
    }
}

#[test]
fn rise_of_the_dark_realms_takes_every_graveyard_creature_under_the_caster() {
    let (s, moved) = crate::return_from_two_graveyards("Rise of the Dark Realms");
    let state = &s.game().state;
    for object in [moved.momo, moved.sailor, moved.drake, moved.their_sailor] {
        let permanent = permanent_of(&s, object).unwrap();
        assert_eq!(
            state.permanents[permanent].as_ref().unwrap().controller,
            PlayerId(0)
        );
    }
    assert_eq!(state[moved.their_sailor].owner, PlayerId(1));
    assert_eq!(zone_of(&s, moved.bolt), Some(ZoneType::Graveyard));
    let momo = permanent_of(&s, moved.momo).unwrap();
    assert_eq!(
        s.game().characteristics(momo).power,
        4,
        "both Sailors and the Drake entered with Momo under one controller"
    );
}

#[test]
fn cr_610_3d_banisher_priests_return_both_cards_together() {
    use crate::support::{
        game::{five_color_setup, inject_ability},
        inspect::{card_of, zone_of},
        play::{cast, enter_until_target, settle, spend_colorless},
    };
    use managym::state::{
        ability::{
            Condition, Effect, ObjectSelector, TriggerCondition, TriggerSubject, TriggeredAbility,
        },
        predicate::CardPredicate,
    };

    let mut s = five_color_setup(&[
        "Banisher Priest",
        "Day of Judgment",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let targets = ["Gray Ogre", "Hill Giant"].map(|name| s.force_permanent_on_battlefield(1, name));
    let cards = targets.map(|id| card_of(&s, id));
    // Each returning creature checks that the other is already on the battlefield.
    for card in cards {
        inject_ability(
            &mut s,
            card,
            TriggeredAbility {
                condition: TriggerCondition::EntersTheBattlefield {
                    subject: TriggerSubject::This,
                    per: managym_state::ability::Per::Object,
                },
                intervening_if: Some(Condition::at_least(
                    ObjectSelector::each_you_control(CardPredicate::creature()).count(),
                    2,
                )),
                program: vec![Effect::draw_cards(1.into())].into(),
            },
        );
    }
    let priests = targets.map(|target| {
        let priest = enter_until_target(&mut s, "Banisher Priest");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        priest
    });
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    let hand = s.zone_size(1, ZoneType::Hand);
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    settle(&mut s);
    for card in priests {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    }
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand + 2);
}

/// A Banisher Priest that leaves before its entry trigger resolves exiles
/// nothing (CR 610.3c), and a creature returning when Priest dies was not on
/// the battlefield to see it die (CR 603.10a).
#[test]
fn banisher_priest_leaving_early_exiles_nothing_and_the_returned_card_misses_its_death() {
    use crate::support::{
        game::inject_ability,
        inspect::card_of,
        play::{bolt, enter_until_target},
    };
    use managym::state::{
        ability::{Effect, TriggerCondition, TriggerSubject, TriggeredAbility},
        predicate::CardPredicate,
    };

    for early in [true, false] {
        let mut s = five_color_setup(&["Banisher Priest", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        inject_ability(
            &mut s,
            ogre_card,
            TriggeredAbility {
                condition: TriggerCondition::dies(TriggerSubject::another(
                    CardPredicate::creature(),
                )),
                intervening_if: None,
                program: vec![Effect::draw_cards(1.into())].into(),
            },
        );
        let priest_card = enter_until_target(&mut s, "Banisher Priest");
        assert!(s.choose_target(Target::Permanent(ogre)));
        if !early {
            settle(&mut s);
            assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        }
        let hand = s.zone_size(1, ZoneType::Hand);
        let priest = permanent_of(&s, priest_card).unwrap();
        if early {
            s.pass_priority(); // the trigger was placed while player 1 held priority
        }
        bolt(&mut s, priest);
        settle(&mut s);
        assert!(permanent_of(&s, priest_card).is_none());
        assert!(permanent_of(&s, ogre_card).is_some());
        let drawn = if early { 1 } else { 0 };
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand + drawn);
    }
}

/// A token copy of Banisher Priest returns its exiled card when the token is
/// exiled at the next end step. Splinter Twin stands in for Seance.
#[test]
fn banisher_priest_token_returns_its_card_when_the_token_is_exiled() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::card_of,
        play::{activate, cast},
    };

    let mut s = five_color_setup(&["Banisher Priest", "Splinter Twin", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let priest = s.force_permanent_on_battlefield(0, "Banisher Priest");
    clear_summoning_sickness(&mut s, priest);
    cast(&mut s, "Splinter Twin");
    assert!(s.choose_target(Target::Permanent(priest)));
    spend_colorless(&mut s);
    settle(&mut s);
    activate(&mut s, priest, 0);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    assert_eq!(
        s.battlefield_permanents_named(0, "Banisher Priest").len(),
        2
    );

    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(
        s.battlefield_permanents_named(0, "Banisher Priest").len(),
        1
    );
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Archangel of Thune: lifelink damage is life gain, which puts a +1/+1
/// counter on each creature its controller has.
#[test]
fn archangel_of_thune_grows_the_team_on_life_gain() {
    use crate::support::{game::clear_summoning_sickness, inspect::counters, play::attack_with};
    let mut s = five_color_setup(&["Archangel of Thune", "Gray Ogre"]);
    let angel = s.force_permanent_on_battlefield(0, "Archangel of Thune");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(0, 23);
    assert_eq!(counters(&s, angel), 1);
    assert_eq!(counters(&s, ogre), 1);
}

/// Lifelink is a separate life-gain event per creature: two lifelinkers dealing
/// combat damage together trigger Archangel of Thune twice.
#[test]
fn archangel_of_thune_triggers_once_per_lifelinking_creature() {
    use crate::support::{
        game::clear_summoning_sickness, inspect::counters, play::attack_with_group,
    };
    let mut s = five_color_setup(&["Archangel of Thune", "Healer's Hawk"]);
    let angel = s.force_permanent_on_battlefield(0, "Archangel of Thune");
    let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
    clear_summoning_sickness(&mut s, angel);
    clear_summoning_sickness(&mut s, hawk);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[angel, hawk]);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(0, 24);
    assert_eq!(counters(&s, angel), 2);
    assert_eq!(counters(&s, hawk), 2);
}

/// "Gain N life for each X" is one life-gain event (CR 119.9): three Gates make
/// Archway Angel gain six at once, so Archangel of Thune triggers only once.
#[test]
fn archangel_of_thune_triggers_once_for_a_gain_life_for_each_effect() {
    use crate::support::game::force_lands;
    let mut s = five_color_setup(&["Archangel of Thune", "Archway Angel", "Azorius Guildgate"]);
    let angel = s.force_permanent_on_battlefield(0, "Archangel of Thune");
    force_lands(&mut s, 0, "Azorius Guildgate", 3);
    enter_and_settle(&mut s, "Archway Angel");
    s.assert_life(0, 26);
    assert_eq!(counters(&s, angel), 1);
}

/// One lifelinking creature dealing damage to several blockers gains life in a
/// single event, so Archangel of Thune triggers only once.
#[test]
fn archangel_of_thune_triggers_once_when_one_lifelinker_damages_two_blockers() {
    use crate::support::{game::clear_summoning_sickness, inspect::counters, play::attack_with};
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Archangel of Thune", "Healer's Hawk"]);
    let angel = s.force_permanent_on_battlefield(0, "Archangel of Thune");
    s.force_permanent_on_battlefield(1, "Healer's Hawk");
    s.force_permanent_on_battlefield(1, "Healer's Hawk");
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, angel);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        let block = s
            .action_space()
            .actions
            .iter()
            .position(
                |a| matches!(a, Action::DeclareBlocker { attacker: Some(at), .. } if *at == angel),
            )
            .expect("each hawk blocks the Angel");
        s.step_action(block);
    }
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    // 3 damage split across the blockers is one 3-life event.
    s.assert_life(0, 23);
    assert_eq!(counters(&s, angel), 1);
}

/// Counters from the life-gain trigger arrive after state-based actions, too
/// late to save a creature dealt lethal damage in the same combat damage step.
#[test]
fn archangel_of_thune_counter_arrives_too_late_to_save_a_lethally_damaged_creature() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    let mut s = five_color_setup(&["Archangel of Thune", "Gray Ogre", "Hill Giant"]);
    let angel = s.force_permanent_on_battlefield(0, "Archangel of Thune");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, angel);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[angel, ogre]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let block = s
        .action_space()
        .actions
        .iter()
        .position(|a| {
            matches!(a, managym::agent::action::Action::DeclareBlocker { blocker, attacker: Some(at), .. }
                if *blocker == giant && *at == ogre)
        })
        .unwrap();
    s.step_action(block);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    // The 2/2 Ogre took 3 from the Giant while the Angel's lifelink triggered.
    assert!(s.game().state.permanents[ogre].is_none());
}

const SAVAGE: &str = "Savage Summoning";

#[test]
fn savage_summoning_waits_through_a_noncreature_then_stacks_on_an_exile_cast() {
    use crate::support::{
        game::{move_card, move_to_hand},
        play::{cast, castable},
    };

    let mut s = five_color_setup(&[SAVAGE, "Consider", "Squee, the Immortal", "Savannah Lions"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let squee = move_to_hand(&mut s, "Squee, the Immortal");
    let squee = move_card(&mut s, squee, ZoneType::Exile);
    let lion = move_to_hand(&mut s, "Savannah Lions");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.set_player_mana_pool(0, "10GGGWWUURRR");
    assert!(!castable(&mut s, squee));
    for _ in 0..2 {
        cast(&mut s, SAVAGE);
        settle(&mut s);
    }
    cast(&mut s, "Consider");
    settle(&mut s);
    let observation = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert!(observation.shared_effects.unwrap().iter().any(|entry| {
        entry.effect.description.as_deref().is_some_and(|text| {
            text.contains(
                "next creature spell you cast this turn can be cast as though it had flash",
            )
        })
    }));
    assert!(castable(&mut s, squee));
    cast_card(&mut s, squee);
    settle(&mut s);
    assert_eq!(counters(&s, permanent_of(&s, squee).unwrap()), 2);
    assert!(
        !castable(&mut s, lion),
        "the next creature has already been cast"
    );
}

#[test]
fn savage_summoning_and_the_creature_survive_a_counterspell_that_draws() {
    use crate::support::{
        inspect::{hand, now},
        play::{cast, choose_mode},
    };

    let mut s = five_color_setup(&[SAVAGE, "Cryptic Command", "Savannah Lions"]);
    s.set_player_mana_pool(0, "10WWUUUUUUUUGG");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for name in [SAVAGE, "Savannah Lions"] {
        let spell = cast(&mut s, name);
        cast(&mut s, "Cryptic Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(Target::StackSpell(now(&s, spell))));
        let before = hand(&s, 0).len();
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "the draw still resolves");
        if name == "Savannah Lions" {
            assert_eq!(zone_of(&s, spell), Some(ZoneType::Battlefield));
            assert_eq!(counters(&s, permanent_of(&s, spell).unwrap()), 1);
        }
    }
}

/// Elvish Mystic taps for {G}, but not the turn it arrives (CR 302.6).
#[test]
fn elvish_mystic_taps_for_green_once_it_has_been_under_control_since_the_turn_began() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::can_activate,
        play::tap_for_mana,
    };
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Elvish Mystic"]);
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "G");
    let card = enter_and_settle(&mut s, "Elvish Mystic");
    let mystic = permanent_of(&s, card).unwrap();
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, mystic));
    clear_summoning_sickness(&mut s, mystic);
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, mystic);
    assert_eq!(
        *s.game().state.players[0].mana_pool.mana(),
        Mana::parse("G")
    );
}

#[test]
fn young_pyromancer_makes_an_elemental_for_instants_and_sorceries_only() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything, spend_colorless, target_opponent},
    };

    let mut s = five_color_setup(&["Young Pyromancer", "Lightning Bolt", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Young Pyromancer");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Elemental Token")
        .is_empty());
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Elemental Token").len(),
        1
    );
}
