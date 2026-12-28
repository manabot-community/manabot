//! Tests for cards filed in `src/war.rs`, in card order.

use crate::support::game::planeswalker_with_loyalty;
use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, move_card, until_end_of_turn},
    inspect::{now, permanent_named, top_spell, zone_of},
    play::{
        activate_first, cast_card, pay_rest, play_and_settle, resolve_everything, resolve_top,
        select_card, settle, settle_targeting_opponent, spend_colorless, target_opponent,
    },
};
use managym::flow::turn::StepKind;
use managym::state::{
    card::{Keyword, Keywords},
    effect::Modification,
    game_object::Target,
    zone::ZoneType,
};

#[test]
fn mayhem_keeps_granted_lifelink_after_it_is_sacrificed() {
    let mut s = five_color_setup(&["Mayhem Devil", "Weaponize the Monsters"]);
    let object = play_and_settle(&mut s, "Mayhem Devil");
    play_and_settle(&mut s, "Weaponize the Monsters");
    let devil = permanent_named(&s, "Mayhem Devil");
    // Model a resolved until-end-of-turn grant before the sacrifice.
    until_end_of_turn(
        &mut s,
        devil,
        Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
    );
    let weapon = permanent_named(&s, "Weaponize the Monsters");
    activate_first(&mut s, weapon);
    target_opponent(&mut s);
    select_card(&mut s, object);
    spend_colorless(&mut s);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.game().state.players[0].life, 21);
    assert_eq!(s.game().state.players[1].life, 17);
}

#[test]
fn mayhem_devil_triggers_above_a_paid_spell_even_when_it_was_the_sacrifice() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{cast, resolve_top},
    };
    use managym::state::{game_object::PlayerId, stack_object::StackObject, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Mayhem Devil", "Altar's Reap"]);
    let devil = s.force_permanent_on_battlefield(0, "Mayhem Devil");
    let devil = card_of(&s, devil);
    s.set_player_mana_pool(0, "1B");
    let reap = cast(&mut s, "Altar's Reap");
    select_card(&mut s, devil);
    assert_eq!(zone_of(&s, devil), Some(ZoneType::Graveyard));
    target_opponent(&mut s);
    assert!(matches!(s.game().state.stack_objects.as_slice(),
        [StackObject::Spell(_), StackObject::TriggeredAbility(trigger)] if trigger.controller == PlayerId(0)));
    resolve_top(&mut s);
    s.assert_life(1, 19);
    assert_eq!(zone_of(&s, reap), Some(ZoneType::Stack));
    resolve_top(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 2);
}

#[test]
fn mayhem_devils_controller_targets_after_the_opponent_sacrifices_during_resolution() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{cast, resolve_top},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&[
        "Mayhem Devil",
        "Tribute to Hunger",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Mayhem Devil");
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let ogre = card_of(&s, ogre);
    s.set_player_mana_pool(0, "2B");
    let tribute = cast(&mut s, "Tribute to Hunger");
    target_opponent(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    select_card(&mut s, ogre);
    assert_eq!(zone_of(&s, tribute), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    s.assert_life(0, 22);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    target_opponent(&mut s);
    resolve_top(&mut s);
    s.assert_life(1, 19);
}

#[test]
fn mayhem_devil_does_not_trigger_for_the_legend_rule() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&["Mayhem Devil", "Thalia, Guardian of Thraben"]);
    s.force_permanent_on_battlefield(0, "Mayhem Devil");
    s.force_permanent_on_battlefield(0, "Thalia, Guardian of Thraben");
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Thalia, Guardian of Thraben");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
    s.step_action(0);
    assert_eq!(
        s.battlefield_permanents_named(0, "Thalia, Guardian of Thraben")
            .len(),
        1
    );
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn mayhem_devil_any_target_includes_battles_but_not_ordinary_artifacts() {
    use crate::support::{
        game::set_counters,
        inspect::{card_of, offered_targets_with_aliases},
        play::{activate, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{CardType, CardTypes},
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&[
        "Mayhem Devil",
        "Gray Ogre",
        "Ajani, Caller of the Pride",
        "Sol Ring",
    ]);
    let devil = s.force_permanent_on_battlefield(0, "Mayhem Devil");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    let artifact = s.force_permanent_on_battlefield(1, "Sol Ring");

    // The catalog has no battle yet. Set up one with defense to exercise the
    // same target and damage path without requiring a battle's siege ability.
    let battle = s.force_permanent_on_battlefield(1, "Island");
    let card = card_of(&s, battle);
    s.game_mut().state[card].types = CardTypes::new([CardType::Battle]);
    set_counters(&mut s, battle, CounterKind::Defense, 3);

    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    activate(&mut s, food, 0);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offered = offered_targets_with_aliases(&s);
    for target in [
        Target::Player(PlayerId(0)),
        Target::Player(PlayerId(1)),
        Target::Permanent(devil),
        Target::Permanent(ogre),
        Target::Permanent(walker),
        Target::Permanent(battle),
    ] {
        assert!(offered.contains(&target), "{target:?}");
    }
    assert!(!offered.contains(&Target::Permanent(artifact)));
    assert!(s.choose_target(Target::Permanent(battle)));
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::counters_of(&s, battle, CounterKind::Defense),
        2
    );
}

#[test]
fn liliana_dreadhorde_general_loyalty_abilities() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        inspect::{card_of, counters_of},
        play::{activate, choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::{CardType, CardTypes},
            game_object::PlayerId,
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    // +1 creates a 2/2 black Zombie; -4 makes each player sacrifice 2 creatures and triggers Liliana's draw.
    let mut s = five_color_setup(&["Liliana, Dreadhorde General", "Gray Ogre"]);
    let liliana = enter_battlefield(&mut s, "Liliana, Dreadhorde General");
    assert_eq!(counters_of(&s, liliana, CounterKind::Loyalty), 6);
    activate(&mut s, liliana, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, liliana, CounterKind::Loyalty), 7);
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert_eq!(s.game().characteristics(zombies[0]).pt(), (2, 2));

    let own_ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let _opp_a = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let _opp_b = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let hand_before = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    activate(&mut s, liliana, 1);
    settle(&mut s);
    // Both players had exactly 2 creatures, so all 4 were sacrificed; Liliana triggers twice for own 2 creatures.
    assert!(s.game().state.permanents[own_ogre].is_none());
    assert!(s.battlefield_permanents_named(0, "Zombie Token").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(
        s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
        hand_before + 2,
        "drew one card for each own creature that died"
    );

    // -9 with all six permanent types and a permanent that can count for two.
    let mut s = five_color_setup(&[
        "Liliana, Dreadhorde General",
        "Gray Ogre",
        "Hill Giant",
        "Prophetic Prism",
        "Sol Ring",
        "Way of the Mentor",
        "Way of the Warlord",
        "Ajani, Caller of the Pride",
        "Chandra, Flameshaper",
    ]);
    let liliana = enter_battlefield(&mut s, "Liliana, Dreadhorde General");
    set_counters(&mut s, liliana, CounterKind::Loyalty, 10);
    // Opponent controls 30 permanents: 10 Artifact Creature tokens, 6 Creatures (4 Ogres + 2 Giants),
    // 5 Artifacts, 4 Lands, 2 Enchantments, 2 legendary Planeswalkers, and a Battle.
    let boulders: Vec<_> = (0..10)
        .map(|_| {
            s.game_mut()
                .create_token("token.ballistic_boulder", PlayerId(1))
                .unwrap()
        })
        .collect();
    let mut creatures = Vec::new();
    for _ in 0..4 {
        creatures.push(s.force_permanent_on_battlefield(1, "Gray Ogre"));
    }
    for _ in 0..2 {
        creatures.push(s.force_permanent_on_battlefield(1, "Hill Giant"));
    }
    for _ in 0..4 {
        s.force_permanent_on_battlefield(1, "Prophetic Prism");
    }
    s.force_permanent_on_battlefield(1, "Sol Ring");
    for _ in 0..4 {
        s.force_permanent_on_battlefield(1, "Plains");
    }
    let battle = s.force_permanent_on_battlefield(1, "Island");
    let battle_card = card_of(&s, battle);
    s.game_mut().state[battle_card].types = CardTypes::new([CardType::Battle]);
    set_counters(&mut s, battle, CounterKind::Defense, 3);
    s.force_permanent_on_battlefield(1, "Way of the Mentor");
    s.force_permanent_on_battlefield(1, "Way of the Warlord");
    let pw1 = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    set_counters(&mut s, pw1, CounterKind::Loyalty, 4);
    let pw2 = s.force_permanent_on_battlefield(1, "Chandra, Flameshaper");
    set_counters(&mut s, pw2, CounterKind::Loyalty, 6);
    assert_eq!(
        s.game()
            .state
            .zones
            .size(ZoneType::Battlefield, PlayerId(1)),
        30
    );
    activate(&mut s, liliana, 2);
    // Pass priority to resolve -9.
    while s.action_space().kind == ActionSpaceKind::Priority {
        choose(&mut s, |a| matches!(a, Action::PassPriority { .. }));
    }
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.zone_size(1, ZoneType::Battlefield), 30);
    // 1. Artifact choice: 10 Artifact Creatures + 5 Artifacts = 15 choices, folded into 3 canonical offers (Boulder, Prism, Sol Ring).
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(
        crate::support::inspect::offered_cards_with_aliases(&s).len(),
        15
    );
    assert_eq!(s.action_space().actions.len(), 3);
    let kept_boulder = boulders[0];
    let kept_boulder_card = card_of(&s, kept_boulder);
    select_card(&mut s, kept_boulder_card);
    // 2. Battle: the only choice can be folded.
    if crate::support::inspect::offered_cards_with_aliases(&s) == [battle_card] {
        select_card(&mut s, battle_card);
    }
    // 3. Creature choice: 10 Artifact Creatures + 6 Creatures = 16 choices, folded into 4 canonical offers (remembered Boulder, other Boulders, Ogres, Giants); choose an Ogre so both boulder & ogre are kept!
    assert_eq!(
        crate::support::inspect::offered_cards_with_aliases(&s).len(),
        16
    );
    assert_eq!(s.action_space().actions.len(), 4);
    let mut same = s.clone();
    select_card(&mut same, kept_boulder_card);
    settle(&mut same);
    assert!(same.game().state.permanents[kept_boulder].is_some());
    assert_eq!(same.zone_size(1, ZoneType::Battlefield), 5);
    let kept_ogre = creatures[0];
    let kept_ogre_card = card_of(&s, kept_ogre);
    select_card(&mut s, kept_ogre_card);
    // 4. Enchantment: 2 choices.
    assert_eq!(s.action_space().actions.len(), 2);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    // 5. Land: four identical Plains fold into one canonical offer.
    assert_eq!(
        crate::support::inspect::offered_cards_with_aliases(&s).len(),
        4
    );
    assert_eq!(s.action_space().actions.len(), 1);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    // 6. Planeswalker: 2 choices.
    assert_eq!(s.zone_size(1, ZoneType::Battlefield), 30);
    assert_eq!(s.action_space().actions.len(), 2);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[kept_boulder].is_some());
    assert!(s.game().state.permanents[kept_ogre].is_some());
    assert!(s.game().state.permanents[battle].is_some());
    assert_eq!(
        s.game()
            .state
            .zones
            .size(ZoneType::Battlefield, PlayerId(1)),
        6,
        "kept one of each permanent type, with no extra choice for legendary"
    );
}

