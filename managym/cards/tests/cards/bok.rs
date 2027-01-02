use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, set_counters, Scenario},
    inspect::{card_of, counters_of, permanent_of, tapped, zone_of},
    play::{activate, attack_with, cast, choose_mode, settle, spend_colorless},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{AttachmentTarget, PermanentId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

#[test]
fn cr_614_12_orb_of_dreams_does_not_tap_its_own_entry() {
    let mut s = five_color_setup(&["Orb of Dreams", "Gray Ogre"]);
    let orb = cast(&mut s, "Orb of Dreams");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, permanent_of(&s, orb).unwrap()));
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, permanent_of(&s, ogre).unwrap()));
}

#[test]
fn umezawas_jitte_charges_on_combat_damage_and_spends_one_per_mode() {
    let mut s = five_color_setup(&["Umezawa's Jitte", "Gray Ogre", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let jitte = s.force_permanent_on_battlefield(0, "Umezawa's Jitte");
    let bears = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, jitte, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 2);

    let life = s.life(0);
    activate(&mut s, jitte, 0);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(s.life(0), life + 2);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 1);

    activate(&mut s, jitte, 0);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(bears)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(bears).pt(), (1, 1));
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 0);
    assert!(permanent_of(&s, card_of(&s, jitte)).is_some());
}

#[test]
fn jitte_trample_combat_damage_triggers_once() {
    let mut s = five_color_setup(&[
        "Umezawa's Jitte",
        "Ulvenwald Oddity",
        "Llanowar Elves",
        "Predator Ooze",
    ]);
    let blocker = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let ooze = s.force_permanent_on_battlefield(1, "Predator Ooze");
    let blocker_card = card_of(&s, blocker);
    let jitte = attack_with_jitte(&mut s, "Ulvenwald Oddity");
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.declare_block();
    for _ in 0..2 {
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
    }
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(zone_of(&s, blocker_card), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[ooze].is_some());
    assert_eq!(s.life(1), 18);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 2);
}

#[test]
fn jitte_double_strike_triggers_twice() {
    let mut s = five_color_setup(&["Umezawa's Jitte", "Raging Redcap"]);
    let jitte = attack_with_jitte(&mut s, "Raging Redcap");
    s.advance_to_active_step(0, StepKind::CombatDamage);
    settle(&mut s);
    assert_eq!(s.current_step(), StepKind::CombatDamage);
    assert_eq!(s.life(1), 19);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 2);

    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(s.life(1), 18);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 4);
}

fn attack_with_jitte(s: &mut Scenario, creature: &str) -> PermanentId {
    let jitte = s.force_permanent_on_battlefield(0, "Umezawa's Jitte");
    let attacker = s.force_permanent_on_battlefield(0, creature);
    jitte_attach(s, jitte, attacker);
    clear_summoning_sickness(s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, attacker);
    jitte
}

fn jitte_attach(s: &mut Scenario, jitte: PermanentId, to: PermanentId) {
    let donor = card_of(s, to);
    s.game_mut().state.permanents[jitte]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(donor));
}

fn jitte_setup() -> (Scenario, PermanentId, [PermanentId; 2]) {
    let mut s = five_color_setup(&["Umezawa's Jitte", "Gray Ogre", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let jitte = s.force_permanent_on_battlefield(0, "Umezawa's Jitte");
    set_counters(&mut s, jitte, CounterKind::Charge, 1);
    (s, jitte, [first, second])
}

/// Ruling: the +2/+2 mode does not target, so it resolves for whatever
/// creature the Jitte is attached to at resolution, or for the creature it
/// last equipped if it left the battlefield (CR 608.2h, 113.7a).
#[test]
fn jitte_plus_two_resolves_unequipped_without_effect() {
    let (mut s, jitte, [first, second]) = jitte_setup();
    activate(&mut s, jitte, 0);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 0);
    assert_eq!(s.game().characteristics(first).pt(), (2, 2));
    assert_eq!(s.game().characteristics(second).pt(), (2, 2));
}

#[test]
fn jitte_plus_two_follows_the_jitte_to_a_new_creature() {
    let (mut s, jitte, [first, second]) = jitte_setup();
    jitte_attach(&mut s, jitte, first);
    activate(&mut s, jitte, 0);
    choose_mode(&mut s, 0);
    jitte_attach(&mut s, jitte, second);
    settle(&mut s);
    assert_eq!(s.game().characteristics(first).pt(), (2, 2));
    assert_eq!(s.game().characteristics(second).pt(), (4, 4));
}

#[test]
fn jitte_plus_two_uses_last_known_equipped_creature_when_the_jitte_left() {
    let (mut s, jitte, [first, second]) = jitte_setup();
    jitte_attach(&mut s, jitte, first);
    activate(&mut s, jitte, 0);
    choose_mode(&mut s, 0);
    let card = card_of(&s, jitte);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().characteristics(first).pt(), (4, 4));
    assert_eq!(s.game().characteristics(second).pt(), (2, 2));
}

