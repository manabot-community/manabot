//! Urza's Saga card behavior.
use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, set_counters},
    play::{attack_with, command, pass_until, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{game_object::PlayerId, mana::Mana, permanent::CounterKind},
};

#[test]
fn fog_bank_blocks_a_lifelinker_in_both_replacement_orders() {
    let mut s = five_color_setup(&["Fog Bank", "Healer's Hawk", "Twinflame Tyrant"]);
    let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
    s.force_permanent_on_battlefield(0, "Twinflame Tyrant");
    let fog = s.force_permanent_on_battlefield(1, "Fog Bank");
    set_counters(&mut s, fog, CounterKind::PlusOnePlusOne, 1);
    clear_summoning_sickness(&mut s, hawk);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, hawk);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.action_space().actions.len(), 2);
    for mode in 0..2 {
        let mut branch = s.clone();
        let (mut replay, _) = command(
            &mut branch,
            |action| matches!(action, Action::ChooseMode {mode: choice, ..} if *choice == mode),
        );
        for game in [&mut branch, &mut replay] {
            game.advance_to_active_step(0, StepKind::EndOfCombat);
            assert_eq!(game.life(0), 20);
            for creature in [hawk, fog] {
                assert_eq!(
                    game.game().state.permanents[creature]
                        .as_ref()
                        .unwrap()
                        .damage,
                    0
                );
            }
        }
    }
}

#[test]
fn foundations_discard_duress() {
    crate::assert_revealed_discard("Duress", &["Lightning Bolt", "Giant Growth"]);
}

#[test]
fn confiscate_competes_with_later_control_and_releases_its_permanent() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent, permanent_named},
        play::{cast, settle, spend_colorless},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            effect::{EffectDuration, Modification},
            game_object::Target,
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Confiscate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.force_permanent_on_battlefield(1, "Island");
    cast(&mut s, "Confiscate");
    let (mut fork, _) = command(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == ogre),
    );
    for s in [&mut s, &mut fork] {
        spend_colorless(s);
        settle(s);
        assert_eq!(permanent(s, ogre).controller, PlayerId(0));
        assert!(permanent(s, ogre).without_continuous_control);
        let view = Observation::for_player(s.game(), PlayerId(1));
        let row = crate::support::inspect::visible_permanent(s.game(), &view, ogre);
        assert_eq!(row.entry_controller_id, Some(view.agent.id));
        assert_eq!(row.controller_id, view.opponent.id);
        let affected = s.game().affected_permanent(ogre);
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            affected,
            Modification::Control,
            EffectDuration::EndOfTurn,
        );
        assert_eq!(permanent(s, ogre).controller, PlayerId(1));
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(permanent(s, ogre).controller, PlayerId(0));
        let aura = card_of(s, permanent_named(s, "Confiscate"));
        move_card(s, aura, ZoneType::Graveyard);
        assert_eq!(permanent(s, ogre).controller, PlayerId(1));
        assert!(permanent(s, ogre).without_continuous_control);
    }
    assert_eq!(
        s.game().state.deterministic_hash(),
        fork.game().state.deterministic_hash()
    );
}

#[test]
fn confiscate_follows_its_own_controller_even_when_it_is_the_older_aura() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent, permanent_named},
        play::{cast, settle},
    };
    use managym::state::{
        effect::{EffectDuration, Modification},
        game_object::Target,
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Confiscate"]);
    let land = s.force_permanent_on_battlefield(1, "Island");
    s.force_permanent_on_battlefield(0, "Forest");
    s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    cast(&mut s, "Confiscate");
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);
    let aura = permanent_named(&s, "Confiscate");
    assert_eq!(permanent(&s, land).controller, PlayerId(0));
    let affected = s.game().affected_permanent(aura);
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        affected,
        Modification::Control,
        EffectDuration::Indefinite,
    );
    assert_eq!(permanent(&s, land).controller, PlayerId(1));
    let card = card_of(&s, aura);
    move_card(&mut s, card, ZoneType::Graveyard);
    assert_eq!(permanent(&s, land).controller, PlayerId(1));
    assert!(permanent(&s, land).tapped);
}

#[test]
fn confiscates_departure_removes_the_blocker_but_the_attacker_stays_blocked() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{card_of, permanent, permanent_named},
        play::{cast, settle},
    };
    use managym::{
        agent::observation::Observation,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Confiscate", "Gray Ogre", "Hill Giant", "Giant Growth"]);
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let attacker = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Confiscate");
    assert!(s.choose_target(Target::Permanent(blocker)));
    settle(&mut s);
    s.force_permanent_on_battlefield(0, "Forest");
    move_to_hand(&mut s, "Giant Growth");
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.advance_to_active_step(1, StepKind::DeclareBlockers);
    s.declare_block();
    let aura = card_of(&s, permanent_named(&s, "Confiscate"));
    move_card(&mut s, aura, ZoneType::Graveyard);
    assert_eq!(permanent(&s, blocker).controller, PlayerId(1));
    let obs = Observation::for_player(s.game(), PlayerId(1));
    let row = |id| {
        obs.agent_permanents
            .iter()
            .find(|p| p.id == permanent(&s, id).id.0 as i32)
            .unwrap()
    };
    assert!(row(attacker).blocked);
    assert_eq!(row(blocker).blocking, None);
    s.advance_to_active_step(1, StepKind::EndOfCombat);
    assert_eq!(s.life(0), 20);
    assert_eq!(permanent(&s, attacker).damage, 0);
    assert_eq!(permanent(&s, blocker).damage, 0);
}