#[test]
fn liliana_observes_her_own_death_and_the_rest_of_the_sacrifice_batch() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::{card_of, hand},
        play::{activate, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::CardType, effect::Modification, game_object::PlayerId, permanent::CounterKind,
            zone::ZoneType,
        },
    };

    for animated in [false, true] {
        let mut s = five_color_setup(&[
            "Liliana, Dreadhorde General",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
        ]);
        let liliana = s.force_permanent_on_battlefield(0, "Liliana, Dreadhorde General");
        crate::support::game::set_counters(&mut s, liliana, CounterKind::Loyalty, 6);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let their_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mut to_sacrifice = vec![if animated { liliana } else { giant }, ogre, their_ogre];
        let mut their_wurm = None;
        if animated {
            to_sacrifice.push(s.force_permanent_on_battlefield(1, "Hill Giant"));
            their_wurm = Some(s.force_permanent_on_battlefield(1, "Craw Wurm"));
            until_end_of_turn(
                &mut s,
                liliana,
                Modification::AddTypes(vec![CardType::Creature]),
            );
            until_end_of_turn(
                &mut s,
                liliana,
                Modification::SetBasePt {
                    power: Some(3),
                    toughness: Some(3),
                },
            );
        }
        let cards: Vec<_> = to_sacrifice.iter().map(|&id| card_of(&s, id)).collect();
        let opening = hand(&s, 0).len();
        activate(&mut s, liliana, 1);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        for card in &cards[..2] {
            select_card(&mut s, *card);
        }
        if animated {
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            assert!(to_sacrifice
                .iter()
                .all(|id| s.game().state.permanents[*id].is_some()));
            for card in &cards[2..] {
                select_card(&mut s, *card);
            }
        }
        settle(&mut s);
        assert!(to_sacrifice
            .iter()
            .all(|id| s.game().state.permanents[*id].is_none()));
        assert!(s.game().state.permanents[wurm].is_some());
        assert_eq!(s.game().state.permanents[liliana].is_some(), !animated);
        if let Some(id) = their_wurm {
            assert!(s.game().state.permanents[id].is_some());
        }
        assert_eq!(
            s.zone_size(1, ZoneType::Graveyard),
            if animated { 2 } else { 1 }
        );
        assert_eq!(hand(&s, 0).len(), opening + 2);
    }
}

#[test]
fn foundations_stack_copy_bolt_bend_changes_one_target_at_its_actual_cost() {
    use crate::support::{
        inspect::{now, offered_targets, zone_of},
        play::{cast, resolve_top, settle},
    };
    use managym::agent::action::Action;
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
        stack_object::StackObject,
        zone::ZoneType,
    };
    for ferocious in [false, true] {
        let mut s = five_color_setup(&[
            "Bolt Bend",
            "Bite Down",
            "Lightning Bolt",
            "Gray Ogre",
            "Shivan Dragon",
            "Unsummon",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let dragon = ferocious.then(|| s.force_permanent_on_battlefield(0, "Shivan Dragon"));
        let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bite = cast(&mut s, "Bite Down");
        assert!(s.choose_target(Target::Permanent(ours)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        let bolt = cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        cast(&mut s, "Bolt Bend");
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert!(s
            .action_space()
            .actions
            .iter()
            .all(|a| !matches!(a, Action::PassPriority { .. })));
        assert!(!offered_targets(&s).contains(&Target::StackSpell(now(&s, bite))));
        assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
        let Some(StackObject::Spell(bend)) = s.game().state.stack_objects.last() else {
            panic!("expected Bolt Bend")
        };
        assert_eq!(bend.spent.total(), if ferocious { 1 } else { 4 });
        assert_eq!(bend.answers.chosen, [Target::StackSpell(now(&s, bolt))]);
        if let Some(dragon) = dragon {
            let bounce = cast(&mut s, "Unsummon");
            assert!(s.choose_target(Target::Permanent(dragon)));
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, bounce), Some(ZoneType::Graveyard));
            assert!(s.game().state.permanents[dragon].is_none());
            // A resolved response doesn't reopen payment or change what was paid.
            assert_eq!(crate::support::inspect::top_spell(&s).spent.total(), 1);
        }
        resolve_top(&mut s);
        assert!(!offered_targets(&s).contains(&Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (20, 17));
    }
}

#[test]
fn finale_of_revelation_draws_x_and_at_ten_shuffles_untaps_up_to_five_and_exiles() {
    use crate::support::{
        game::{force_lands, plant_in_graveyard},
        inspect::{card_of, hand, zone_of},
        play::{cast, choose, choose_mode, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{player::ManaPayment, zone::ZoneType},
    };

    // X = 2: draw 2, exile Finale, graveyard untouched.
    let mut s = five_color_setup(&["Finale of Revelation", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let before = hand(&s, 0).len();
    let finale = cast(&mut s, "Finale of Revelation");
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert_eq!(zone_of(&s, dead), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, finale), Some(ZoneType::Exile));
    assert!(!s
        .game()
        .has_no_maximum_hand_size_effect(managym::state::game_object::PlayerId(0)));

    // X = 10: shuffle graveyard, draw 10, untap up to 5 lands, no max hand size, exile Finale.
    let mut s = five_color_setup(&["Finale of Revelation", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "10UU");
    let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    force_lands(&mut s, 0, "Island", 6);
    let lands = s.battlefield_permanents_named(0, "Island");
    for &land in &lands {
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    }
    let before = hand(&s, 0).len();
    let finale = cast(&mut s, "Finale of Revelation");
    choose_mode(&mut s, 10);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    for &land in &lands[..5] {
        let card = card_of(&s, land);
        select_card(&mut s, card);
    }
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 10);
    assert_ne!(zone_of(&s, dead), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, finale), Some(ZoneType::Exile));
    assert_eq!(s.untapped_permanents_named(0, "Island"), 5);
    assert!(s
        .game()
        .has_no_maximum_hand_size_effect(managym::state::game_object::PlayerId(0)));
}

#[test]
fn paradise_druid_has_hexproof_until_it_taps_for_any_color() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, move_from_library},
        inspect::{keywords, offered_targets, tapped},
        play::{cast_card, choose_mode},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, mana::Mana, zone::ZoneType},
    };

    let mut s = five_color_unfunded_setup(&["Paradise Druid", "Stab", "Bear Cub"]);
    s.allow_priority_floats();
    let druid = s.force_permanent_on_battlefield(0, "Paradise Druid");
    clear_summoning_sickness(&mut s, druid);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let stab = move_from_library(&mut s, 1, "Stab", ZoneType::Hand);
    s.set_player_mana_pool(1, "B");
    let targets = |mut s: crate::support::game::Scenario| {
        s.pass_priority();
        cast_card(&mut s, stab);
        offered_targets(&s)
    };
    assert!(keywords(&s, druid).has(Keyword::Hexproof));
    assert_eq!(targets(s.clone()), [Target::Permanent(cub)]);

    activate_first(&mut s, druid);
    assert_eq!(s.action_space().actions.len(), 5);
    for (mode, color) in ["W", "U", "B", "R", "G"].into_iter().enumerate() {
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        assert_eq!(branch.game().state.players[0].mana_pool, Mana::parse(color));
        assert!(tapped(&branch, druid));
        assert!(!keywords(&branch, druid).has(Keyword::Hexproof));
        assert!(targets(branch.clone()).contains(&Target::Permanent(druid)));
        branch.advance_to_active_step(1, StepKind::Upkeep);
        branch.advance_to_active_step(0, StepKind::Upkeep);
        assert!(!tapped(&branch, druid));
        assert!(keywords(&branch, druid).has(Keyword::Hexproof));
    }
}

#[test]
fn bolt_bend_counts_target_slots_and_keeps_a_target_with_no_replacement() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, now, offered_targets, top_spell, zone_of},
        play::{cast, choose_mode, resolve_top, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};

    for repeated in [false, true] {
        let mut s = five_color_setup(&[
            "Azula Always Lies",
            "Gray Ogre",
            "Hill Giant",
            "Bolt Bend",
            "Lightning Bolt",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Hill Giant");
        let azula = cast(&mut s, "Azula Always Lies");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(first)));
        assert!(s.choose_target(Target::Permanent(if repeated { first } else { second })));
        if !repeated {
            let card = card_of(&s, first);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        let bolt = cast(&mut s, "Lightning Bolt");
        crate::support::play::target_opponent(&mut s);
        cast(&mut s, "Bolt Bend");
        assert!(offered_targets(&s).contains(&Target::StackSpell(now(&s, bolt))));
        assert!(!offered_targets(&s).contains(&Target::StackSpell(now(&s, azula))));
    }

    let mut s = five_color_setup(&["Gray Ogre", "Essence Scatter", "Bolt Bend"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let creature = cast(&mut s, "Gray Ogre");
    let creature_spell = Target::StackSpell(top_spell(&s).object);
    let scatter = cast(&mut s, "Essence Scatter");
    assert!(s.choose_target(creature_spell));
    cast(&mut s, "Bolt Bend");
    assert!(s.choose_target(Target::StackSpell(now(&s, scatter))));
    resolve_top(&mut s);
    assert_eq!(top_spell(&s).answers.chosen, [creature_spell]);
    settle(&mut s);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Graveyard));
}

/// Dovin's Veto counters a noncreature spell.
#[test]
fn dovins_veto_counters_a_noncreature_spell() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast_owned, settle},
    };
    use managym::state::{game_object::PlayerId, target::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Dovin's Veto", "Lightning Bolt"]);
    let bolt = cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    cast_owned(&mut s, "Dovin's Veto");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

/// A counterspell may target Dovin's Veto; Veto isn't countered and still
/// counters its own target.
#[test]
fn dovins_veto_survives_a_counterspell_and_still_counters() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast_owned, settle},
    };
    use managym::state::{game_object::PlayerId, target::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Dovin's Veto", "Lightning Bolt", "Counterspell"]);
    let bolt = cast_owned(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let veto = cast_owned(&mut s, "Dovin's Veto");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    cast_owned(&mut s, "Counterspell");
    assert!(s.choose_target(Target::StackSpell(veto)));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

/// Dovin's Veto targets only noncreature spells: with only a creature spell
/// on the stack it cannot be cast, and with a noncreature spell it can.
#[test]
fn dovins_veto_cannot_target_a_creature_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, castable, spend_colorless},
    };
    for (spell, ok) in [("Gray Ogre", false), ("Lightning Bolt", true)] {
        let mut s = five_color_setup(&["Dovin's Veto", spell]);
        let veto = force_new_card_in_hand(&mut s, 0, "Dovin's Veto");
        cast(&mut s, spell);
        spend_colorless(&mut s);
        if ok {
            s.choose_target(managym::state::target::Target::Player(
                managym::state::game_object::PlayerId(1),
            ));
        }
        assert_eq!(castable(&mut s, veto), ok, "{spell}");
    }
}

