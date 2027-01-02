//! Tests for cards filed in `src/arb.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, combat_priority_setup, five_color_setup, move_card},
    inspect::zone_of,
    play::{attack_with_group, cast, pass_until, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{game_object::Target, zone::ZoneType},
};

/// Maelstrom Pulse destroys its target and every other permanent with the
/// same name, on either side, at once. A target gone before resolution
/// leaves the spell without a legal target, and nothing is destroyed.
#[test]
fn maelstrom_pulse_destroys_the_target_and_its_namesakes() {
    for target_leaves in [false, true] {
        let mut s = five_color_setup(&["Maelstrom Pulse", "Gray Ogre", "Hill Giant"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let namesakes = [
            s.force_permanent_on_battlefield(1, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
        ];
        let other = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Maelstrom Pulse");
        assert!(s.choose_target(Target::Permanent(target)));
        if target_leaves {
            let object = s.game().permanent_object(target).unwrap();
            move_card(&mut s, object, ZoneType::Hand);
        }
        settle(&mut s);
        for namesake in namesakes {
            assert_eq!(
                s.game().state.permanents[namesake].is_some(),
                target_leaves,
                "namesakes survive only a fizzle"
            );
        }
        assert!(s.game().state.permanents[other].is_some());
    }
}

#[test]
fn maelstrom_pulse_checks_only_its_target_and_matches_actual_token_names() {
    use crate::support::{
        game::until_end_of_turn,
        inspect::{card_of, offered_targets, top_spell, zone_of},
        play::play_and_settle,
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Maelstrom Pulse", "Resolute Reinforcements"]);
    play_and_settle(&mut s, "Resolute Reinforcements");
    let [soldier] = s.battlefield_permanents_named(0, "Soldier Token")[..] else {
        panic!("Reinforcements makes a Soldier Token");
    };
    let namesake = s
        .game_mut()
        .create_token("token.soldier", PlayerId(1))
        .unwrap();
    let different_name = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(1))
        .unwrap();
    let kept = card_of(&s, soldier);
    let destroyed = card_of(&s, namesake);
    let other = card_of(&s, different_name);
    for (permanent, keyword) in [
        (soldier, Keyword::Indestructible),
        (namesake, Keyword::Hexproof),
    ] {
        until_end_of_turn(
            &mut s,
            permanent,
            Modification::AddKeywords(Keywords::of(&[keyword])),
        );
    }
    cast(&mut s, "Maelstrom Pulse");
    assert!(!offered_targets(&s).contains(&Target::Permanent(namesake)));
    assert!(s.choose_target(Target::Permanent(soldier)));
    crate::support::play::spend_colorless(&mut s);
    assert_eq!(top_spell(&s).answers.chosen, [Target::Permanent(soldier)]);
    let mut illegal = s.clone();
    move_card(&mut illegal, kept, ZoneType::Exile);
    settle(&mut illegal);
    assert_eq!(zone_of(&illegal, destroyed), Some(ZoneType::Battlefield));
    settle(&mut s);
    assert_eq!(zone_of(&s, kept), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, destroyed), None);
    assert_eq!(zone_of(&s, other), Some(ZoneType::Battlefield));
}

/// Sen Triplets' upkeep trigger lets its controller cast spells and play
/// lands from the targeted opponent's hand for the turn, and not before the
/// trigger resolves.
#[test]
fn sen_triplets_opens_the_opponents_hand_to_its_controller() {
    use crate::support::{
        game::move_from_library,
        inspect::{can_cast, can_play_land},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Sen Triplets", "Gray Ogre", "Dryad Arbor"]);
    s.force_permanent_on_battlefield(0, "Sen Triplets");
    let mine = crate::support::game::move_to_hand(&mut s, "Gray Ogre");
    let spell = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);
    let land = move_from_library(&mut s, 1, "Dryad Arbor", ZoneType::Hand);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    assert!(can_cast(&s, mine), "baseline");
    assert!(!can_cast(&s, spell) && !can_play_land(&s, land));
    // Back in a new turn's upkeep, the trigger targets the lone opponent.
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().kind != ActionSpaceKind::Priority
        || s.action_space().player != Some(PlayerId(0))
    {
        if s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))) {
            continue;
        }
        s.pass_priority();
    }
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_cast(&s, mine), "own hand still castable");
    let view = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert!(view
        .agent
        .effects
        .iter()
        .any(|e| e.description.as_deref() == Some("You may play cards from your opponents' hand")));
    assert!(can_cast(&s, spell), "opponent's hand spell is castable");
    assert!(can_play_land(&s, land), "opponent's hand land is playable");
}