#[test]
fn blanchwood_armor_counts_the_auras_controllers_forests() {
    use crate::support::play::{cast, settle};
    use managym::state::{
        effect::{EffectDuration, Modification},
        game_object::Target,
    };
    let mut s = five_color_setup(&["Blanchwood Armor", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Forest");
    cast(&mut s, "Blanchwood Armor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    let affected = s.game().affected_permanent(ogre);
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        affected,
        Modification::Control,
        EffectDuration::Indefinite,
    );
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    s.force_permanent_on_battlefield(0, "Forest");
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
}

#[test]
fn cr_707_2_clone_copies_chimeric_staff_without_its_animation() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_of,
        play::{activate, cast_clone_as, choose_mode, offers_ability, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Chimeric Staff", "Clone"]);
    let staff = s.force_permanent_on_battlefield(0, "Chimeric Staff");
    let animate = |s: &mut crate::support::game::Scenario, id, x| {
        activate(s, id, 0);
        choose_mode(s, x);
        spend_colorless(s);
        settle(s);
    };
    animate(&mut s, staff, 5);
    let original = s.game().characteristics(staff);
    assert_eq!(original.pt(), (5, 5));
    assert!(original.subtypes.iter().any(|name| name == "Construct"));
    let clone = cast_clone_as(&mut s, staff);
    let copy = permanent_of(&s, clone).unwrap();
    let view = s.game().characteristics(copy);
    assert!(view.types.is_artifact());
    assert!(!view.types.is_creature());
    assert!(view.subtypes.is_empty());
    assert!(offers_ability(&mut s, copy, 0));
    animate(&mut s, copy, 3);
    assert_eq!(s.game().characteristics(copy).pt(), (3, 3));
}

/// Telepathy shows its controller the opponent's hand while it is on the
/// battlefield, and the hand is hidden again once it leaves.
#[test]
fn telepathy_reveals_the_opponents_hand_only_while_on_the_battlefield() {
    use crate::support::{game::force_new_card_in_hand, inspect::card_of};
    use managym::{agent::observation::Observation, state::zone::ZoneType};
    let mut s = five_color_setup(&["Telepathy", "Plains"]);
    force_new_card_in_hand(&mut s, 1, "Plains");
    let seen = |s: &crate::support::game::Scenario| {
        Observation::for_player(s.game(), PlayerId(0))
            .opponent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Hand)
            .count()
    };
    assert_eq!(seen(&s), 0);
    let telepathy = s.force_permanent_on_battlefield(0, "Telepathy");
    assert_eq!(seen(&s), s.zone_size(1, ZoneType::Hand));
    let card = card_of(&s, telepathy);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    assert_eq!(seen(&s), 0);
}

#[test]
fn confiscate_changes_controllers_without_moving_attachments() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{card_of, permanent, permanent_of},
        play::{activate, cast, cast_card, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Confiscate", "Gray Ogre", "Goldvein Pick", "Pacifism"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let equipment = s.force_permanent_on_battlefield(0, "Goldvein Pick");
    activate(&mut s, equipment, 0);
    settle(&mut s);
    let pacifism = cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let aura = permanent_of(&s, pacifism).unwrap();
    let ogre_object = card_of(&s, ogre);
    s.advance_to_active_step(1, StepKind::Main);
    for target in [ogre, equipment, aura] {
        s.set_player_mana_pool(1, "4UU");
        let confiscate = force_new_card_in_hand(&mut s, 1, "Confiscate");
        cast_card(&mut s, confiscate);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(permanent(&s, target).controller, PlayerId(1));
        for attachment in [equipment, aura] {
            assert_eq!(
                permanent(&s, attachment).attached_object(),
                Some(ogre_object)
            );
        }
        if target == ogre {
            assert_eq!(permanent(&s, equipment).controller, PlayerId(0));
            assert_eq!(permanent(&s, aura).controller, PlayerId(0));
        }
    }
}

#[test]
fn fog_bank_requires_lethal_assignment_before_trample_can_hit_the_player() {
    use crate::support::{game::until_end_of_turn, inspect::permanent, play::choose_mode};
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };

    let mut s = five_color_setup(&["Fog Bank", "Wind Drake"]);
    let flyer = s.force_permanent_on_battlefield(0, "Wind Drake");
    let fog = s.force_permanent_on_battlefield(1, "Fog Bank");
    set_counters(&mut s, flyer, CounterKind::PlusOnePlusOne, 3);
    until_end_of_turn(
        &mut s,
        flyer,
        Modification::AddKeywords(Keywords::of(&[Keyword::Trample])),
    );
    clear_summoning_sickness(&mut s, flyer);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, flyer);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_step(StepKind::CombatDamage);
    let amounts: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .map(|action| match action {
            Action::ChooseMode { mode, .. } => *mode,
            _ => panic!("expected a damage amount"),
        })
        .collect();
    assert_eq!(amounts, [2, 3, 4, 5]);
    choose_mode(&mut s, 2);
    assert_eq!(permanent(&s, fog).damage, 0);
    s.assert_life(1, 17);
}

#[test]
fn chimeric_staff_reanimation_resets_types_and_base_stats_but_keeps_pumps_and_damage() {
    use crate::support::{
        game::{five_color_unfunded_setup, set_counters, until_end_of_turn, Scenario},
        inspect::permanent,
        play::{activate, choose_mode, pay_rest, settle},
    };
    use managym::state::{effect::Modification, permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Chimeric Staff"]);
    let staff = s.force_permanent_on_battlefield(0, "Chimeric Staff");
    let animate = |s: &mut Scenario, x, mana| {
        s.set_player_mana_pool(0, mana);
        activate(s, staff, 0);
        choose_mode(s, x);
        pay_rest(s);
        settle(s);
    };
    animate(&mut s, 3, "3");
    until_end_of_turn(
        &mut s,
        staff,
        Modification::SetCreatureTypes(vec!["Snake".into()]),
    );
    until_end_of_turn(&mut s, staff, Modification::pump(-1, -1));
    set_counters(&mut s, staff, CounterKind::PlusOnePlusOne, 2);
    s.game_mut().state.permanents[staff]
        .as_mut()
        .unwrap()
        .damage = 1;
    let animated = s.game().characteristics(staff);
    assert!(animated.has_subtype("Snake"));
    assert!(!animated.has_subtype("Construct"));
    assert_eq!(animated.pt(), (4, 4));
    animate(&mut s, 4, "4");
    let animated = s.game().characteristics(staff);
    assert!(animated.types.is_artifact() && animated.types.is_creature());
    assert!(animated.has_subtype("Construct"));
    assert!(!animated.has_subtype("Snake"));
    assert_eq!(animated.pt(), (5, 5));
    assert_eq!(permanent(&s, staff).damage, 1);
}

#[test]
fn annul_counters_artifacts_and_enchantments_but_not_other_spells() {
    crate::check_counterspell("Annul", "Sol Ring", "Gray Ogre");
    crate::check_counterspell("Annul", "Terrasymbiosis", "Gray Ogre");
}

#[test]
fn annul_copy_can_change_to_an_artifact_but_not_to_the_original() {
    use crate::support::{
        game::move_to_hand,
        inspect::{now, offered_targets_with_aliases, zone_of},
        play::{cast, cast_card, pay_rest, resolve_top, settle},
    };
    use managym::state::{
        card::{CardType, CardTypes},
        game_object::Target,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Annul", "Fork", "Sol Ring", "Illvoi Galeblade"]);
    let dual = move_to_hand(&mut s, "Sol Ring");
    s.game_mut().state[dual].types = CardTypes::new([CardType::Artifact, CardType::Enchantment]);

    cast_card(&mut s, dual);
    pay_rest(&mut s);
    let dual_target = Target::StackSpell(now(&s, dual));
    let flash = move_to_hand(&mut s, "Illvoi Galeblade");
    s.game_mut().state[flash].types = CardTypes::new([CardType::Artifact, CardType::Creature]);
    cast_card(&mut s, flash);
    pay_rest(&mut s);
    let flash_target = Target::StackSpell(now(&s, flash));
    let original = cast(&mut s, "Annul");
    let targets = offered_targets_with_aliases(&s);
    assert_eq!(targets.len(), 2);
    assert!(targets.contains(&dual_target) && targets.contains(&flash_target));
    assert!(s.choose_target(dual_target));
    pay_rest(&mut s);

    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(now(&s, original))));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(offered_targets_with_aliases(&s), vec![flash_target]);
    assert!(s.choose_target(flash_target));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, flash), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, dual), Some(ZoneType::Stack));
    assert_eq!(zone_of(&s, original), Some(ZoneType::Stack));
    settle(&mut s);
    assert_eq!(zone_of(&s, original), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, dual), Some(ZoneType::Graveyard));
}