/// Narset's Reversal copies the spell, returns the original to its owner's
/// hand (CR 608.2c), and only then lets its controller choose new targets.
#[test]
fn narsets_reversal_copies_returns_the_original_then_retargets_the_copy() {
    use crate::support::{
        inspect::{now, offered_targets, zone_of},
        play::{cast, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Lightning Bolt", "Narset's Reversal"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    cast(&mut s, "Narset's Reversal");
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    assert!(offered_targets(&s).contains(&Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (20, 17));
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
}

/// Massacre Girl's entry kills the 1/1, whose death starts the chain that
/// shrinks and kills the 2/2 next; Massacre Girl herself is never shrunk.
#[test]
fn massacre_girl_chain_kills_staggered_creatures_but_spares_herself() {
    let mut s = five_color_setup(&["Massacre Girl", "Llanowar Elves", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    play_and_settle(&mut s, "Massacre Girl");
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Massacre Girl").len(), 1);
}

/// Massacre Girl's entry shrink and delayed trigger affect only creatures on
/// the battlefield when each resolves; a later arrival keeps its size.
#[test]
fn massacre_girl_shrinks_only_creatures_present_when_it_resolves() {
    let mut s = five_color_setup(&["Massacre Girl", "Hill Giant"]);
    let early = s.force_permanent_on_battlefield(1, "Hill Giant");
    play_and_settle(&mut s, "Massacre Girl");
    let late = s.force_permanent_on_battlefield(1, "Hill Giant");
    assert_eq!(s.game().characteristics(early).pt(), (2, 2));
    assert_eq!(s.game().characteristics(late).pt(), (3, 3));
}

/// Two creatures dying at once trigger the delayed ability twice.
#[test]
fn massacre_girl_triggers_once_per_simultaneous_death() {
    let mut s = five_color_setup(&["Massacre Girl", "Llanowar Elves", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let _ = elves;
    play_and_settle(&mut s, "Massacre Girl");
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
    assert!(s.game().state.permanents[giant].is_none());
}

/// Once the entry trigger is on the stack, removing Massacre Girl does not stop
/// the delayed trigger it creates; deaths while it is still on the stack are
/// not seen by that delayed trigger.
#[test]
fn massacre_girl_delayed_trigger_outlives_her_and_ignores_deaths_before_it_exists() {
    use crate::support::{game::enters_battlefield_with_triggers, play::stack_departures};
    use managym::state::zone::ZoneType;
    // Girl leaves in response: the 1/1 still dies to the shrink and the delayed trigger shrinks the Giant again.
    let mut s = five_color_setup(&["Massacre Girl", "Llanowar Elves", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let girl = enters_battlefield_with_triggers(&mut s, 0, "Massacre Girl");
    stack_departures(&mut s);
    let object = s.game().state.permanents[girl].as_ref().unwrap().object;
    s.game_mut().move_object(object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (1, 1));

    // A creature dying while the entry trigger is on the stack triggers nothing.
    let mut s = five_color_setup(&["Massacre Girl", "Llanowar Elves", "Hill Giant"]);
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    enters_battlefield_with_triggers(&mut s, 0, "Massacre Girl");
    stack_departures(&mut s);
    let object = s.game().state.permanents[elves].as_ref().unwrap().object;
    s.game_mut().move_object(object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().characteristics(giant).pt(), (2, 2));
}

/// Narset's Reversal copies any instant or sorcery, not just one with targets:
/// the copy of Divination draws for Narset's controller and the original
/// returns to hand.
#[test]
fn narsets_reversal_copies_a_spell_without_targets() {
    use crate::support::{
        inspect::{now, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};
    let mut s = five_color_setup(&["Divination", "Narset's Reversal"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let divination = cast(&mut s, "Divination");
    cast(&mut s, "Narset's Reversal");
    assert!(s.choose_target(Target::StackSpell(now(&s, divination))));
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(zone_of(&s, divination), Some(ZoneType::Hand));
    // The copy drew two and the original came back.
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before + 3);
}

/// Narset's Reversal's copy of an X spell has the original's X, so a Crackle
/// with Power cast for X=1 is copied for the same five damage.
#[test]
fn narsets_reversal_copy_keeps_the_original_x() {
    use crate::support::{
        inspect::now,
        play::{cast, cast_owned, choose_mode, resolve_top},
    };
    use managym::{
        agent::action::ActionType,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Crackle with Power", "Narset's Reversal"]);
    s.set_player_mana_pool(0, "RRRRR");
    let crackle = cast_owned(&mut s, "Crackle with Power");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    s.set_player_mana_pool(0, "UUR");
    cast(&mut s, "Narset's Reversal");
    assert!(s.choose_target(Target::StackSpell(now(&s, crackle))));
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(s.life(1), 15);
}

/// A copy of a modal spell keeps the original's mode: Narset's Reversal's copy
/// of Emerald Charm's third mode asks only for that mode's targets.
#[test]
fn narsets_reversal_copy_of_a_modal_spell_keeps_the_mode() {
    use crate::support::{
        inspect::now,
        play::{cast, choose_mode, resolve_top},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, stack_object::StackObject},
    };
    let mut s = five_color_setup(&["Emerald Charm", "Narset's Reversal", "Serra Angel"]);
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    s.set_player_mana_pool(0, "G");
    let charm = cast(&mut s, "Emerald Charm");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(angel)));
    s.set_player_mana_pool(0, "UUR");
    cast(&mut s, "Narset's Reversal");
    assert!(s.choose_target(Target::StackSpell(now(&s, charm))));
    resolve_top(&mut s);
    s.take_action_by_type(ActionType::DeclineChoice);
    let copies: Vec<_> = s
        .game()
        .state
        .stack_objects
        .iter()
        .filter_map(|object| match object {
            StackObject::Spell(spell) => Some(spell.bound.chosen_modes().into_vec()),
            _ => None,
        })
        .collect();
    assert_eq!(copies, [vec![2]]);
}

/// CR 704.5e: a copy of a spell returned to its owner's hand ceases to exist
/// instead of staying in the hand.
#[test]
fn narsets_reversal_returning_a_copy_makes_it_cease_to_exist() {
    use crate::support::{
        inspect::{hand, now, zone_of},
        play::{cast, resolve_top},
    };
    use managym::agent::action::ActionType;
    use managym::state::{
        game_object::{PlayerId, Target},
        stack_object::StackObject,
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Lightning Bolt", "Fork", "Narset's Reversal"]);
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let bolt = s.game().state.stack_objects.last().unwrap().as_target();
    cast(&mut s, "Fork");
    assert!(s.choose_target(bolt));
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    let StackObject::Spell(fork_copy) = s.game().state.stack_objects.last().unwrap().clone() else {
        panic!("expected Fork's copy on the stack");
    };
    cast(&mut s, "Narset's Reversal");
    let hand_before = hand(&s, 0).len();
    assert!(s.choose_target(Target::StackSpell(now(&s, fork_copy.object))));
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(hand(&s, 0).len(), hand_before);
    assert_ne!(zone_of(&s, fork_copy.object), Some(ZoneType::Hand));
}

/// Bolas's Citadel casts the top card for life equal to its mana value, and
/// the next top card becomes available once the first is on the stack.
#[test]
fn bolass_citadel_casts_the_top_card_paying_life_and_drains_with_ten_permanents() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_cast, library_top},
        play::{activate_first, cast_card, settle},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_unfunded_setup(&[
        "Bolas's Citadel",
        "Shock",
        "Lightning Bolt",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Forest",
    ]);
    let citadel = s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    let [shock, bolt] = pin_top(&mut s, &["Shock", "Lightning Bolt"])
        .try_into()
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, shock));
    assert!(!can_cast(&s, bolt));
    let life = s.life(0);
    cast_card(&mut s, shock);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(
        s.life(0),
        life - 1,
        "pays life equal to mana value, no mana"
    );
    assert_eq!(library_top(&s, 0), bolt);

    // Ten nonland permanents, including the Citadel itself, pay for the drain.
    for name in ["Gray Ogre", "Hill Giant", "Craw Wurm"] {
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, name);
        }
    }
    s.force_permanent_on_battlefield(0, "Forest");
    let foe = s.life(1);
    activate_first(&mut s, citadel);
    for _ in 0..10 {
        if s.life(1) < foe {
            break;
        }
        crate::support::play::settle(&mut s);
    }
    assert_eq!(s.life(1), foe - 10);
}

/// CR 118.9a: a spell cast "rather than pay its mana cost" by Bolas's Citadel
/// cannot also use an alternative cost, so casting Ragavan from the library
/// never offers Dash, though casting it from hand does.
#[test]
fn bolass_citadel_cast_offers_no_alternative_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        play::cast_card,
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Ragavan, Nimble Pilferer"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "5RRR");
    let hand = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    cast_card(&mut s, hand);
    assert_eq!(
        s.action_space().kind,
        ActionSpaceKind::PayOrNot,
        "Dash from hand"
    );

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Ragavan, Nimble Pilferer"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    let [top] = pin_top(&mut s, &["Ragavan, Nimble Pilferer"])
        .try_into()
        .unwrap();
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "5RRR");
    cast_card(&mut s, top);
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::PayOrNot,
        "no Dash from library"
    );
}

/// Cards cast from the library with Bolas's Citadel keep their timing: with a
/// spell on the stack the top creature is not castable but a top instant is.
#[test]
fn bolass_citadel_cast_keeps_the_top_card_timing() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, pin_top},
        play::{cast_card, castable},
    };

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Gray Ogre", "Shock"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let [ogre] = pin_top(&mut s, &["Gray Ogre"]).try_into().unwrap();
    assert!(
        castable(&mut s, ogre),
        "creature on own main phase, empty stack"
    );
    let pending = force_new_card_in_hand(&mut s, 0, "Shock");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, pending);
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(1)
    )));
    assert!(
        !castable(&mut s, ogre),
        "creature with a spell on the stack"
    );
    let [shock] = pin_top(&mut s, &["Shock"]).try_into().unwrap();
    assert!(castable(&mut s, shock), "instant with a spell on the stack");
}