/// The revealed hand is remembered even when the board was already cached:
/// a continuous reveal effect (not a static) must dirty the visibility
/// feature, and it ends with the turn.
#[test]
fn sen_triplets_reveal_reaches_the_known_decklist_and_expires_at_cleanup() {
    use crate::support::{game::move_from_library, inspect::can_cast};
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Sen Triplets", "Gray Ogre", "Dryad Arbor"]);
    s.force_permanent_on_battlefield(0, "Sen Triplets");
    let spell = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    // Warm the board cache before the reveal resolves.
    assert!(!can_cast(&s, spell));
    assert!(!s
        .game()
        .known_decklist(PlayerId(0))
        .unwrap()
        .known_main
        .contains_key("Gray Ogre"));
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().kind != ActionSpaceKind::Priority
        || s.action_space().player != Some(PlayerId(0))
    {
        if s.choose_target(Target::Player(PlayerId(1))) {
            continue;
        }
        s.pass_priority();
    }
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_cast(&s, spell));
    let sees_ogre = |s: &crate::support::game::Scenario| {
        managym::agent::observation::Observation::for_player(s.game(), PlayerId(0))
            .opponent_cards
            .iter()
            .any(|card| card.zone == ZoneType::Hand && card.characteristics.name == "Gray Ogre")
    };
    assert!(sees_ogre(&s), "the viewer sees the revealed card");
    let known = s.game().known_decklist(PlayerId(0)).unwrap();
    assert!(
        known.known_main.contains_key("Gray Ogre"),
        "revealed hand card is remembered"
    );
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!can_cast(&s, spell), "the reveal ended at cleanup");
    assert!(!sees_ogre(&s), "the reveal ended for the viewer too");
    let hidden_hand = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0))
        .opponent_cards
        .iter()
        .filter(|card| card.zone == ZoneType::Hand)
        .count();
    assert_eq!(hidden_hand, 0, "post-cleanup opponent hand stays hidden");
}

/// The lock Sen Triplets lays on the opponent stops their own casts and
/// an instant they could otherwise cast on their own priority.
#[test]
fn sen_triplets_locks_the_opponent_out_of_casting() {
    use crate::support::{game::move_from_library, inspect::can_cast};
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    for locked in [false, true] {
        let mut s = five_color_setup(&["Sen Triplets", "Gray Ogre", "Lightning Bolt", "Mountain"]);
        if locked {
            s.force_permanent_on_battlefield(0, "Sen Triplets");
        }
        let theirs = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
        let _lands: Vec<_> = (0..3)
            .map(|_| s.force_permanent_on_battlefield(1, "Mountain"))
            .collect();
        s.advance_to_active_step(0, StepKind::Upkeep);
        while s.action_space().kind != ActionSpaceKind::Priority
            || s.action_space().player != Some(PlayerId(0))
        {
            if s.choose_target(Target::Player(PlayerId(1))) {
                continue;
            }
            s.pass_priority();
        }
        settle(&mut s);
        s.pass_priority();
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert_eq!(can_cast(&s, theirs), !locked, "instant, locked={locked}");
    }
}

/// Sen Triplets lets its controller cast and play from the opponent's hand,
/// but not activate abilities of those cards (Night Market's cycling), and it
/// leaves the one-land-per-turn limit alone.
#[test]
fn sen_triplets_does_not_open_hand_activations_or_extra_land_drops() {
    use crate::support::{
        game::move_from_library,
        inspect::{can_activate_card, can_play_land},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::PlayerId,
    };

    let mut s = five_color_setup(&["Sen Triplets", "Night Market", "Dryad Arbor", "Mountain"]);
    s.force_permanent_on_battlefield(0, "Sen Triplets");
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let market = move_from_library(&mut s, 1, "Night Market", ZoneType::Hand);
    let theirs = move_from_library(&mut s, 1, "Dryad Arbor", ZoneType::Hand);
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Dryad Arbor");
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().kind != ActionSpaceKind::Priority
        || s.action_space().player != Some(PlayerId(0))
    {
        if s.choose_target(Target::Player(PlayerId(1))) {
            continue;
        }
        s.pass_priority();
    }
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(
        !can_activate_card(&s, market),
        "opponent hand cards keep their abilities closed"
    );
    assert!(can_play_land(&s, theirs));
    crate::support::play::play_land(&mut s, "Dryad Arbor");
    assert!(!can_play_land(&s, theirs), "one land drop per turn");
}