/// Bedlam: no creature may block, so the walk through the block declaration
/// offers nothing.
#[test]
fn bedlam_stops_every_creature_from_blocking() {
    use crate::support::game::clear_summoning_sickness;
    let mut s = five_color_setup(&["Bedlam", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Bedlam");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    let blocks = crate::walk_block_declaration(&mut s);
    assert!(blocks.is_empty(), "{blocks:?}");
}

/// Show and Tell: each player may put a permanent card from hand onto the battlefield.
#[test]
fn show_and_tell_lets_each_player_put_a_card_onto_the_battlefield() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::{cast, select_card, settle, spend_colorless};
    let mut s = five_color_setup(&["Show and Tell", "Gray Ogre"]);
    let mine = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let theirs = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Show and Tell");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, mine);
    select_card(&mut s, theirs);
    settle(&mut s);
    use managym::state::zone::ZoneType;
    assert_eq!(
        crate::support::inspect::zone_of(&s, mine),
        Some(ZoneType::Battlefield)
    );
    assert_eq!(
        crate::support::inspect::zone_of(&s, theirs),
        Some(ZoneType::Battlefield)
    );
}

/// Show and Tell rulings: nothing is chosen on cast; the active player picks first,
/// then the opponent, and both cards enter together only after both choices.
#[test]
fn show_and_tell_chooses_on_resolution_in_turn_order_and_enters_simultaneously() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, resolve_top, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Show and Tell", "Gray Ogre"]);
    let mine = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let theirs = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Show and Tell");
    spend_colorless(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    select_card(&mut s, mine);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Hand));
    select_card(&mut s, theirs);
    settle(&mut s);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Battlefield));
}

/// CR 303.4f: an Aura put onto the battlefield without being cast needs a legal
/// object already on the battlefield; a creature entering with it does not count.
#[test]
fn show_and_tell_leaves_an_aura_in_hand_when_nothing_on_the_battlefield_can_be_enchanted() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, resolve_top, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Show and Tell", "Pacifism", "Gray Ogre"]);
    let aura = force_new_card_in_hand(&mut s, 0, "Pacifism");
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Show and Tell");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, aura);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
}

fn pool_total(s: &crate::support::game::Scenario, player: usize) -> u16 {
    s.game().state.players[player].mana_pool.mana().total()
}

/// Turn 3 of a game where player 0 has Carpet of Flowers and the opponent
/// controls `islands` Islands, stopped at the beginning of player 0's first
/// main phase.
fn carpet_first_main(islands: usize) -> crate::support::game::Scenario {
    use crate::support::game::five_color_unfunded_setup;
    let mut s = five_color_unfunded_setup(&["Carpet of Flowers"]);
    s.force_permanent_on_battlefield(0, "Carpet of Flowers");
    for _ in 0..islands {
        s.force_permanent_on_battlefield(1, "Island");
    }
    s.advance_to_active_step(1, StepKind::Draw);
    s.advance_to_active_step(0, StepKind::Main);
    s
}

fn resolve_carpet_trigger(s: &mut crate::support::game::Scenario, accept: bool) {
    use crate::support::play::{choose, target_opponent};
    target_opponent(s);
    s.pass_priority();
    s.pass_priority();
    if accept {
        choose(s, |a| matches!(a, Action::PayCost { .. }));
        choose(s, |a| matches!(a, Action::ChooseMode { mode: 4, .. }));
    } else {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }
}

#[test]
fn carpet_of_flowers_adds_x_mana_once_and_skips_the_second_main_phase() {
    let mut s = carpet_first_main(2);
    resolve_carpet_trigger(&mut s, true);
    assert_eq!(pool_total(&s, 0), 2);
    // Mana was added with this ability this turn: it does not trigger again.
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn carpet_of_flowers_declined_first_main_triggers_again_in_the_second() {
    let mut s = carpet_first_main(3);
    resolve_carpet_trigger(&mut s, false);
    assert_eq!(pool_total(&s, 0), 0);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    resolve_carpet_trigger(&mut s, true);
    assert_eq!(pool_total(&s, 0), 3);
}

#[test]
fn carpet_of_flowers_adding_no_mana_does_not_use_it_up() {
    use crate::support::play::target_opponent;
    // No Islands: it still triggers and targets (the only gate is "haven't
    // added mana with this ability"), but X = 0 offers nothing and spends
    // nothing, so it triggers again in the second main phase.
    let mut s = carpet_first_main(0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(pool_total(&s, 0), 0);
    s.force_permanent_on_battlefield(1, "Island");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    target_opponent(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
}

#[test]
fn carpet_of_flowers_island_arriving_in_response_counts_at_resolution() {
    use crate::support::play::{choose, target_opponent};
    let mut s = carpet_first_main(0);
    target_opponent(&mut s);
    s.force_permanent_on_battlefield(1, "Island");
    s.pass_priority();
    s.pass_priority();
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 4, .. }));
    assert_eq!(pool_total(&s, 0), 1);
}

#[test]
fn carpet_of_flowers_island_removed_in_response_adds_nothing_and_stays_unused() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card},
        inspect::card_of,
        play::target_opponent,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Carpet of Flowers"]);
    s.force_permanent_on_battlefield(0, "Carpet of Flowers");
    let island = s.force_permanent_on_battlefield(1, "Island");
    s.advance_to_active_step(1, StepKind::Draw);
    s.advance_to_active_step(0, StepKind::Main);
    target_opponent(&mut s);
    // In response, the opponent's only Island leaves: the intervening "if"
    // fails on resolution (CR 603.4) and the ability does nothing.
    let card = card_of(&s, island);
    move_card(&mut s, card, ZoneType::Graveyard);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(pool_total(&s, 0), 0);
    assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    // Nothing was added, so the use is unspent and it triggers in main 2.
    s.force_permanent_on_battlefield(1, "Island");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    target_opponent(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
}