#[test]
fn modal_activated_limits_and_history_follow_the_slot() {
    use crate::support::{inspect::top_activation, play::offers_ability};
    use managym::{
        agent::action::Action,
        state::ability::{Effect, Modes},
    };
    for (once_only, once_each_turn, this_turn) in [
        (true, false, false),
        (false, true, false),
        (false, false, false),
        (false, false, true),
    ] {
        let (mut s, _, [source, _]) = jitte_setup();
        let card = card_of(&s, source);
        s.game_mut().state[card].activated_abilities =
            vec![managym::state::card::ActivatedAbilityDefinition {
                restrictions: managym::state::card::ActivationRestrictions {
                    once_only,
                    once_each_turn,
                    ..Default::default()
                },
                effects: Modes {
                    modes: vec![
                        vec![Effect::gain_life(1)],
                        vec![Effect::gain_life(2)],
                        vec![Effect::gain_life(3)],
                    ],
                    unchosen: !this_turn,
                    unchosen_this_turn: this_turn,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }];
        activate(&mut s, source, 0);
        choose_mode(&mut s, 1);
        assert_eq!(top_activation(&s).bound.chosen_modes().as_slice(), [1]);
        settle(&mut s);
        assert!(!offers_ability(&mut s, source, 1));
        if once_only || once_each_turn {
            assert!(!offers_ability(&mut s, source, 0));
        } else {
            activate(&mut s, source, 0);
            let modes: Vec<_> = s
                .action_space()
                .actions
                .iter()
                .filter_map(|a| match a {
                    Action::ChooseMode { mode, .. } => Some(*mode),
                    _ => None,
                })
                .collect();
            assert_eq!(modes, [0, 2]);
            choose_mode(&mut s, 2);
            settle(&mut s);
        }
    }
}

#[test]
fn goryos_vengeance_exiles_only_the_returned_appearance() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::offered_cards,
    };
    use managym::state::card::Keyword;
    for reenter in [false, true] {
        let mut s =
            five_color_setup(&["Goryo's Vengeance", "Azusa, Lost but Seeking", "Gray Ogre"]);
        let legend = plant_in_graveyard(&mut s, 0, "Azusa, Lost but Seeking");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        cast(&mut s, "Goryo's Vengeance");
        assert!(offered_cards(&s).is_empty());
        assert!(!s.choose_target(Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(legend)));
        spend_colorless(&mut s);
        settle(&mut s);
        let entered = permanent_of(&s, legend).unwrap();
        assert!(s
            .game()
            .characteristics(entered)
            .keywords
            .has(Keyword::Haste));
        if reenter {
            let grave = move_card(&mut s, legend, ZoneType::Graveyard);
            move_card(&mut s, grave, ZoneType::Battlefield);
        }
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(
            zone_of(&s, legend),
            Some(if reenter {
                ZoneType::Battlefield
            } else {
                ZoneType::Exile
            })
        );
    }
}

/// Disrupting Shoal: X is the mana value of the blue card pitched (CR 107.3c),
/// so the payable X values are the distinct mana values in hand, gaps included.
mod disrupting_shoal {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{card_of, now, top_spell, zone_of},
        play::{cast, cast_card, choose, select_card, settle, target_opponent},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{
        game_object::{ObjectId, Target},
        zone::ZoneType,
    };