/// Resolve Sen Triplets' upkeep trigger on the lone opponent, leaving its
/// controller with priority in their upkeep.
fn resolve_sen_triplets_lock(s: &mut crate::support::game::Scenario) {
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().kind != ActionSpaceKind::Priority
        || s.action_space().player != Some(PlayerId(0))
    {
        if s.choose_target(Target::Player(PlayerId(1))) {
            continue;
        }
        s.pass_priority();
    }
    settle(s);
}

/// Sen Triplets stops the opponent's mana abilities too (ruling eb0d1f5e68bb):
/// their untapped Mountain pays for nothing while the lock lasts, which is the
/// payment source scan every cost the opponent could owe goes through.
#[test]
fn sen_triplets_locks_the_opponents_mana_abilities() {
    use managym::state::{game_object::PlayerId, mana::ManaCost};

    for locked in [false, true] {
        let mut s = five_color_setup(&["Sen Triplets", "Mountain"]);
        s.force_permanent_on_battlefield(1, "Mountain");
        if locked {
            s.force_permanent_on_battlefield(0, "Sen Triplets");
            resolve_sen_triplets_lock(&mut s);
        }
        let paid = s
            .game()
            .can_pay_mana_cost(PlayerId(1), &ManaCost::parse("{R}"));
        assert_eq!(paid, !locked, "locked={locked}");
        // The controller's own mana is untouched.
        s.force_permanent_on_battlefield(0, "Mountain");
        assert!(s
            .game()
            .can_pay_mana_cost(PlayerId(0), &ManaCost::parse("{R}")));
    }
}

/// Replacement effects ignore the lock (ruling 991f6794539c): a tapped land
/// played from the opponent's hand still enters tapped.
#[test]
fn sen_triplets_leaves_replacement_effects_alone() {
    use crate::support::{
        game::move_from_library,
        inspect::{can_play_land, permanent_of},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Sen Triplets", "Tranquil Cove"]);
    s.force_permanent_on_battlefield(0, "Sen Triplets");
    let cove = move_from_library(&mut s, 1, "Tranquil Cove", ZoneType::Hand);
    resolve_sen_triplets_lock(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_play_land(&s, cove));
    let index = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, managym::agent::action::Action::PlayLand { object, .. } if *object == cove))
        .expect("the opponent's land is playable");
    s.step_action(index);
    settle(&mut s);
    let land = permanent_of(&s, cove).expect("the land entered");
    let land = s.game().state.permanents[land].as_ref().unwrap();
    assert!(land.tapped, "enters tapped is a replacement the lock skips");
    assert_eq!(land.controller, PlayerId(0));
}

/// Triggered abilities ignore the lock (ruling f41bbc9e607b): the locked
/// opponent's Howling Mine still triggers in the controller's draw step.
#[test]
fn sen_triplets_leaves_triggered_abilities_alone() {
    use crate::support::inspect::hand;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Sen Triplets", "Howling Mine"]);
    s.force_permanent_on_battlefield(0, "Sen Triplets");
    s.force_permanent_on_battlefield(1, "Howling Mine");
    resolve_sen_triplets_lock(&mut s);
    let before = hand(&s, 0).len();
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(hand(&s, 0).len(), before + 2, "the draw and Howling Mine's");
}