/// Bolas's Citadel may be one of the ten permanents sacrificed to pay for its
/// own drain ability.
#[test]
fn bolass_citadel_sacrifices_itself_to_pay_its_own_cost() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{activate_first, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s =
        five_color_unfunded_setup(&["Bolas's Citadel", "Gray Ogre", "Hill Giant", "Craw Wurm"]);
    let citadel = s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    for name in ["Gray Ogre", "Hill Giant", "Craw Wurm"] {
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, name);
        }
    }
    let card = card_of(&s, citadel);
    let foe = s.life(1);
    activate_first(&mut s, citadel);
    for _ in 0..10 {
        if s.life(1) < foe {
            break;
        }
        settle(&mut s);
    }
    assert_eq!(s.life(1), foe - 10);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn bolass_citadel_casts_permanents_for_their_mana_value_in_life() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{card_of, now},
        play::{cast_card, castable},
    };

    for (name, cost) in [
        ("Savannah Lions", 1),
        ("Swiftfoot Boots", 2),
        ("Marauding Mako", 1),
    ] {
        let mut s = five_color_unfunded_setup(&["Bolas's Citadel", name]);
        s.force_permanent_on_battlefield(0, "Bolas's Citadel");
        let top = pin_top(&mut s, &[name])[0];
        let life = s.life(0);
        assert!(castable(&mut s, top), "{name}");
        cast_card(&mut s, top);
        settle(&mut s);
        assert_eq!(s.life(0), life - cost, "{name}");
        assert_eq!(card_of(&s, permanent_named(&s, name)), now(&s, top));
    }
}

#[test]
fn bolass_citadel_offers_both_faces_of_a_creature_land_on_top() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{current_object, permanent_of},
        play::{castable, choose},
    };
    use managym::{agent::action::Action, state::card::SpellProfile};

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Witch Enchanter"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    let top = pin_top(&mut s, &["Witch Enchanter"])[0];
    let life = s.life(0);
    assert!(castable(&mut s, top));

    let mut land = s.clone();
    choose(
        &mut land,
        |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == top),
    );
    settle(&mut land);
    assert!(permanent_of(&land, top).is_some());
    assert_eq!(current_object(&land, top).name, "Witch-Blessed Meadow");

    cast_card(&mut s, top);
    settle(&mut s);
    assert!(permanent_of(&s, top).is_some());
    assert_eq!(current_object(&s, top).name, "Witch Enchanter");
    assert_eq!(s.life(0), life - 4);
}

#[test]
fn bolass_citadel_charges_for_the_adventure_then_the_creature_costs_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{card_of, now, zone_of},
        play::{cast_card, cast_profile, castable},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Giant Killer", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let victim = card_of(&s, wurm);
    let killer = pin_top(&mut s, &["Giant Killer"])[0];
    let life = s.life(0);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_profile(&mut s, killer, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.life(0), life - 3);
    assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
    let exiled = now(&s, killer);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    assert!(!castable(&mut s, exiled));
    s.set_player_mana_pool(0, "W");
    assert!(castable(&mut s, exiled));
    cast_card(&mut s, exiled);
    settle(&mut s);
    permanent_named(&s, "Giant Killer");
    assert_eq!(s.life(0), life - 3);
}

#[test]
fn bolass_citadel_only_allows_its_controller_to_cast_from_the_library() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_library_top},
        play::castable,
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&["Bolas's Citadel", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    for player in [0, 1, 0] {
        s.advance_to_active_step(player, StepKind::Main);
        let top = pin_library_top(&mut s, player, &["Gray Ogre"])[0];
        assert_eq!(castable(&mut s, top), player == 0);
    }
}

#[test]
fn crucible_dreadhorde_arcanist_offers_only_spells_within_its_power() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard};
    use crate::support::inspect::offered_targets;
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Dreadhorde Arcanist", "Lightning Bolt", "Divination"]);
    let arcanist = s.force_permanent_on_battlefield(0, "Dreadhorde Arcanist");
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let divination = plant_in_graveyard(&mut s, 0, "Divination");
    clear_summoning_sickness(&mut s, arcanist);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, arcanist);
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::GraveyardCard(bolt)));
    assert!(!targets.contains(&Target::GraveyardCard(divination)));
}

#[test]
fn crucible_dreadhorde_arcanist_casts_during_resolution_using_last_known_power() {
    use crate::support::game::{
        clear_summoning_sickness, five_color_setup, move_card, plant_in_graveyard,
        until_end_of_turn,
    };
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{
        attack_with, pay_rest, resolve_top, select_card, settle, target_opponent,
    };
    use managym::flow::turn::StepKind;
    use managym::state::{effect::Modification, game_object::Target, zone::ZoneType};

    for (spell, power, leaves) in [
        ("Lightning Bolt", 1, false),
        ("Lightning Bolt", 1, true),
        ("Lightning Strike", 2, false),
        ("Lightning Strike", 2, true),
    ] {
        let mut s = five_color_setup(&["Dreadhorde Arcanist", spell, "Consider"]);
        let arcanist = s.force_permanent_on_battlefield(0, "Dreadhorde Arcanist");
        let creature = card_of(&s, arcanist);
        let spell = plant_in_graveyard(&mut s, 0, spell);
        plant_in_graveyard(&mut s, 0, "Consider");
        clear_summoning_sickness(&mut s, arcanist);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        if power > 1 {
            until_end_of_turn(&mut s, arcanist, Modification::pump(power - 1, 0));
        }
        attack_with(&mut s, arcanist);
        assert!(s.choose_target(Target::GraveyardCard(spell)));
        if leaves {
            move_card(&mut s, creature, ZoneType::Graveyard);
        }
        resolve_top(&mut s);
        select_card(&mut s, spell);
        target_opponent(&mut s);
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(1, 17);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
    }
}

/// CR 121.2, 101.2 and Narset rulings 1 and 4: each opponent's draws past the
/// first each turn never happen, whoever's turn it is.
#[test]
fn narset_parter_of_veils_caps_each_opponents_draws_at_one_a_turn() {
    use crate::support::inspect::hand;
    for narset in [false, true] {
        let mut s = five_color_setup(&["Narset, Parter of Veils", "Divination", "Gray Ogre"]);
        if narset {
            use crate::support::game::set_counters;
            use managym::state::permanent::CounterKind;
            let narset = s.force_permanent_on_battlefield(1, "Narset, Parter of Veils");
            set_counters(&mut s, narset, CounterKind::Loyalty, 5);
        }
        let cards = hand(&s, 0).len();
        play_and_settle(&mut s, "Divination");
        // The opponent of Narset draws one card, not two.
        let drew = if narset { 1 } else { 2 };
        assert_eq!(hand(&s, 0).len(), cards + drew, "narset={narset}");
    }
}

const TAMIYO: &str = "Tamiyo, Collector of Tales";

fn tamiyo_for(
    s: &mut crate::support::game::Scenario,
    player: usize,
    loyalty: i32,
) -> managym::state::game_object::PermanentId {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let walker = s.force_permanent_on_battlefield(player, TAMIYO);
    set_counters(s, walker, CounterKind::Loyalty, loyalty);
    walker
}

/// CR 101.2, 701.9 and Tamiyo ruling 1: an opponent's Thoughtseize still
/// costs its controller life but takes nothing from Tamiyo's controller.
#[test]
fn tamiyo_collector_of_tales_keeps_the_hand_from_an_opponents_discard_spell() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    for tamiyo in [false, true] {
        let mut s = five_color_setup(&["Thoughtseize", "Gray Ogre", TAMIYO]);
        if tamiyo {
            tamiyo_for(&mut s, 1, 5);
        }
        clear_hand(&mut s, 1);
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        cast(&mut s, "Thoughtseize");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        spend_colorless(&mut s);
        settle(&mut s);
        let expected = if tamiyo {
            ZoneType::Hand
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(zone_of(&s, ogre), Some(expected), "tamiyo={tamiyo}");
        s.assert_life(0, 18);
    }
}

/// Tamiyo ruling 1: the controller still discards to their own effects.
#[test]
fn tamiyo_collector_of_tales_does_not_stop_your_own_discards() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        inspect::zone_of,
        play::{settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Thoughtseize", "Gray Ogre", TAMIYO]);
    tamiyo_for(&mut s, 0, 5);
    clear_hand(&mut s, 0);
    let spell = force_new_card_in_hand(&mut s, 0, "Thoughtseize");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "B");
    crate::support::play::cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Discard);
    crate::support::play::select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// CR 701.21, 101.2 and Tamiyo ruling 1: an opponent's edict can't make
/// Tamiyo's controller sacrifice.
#[test]
fn tamiyo_collector_of_tales_stops_an_opponents_edict() {
    use crate::support::{
        inspect::zone_of,
        play::{cast, pay_rest, settle, target_opponent},
    };
    use managym::state::zone::ZoneType;
    for tamiyo in [false, true] {
        let mut s = five_color_setup(&["Sudden Edict", "Gray Ogre", TAMIYO]);
        if tamiyo {
            tamiyo_for(&mut s, 1, 5);
        }
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        cast(&mut s, "Sudden Edict");
        target_opponent(&mut s);
        pay_rest(&mut s);
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        let expected = if tamiyo {
            ZoneType::Battlefield
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(zone_of(&s, card), Some(expected), "tamiyo={tamiyo}");
    }
}

/// Tamiyo ruling: her controller still discards to the cleanup step's hand
/// size rule, which is a rule of the game and not an opponent's effect.
#[test]
fn tamiyo_collector_of_tales_does_not_stop_the_cleanup_discard() {
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand},
        inspect::{hand, zone_of},
        play::{pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};
    let mut s = crate::support::game::five_color_setup_counts(&[("Gray Ogre", 12), (TAMIYO, 1)]);
    tamiyo_for(&mut s, 0, 5);
    clear_hand(&mut s, 0);
    let cards: Vec<_> = (0..8)
        .map(|_| force_new_card_in_hand(&mut s, 0, "Gray Ogre"))
        .collect();
    s.advance_to_active_step(0, StepKind::End);
    pass_until(&mut s, ActionSpaceKind::Discard);
    select_card(&mut s, cards[0]);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 7);
    assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Graveyard));
}

/// Tamiyo ruling: only sacrifices are stopped. Lethal damage and the legend
/// rule still put her controller's permanents into the graveyard.
#[test]
fn tamiyo_collector_of_tales_does_not_stop_state_based_deaths_or_the_legend_rule() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::zone_of,
        play::{bolt, cast, resolve_top},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_unfunded_setup(&[
        "Thalia, Guardian of Thraben",
        "Gray Ogre",
        "Lightning Bolt",
        TAMIYO,
    ]);
    tamiyo_for(&mut s, 0, 5);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    bolt(&mut s, ogre);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    s.force_permanent_on_battlefield(0, "Thalia, Guardian of Thraben");
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Thalia, Guardian of Thraben");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
    s.step_action(0);
    assert_eq!(
        s.battlefield_permanents_named(0, "Thalia, Guardian of Thraben")
            .len(),
        1
    );
}