/// Phyrexian Tower: the second ability needs a creature sacrifice.
#[test]
fn phyrexian_tower_sacrifices_a_creature_for_two_black() {
    use crate::support::play::{activate, settle};
    let mut s = five_color_setup(&["Phyrexian Tower", "Gray Ogre"]);
    let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    activate(&mut s, tower, 0);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Exploration allows a second land play each turn, and no third.
#[test]
fn exploration_allows_exactly_one_additional_land_play() {
    use crate::support::{game::five_color_setup_counts, inspect::can_play_land, play::play_land};
    let mut s = five_color_setup_counts(&[("Exploration", 1), ("Forest", 4)]);
    s.force_permanent_on_battlefield(0, "Exploration");
    play_land(&mut s, "Forest");
    play_land(&mut s, "Forest");
    let third = crate::support::game::move_to_hand(&mut s, "Forest");
    assert!(!can_play_land(&s, third));
}

/// Two Explorations stack: three land plays in a turn.
#[test]
fn two_explorations_allow_two_additional_land_plays() {
    use crate::support::{
        game::{five_color_setup_counts, move_to_hand},
        inspect::can_play_land,
        play::play_land,
    };
    let mut s = five_color_setup_counts(&[("Exploration", 2), ("Forest", 5)]);
    s.force_permanent_on_battlefield(0, "Exploration");
    s.force_permanent_on_battlefield(0, "Exploration");
    for _ in 0..3 {
        play_land(&mut s, "Forest");
    }
    let fourth = move_to_hand(&mut s, "Forest");
    assert!(!can_play_land(&s, fourth));
}

/// Tap `source` at priority with an empty pool and report what it added.
fn tapped_for(
    s: &mut crate::support::game::Scenario,
    source: managym::state::game_object::PermanentId,
) -> managym::state::mana::ManaPool {
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::tap_for_mana(s, source);
    assert!(s.game().state.stack_objects.is_empty(), "a mana ability");
    s.game().state.players[0].mana_pool.clone()
}

/// CR 605.3a, 106.12: Gaea's Cradle adds {G} for each creature its controller
/// controls (opponents' creatures do not count) and taps legally for none.
/// A trigger that adds mana "when tapped for mana" adds nothing to an empty
/// output (ruling 2004-10-04 / CR 106.12a), so Heartbeat of Spring doubles
/// only a non-empty Cradle.
#[test]
fn gaeas_cradle_counts_only_your_creatures_and_adds_nothing_when_empty() {
    let mut s = five_color_setup(&[
        "Gaea's Cradle",
        "Llanowar Elves",
        "Savannah Lions",
        "Heartbeat of Spring",
    ]);
    let cradle = s.force_permanent_on_battlefield(0, "Gaea's Cradle");
    s.force_permanent_on_battlefield(0, "Heartbeat of Spring");
    assert_eq!(
        tapped_for(&mut s, cradle),
        Mana::default(),
        "no creatures, no mana"
    );
    assert!(crate::support::inspect::tapped(&s, cradle), "still tapped");

    let mut s = five_color_setup(&["Gaea's Cradle", "Llanowar Elves", "Savannah Lions"]);
    let cradle = s.force_permanent_on_battlefield(0, "Gaea's Cradle");
    for name in ["Llanowar Elves", "Savannah Lions"] {
        s.force_permanent_on_battlefield(0, name);
    }
    s.force_permanent_on_battlefield(1, "Savannah Lions");
    assert_eq!(tapped_for(&mut s, cradle), Mana::parse("GG"));

    let mut s = five_color_setup(&["Gaea's Cradle", "Llanowar Elves", "Heartbeat of Spring"]);
    let cradle = s.force_permanent_on_battlefield(0, "Gaea's Cradle");
    s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.force_permanent_on_battlefield(0, "Heartbeat of Spring");
    assert_eq!(tapped_for(&mut s, cradle), Mana::parse("GG"));
}

/// CR 605.3a: Tolarian Academy adds {U} for each artifact its controller
/// controls (itself not an artifact, opponents' artifacts not counted).
#[test]
fn tolarian_academy_counts_only_your_artifacts() {
    let mut s = five_color_setup(&["Tolarian Academy", "Sol Ring", "Feldon's Cane"]);
    let academy = s.force_permanent_on_battlefield(0, "Tolarian Academy");
    assert_eq!(tapped_for(&mut s, academy), Mana::default(), "no artifacts");

    let mut s = five_color_setup(&["Tolarian Academy", "Sol Ring", "Feldon's Cane"]);
    let academy = s.force_permanent_on_battlefield(0, "Tolarian Academy");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    s.force_permanent_on_battlefield(0, "Feldon's Cane");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    assert_eq!(tapped_for(&mut s, academy), Mana::parse("UU"));
}

#[test]
fn time_spiral_shuffles_hands_and_graveyards_in_and_both_players_draw_seven() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast_owned, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Time Spiral"]);
    s.set_player_mana_pool(0, "4UU");
    cast_owned(&mut s, "Time Spiral");
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 7);
    s.assert_zone_size(1, ZoneType::Hand, 7);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Exile, 1);
}

/// Time Spiral's untap clause is chosen at resolution without targeting, and
/// reaches the opponent's lands too (CR 608.2d, 701.26a).
#[test]
fn time_spiral_untaps_opponents_lands_without_targeting() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast_owned, resolve_top, select_card, settle},
    };

    let mut s = five_color_setup(&["Time Spiral", "Island"]);
    let land = s.force_permanent_on_battlefield(1, "Island");
    s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    let card = card_of(&s, land);
    s.set_player_mana_pool(0, "4UU");
    cast_owned(&mut s, "Time Spiral");
    resolve_top(&mut s);
    select_card(&mut s, card);
    settle(&mut s);
    assert!(!s.game().state.permanents[land].as_ref().unwrap().tapped);
}

#[test]
fn sneak_attack_puts_a_creature_from_hand_onto_the_battlefield_with_haste_and_sacrifices_it_at_end_step(
) {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::permanent_named,
        play::{activate_named, resolve_top, select_card, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Sneak Attack", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Sneak Attack");
    let wurm = force_new_card_in_hand(&mut s, 0, "Craw Wurm");
    s.set_player_mana_pool(0, "R");
    activate_named(&mut s, "Sneak Attack", 0);
    resolve_top(&mut s);
    select_card(&mut s, wurm);
    settle(&mut s);
    let _ = permanent_named(&s, "Craw Wurm");
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 0);
}