/// Spells cast from the opponent's hand follow ordinary zone rules: an
/// instant ends in its owner's graveyard, a permanent enters under the
/// caster's control, and the permission and the lock both outlast Sen
/// Triplets leaving the battlefield (CR 611.2a).
#[test]
fn sen_triplets_spells_keep_their_owner_and_effects_outlast_the_source() {
    use crate::support::{
        game::{move_card, move_from_library},
        inspect::{can_cast, card_of, now, permanent, permanent_of},
        play::{cast_card, choose},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Sen Triplets", "Gray Ogre", "Lightning Bolt", "Mountain"]);
    let triplets = s.force_permanent_on_battlefield(0, "Sen Triplets");
    let island = move_from_library(&mut s, 1, "Island", ZoneType::Hand);
    let ogre = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);
    let bolt = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
    let theirs = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Mountain");
        s.force_permanent_on_battlefield(1, "Mountain");
    }
    resolve_sen_triplets_lock(&mut s);
    let object = card_of(&s, triplets);
    move_card(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_cast(&s, ogre), "the permission outlasts its source");

    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state[now(&s, bolt)].owner, PlayerId(1));

    s.assert_life(1, 17);
    cast_card(&mut s, ogre);
    settle(&mut s);
    let creature = permanent_of(&s, ogre).expect("the Ogre resolved");
    assert_eq!(permanent(&s, creature).controller, PlayerId(0));
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == island),
    );
    settle(&mut s);
    let land = permanent_of(&s, island).expect("the opponent's Island entered");
    assert_eq!(permanent(&s, land).controller, PlayerId(0));
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!can_cast(&s, theirs), "the lock outlasts its source too");
}

/// Fight to the Death destroys every blocking creature and every blocked
/// creature (CR 509.1g-h) and leaves an unblocked attacker alone.
#[test]
fn fight_to_the_death_destroys_blockers_and_blocked_attackers_only() {
    let mut s = combat_priority_setup(&[
        "Fight to the Death",
        "Hill Giant",
        "Gray Ogre",
        "Wind Drake",
        "Wall of Stone",
    ]);
    s.force_permanent_on_battlefield(0, "Plains");
    let blocked = s.force_permanent_on_battlefield(0, "Hill Giant");
    let unblocked = s.force_permanent_on_battlefield(0, "Wind Drake");
    clear_summoning_sickness(&mut s, blocked);
    clear_summoning_sickness(&mut s, unblocked);
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bystander = s.force_permanent_on_battlefield(1, "Wall of Stone");
    let cards: Vec<_> = [blocked, unblocked, blocker, bystander]
        .map(|p| crate::support::inspect::card_of(&s, p))
        .into();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with_group(&mut s, &[blocked, unblocked]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(at), .. }
                    if *b == blocker && *at == blocked)
            })
            .or_else(|| {
                s.action_space()
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. }))
            })
            .expect("block or decline offer");
        s.step_action(index);
    }
    pass_until(&mut s, ActionSpaceKind::Priority);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast(&mut s, "Fight to the Death");
    settle(&mut s);
    let zones: Vec<_> = cards.iter().map(|&c| zone_of(&s, c)).collect();
    assert_eq!(zones[0], Some(ZoneType::Graveyard), "blocked attacker");
    assert_eq!(zones[1], Some(ZoneType::Battlefield), "unblocked attacker");
    assert_eq!(zones[2], Some(ZoneType::Graveyard), "blocking creature");
    assert_eq!(zones[3], Some(ZoneType::Battlefield), "bystander");
}

/// Fight to the Death does nothing before blockers are declared; blocked and
/// blocking status outlives the other half of the pair (CR 509.1h, 506.4).
#[test]
fn fight_to_the_death_needs_declared_blocks_and_outlives_the_other_half() {
    #[derive(Clone, Copy)]
    enum Case {
        BeforeBlocks,
        BlockerGone,
        AttackerGone,
    }
    for case in [Case::BeforeBlocks, Case::BlockerGone, Case::AttackerGone] {
        let mut s = combat_priority_setup(&["Fight to the Death", "Hill Giant", "Wall of Stone"]);
        s.force_permanent_on_battlefield(0, "Plains");
        let attacker = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, attacker);
        let blocker = s.force_permanent_on_battlefield(1, "Wall of Stone");
        let attacker_card = crate::support::inspect::card_of(&s, attacker);
        let blocker_card = crate::support::inspect::card_of(&s, blocker);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with_group(&mut s, &[attacker]);
        if !matches!(case, Case::BeforeBlocks) {
            pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
            let index = s
                .action_space()
                .actions
                .iter()
                .position(|a| {
                    matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(at), .. }
                        if *b == blocker && *at == attacker)
                })
                .expect("block offer");
            s.step_action(index);
            while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                s.step_action(0);
            }
        }
        if s.action_space().kind != ActionSpaceKind::Priority {
            pass_until(&mut s, ActionSpaceKind::Priority);
        }
        match case {
            Case::BlockerGone => {
                move_card(&mut s, blocker_card, ZoneType::Graveyard);
            }
            Case::AttackerGone => {
                move_card(&mut s, attacker_card, ZoneType::Graveyard);
            }
            Case::BeforeBlocks => {}
        }
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast(&mut s, "Fight to the Death");
        settle(&mut s);
        use crate::support::inspect::zone_of as z;
        match case {
            Case::BeforeBlocks => {
                assert_eq!(z(&s, attacker_card), Some(ZoneType::Battlefield));
                assert_eq!(z(&s, blocker_card), Some(ZoneType::Battlefield));
            }
            Case::BlockerGone => assert_eq!(z(&s, attacker_card), Some(ZoneType::Graveyard)),
            Case::AttackerGone => assert_eq!(z(&s, blocker_card), Some(ZoneType::Graveyard)),
        }
    }
}