    /// Player 0 casts `spell`; player 1 holds Disrupting Shoal plus `hand`.
    fn facing(spell: &str, hand: &[&str]) -> (Scenario, ObjectId, ObjectId, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            "Disrupting Shoal",
            spell,
            "Counterspell",
            "Opt",
            "Brainstorm",
            "Giant Growth",
            "Fire // Ice",
        ]);
        let victim = cast(&mut s, spell);
        if spell == "Lightning Bolt" {
            target_opponent(&mut s);
        }
        let victim = now(&s, victim);
        s.pass_priority();
        clear_hand(&mut s, 1);
        s.set_player_mana_pool(1, "");
        let pitched = hand
            .iter()
            .map(|name| force_new_card_in_hand(&mut s, 1, name))
            .collect();
        let shoal = force_new_card_in_hand(&mut s, 1, "Disrupting Shoal");
        (s, victim, shoal, pitched)
    }

    fn x_menu(s: &Scenario) -> Vec<usize> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ChooseMode { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn x_menu_is_the_pitchable_mana_values_not_a_range() {
        // Counterspell (MV 2) and Opt (MV 1): X ∈ {1, 2}; 0 is a gap.
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Counterspell", "Opt"]);
        cast_card(&mut s, shoal);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(x_menu(&s), vec![1, 2]);
    }

    #[test]
    fn pitching_a_matching_card_counters_the_spell_and_stack_value_includes_x() {
        // Lightning Bolt is MV 1; pitch Opt (MV 1): X = 1, Shoal's MV is 1 + 2.
        let (mut s, victim, shoal, pitched) = facing("Lightning Bolt", &["Counterspell", "Opt"]);
        cast_card(&mut s, shoal);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        crate::support::play::choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::StackSpell(victim)));
        select_card(&mut s, pitched[1]);
        assert_eq!(zone_of(&s, pitched[1]), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, pitched[0]), Some(ZoneType::Hand));
        let stack = top_spell(&s);
        assert_eq!(stack.x, 1);
        // Mana value on the stack is X + 2 = 3 though no mana was spent on X,
        // so Spell Snare (mana value 2) could not target it.
        assert_eq!(s.game().state[stack.object].mana_value_with_x(stack.x), 3);
        settle(&mut s);
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
        s.assert_life(1, 20);
        let _ = ActionSpaceKind::ChooseTarget;
    }

    #[test]
    fn a_pitched_card_with_x_in_its_cost_counts_x_as_zero() {
        // Ruling f471aa625b44: the second Shoal in hand is {X}{U}{U}, mana
        // value 2 in hand, so the only payable X is 2.
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Disrupting Shoal"]);
        cast_card(&mut s, shoal);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(x_menu(&s), vec![2]);
    }

    #[test]
    fn a_split_card_is_pitched_at_its_combined_mana_value() {
        // CR 709.4b: Fire // Ice in hand has mana value 4 (blue and red).
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Fire // Ice"]);
        cast_card(&mut s, shoal);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(x_menu(&s), vec![4]);
    }

    #[test]
    fn a_mismatched_value_resolves_without_countering() {
        // Pitch Counterspell (MV 2, X = 2) against a Bolt (MV 1): Bolt lands.
        let (mut s, victim, shoal, pitched) = facing("Lightning Bolt", &["Counterspell", "Opt"]);
        cast_card(&mut s, shoal);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        crate::support::play::choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::StackSpell(victim)));
        select_card(&mut s, pitched[0]);
        settle(&mut s);
        s.assert_life(1, 17);
    }

    #[test]
    fn a_cast_prohibition_on_every_pitchable_value_leaves_no_cast_offer() {
        // Shoal's stack value is X + 2: with "can't cast spells with mana
        // value 3 or greater" every pitchable X >= 1 is illegal.
        use managym::state::{
            ability::Actor, card::StaticAbility, effect::Modification, predicate::CardPredicate,
        };
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Counterspell", "Opt"]);
        let source = s.force_permanent_on_battlefield(0, "Lightning Bolt");
        let object = card_of(&s, source);
        s.game_mut().state[object].statics = vec![StaticAbility::PlayerHas {
            who: Actor::Opponent,
            modification: Box::new(Modification::CantCast(Box::new(
                CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
            ))),
            condition: None,
            enchanted: false,
        }];
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!crate::support::play::castable(&mut s, shoal));
    }

    #[test]
    fn the_alternative_cost_prompt_names_the_exiled_card_not_a_zero_cost() {
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Counterspell", "Opt"]);
        // With mana for {X}{U}{U} the pitch is offered beside the mana cost.
        s.set_player_mana_pool(1, "UUU");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, shoal);
        let observation = managym::agent::observation::Observation::for_player(
            s.game(),
            managym::state::game_object::PlayerId(1),
        );
        let labels: Vec<_> = observation
            .action_space
            .actions
            .iter()
            .filter_map(|option| option.description.clone())
            .collect();
        assert!(
            labels
                .iter()
                .any(|l| l.contains("Exile a card from your hand")),
            "{labels:?}"
        );
        assert!(labels.iter().all(|l| !l.contains("Pay {0}")), "{labels:?}");
    }

    #[test]
    fn it_cannot_pitch_itself_or_a_nonblue_card() {
        let (mut s, _, shoal, _) = facing("Lightning Bolt", &["Giant Growth"]);
        assert!(!crate::support::play::castable(&mut s, shoal));
    }
}