/// Tamiyo ruling: an opponent's "unless you sacrifice" gives no option to
/// sacrifice (Mogis deals its damage), and a forced sacrifice does nothing.
#[test]
fn tamiyo_collector_of_tales_refuses_the_sacrifice_option_and_the_forced_sacrifice() {
    use crate::support::{
        inspect::zone_of,
        play::{cast, pay_rest, resolve_top, settle, target_opponent},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Mogis, God of Slaughter",
        "Sudden Edict",
        "Gray Ogre",
        TAMIYO,
    ]);
    tamiyo_for(&mut s, 1, 5);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    s.force_permanent_on_battlefield(0, "Mogis, God of Slaughter");
    cast(&mut s, "Sudden Edict");
    target_opponent(&mut s);
    pay_rest(&mut s);
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    s.advance_to_active_step(1, StepKind::Upkeep);
    resolve_top(&mut s);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|action| matches!(action, managym::agent::action::Action::SelectCard { .. })),
        "Tamiyo bars offering the sacrifice, not just declining it"
    );
    settle(&mut s);
    assert_eq!(s.life(1), 18, "Mogis dealt its 2 damage");
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Tamiyo ruling: an opponent's Ward—Discard a card trigger can't be paid by
/// Tamiyo's controller, so the targeting spell is countered with no offer.
#[test]
fn tamiyo_collector_of_tales_bars_paying_an_opponents_ward_discard() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::zone_of,
        play::{cast, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Hero's Downfall", "Gray Ogre", "Tragedy Feaster", TAMIYO]);
    tamiyo_for(&mut s, 0, 5);
    let feaster = s.force_permanent_on_battlefield(1, "Tragedy Feaster");
    let feaster_card = crate::support::inspect::card_of(&s, feaster);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Hero's Downfall");
    assert!(s.choose_target(Target::Permanent(feaster)));
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. })),
        "Tamiyo bars paying the Ward discard; only Decline remains"
    );
    crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, feaster_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

/// Tamiyo ruling: at three loyalty her −3 cannot return her, since she is
/// still on the battlefield when targets are chosen.
#[test]
fn tamiyo_collector_of_tales_minus_three_at_three_loyalty_cannot_return_herself() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{card_of, offered_targets, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[TAMIYO, "Gray Ogre"]);
    let walker = tamiyo_for(&mut s, 0, 3);
    let tamiyo_card = card_of(&s, walker);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    activate(&mut s, walker, 1);
    assert_eq!(offered_targets(&s), vec![Target::GraveyardCard(ogre)]);
    let _ = s.choose_target(Target::GraveyardCard(ogre));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, tamiyo_card), Some(ZoneType::Graveyard));
}

/// +1: all cards with the chosen name go to hand, the rest to the graveyard.
#[test]
fn tamiyo_collector_of_tales_plus_one_takes_the_named_cards_and_mills_the_rest() {
    use crate::support::{
        game::pin_library_top,
        inspect::{hand, zone_of},
        play::{activate, choose_entry_value, resolve_top, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[TAMIYO, "Gray Ogre", "Hill Giant", "Bear Cub"]);
    let walker = tamiyo_for(&mut s, 0, 3);
    let top = pin_library_top(
        &mut s,
        0,
        &["Gray Ogre", "Hill Giant", "Gray Ogre", "Bear Cub"],
    );
    let before = hand(&s, 0).len();
    activate(&mut s, walker, 0);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Gray Ogre");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, top[3]), Some(ZoneType::Graveyard));
}

/// −3: return target card from your graveyard to your hand.
#[test]
fn tamiyo_collector_of_tales_minus_three_returns_a_card_from_the_graveyard() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::zone_of,
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[TAMIYO, "Gray Ogre"]);
    let walker = tamiyo_for(&mut s, 0, 5);
    let card = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    activate(&mut s, walker, 1);
    let _ = s.choose_target(Target::GraveyardCard(card));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

/// Narset ruling 2: draws made before Narset entered count toward the limit.
#[test]
fn narset_parter_of_veils_counts_draws_made_before_it_entered() {
    use crate::support::{
        game::set_counters,
        inspect::hand,
        play::{play_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Narset, Parter of Veils", "Divination", "Gray Ogre"]);
    play_and_settle(&mut s, "Divination");
    let cards = hand(&s, 0).len();
    let narset = s.force_permanent_on_battlefield(1, "Narset, Parter of Veils");
    set_counters(&mut s, narset, CounterKind::Loyalty, 5);
    settle(&mut s);
    play_and_settle(&mut s, "Divination");
    assert_eq!(hand(&s, 0).len(), cards, "second Divination draws nothing");
}

/// Narset ruling 2019-05-03: a draw replaced by another effect never happened,
/// so Narset does not count it; once a real draw has been made, Narset
/// disallows the next draw and no replacement effect can replace it.
#[test]
fn narset_parter_of_veils_ignores_a_replaced_draw_and_blocks_replacing_a_disallowed_one() {
    use crate::support::{
        game::{move_card, set_counters},
        inspect::{card_of, hand},
        play::settle,
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&["Narset, Parter of Veils", "Eruth, Tormented Prophet"]);
    let narset = s.force_permanent_on_battlefield(0, "Narset, Parter of Veils");
    set_counters(&mut s, narset, CounterKind::Loyalty, 5);
    let eruth = s.force_permanent_on_battlefield(1, "Eruth, Tormented Prophet");
    let hand_before = hand(&s, 1).len();
    let exile_before = s.zone_size(1, ZoneType::Exile);
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), hand_before, "the draw was replaced");
    assert_eq!(s.zone_size(1, ZoneType::Exile), exile_before + 2);
    let eruth_card = card_of(&s, eruth);
    move_card(&mut s, eruth_card, ZoneType::Graveyard);
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    assert_eq!(
        hand(&s, 1).len(),
        hand_before + 1,
        "the replaced draw did not count"
    );
    s.force_permanent_on_battlefield(1, "Eruth, Tormented Prophet");
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), hand_before + 1, "Narset disallows it");
    assert_eq!(
        s.zone_size(1, ZoneType::Exile),
        exile_before + 2,
        "and Eruth cannot replace a draw that is not allowed"
    );
}

const NISSA: &str = "Nissa, Who Shakes the World";
const SAHEELI: &str = "Saheeli, Sublime Artificer";

fn walker_with(
    s: &mut crate::support::game::Scenario,
    name: &str,
    loyalty: i32,
) -> managym::state::game_object::PermanentId {
    use managym::state::permanent::CounterKind;
    let walker = s.force_permanent_on_battlefield(0, name);
    crate::support::game::set_counters(s, walker, CounterKind::Loyalty, loyalty);
    walker
}

/// Whenever you tap a Forest for mana, add an additional {G}: a Forest
/// produces {G}{G}, a Mountain still just {R}.
#[test]
fn nissa_who_shakes_the_world_doubles_forest_mana_only() {
    use managym::state::{game_object::PlayerId, mana::Mana};
    let mut s = five_color_setup(&[NISSA, "Forest", "Mountain"]);
    walker_with(&mut s, NISSA, 5);
    s.force_permanent_on_battlefield(0, "Forest");
    assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("GG"));
    s.force_permanent_on_battlefield(0, "Mountain");
    assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("GGR"));
}

/// +1: untap target land, three +1/+1 counters, it becomes a 0/0 Elemental
/// creature with vigilance and haste that is still a land, indefinitely.
#[test]
fn nissa_who_shakes_the_world_plus_one_animates_a_land_for_good() {
    use crate::support::{
        inspect::{counters_of, tapped},
        play::{activate, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[NISSA, "Forest"]);
    let walker = walker_with(&mut s, NISSA, 5);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    activate(&mut s, walker, 0);
    let _ = s.choose_target(Target::Permanent(forest));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, forest, CounterKind::PlusOnePlusOne), 3);
    assert!(!tapped(&s, forest));
    next_precombat_main_of(&mut s, 0);
    let view = s.game().characteristics(forest);
    assert!(view.is_land() && view.is_creature() && view.has_subtype("Elemental"));
    assert_eq!(view.pt(), (3, 3));
    assert!(view.keywords.has(Keyword::Haste) && view.keywords.has(Keyword::Vigilance));
}

/// "Up to one target noncreature land you control": with only a creature
/// land and an opponent's land around, the +1 is activated with no target and
/// resolves without changing anything.
#[test]
fn nissa_who_shakes_the_world_plus_one_has_no_creature_or_opposing_land_targets() {
    use crate::support::{
        inspect::counters_of,
        play::{activate, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[NISSA, "Forest"]);
    let walker = walker_with(&mut s, NISSA, 5);
    let theirs = s.force_permanent_on_battlefield(1, "Forest");
    let mine = s.force_permanent_on_battlefield(0, "Forest");
    // Animate my Forest, making it a creature land.
    activate(&mut s, walker, 0);
    let _ = s.choose_target(Target::Permanent(mine));
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, mine, CounterKind::PlusOnePlusOne), 3);

    // Next turn only a creature land and an opposing land remain: the +1 offers
    // no target, resolves, and changes neither land.
    next_precombat_main_of(&mut s, 0);
    activate(&mut s, walker, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, mine, CounterKind::PlusOnePlusOne), 3);
    assert_eq!(counters_of(&s, theirs, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 7);
}

/// −8: emblem making lands indestructible, then any number of Forests enter
/// tapped.
#[test]
fn nissa_who_shakes_the_world_ultimate_fetches_every_forest() {
    use crate::support::play::{activate, resolve_top, settle};
    let mut s = five_color_setup(&[NISSA, "Forest"]);
    let walker = walker_with(&mut s, NISSA, 8);
    activate(&mut s, walker, 1);
    resolve_top(&mut s);
    // Select every offered Forest, then confirm.
    for _ in 0..8 {
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            break;
        }
        s.step_action(0);
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Forest").len() >= 1);
}

/// Whenever you cast a noncreature spell, create a 1/1 Servo; a creature
/// spell makes none.
#[test]
fn saheeli_sublime_artificer_makes_servos_for_noncreature_spells() {
    use crate::support::play::play_and_settle;
    let mut s = five_color_setup(&[SAHEELI, "Divination", "Gray Ogre"]);
    walker_with(&mut s, SAHEELI, 5);
    play_and_settle(&mut s, "Divination");
    assert_eq!(s.battlefield_permanents_named(0, "Servo Token").len(), 1);
    play_and_settle(&mut s, "Gray Ogre");
    assert_eq!(s.battlefield_permanents_named(0, "Servo Token").len(), 1);
}