/// Choose one: return a creature card from your graveyard to your hand.
#[test]
fn soul_manipulation_returns_a_creature_card() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Soul Manipulation", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    cast(&mut s, "Soul Manipulation");
    choose_mode(&mut s, 1);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
    }
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
}

/// Choose both: counter a creature spell and return a creature card.
#[test]
fn soul_manipulation_can_do_both_modes() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Soul Manipulation", "Gray Ogre", "Serra Angel"]);
    let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    cast(&mut s, "Soul Manipulation");
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, angel))));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, angel), Some(ZoneType::Hand));
}

/// Bloodbraid Elf's cascade exiles to the first cheaper nonland card and
/// casts it free; the rest go to the bottom.
#[test]
fn bloodbraid_elf_cascades_into_a_cheaper_spell() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, pin_top},
        inspect::zone_of,
        play::{cast_card, choose, spend_colorless},
    };
    let mut s = five_color_setup(&["Bloodbraid Elf", "Forest", "Gray Ogre", "Hill Giant"]);
    let elf = move_to_hand(&mut s, "Bloodbraid Elf");
    let pinned = pin_top(&mut s, &["Forest", "Hill Giant", "Gray Ogre"]);
    cast_card(&mut s, elf);
    spend_colorless(&mut s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    // Hill Giant costs as much as the Elf, so cascade passes it for the Ogre.
    let ogre = crate::support::inspect::now(&s, pinned[2]);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre),
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert!(!s
        .battlefield_permanents_named(0, "Bloodbraid Elf")
        .is_empty());
}

/// 2021-06-18 ruling (CR 708.4/702.85a): cascade compares a split card's
/// combined mana value, so Consign // Oblivion (7) is passed over, while
/// Life // Death (3) is cheaper than the Elf and one half may be cast.
#[test]
fn bloodbraid_elf_cascade_uses_a_split_cards_combined_mana_value() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, pin_top},
        inspect::zone_of,
        play::{cast_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Bloodbraid Elf", "Consign // Oblivion", "Life // Death"]);
    let elf = move_to_hand(&mut s, "Bloodbraid Elf");
    let pinned = pin_top(&mut s, &["Consign // Oblivion", "Life // Death"]);
    cast_card(&mut s, elf);
    spend_colorless(&mut s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    let consign = crate::support::inspect::now(&s, pinned[0]);
    let life = crate::support::inspect::now(&s, pinned[1]);
    let offered = s.action_space().actions.clone();
    assert!(
        !offered
            .iter()
            .any(|a| matches!(a, Action::CastSpell { object, .. } if *object == consign)),
        "combined mana value 7 is not cheaper than the Elf"
    );
    assert!(
        offered.iter().any(|a| matches!(
            a,
            Action::CastSpell { object, profile: managym::state::card::SpellProfile::SplitLeft, .. }
                if *object == life
        )),
        "Life (combined value 3) may be cast as one half"
    );
    let pick = offered
        .iter()
        .position(|a| matches!(a, Action::CastSpell { object, .. } if *object == life))
        .unwrap();
    s.step_action(pick);
    settle(&mut s);
    assert_eq!(zone_of(&s, life), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, consign), Some(ZoneType::Library));
}