mod yawgmoths_will {
    use super::*;
    use crate::support::{
        game::{move_from_library, move_to_hand, Scenario},
        inspect::{can_activate_card, can_cast, can_play_land, mode_labels, zone_of},
        play::{cast, select_card, settle, spend_colorless},
    };
    use managym::{agent::observation::Observation, state::zone::ZoneType};

    const WILL: &str = "Yawgmoth's Will";

    fn resolve_will(s: &mut Scenario) {
        let will = cast(s, WILL);
        spend_colorless(s);
        settle(s);
        assert_eq!(zone_of(s, will), Some(ZoneType::Exile));
    }

    #[test]
    fn token_dies_but_a_creature_card_is_exiled() {
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[WILL, "Vengeful Bloodwitch", "Gray Ogre", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Vengeful Bloodwitch");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let token = s
            .game_mut()
            .create_token("token.saproling", PlayerId(0))
            .unwrap();
        resolve_will(&mut s);
        for (victim, life) in [(ogre, 20), (token, 21)] {
            cast(&mut s, "Lightning Bolt");
            assert!(s.choose_target(Target::Permanent(victim)));
            settle(&mut s);
            s.assert_life(0, life);
        }
    }

    #[test]
    fn stolen_creature_still_goes_to_its_owners_graveyard() {
        use crate::support::inspect::{card_of, permanent};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[WILL, "Act of Treason", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        resolve_will(&mut s);
        cast(&mut s, "Act of Treason");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn discard_effect_only_offers_hand_cards_and_exiles_them() {
        let mut s = five_color_setup(&[WILL, "Faithless Looting", "Dark Ritual"]);
        let grave = move_from_library(&mut s, 0, "Dark Ritual", ZoneType::Graveyard);
        let hand = move_to_hand(&mut s, "Dark Ritual");
        resolve_will(&mut s);
        assert!(can_cast(&s, grave));
        cast(&mut s, "Faithless Looting");
        pass_until(&mut s, ActionSpaceKind::Discard);
        assert_eq!(s.action_space().actions.len(), 3);
        select_card(&mut s, hand);
        settle(&mut s);
        assert_eq!(zone_of(&s, hand), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, grave), Some(ZoneType::Graveyard));
    }

    #[test]
    fn graveyard_plays_respect_priority_timing_and_remand() {
        use crate::support::{inspect::top_spell, play::cast_card};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[WILL, "Dark Ritual", "Gray Ogre", "Remand"]);
        let spell = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let instant = move_from_library(&mut s, 0, "Dark Ritual", ZoneType::Graveyard);
        let land = move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        let answer = move_from_library(&mut s, 1, "Remand", ZoneType::Hand);
        resolve_will(&mut s);
        cast_card(&mut s, spell);
        spend_colorless(&mut s);
        let target = top_spell(&s).object;
        assert!(can_cast(&s, instant));
        assert!(!can_play_land(&s, land));
        s.pass_priority();
        assert!(!can_cast(&s, instant));
        cast_card(&mut s, answer);
        assert!(s.choose_target(Target::StackSpell(target)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, answer), Some(ZoneType::Graveyard));
        assert!(can_play_land(&s, land));
    }

    #[test]
    fn exiles_itself_on_resolution_and_describes_both_effects() {
        let mut s = five_color_setup(&[WILL]);
        resolve_will(&mut s);
        for viewer in [0, 1] {
            let view = Observation::for_player(s.game(), PlayerId(viewer));
            let holder = if viewer == 0 {
                &view.agent
            } else {
                &view.opponent
            };
            let lines: Vec<_> = holder
                .effects
                .iter()
                .filter(|effect| effect.source_name.as_deref() == Some(WILL))
                .filter_map(|effect| effect.description.as_deref())
                .collect();
            assert_eq!(
                lines,
                [
                    "You may play cards from your graveyard",
                    "If a card would be put into your graveyard from anywhere, exile it instead",
                ]
            );
        }
    }

    #[test]
    fn plays_land_and_casts_spell_from_graveyard() {
        let mut s = five_color_setup(&[WILL, "Dark Ritual"]);
        let land = move_from_library(&mut s, 0, "Swamp", ZoneType::Graveyard);
        let other = move_from_library(&mut s, 0, "Island", ZoneType::Graveyard);
        let spell = move_from_library(&mut s, 0, "Dark Ritual", ZoneType::Graveyard);
        let theirs = move_from_library(&mut s, 1, "Dark Ritual", ZoneType::Graveyard);
        resolve_will(&mut s);
        assert!(can_play_land(&s, land) && can_play_land(&s, other));
        assert!(can_cast(&s, spell) && !can_cast(&s, theirs));
        let (mut replay, _) = command(
            &mut s,
            |a| matches!(a, Action::PlayLand {object, ..} if *object == land),
        );
        for game in [&mut s, &mut replay] {
            assert_eq!(zone_of(game, land), Some(ZoneType::Battlefield));
            assert!(!can_play_land(game, other));
            command(
                game,
                |a| matches!(a, Action::CastSpell {object, ..} if *object == spell),
            );
            settle(game);
            assert_eq!(zone_of(game, spell), Some(ZoneType::Exile));
        }
        assert_eq!(
            s.game().state.deterministic_hash(),
            replay.game().state.deterministic_hash()
        );
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!can_play_land(&s, other));
        assert!(Observation::for_player(s.game(), PlayerId(0))
            .agent
            .effects
            .iter()
            .all(|e| e.source_name.as_deref() != Some(WILL)));
    }