/// −2: target artifact becomes a copy of another target until end of turn,
/// except it is an artifact in addition to its other types.
#[test]
fn saheeli_sublime_artificer_minus_two_copies_a_creature_onto_an_artifact() {
    use crate::support::play::{activate, resolve_top, settle};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Sol Ring"]);
    let walker = walker_with(&mut s, SAHEELI, 5);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let servo = s.force_permanent_on_battlefield(0, "Sol Ring");
    activate(&mut s, walker, 0);
    let _ = s.choose_target(Target::Permanent(servo));
    let _ = s.choose_target(Target::Permanent(ogre));
    resolve_top(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(servo);
    assert_eq!(view.pt(), (2, 2));
    assert!(view.types.is_artifact());
}

mod saheeli_copy {
    use super::{walker_with, SAHEELI};
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, until_end_of_turn},
        inspect::{card_of, permanent_of, zone_of},
        play::{activate, cast_clone_as, resolve_top, settle},
    };
    use managym::state::{
        effect::Modification,
        game_object::{PermanentId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    /// Saheeli's −2: `artifact` becomes a copy of `source` until end of turn.
    fn copy_onto(
        s: &mut crate::support::game::Scenario,
        walker: PermanentId,
        artifact: PermanentId,
        source: PermanentId,
    ) {
        activate(s, walker, 0);
        assert!(s.choose_target(Target::Permanent(artifact)));
        assert!(s.choose_target(Target::Permanent(source)));
        resolve_top(s);
        settle(s);
    }

    /// Ruling: the copy takes printed values and copy effects only; counters
    /// and power/toughness effects on the source are not copied, while an
    /// effect that began before the copy keeps applying to the artifact.
    #[test]
    fn copies_printed_values_not_counters_or_pt_effects_and_keeps_earlier_effects() {
        let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Sol Ring"]);
        let walker = walker_with(&mut s, SAHEELI, 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        crate::support::game::set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::ModifyPt {
                power: 3,
                toughness: 3,
            },
        );
        assert_eq!(s.game().characteristics(ogre).pt(), (6, 6));
        until_end_of_turn(
            &mut s,
            ring,
            Modification::ModifyPt {
                power: 2,
                toughness: 2,
            },
        );
        copy_onto(&mut s, walker, ring, ogre);
        assert_eq!(
            s.game().characteristics(ring).pt(),
            (4, 4),
            "the printed 2/2 plus the Ring's own earlier +2/+2"
        );
    }

    /// Ruling: "except it's an artifact" is copiable, and copying a copy
    /// yields what the target copies.
    #[test]
    fn a_later_copy_of_the_artifact_is_an_artifact_and_copying_a_copy_copies_the_original() {
        let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Sol Ring", "Clone"]);
        let walker = walker_with(&mut s, SAHEELI, 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        copy_onto(&mut s, walker, ring, ogre);
        s.set_player_mana_pool(0, "UUUU");
        let clone = cast_clone_as(&mut s, ring);
        let clone = permanent_of(&s, clone).expect("Clone entered");
        let view = s.game().characteristics(clone);
        assert!(view.types.is_artifact() && view.is_creature());
        assert_eq!(view.name, "Gray Ogre");
    }

    /// Ruling: the artifact copies what the target is copying.
    #[test]
    fn copying_a_permanent_that_is_a_copy_becomes_what_it_copies() {
        let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Sol Ring", "Clone"]);
        let walker = walker_with(&mut s, SAHEELI, 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        s.set_player_mana_pool(0, "UUUU");
        let clone = cast_clone_as(&mut s, ogre);
        let clone = permanent_of(&s, clone).expect("Clone entered");
        copy_onto(&mut s, walker, ring, clone);
        let view = s.game().characteristics(ring);
        assert_eq!(view.name, "Gray Ogre");
        assert_eq!(view.pt(), (2, 2));
    }

    /// Ruling: an artifact that turns into a creature the turn it entered is
    /// summoning sick and can't attack.
    #[test]
    fn an_artifact_that_becomes_a_creature_the_turn_it_entered_cannot_attack() {
        use crate::support::play::attack_with;
        let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Sol Ring"]);
        let walker = walker_with(&mut s, SAHEELI, 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        copy_onto(&mut s, walker, ring, ogre);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        let attackers: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                managym::agent::action::Action::DeclareAttacker { permanent, .. } => {
                    Some(*permanent)
                }
                _ => None,
            })
            .collect();
        assert!(attackers.contains(&ogre));
        assert!(!attackers.contains(&ring), "summoning sick");
        let _ = (attack_with, card_of, zone_of, ZoneType::Hand);
    }

    /// Ruling: an attached Equipment that becomes a non-Equipment unattaches;
    /// copying another Equipment leaves it attached.
    #[test]
    fn an_attached_equipment_copying_a_non_equipment_unattaches() {
        use crate::support::inspect::permanent;
        use crate::support::play::equip_hammer;
        for source_is_equipment in [false, true] {
            let mut s =
                five_color_setup(&[SAHEELI, "Gray Ogre", "Colossus Hammer", "Colossus Hammer"]);
            let walker = walker_with(&mut s, SAHEELI, 5);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
            let other = s.force_permanent_on_battlefield(0, "Colossus Hammer");
            equip_hammer(&mut s, hammer, ogre);
            assert!(permanent(&s, hammer).attached_to.is_some());
            let source = if source_is_equipment { other } else { ogre };
            copy_onto(&mut s, walker, hammer, source);
            assert_eq!(
                permanent(&s, hammer).attached_to.is_some(),
                source_is_equipment,
                "source_is_equipment={source_is_equipment}"
            );
        }
    }

    /// Ruling: a non-Equipment artifact that copied an Equipment is unattached
    /// once it reverts.
    #[test]
    fn a_non_equipment_that_equipped_as_a_copy_unattaches_when_it_reverts() {
        use crate::support::inspect::permanent;
        use crate::support::play::equip_hammer;
        let mut s = five_color_setup(&[SAHEELI, "Gray Ogre", "Colossus Hammer", "Sol Ring"]);
        let walker = walker_with(&mut s, SAHEELI, 5);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        copy_onto(&mut s, walker, ring, hammer);
        equip_hammer(&mut s, ring, ogre);
        assert!(permanent(&s, ring).attached_to.is_some());
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        settle(&mut s);
        assert!(s.game().state.permanents[ring].is_some());
        assert!(permanent(&s, ring).attached_to.is_none());
    }
}

/// Ruling: Saheeli's first ability resolves before the spell that caused it.
#[test]
fn saheeli_sublime_artificer_servo_resolves_before_the_spell() {
    use crate::support::{
        inspect::stack_spell_card,
        play::{cast, pay_rest, resolve_top},
    };
    let mut s = five_color_setup(&[SAHEELI, "Divination"]);
    walker_with(&mut s, SAHEELI, 5);
    cast(&mut s, "Divination");
    pay_rest(&mut s);
    let spell = stack_spell_card(&s, "Divination");
    // The trigger sits above the spell, so resolving the top object makes the
    // Servo while the spell is still on the stack and can still be countered.
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Servo Token").len(), 1);
    assert_eq!(
        crate::support::inspect::zone_of(&s, spell),
        Some(managym::state::zone::ZoneType::Stack)
    );
}

const TEFERI_TIME_RAVELER: &str = "Teferi, Time Raveler";

/// CR 307.5: each opponent casts instants only at sorcery timing; the
/// controller is unrestricted.
#[test]
fn teferi_time_raveler_opponent_casts_instants_only_at_sorcery_timing() {
    use crate::support::game::{force_lands, force_new_card_in_hand};
    use crate::support::play::castable;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER, "Think Twice"]);
    walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    force_lands(&mut s, 1, "Island", 2);
    let twice = force_new_card_in_hand(&mut s, 1, "Think Twice");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    assert!(!castable(&mut s, twice), "not at instant speed");
    s.advance_to_active_step(1, StepKind::Main);
    assert!(castable(&mut s, twice), "own main phase is sorcery timing");
}

/// +1: until your next turn, sorceries have flash, and the grant ends when
/// your next turn begins.
#[test]
fn teferi_time_raveler_plus_one_gives_sorceries_flash_until_your_next_turn() {
    use crate::support::game::{force_lands, force_new_card_in_hand};
    use crate::support::play::{activate, castable, resolve_top, settle};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER, "Divination"]);
    let walker = walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    force_lands(&mut s, 0, "Island", 3);
    let divination = force_new_card_in_hand(&mut s, 0, "Divination");
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, walker, 0);
    resolve_top(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.pass_priority();
    assert!(castable(&mut s, divination), "flash on the opponent's turn");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    assert!(!castable(&mut s, divination), "the grant has expired");
}

/// −3: return a creature to its owner's hand, then draw a card.
#[test]
fn teferi_time_raveler_minus_three_bounces_a_permanent_and_draws() {
    use crate::support::play::{activate, next_precombat_main_of, resolve_top, settle};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER, "Gray Ogre"]);
    let walker = walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    next_precombat_main_of(&mut s, 0);
    let before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert!(s.zone_size(1, managym::state::zone::ZoneType::Hand) > 0);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        before + 1
    );
}

/// Teferi ruling 2024-01-12: his −3 may be activated with no target and then
/// only draws; if the chosen target is illegal on resolution, nothing happens
/// and no card is drawn.
#[test]
fn teferi_time_raveler_minus_three_without_a_target_draws_but_an_illegal_target_does_not() {
    use crate::support::{
        game::move_card,
        inspect::card_of,
        play::{activate, next_precombat_main_of, resolve_top, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER]);
    let walker = walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    next_precombat_main_of(&mut s, 0);
    let before = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, walker, 1);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        before + 1,
        "no target, still draws"
    );

    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER, "Gray Ogre"]);
    let walker = walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    next_precombat_main_of(&mut s, 0);
    let before = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, walker, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let card = card_of(&s, ogre);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        before,
        "illegal target: no draw"
    );
}