/// Thopter Foundry sacrifices a nontoken artifact for a Thopter and 1 life;
/// the Thopter token itself is not a legal sacrifice.
#[test]
fn thopter_foundry_sacrifices_nontoken_artifacts_for_thopters() {
    use crate::support::{
        inspect::card_of,
        play::{activate, resolve_top, select_cost_cards},
    };
    let mut s = five_color_setup(&["Thopter Foundry", "Sol Ring"]);
    let foundry = s.force_permanent_on_battlefield(0, "Thopter Foundry");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ring_card = card_of(&s, ring);
    let foundry_card = card_of(&s, foundry);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, foundry, 0);
    select_cost_cards(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 21);
    assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 1);
    let sacrificed = [ring_card, foundry_card]
        .iter()
        .filter(|c| zone_of(&s, **c) == Some(ZoneType::Graveyard))
        .count();
    assert_eq!(sacrificed, 1);
}

/// Thopter Foundry may sacrifice itself to pay its own cost (ruling
/// 2020-08-07), and the Thopter token it makes is never a legal sacrifice
/// (the cost reads "nontoken").
#[test]
fn thopter_foundry_may_sacrifice_itself_and_never_a_token() {
    use crate::support::{
        inspect::{card_of, offered_cards},
        play::{activate, resolve_top, select_card},
    };
    let mut s = five_color_setup(&["Thopter Foundry", "Sol Ring"]);
    let foundry = s.force_permanent_on_battlefield(0, "Thopter Foundry");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let foundry_card = card_of(&s, foundry);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, foundry, 0);
    assert!(offered_cards(&s).contains(&foundry_card));
    select_card(&mut s, foundry_card);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, foundry_card), Some(ZoneType::Graveyard));
    assert_eq!(s.life(0), 21);
    let thopters = s.battlefield_permanents_named(0, "Thopter Token");
    assert_eq!(thopters.len(), 1);

    // The new Thopter is an artifact token: with the Foundry gone it is not offered.
    let ring = card_of(&s, s.battlefield_permanents_named(0, "Sol Ring")[0]);
    let again = s.force_permanent_on_battlefield(0, "Thopter Foundry");
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, again, 0);
    let token_card = card_of(&s, thopters[0]);
    let offered = offered_cards(&s);
    assert!(offered.contains(&ring));
    assert!(!offered.contains(&token_card));
}

mod qasali_pridemage {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::{activate, resolve_top},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn exalted_counts_declared_attackers() {
        crate::support::cards::exalted_counts_declared_attackers("Qasali Pridemage");
    }

    #[test]
    fn sacrifices_itself_to_destroy_an_artifact_or_enchantment() {
        let mut s = five_color_setup(&["Qasali Pridemage", "Sol Ring"]);
        let pridemage = s.force_permanent_on_battlefield(0, "Qasali Pridemage");
        clear_summoning_sickness(&mut s, pridemage);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let (pridemage_card, ring_card) = (card_of(&s, pridemage), card_of(&s, ring));
        s.set_player_mana_pool(0, "1");
        activate(&mut s, pridemage, 0);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(ring)));
        resolve_top(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, pridemage_card)),
            Some(ZoneType::Graveyard)
        );
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, ring_card)),
            Some(ZoneType::Graveyard)
        );
    }
}

#[test]
fn bloodbraid_elf_cascades_into_the_creature_just_put_on_the_bottom() {
    use crate::support::{
        game::{move_to_hand, shorten_library},
        inspect::card_of,
        play::{cast_card, select_card},
    };
    let mut s = five_color_setup(&["Bloodbraid Elf", "The Spot's Portal", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let elf = move_to_hand(&mut s, "Bloodbraid Elf");
    let portal = move_to_hand(&mut s, "The Spot's Portal");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    shorten_library(&mut s, 0, 0);
    cast_card(&mut s, portal);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
    cast_card(&mut s, elf);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, card);
    settle(&mut s);
    for id in [card, elf] {
        assert_eq!(zone_of(&s, id), Some(ZoneType::Battlefield));
    }
}

/// Violent Outburst cascades on cast, and its +1/+0 applies to creatures you
/// control when it resolves.
#[test]
fn violent_outburst_cascades_and_pumps_your_creatures() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_top},
        play::{cast_owned, choose, spend_colorless},
    };
    let mut s = five_color_setup(&["Violent Outburst", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let pinned = pin_top(&mut s, &["Lightning Bolt"]);
    cast_owned(&mut s, "Violent Outburst");
    spend_colorless(&mut s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let hit = crate::support::inspect::now(&s, pinned[0]);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == hit),
    );
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 17);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
}