    #[test]
    fn cannot_suspend_or_cycle_from_graveyard() {
        let mut s = five_color_setup(&[WILL, "Living End", "Indatha Triome"]);
        let end = move_from_library(&mut s, 0, "Living End", ZoneType::Graveyard);
        let land = move_from_library(&mut s, 0, "Indatha Triome", ZoneType::Graveyard);
        let hand_end = move_to_hand(&mut s, "Living End");
        let hand_land = move_to_hand(&mut s, "Indatha Triome");
        resolve_will(&mut s);
        let suspend = |id| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Suspend {object, ..} if *object == id))
        };
        assert!(suspend(hand_end) && !suspend(end));
        assert!(!can_cast(&s, end));
        assert!(can_play_land(&s, land));
        assert!(can_activate_card(&s, hand_land) && !can_activate_card(&s, land));
    }

    #[test]
    fn competing_graveyard_replacement_lets_affected_player_choose() {
        let mut s = five_color_setup(&[WILL, "Darksteel Colossus", "Seize the Spoils"]);
        let card = move_to_hand(&mut s, "Darksteel Colossus");
        resolve_will(&mut s);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Seize the Spoils");
        select_card(&mut s, card);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        let labels = mode_labels(&s);
        assert_eq!(labels.len(), 2);
        for (label, destination) in [
            ("Yawgmoth's Will: Exile instead", ZoneType::Exile),
            (
                "Darksteel Colossus: Reveal and shuffle into owner's library",
                ZoneType::Library,
            ),
        ] {
            let mode = labels
                .iter()
                .position(|l| l == label)
                .unwrap_or_else(|| panic!("{labels:?}"));
            let mut branch = s.clone();
            command(
                &mut branch,
                |a| matches!(a, Action::ChooseMode {mode: m, ..} if *m == mode),
            );
            assert_eq!(zone_of(&branch, card), Some(destination));
        }
    }

    #[test]
    fn countered_will_grants_neither_effect() {
        use crate::support::{game::response_priority_setup, play::cast_card};
        let mut s = response_priority_setup(&[WILL, "Counterspell"]);
        let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
        let will = cast(&mut s, WILL);
        s.pass_priority();
        cast_card(&mut s, counter);
        settle(&mut s);
        assert_eq!(zone_of(&s, will), Some(ZoneType::Graveyard));
        assert!(!can_cast(&s, will));
    }

    #[test]
    fn graveyard_cast_does_not_trigger_cast_from_hand() {
        use crate::support::{inspect::top_spell, play::cast_card};
        use managym::state::ability::{HistoryTurn, TurnCount};
        let mut s = five_color_setup(&[WILL, "Jodah, the Unifier", "Tymna the Weaver"]);
        s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
        let grave = move_from_library(&mut s, 0, "Tymna the Weaver", ZoneType::Graveyard);
        let hand = move_to_hand(&mut s, "Tymna the Weaver");
        resolve_will(&mut s);
        for (card, origin, outside, stack) in [
            (grave, ZoneType::Graveyard, 1, 1),
            (hand, ZoneType::Hand, 0, 2),
        ] {
            let mut branch = s.clone();
            branch.set_player_mana_pool(0, "1WB");
            cast_card(&mut branch, card);
            let state = &branch.game().state;
            assert_eq!(state.stack_objects.len(), stack);
            assert_eq!(
                state.turn.count(
                    PlayerId(0),
                    HistoryTurn::ThisTurn,
                    TurnCount::PlaysOutsideHand
                ),
                outside
            );
            assert_eq!(top_spell(&branch).cast_from, Some(origin));
        }
    }

    #[test]
    fn exiles_sacrifices_and_mill_but_only_for_its_owner() {
        use crate::support::{game::pin_top, inspect::card_of, play::activate};
        let mut s = five_color_setup(&[
            WILL,
            "Phyrexian Tower",
            "Gray Ogre",
            "Sparring Dummy",
            "Fumigate",
        ]);
        resolve_will(&mut s);
        let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let sacrificed = card_of(&s, ogre);
        let opponent = card_of(&s, theirs);
        s.set_player_mana_pool(0, "");
        s.allow_priority_floats();
        activate(&mut s, tower, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Exile));
        let dummy = s.force_permanent_on_battlefield(0, "Sparring Dummy");
        let killed = card_of(&s, dummy);
        clear_summoning_sickness(&mut s, dummy);
        let milled = pin_top(&mut s, &["Gray Ogre"])[0];
        activate(&mut s, dummy, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, milled), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, "Fumigate");
        settle(&mut s);
        assert_eq!(zone_of(&s, killed), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, opponent), Some(ZoneType::Graveyard));
    }

    #[test]
    fn cleanup_discard_precedes_expiry() {
        use crate::support::game::{clear_hand, force_new_card_in_hand};
        let mut s = five_color_setup(&[WILL]);
        resolve_will(&mut s);
        clear_hand(&mut s, 0);
        let cards: Vec<_> = (0..8)
            .map(|_| force_new_card_in_hand(&mut s, 0, "Forest"))
            .collect();
        s.advance_to_active_step(0, StepKind::End);
        pass_until(&mut s, ActionSpaceKind::Discard);
        select_card(&mut s, cards[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, cards[0]), Some(ZoneType::Exile));
    }

    #[test]
    fn preserves_flashback_split_halves_and_cast_restrictions() {
        use crate::support::{
            inspect::top_spell,
            play::{cast_profiles, choose},
        };
        use managym::{flow::cast_permission::PlayRoute, state::card::SpellProfile};
        let mut s = five_color_setup(&[
            WILL,
            "Think Twice",
            "Consign // Oblivion",
            "Sol Ring",
            "Drannith Magistrate",
        ]);
        s.force_permanent_on_battlefield(0, "Sol Ring");
        let flashback = move_from_library(&mut s, 0, "Think Twice", ZoneType::Graveyard);
        let split = move_from_library(&mut s, 0, "Consign // Oblivion", ZoneType::Graveyard);
        let land = move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        resolve_will(&mut s);
        resolve_will(&mut s);
        assert_eq!(cast_profiles(&mut s, flashback), [SpellProfile::Front; 2]);
        let halves = cast_profiles(&mut s, split);
        assert!(
            halves.contains(&SpellProfile::SplitLeft) && halves.contains(&SpellProfile::SplitRight),
            "{halves:?}"
        );
        assert_eq!(
            s.action_space()
                .actions
                .iter()
                .filter(|a| matches!(a, Action::PlayLand {object, ..} if *object == land))
                .count(),
            1
        );
        for (will, price) in [(true, 2), (false, 3)] {
            let mut branch = s.clone();
            choose(
                &mut branch,
                |a| matches!(a, Action::CastSpell {object, route: Some(route), ..} if *object == flashback && matches!(route, PlayRoute::Static {..}) == will),
            );
            spend_colorless(&mut branch);
            assert_eq!(top_spell(&branch).spent.total(), price);
            settle(&mut branch);
            assert_eq!(zone_of(&branch, flashback), Some(ZoneType::Exile));
        }
        s.force_permanent_on_battlefield(1, "Drannith Magistrate");
        assert!(cast_profiles(&mut s, flashback).is_empty());
        assert!(!can_cast(&s, split));
        assert!(can_play_land(&s, land));
    }
}