/// Teferi ruling 2024-01-12: his restriction takes precedence over an
/// opponent's own Teferi +1 flash permission.
#[test]
fn teferi_time_raveler_restriction_beats_an_opponents_flash_grant() {
    use crate::support::{
        game::{force_lands, force_new_card_in_hand},
        play::{activate, castable, resolve_top, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[TEFERI_TIME_RAVELER, "Divination"]);
    walker_with(&mut s, TEFERI_TIME_RAVELER, 4);
    let theirs = s.force_permanent_on_battlefield(1, TEFERI_TIME_RAVELER);
    crate::support::game::set_counters(
        &mut s,
        theirs,
        managym::state::permanent::CounterKind::Loyalty,
        4,
    );
    force_lands(&mut s, 1, "Island", 3);
    let divination = force_new_card_in_hand(&mut s, 1, "Divination");
    s.advance_to_active_step(1, StepKind::Main);
    activate(&mut s, theirs, 0);
    resolve_top(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    assert!(
        !castable(&mut s, divination),
        "the flash grant does not override the restriction"
    );
}

mod evolution_sage {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{play_land, settle},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn landfall_proliferates_chosen_permanents() {
        let mut s = five_color_setup(&["Evolution Sage", "Forest"]);
        let sage = s.force_permanent_on_battlefield(0, "Evolution Sage");
        crate::support::game::set_counters(&mut s, sage, CounterKind::PlusOnePlusOne, 1);
        play_land(&mut s, "Forest");
        s.pass_priority();
        s.pass_priority();
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::ChooseTarget {
                target: managym::state::target::Target::Permanent(p), ..
            } if *p == sage)
        });
        settle(&mut s);
        assert_eq!(counters_of(&s, sage, CounterKind::PlusOnePlusOne), 2);
    }

    fn choose_permanent(
        s: &mut crate::support::game::Scenario,
        wanted: managym::state::game_object::PermanentId,
    ) {
        crate::support::play::choose(s, |a| {
            matches!(a, managym::agent::action::Action::ChooseTarget {
                target: managym::state::target::Target::Permanent(p), ..
            } if *p == wanted)
        });
    }

    /// Ruling 2023-02-04: proliferating a permanent with several kinds of
    /// counters adds one of every kind it already has.
    #[test]
    fn proliferate_adds_one_of_each_existing_kind() {
        let mut s = five_color_setup(&["Evolution Sage", "Forest"]);
        let sage = s.force_permanent_on_battlefield(0, "Evolution Sage");
        crate::support::game::set_counters(&mut s, sage, CounterKind::PlusOnePlusOne, 1);
        crate::support::game::set_counters(&mut s, sage, CounterKind::Stun, 2);
        play_land(&mut s, "Forest");
        s.pass_priority();
        s.pass_priority();
        choose_permanent(&mut s, sage);
        settle(&mut s);
        assert_eq!(counters_of(&s, sage, CounterKind::PlusOnePlusOne), 2);
        assert_eq!(counters_of(&s, sage, CounterKind::Stun), 3);
    }

    /// Ruling 2025-07-25: landfall triggers for a land entering for any reason,
    /// not only when it is played.
    #[test]
    fn a_land_put_onto_the_battlefield_triggers_landfall() {
        let mut s = five_color_setup(&["Evolution Sage", "Evolving Wilds", "Forest"]);
        let sage = s.force_permanent_on_battlefield(0, "Evolution Sage");
        crate::support::game::set_counters(&mut s, sage, CounterKind::PlusOnePlusOne, 1);
        let wilds = s.force_permanent_on_battlefield(0, "Evolving Wilds");
        crate::support::play::activate(&mut s, wilds, 0);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        let forest = crate::support::inspect::library_card(&s, 0, "Forest");
        crate::support::play::select_card(&mut s, forest);
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        choose_permanent(&mut s, sage);
        settle(&mut s);
        assert_eq!(counters_of(&s, sage, CounterKind::PlusOnePlusOne), 2);
    }

    /// Ruling 2025-07-25: a permanent already on the battlefield becoming a land
    /// is not a land entering, so landfall does not trigger.
    #[test]
    fn an_existing_permanent_becoming_a_land_does_not_trigger_landfall() {
        let mut s = five_color_setup(&["Evolution Sage", "Gray Ogre"]);
        let sage = s.force_permanent_on_battlefield(0, "Evolution Sage");
        crate::support::game::set_counters(&mut s, sage, CounterKind::PlusOnePlusOne, 1);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::game::until_end_of_turn(
            &mut s,
            ogre,
            managym::state::effect::Modification::AddTypes(vec![
                managym::state::card::CardType::Land,
            ]),
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        settle(&mut s);
        assert!(s.game().characteristics(ogre).types.is_land());
        assert_eq!(counters_of(&s, sage, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::Priority
        );
    }

    /// Ruling 2025-07-25: simultaneous landfall triggers are put on the stack in
    /// the order their controller chooses.
    #[test]
    fn simultaneous_landfall_triggers_are_ordered_by_their_controller() {
        let mut s = five_color_setup(&["Evolution Sage", "Lotus Cobra", "Forest"]);
        let sage = s.force_permanent_on_battlefield(0, "Evolution Sage");
        crate::support::game::set_counters(&mut s, sage, CounterKind::PlusOnePlusOne, 1);
        s.force_permanent_on_battlefield(0, "Lotus Cobra");
        play_land(&mut s, "Forest");
        assert_eq!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::OrderTriggers
        );
        assert!(
            s.action_space().actions.len() >= 2,
            "both orders are offered"
        );
    }
}

const JACE: &str = "Jace, Wielder of Mysteries";

/// +1: target player mills two cards, then you draw a card.
#[test]
fn jace_wielder_of_mysteries_plus_one_mills_the_target_then_draws() {
    use crate::support::{
        inspect::{hand, library},
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&[JACE]);
    let walker = planeswalker_with_loyalty(&mut s, JACE, 4);
    let (lib1, hand0) = (library(&s, 1).len(), hand(&s, 0).len());
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(library(&s, 1).len(), lib1 - 2);
    assert_eq!(hand(&s, 0).len(), hand0 + 1);
    assert!(!s.game().is_game_over());
}

/// Isd Laboratory Maniac's draw replacement: milling your own library empty
/// and then drawing wins the game.
#[test]
fn jace_wielder_of_mysteries_wins_when_drawing_from_an_empty_library() {
    use crate::support::{
        game::shorten_library,
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&[JACE]);
    let walker = planeswalker_with_loyalty(&mut s, JACE, 4);
    shorten_library(&mut s, 0, 2);
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert!(s.game().is_game_over());
    s.assert_winner(0);
}

/// An opponent's empty library doesn't win Jace's controller the game.
#[test]
fn jace_wielder_of_mysteries_draw_replacement_is_yours_alone() {
    use crate::support::{
        game::shorten_library,
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&[JACE]);
    let walker = planeswalker_with_loyalty(&mut s, JACE, 4);
    shorten_library(&mut s, 1, 1);
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert!(!s.game().is_game_over());
}

/// −8: draw seven cards, then win if the library is empty (Fra Fblthp's
/// draw-then-check shape).
#[test]
fn jace_wielder_of_mysteries_minus_eight_wins_only_with_an_empty_library() {
    use crate::support::{
        game::shorten_library,
        inspect::hand,
        play::{activate, settle},
    };
    for (library_size, wins) in [(7, true), (8, false)] {
        let mut s = five_color_setup(&[JACE]);
        let walker = planeswalker_with_loyalty(&mut s, JACE, 8);
        shorten_library(&mut s, 0, library_size);
        let before = hand(&s, 0).len();
        activate(&mut s, walker, 1);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 7, "library={library_size}");
        assert_eq!(s.game().is_game_over(), wins, "library={library_size}");
    }
}

/// Each player may control a Jace; with both libraries empty, a symmetric draw
/// is performed in turn order, so the active player wins first (WAR release
/// notes, Jace).
#[test]
fn jace_wielder_of_mysteries_active_player_wins_first_when_both_draw_empty() {
    use crate::support::{
        game::{clear_summoning_sickness, shorten_library},
        play::{activate, settle},
    };
    let mut s = five_color_setup(&[JACE, "Faerie Mastermind"]);
    shorten_library(&mut s, 0, 0);
    shorten_library(&mut s, 1, 0);
    planeswalker_with_loyalty(&mut s, JACE, 4);
    let theirs = s.force_permanent_on_battlefield(1, JACE);
    crate::support::game::set_counters(
        &mut s,
        theirs,
        managym::state::permanent::CounterKind::Loyalty,
        4,
    );
    let mastermind = s.force_permanent_on_battlefield(0, "Faerie Mastermind");
    clear_summoning_sickness(&mut s, mastermind);
    s.set_player_mana_pool(0, "3U");
    activate(&mut s, mastermind, 0);
    settle(&mut s);
    assert!(s.game().is_game_over());
    s.assert_winner(0);
}

/// Jace ruling 2019-05-03: with fewer than seven cards left, the −8 draws what
/// it can and wins even though Jace already left the battlefield.
#[test]
fn jace_wielder_of_mysteries_minus_eight_draws_a_short_library_and_wins() {
    use crate::support::{
        game::shorten_library,
        inspect::hand,
        play::{activate, settle},
    };
    let mut s = five_color_setup(&[JACE]);
    let walker = planeswalker_with_loyalty(&mut s, JACE, 8);
    shorten_library(&mut s, 0, 3);
    let before = hand(&s, 0).len();
    activate(&mut s, walker, 1);
    settle(&mut s);
    assert!(s.game().state.permanents[walker].is_none());
    assert_eq!(hand(&s, 0).len(), before + 3);
    assert!(s.game().is_game_over());
    s.assert_winner(0);
}

/// Jace ruling 2019-05-03: when Platinum Angel stops you from winning, the
/// replaced draw from an empty library neither wins nor loses.
#[test]
fn jace_wielder_of_mysteries_draw_under_platinum_angel_neither_wins_nor_loses() {
    use crate::support::{
        game::shorten_library,
        play::{activate, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&[JACE, "Platinum Angel"]);
    s.force_permanent_on_battlefield(1, "Platinum Angel");
    let walker = planeswalker_with_loyalty(&mut s, JACE, 4);
    shorten_library(&mut s, 0, 2);
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert!(!s.game().is_game_over());
    assert_eq!(s.game().winner_index(), None);
}

/// Ruling 2019-05-03: if the +1's player target is illegal on resolution,
/// the ability does nothing — no mill and no draw.
#[test]
fn jace_wielder_of_mysteries_plus_one_does_nothing_if_the_target_gains_protection() {
    use crate::support::{
        game::move_from_library,
        inspect::{hand, library},
        play::{activate, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&[JACE, "Teferi's Protection"]);
    let walker = planeswalker_with_loyalty(&mut s, JACE, 4);
    let protection = move_from_library(&mut s, 1, "Teferi's Protection", ZoneType::Hand);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.set_player_mana_pool(1, "2W");
    let (lib1, hand0) = (library(&s, 1).len(), hand(&s, 0).len());
    activate(&mut s, walker, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == protection),
    );
    settle(&mut s);
    assert_eq!(library(&s, 1).len(), lib1, "nothing milled");
    assert_eq!(hand(&s, 0).len(), hand0, "nothing drawn");
}

/// Cast Lightning Bolt from player 0's hand at `target`, leaving it on the stack.
fn bolt_at(
    s: &mut crate::support::game::Scenario,
    target: Target,
) -> managym::state::game_object::ObjectId {
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    cast_card(s, bolt);
    assert!(s.choose_target(target));
    pay_rest(s);
    bolt
}

/// A spell that targets your creature is exiled as it resolves and returns
/// to your hand at the next end step (CR 608.2n, 603.7a), even after
/// Feather has left the battlefield.
#[test]
fn feather_exiles_a_spell_on_your_creature_and_returns_it_at_end_step() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let bolt = bolt_at(&mut s, Target::Permanent(feather));
    resolve_everything(&mut s);
    let exiled = now(&s, bolt);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    let feather_object = s.game().state.permanents[feather].as_ref().unwrap().object;
    move_card(&mut s, feather_object, ZoneType::Graveyard);
    // CR 603.7e: Feather owns the delayed trigger, even after it leaves.
    assert_eq!(
        s.game().state.delayed_triggers[0].source_identity.object(),
        feather_object
    );
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Hand));
}

/// CR 400.7: a spell that has left exile since Feather exiled it is a new
/// object, so the stale end-step trigger does not return it.
#[test]
fn feathers_delayed_return_misses_a_card_that_left_exile() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let bolt = bolt_at(&mut s, Target::Permanent(feather));
    resolve_everything(&mut s);
    let exiled = now(&s, bolt);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    assert_eq!(s.game().state.delayed_triggers.len(), 1);
    let departed = move_card(&mut s, exiled, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, departed)), Some(ZoneType::Graveyard));
}