#[allow(unused_imports)]
mod exhume_tests {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{offered_cards, zone_of},
        play::{cast_card, resolve_everything, resolve_top, select_card},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn exhume_returns_one_creature_per_player_to_their_owners_battlefield() {
        let mut s = five_color_setup(&[
            "Exhume",
            "Savannah Lions",
            "Llanowar Elves",
            "Siege Rhino",
            "Lightning Bolt",
        ]);
        let card = force_new_card_in_hand(&mut s, 0, "Exhume");
        let bears = plant_in_graveyard(&mut s, 0, "Savannah Lions");
        let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let rhino = plant_in_graveyard(&mut s, 1, "Siege Rhino");
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, card);
        resolve_top(&mut s);
        // Only the chooser's own creature cards are offered, never the spell or other players'.
        let offered = offered_cards(&s);
        assert!(offered.contains(&bears) && offered.contains(&elves));
        assert!(!offered.contains(&bolt) && !offered.contains(&rhino));
        select_card(&mut s, elves);
        // The opponent has exactly one creature card, so it returns without a prompt.
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, elves), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, rhino), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, bears), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    }

    #[test]
    fn exhume_shows_the_next_chooser_which_graveyard_creature_was_chosen() {
        let mut s =
            five_color_setup(&["Exhume", "Savannah Lions", "Llanowar Elves", "Siege Rhino"]);
        let card = force_new_card_in_hand(&mut s, 0, "Exhume");
        let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
        plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        plant_in_graveyard(&mut s, 1, "Siege Rhino");
        plant_in_graveyard(&mut s, 1, "Llanowar Elves");
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, card);
        resolve_top(&mut s);
        select_card(&mut s, lions);
        // CR 101.4: the graveyard is public, so the second chooser sees the first pick.
        let context = s
            .game()
            .decision_context(managym::state::game_object::PlayerId(1))
            .unwrap();
        assert!(
            context
                .instruction
                .contains("Already chosen: Savannah Lions"),
            "{}",
            context.instruction
        );
    }
}

mod rain_of_filth {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, tapped, zone_of},
        play::{cast_owned, resolve_top, settle, spend_colorless, tap_for_mana},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::PermanentId, mana::Mana, zone::ZoneType},
    };

    fn offers(s: &crate::support::game::Scenario, land: PermanentId) -> usize {
        s.action_space()
            .actions
            .iter()
            .filter(|a| {
                matches!(a, Action::ActivateAbility { permanent, .. }
                    | Action::TapForMana { permanent, .. } if *permanent == land)
            })
            .count()
    }

    /// The only {W} source cannot be offered for a sacrifice that would leave
    /// the cost unpayable; it taps for {W} first, then sacrifices.
    #[test]
    fn the_only_source_of_a_needed_color_is_not_offered_for_the_sacrifice() {
        use crate::support::game::five_color_unfunded_setup;
        let mut s = five_color_unfunded_setup(&["Rain of Filth", "Plains", "Savannah Lions"]);
        s.allow_priority_floats();
        let plains = s.force_permanent_on_battlefield(0, "Plains");
        s.set_player_mana_pool(0, "B");
        cast_owned(&mut s, "Rain of Filth");
        resolve_top(&mut s);
        settle(&mut s);
        s.set_player_mana_pool(0, "");
        cast_owned(&mut s, "Savannah Lions");
        let mut sacrifice = 0;
        let mut taps = 0;
        for action in &s.action_space().actions {
            match action {
                Action::ActivateAbility { permanent, .. } if *permanent == plains => sacrifice += 1,
                Action::TapForMana { permanent, .. } if *permanent == plains => taps += 1,
                _ => {}
            }
        }
        assert_eq!((sacrifice, taps), (0, 1), "{:?}", s.action_space().actions);
    }

    /// A tapped land still sacrifices itself for {B}; a land that enters
    /// after the spell resolved does not gain the ability (CR 611.2c).
    #[test]
    fn lands_already_in_play_gain_the_sacrifice_ability_but_later_lands_do_not() {
        let mut s = five_color_setup(&["Rain of Filth", "Mountain", "Forest"]);
        s.allow_priority_floats();
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        s.game_mut().state.permanents[mountain]
            .as_mut()
            .unwrap()
            .tapped = true;
        let land = card_of(&s, mountain);
        cast_owned(&mut s, "Rain of Filth");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        settle(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "");
        assert!(tapped(&s, mountain));
        assert_eq!(offers(&s, late), 1, "only its own tap ability");
        assert_eq!(offers(&s, mountain), 1, "only the granted sacrifice");
        tap_for_mana(&mut s, mountain);
        settle(&mut s);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Graveyard));
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("B"));
    }
}

/// CR 605.3a: Serra's Sanctum adds {W} for each enchantment its controller
/// controls (opponents' enchantments do not count).
#[test]
fn serras_sanctum_counts_only_your_enchantments() {
    let mut s = five_color_setup(&["Serra's Sanctum", "Exploration"]);
    let sanctum = s.force_permanent_on_battlefield(0, "Serra's Sanctum");
    assert_eq!(tapped_for(&mut s, sanctum), Mana::default(), "none");

    let mut s = five_color_setup(&["Serra's Sanctum", "Exploration"]);
    let sanctum = s.force_permanent_on_battlefield(0, "Serra's Sanctum");
    s.force_permanent_on_battlefield(0, "Exploration");
    s.force_permanent_on_battlefield(1, "Exploration");
    assert_eq!(tapped_for(&mut s, sanctum), Mana::parse("W"));
}

/// Gamble searches for any card, then discards at random from the whole hand
/// (which can be the card just found), and shuffles afterwards.
#[test]
fn gamble_tutors_then_discards_at_random_from_the_whole_hand() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::hand,
        play::{cast, resolve_top, search_select, settle},
    };
    use managym::state::zone::ZoneType::Graveyard;

    let mut s = five_color_setup(&["Gamble", "Gray Ogre", "Hill Giant"]);
    cast(&mut s, "Gamble");
    resolve_top(&mut s);
    search_select(&mut s, |name| name == "Gray Ogre");
    settle(&mut s);
    assert!(
        hand(&s, 0).is_empty(),
        "the tutored card was the only one to discard"
    );
    assert_eq!(s.zone_size(0, Graveyard), 2, "Gamble and the discard");

    let mut s = five_color_setup(&["Gamble", "Gray Ogre", "Hill Giant"]);
    force_new_card_in_hand(&mut s, 0, "Hill Giant");
    cast(&mut s, "Gamble");
    resolve_top(&mut s);
    pass_until_search(&mut s);
    let mut fork = s.clone();
    for game in [&mut s, &mut fork] {
        search_select(game, |name| name == "Gray Ogre");
        settle(game);
        assert_eq!(hand(game, 0).len(), 1);
        assert_eq!(game.zone_size(0, Graveyard), 2);
    }
    let kept = |game: &crate::support::game::Scenario| {
        game.game().state[hand(game, 0)[0]].name.to_string()
    };
    assert_eq!(kept(&s), kept(&fork), "a fork discards the same card");
}

/// CR 701.19b: the search is mandatory while the library holds a card, an
/// empty library finds and discards nothing, and the opponent never learns the
/// found card.
#[test]
fn gamble_search_is_mandatory_and_private_and_an_empty_library_finds_nothing() {
    use crate::support::{
        game::move_card,
        inspect::{hand, library},
        play::{cast, resolve_top, search_select, settle},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        state::{game_object::PlayerId, zone::ZoneType::Graveyard},
    };

    let mut s = five_color_setup(&["Gamble", "Gray Ogre"]);
    cast(&mut s, "Gamble");
    resolve_top(&mut s);
    pass_until_search(&mut s);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. })),
        "a nonempty library cannot decline to search"
    );
    search_select(&mut s, |name| name == "Gray Ogre");
    settle(&mut s);
    let theirs = Observation::for_player(s.game(), PlayerId(1));
    assert!(theirs.opponent.known_library.is_empty());

    let mut s = five_color_setup(&["Gamble"]);
    let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Gamble");
    for card in library(&s, 0) {
        move_card(&mut s, card, Graveyard);
    }
    let graveyard = s.zone_size(0, Graveyard);
    crate::support::play::cast_card(&mut s, spell);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(hand(&s, 0).is_empty());
    assert_eq!(
        s.zone_size(0, Graveyard),
        graveyard + 1,
        "only Gamble moved"
    );
}

fn pass_until_search(s: &mut crate::support::game::Scenario) {
    crate::support::play::pass_until(s, managym::agent::action::ActionSpaceKind::LookAndSelect);
}

/// Voltaic Key untaps any artifact, itself included; its cost is separate.
#[test]
fn voltaic_key_untaps_any_artifact_including_itself() {
    use crate::support::inspect::tapped;
    use crate::support::play::{activate, settle, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Voltaic Key", "Sol Ring", "Gray Ogre"]);
    let key = s.force_permanent_on_battlefield(0, "Voltaic Key");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.game_mut().state.permanents[ring].as_mut().unwrap().tapped = true;
    activate(&mut s, key, 0);
    assert!(s.choose_target(Target::Permanent(key)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(
        !tapped(&s, key),
        "it untapped itself, tapped as a cost first"
    );

    activate(&mut s, key, 0);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, key), "the tap cost stays paid");
    assert!(!tapped(&s, ring));
}

#[test]
fn reflecting_pool_and_gaeas_cradle_each_produce_green_with_one_creature() {
    let mut s = five_color_setup(&["Gaea's Cradle", "Reflecting Pool", "Gray Ogre"]);
    let cradle = s.force_permanent_on_battlefield(0, "Gaea's Cradle");
    let pool = s.force_permanent_on_battlefield(0, "Reflecting Pool");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(tapped_for(&mut s, cradle), Mana::parse("G"));
    assert_eq!(tapped_for(&mut s, pool), Mana::parse("G"));
}

/// Turnabout's type (artifact, creature, land) and then tap-or-untap are both
/// chosen on resolution, and only the target player's permanents of that type
/// change.
#[test]
fn turnabout_untaps_only_the_chosen_type_of_the_target_player() {
    use crate::support::inspect::tapped;
    use crate::support::play::{cast, choose_mode, pass_until, settle, spend_colorless};
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Turnabout", "Plains", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(1, "Plains");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for id in [land, ogre] {
        s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    }
    cast(&mut s, "Turnabout");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().actions.len(), 3);
    choose_mode(&mut s, 2);
    assert_eq!(s.action_space().actions.len(), 2);
    choose_mode(&mut s, 1);
    settle(&mut s);

    assert!(!tapped(&s, land));
    assert!(tapped(&s, ogre));
}

/// Meltdown destroys each artifact with mana value X or less, on both sides,
/// including X = 0 for zero-mana artifacts.
#[test]
fn meltdown_destroys_artifacts_up_to_x() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, choose_mode, pay_rest, settle},
    };
    let mut s = five_color_setup(&["Meltdown", "Mishra's Bauble", "Sol Ring", "Mind Stone"]);
    let zero = s.force_permanent_on_battlefield(1, "Mishra's Bauble");
    let mine = s.force_permanent_on_battlefield(0, "Sol Ring");
    let theirs = s.force_permanent_on_battlefield(1, "Sol Ring");
    let big = s.force_permanent_on_battlefield(1, "Mind Stone");
    s.set_player_mana_pool(0, "R");
    cast_owned(&mut s, "Meltdown");
    choose_mode(&mut s, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[zero].is_none());
    assert!(s.game().state.permanents[mine].is_some());
    assert!(s.game().state.permanents[theirs].is_some());
    assert!(s.game().state.permanents[big].is_some());

    s.set_player_mana_pool(0, "1R");
    cast_owned(&mut s, "Meltdown");
    choose_mode(&mut s, 1);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[mine].is_none());
    assert!(s.game().state.permanents[theirs].is_none());
    assert!(s.game().state.permanents[big].is_some());
}

/// Corrupt gains life equal to the damage it dealt (CR 120.3), not the
/// target's toughness: 3 Swamps deal 3 to a 2/2 and the caster gains 3.
#[test]
fn corrupt_gains_life_equal_to_the_damage_dealt() {
    use managym::state::{game_object::Target, player::ManaPayment};
    let mut s = five_color_setup(&["Corrupt", "Swamp", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::cast(&mut s, "Corrupt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.assert_life(0, 23);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// CR 120.3 / 608.2h: prevented damage is not dealt, so Corrupt gains only the
/// damage that got through (3 Swamps, 1 prevented -> 2).
#[test]
fn corrupt_gains_only_the_unprevented_damage() {
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
    };
    let mut s = five_color_setup(&["Corrupt", "Swamp", "Bandage"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    crate::support::play::cast(&mut s, "Bandage");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    crate::support::play::cast(&mut s, "Corrupt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
    s.assert_life(0, 22);
}

#[test]
fn corrupt_to_a_player_drains_the_swamp_count() {
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
    };
    let mut s = five_color_setup(&["Corrupt", "Swamp"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    crate::support::play::cast(&mut s, "Corrupt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 18);
    s.assert_life(0, 22);
}

/// Corrupt counts Swamps on resolution (CR 608.2h), including any land with the
/// subtype Swamp regardless of its name.
#[test]
fn corrupt_counts_swamp_subtype_lands_when_it_resolves() {
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
    };
    let mut s = five_color_setup(&["Corrupt", "Swamp", "Underground Sea"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    s.force_permanent_on_battlefield(0, "Underground Sea");
    let swamp = s.force_permanent_on_battlefield(0, "Swamp");
    crate::support::play::cast(&mut s, "Corrupt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let object = s.game().state.permanents[swamp].as_ref().unwrap().object;
    crate::support::game::move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
    settle(&mut s);
    // 3 Swamps + Underground Sea remain on resolution.
    s.assert_life(1, 16);
    s.assert_life(0, 24);
}