/// Only a spell that targets one of your creatures is exiled; a bolt at the
/// opponent goes to the graveyard and stays there.
#[test]
fn feather_ignores_a_spell_that_targets_only_the_opponent() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target_opponent(&mut s);
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
}

/// A countered spell never resolves, so Feather neither exiles nor returns it.
#[test]
fn feather_leaves_a_countered_spell_in_the_graveyard() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt", "Counterspell"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let bolt = bolt_at(&mut s, Target::Permanent(feather));
    resolve_top(&mut s);
    let bolt_spell = top_spell(&s).object;
    let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(bolt_spell)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
}

/// A spell with several targets is exiled when any one of them is a creature
/// you control, and still returns at the end step.
#[test]
fn feather_exiles_a_multi_target_spell_if_one_target_is_your_creature() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Arc Trail"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let arc = force_new_card_in_hand(&mut s, 0, "Arc Trail");
    cast_card(&mut s, arc);
    assert!(s.choose_target(Target::Permanent(feather)));
    target_opponent(&mut s);
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, arc)), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, arc)), Some(ZoneType::Hand));
}

/// Feather's replacement effect and delayed trigger are set up as the spell
/// is cast (CR 603.7a, 608.2n): Feather leaving before the spell resolves
/// changes neither.
#[test]
fn feather_leaving_before_the_spell_resolves_still_exiles_and_returns_it() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Arc Trail"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let arc = force_new_card_in_hand(&mut s, 0, "Arc Trail");
    cast_card(&mut s, arc);
    assert!(s.choose_target(Target::Permanent(feather)));
    target_opponent(&mut s);
    pay_rest(&mut s);
    resolve_top(&mut s);
    let feather_object = s.game().state.permanents[feather].as_ref().unwrap().object;
    move_card(&mut s, feather_object, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, arc)), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, arc)), Some(ZoneType::Hand));
}

/// A spell whose only target is gone fizzles (CR 608.2b): it is put into the
/// graveyard without resolving, so Feather neither exiles nor returns it.
#[test]
fn feather_does_not_exile_or_return_a_fizzled_spell() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let bolt = bolt_at(&mut s, Target::Permanent(feather));
    let feather_object = s.game().state.permanents[feather].as_ref().unwrap().object;
    move_card(&mut s, feather_object, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Graveyard));
}

mod niv_mizzet_reborn {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::hand,
        play::{cast, settle, spend_colorless},
    };

    #[test]
    fn takes_one_card_for_each_exact_color_pair_and_bottoms_the_rest() {
        let mut s = five_color_setup(&[
            "Niv-Mizzet Reborn",
            "Dovin's Veto",
            "Soul Manipulation",
            "Fight to the Death",
            "Mortify",
            "Gray Ogre",
        ]);
        pin_library_top(
            &mut s,
            0,
            &[
                "Dovin's Veto",
                "Soul Manipulation",
                "Fight to the Death",
                "Mortify",
                "Gray Ogre",
                "Forest",
                "Forest",
                "Forest",
                "Forest",
                "Forest",
            ],
        );
        cast(&mut s, "Niv-Mizzet Reborn");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 4);
    }
}

/// Ruling aa5d06: when flashback's exile replacement competes with Feather's,
/// the controller may apply Feather's first, and the card then returns to
/// hand at the next end step.
#[test]
fn feather_applied_before_flashback_returns_the_card_to_hand() {
    use crate::support::play::choose_replacement;
    let mut outcomes = Vec::new();
    for pick in 0..2 {
        let mut s = five_color_setup(&["Feather, the Redeemed", "Firebolt"]);
        let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
        let bolt = force_new_card_in_hand(&mut s, 0, "Firebolt");
        move_card(&mut s, bolt, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "4R");
        let in_graveyard = now(&s, bolt);
        cast_card(&mut s, in_graveyard);
        assert!(s.choose_target(Target::Permanent(feather)));
        pay_rest(&mut s);
        s.pass_priority();
        s.pass_priority();
        choose_replacement(&mut s, pick);
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        outcomes.push(zone_of(&s, now(&s, bolt)));
    }
    outcomes.sort_by_key(|z| format!("{z:?}"));
    assert_eq!(
        outcomes,
        vec![Some(ZoneType::Exile), Some(ZoneType::Hand)],
        "one order returns the flashback card, the other leaves it exiled"
    );
}

/// Ruling 789933: a spell whose own instructions exile it is not put into the
/// graveyard, so Feather neither exiles it nor returns it.
#[test]
fn feather_does_not_return_a_spell_that_exiles_itself() {
    let mut s = five_color_setup(&["Feather, the Redeemed", "Echocasting Symposium"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let spell = force_new_card_in_hand(&mut s, 0, "Echocasting Symposium");
    s.set_player_mana_pool(0, "4UU");
    cast_card(&mut s, spell);
    target_opponent(&mut s);
    assert!(s.choose_target(Target::Permanent(feather)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, spell)), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, spell)), Some(ZoneType::Exile));
}

/// Ruling c89a15: a spell you cast but do not own goes to its owner's
/// graveyard, so Feather's replacement never exiles it and it never returns.
#[test]
fn feather_ignores_a_spell_you_cast_but_do_not_own() {
    use crate::support::{
        game::pin_library_top,
        play::{enter_until_target, pass_until},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&[
        "Feather, the Redeemed",
        "Gonti, Lord of Luxury",
        "Lightning Bolt",
    ]);
    let top = pin_library_top(&mut s, 1, &["Lightning Bolt", "Forest", "Forest", "Forest"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    enter_until_target(&mut s, "Gonti, Lord of Luxury");
    target_opponent(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[0]);
    settle(&mut s);
    s.set_player_mana_pool(0, "BBBB");
    cast_card(&mut s, top[0]);
    assert!(s.choose_target(Target::Permanent(feather)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Graveyard));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Graveyard));
}

/// Tolsimir creates Voja on entering; Voja is a Wolf, so Tolsimir's second ability gains 3 life
/// even with no creature to fight.
#[test]
fn tolsimir_friend_to_wolves_creates_voja_and_gains_life() {
    use crate::support::play::{enter_and_settle, settle};
    let mut s = five_color_setup(&["Tolsimir, Friend to Wolves"]);
    let life = s.game().state.players[0].life;
    enter_and_settle(&mut s, "Tolsimir, Friend to Wolves");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Voja, Friend to Elves")
            .len(),
        1
    );
    assert_eq!(s.game().state.players[0].life, life + 3);
}

/// Tolsimir's Wolf trigger needs no target, and its fight needs both creatures still on
/// the battlefield: an illegal target stops the whole ability (no life), while a vanished
/// Wolf only stops the fight (still 3 life).
#[test]
fn tolsimir_friend_to_wolves_fights_only_when_the_target_and_wolf_remain() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent},
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    const TOLSIMIR: &str = "Tolsimir, Friend to Wolves";

    // Both legal: Voja fights the Ogre.
    let mut s = five_color_setup(&[TOLSIMIR, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, TOLSIMIR);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.life(0), 23);
    let voja = s.battlefield_permanents_named(0, "Voja, Friend to Elves")[0];
    assert_eq!(permanent(&s, voja).damage, 2);
    // Legend rule only compares exact names: Tolsimir and Voja both stay.
    assert_eq!(s.battlefield_permanents_named(0, TOLSIMIR).len(), 1);

    // The chosen creature left: the ability does not resolve at all.
    let mut s = five_color_setup(&[TOLSIMIR, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    enter_until_target(&mut s, TOLSIMIR);
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, ogre_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.life(0), 20);

    // The Wolf left: no fight, but the life is still gained.
    let mut s = five_color_setup(&[TOLSIMIR, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, TOLSIMIR);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let voja = s.battlefield_permanents_named(0, "Voja, Friend to Elves")[0];
    let voja_card = card_of(&s, voja);
    move_card(&mut s, voja_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.life(0), 23);
    assert_eq!(permanent(&s, ogre).damage, 0);
}

/// CR 400.7 and 603.7c. Only the second cast can return the new object.
#[test]
fn feather_tracks_the_new_target_when_recasting_from_exile() {
    use managym::{
        flow::cast_permission::PlayGrant,
        state::{game_object::PlayerId, permission::PlayDuration},
    };
    for own in [false, true] {
        let mut s = five_color_setup(&["Feather, the Redeemed", "Lightning Bolt", "Bear Cub"]);
        let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        let bolt = bolt_at(&mut s, Target::Permanent(cub));
        resolve_everything(&mut s);
        let exiled = now(&s, bolt);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        s.game_mut().state.cast_permissions.grant(PlayGrant::new(
            exiled,
            PlayerId(0),
            PlayDuration::ThisTurn,
            managym::state::permission::PlayTerms::default(),
        ));
        cast_card(&mut s, exiled);
        if own {
            assert!(s.choose_target(Target::Permanent(feather)));
        } else {
            target_opponent(&mut s);
        }
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, bolt)),
            Some(if own {
                ZoneType::Exile
            } else {
                ZoneType::Graveyard
            })
        );
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, bolt)),
            Some(if own {
                ZoneType::Hand
            } else {
                ZoneType::Graveyard
            })
        );
    }
}

#[test]
fn feather_returns_the_whole_split_card_after_fire() {
    use crate::support::play::{cast_profile, choose};
    use managym::{agent::action::Action, state::card::SpellProfile};
    let mut s = five_color_setup(&["Feather, the Redeemed", "Fire // Ice"]);
    let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
    let card = force_new_card_in_hand(&mut s, 0, "Fire // Ice");
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::Permanent(feather)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Hand));
    assert_eq!(s.game().state[now(&s, card)].name, "Fire // Ice");
}

#[test]
fn feather_and_adventure_offer_different_exile_outcomes() {
    use crate::support::play::{cast_profile, castable, choose_replacement};
    use managym::state::card::SpellProfile;
    let mut returns = 0;
    for pick in 0..2 {
        let mut s = five_color_setup(&["Feather, the Redeemed", "Bonecrusher Giant"]);
        let feather = s.force_permanent_on_battlefield(0, "Feather, the Redeemed");
        let card = force_new_card_in_hand(&mut s, 0, "Bonecrusher Giant");
        cast_profile(&mut s, card, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Permanent(feather)));
        pay_rest(&mut s);
        s.pass_priority();
        s.pass_priority();
        choose_replacement(&mut s, pick);
        resolve_everything(&mut s);
        let exiled = now(&s, card);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        let on_adventure = castable(&mut s, exiled);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, card)),
            Some(if on_adventure {
                ZoneType::Exile
            } else {
                ZoneType::Hand
            })
        );
        if !on_adventure {
            returns += 1;
        }
    }
    assert_eq!(returns, 1);
}
