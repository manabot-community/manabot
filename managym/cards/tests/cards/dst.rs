//! Darksteel.
use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, force_new_card_in_hand, move_to_hand, pin_top,
        until_end_of_turn, Scenario,
    },
    inspect::{card_of, keywords, now, permanent, top_spell, zone_of},
    play::{
        activate, attack_with, cast, cast_card, castable, choose, choose_mode, select_card, settle,
        spend_colorless,
    },
};
use managym::{
    agent::action::Action,
    flow::{event::GameEvent, turn::StepKind},
    state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::{PermanentId, PlayerId},
        player::ManaPayment,
        zone::ZoneType,
    },
};

#[test]
fn milling_colossus_reveals_and_shuffles_without_a_zone_change() {
    let mut s = five_color_setup(&["Darksteel Colossus", "Dryad Militant", "Sparring Dummy"]);
    s.force_permanent_on_battlefield(1, "Dryad Militant");
    let dummy = s.force_permanent_on_battlefield(0, "Sparring Dummy");
    clear_summoning_sickness(&mut s, dummy);
    let colossus = pin_top(&mut s, &["Darksteel Colossus"])[0];
    let definition = s.game().state[colossus].definition_id;
    let known = s.game_mut().state.fixture_library_mut(0);
    known.own.insert(0, definition);
    known.public.insert(0, definition);
    let count = s.zone_size(0, ZoneType::Library);
    activate(&mut s, dummy, 0);
    let mut fork = s.clone();
    for game in [&mut s, &mut fork] {
        let cursor = game.game().state.events.len();
        settle(game);
        assert_eq!(zone_of(game, colossus), Some(ZoneType::Library));
        assert_ne!(now(game, colossus), colossus);
        assert!(game.game().state.live(colossus).is_none());
        assert_eq!(game.zone_size(0, ZoneType::Library), count);
        assert!(game.game().state.fixture_library(0).is_empty());
        let events: Vec<_> = game.game().state.events.iter().skip(cursor).collect();
        assert_eq!(events.iter().filter(|e| matches!(e, GameEvent::CardRevealed { owner: PlayerId(0), definition: d } if *d == definition)).count(), 1);
        assert!(!events.iter().any(
            |e| matches!(e, GameEvent::CardMoved { departed: Some(o), .. } if *o == colossus)
        ));
    }
    assert_eq!(
        s.game().state.deterministic_hash(),
        fork.game().state.deterministic_hash()
    );
}

#[test]
fn discarding_colossus_reveals_the_card_and_returns_it_to_its_library() {
    let mut s = five_color_setup(&["Darksteel Colossus", "Seize the Spoils"]);
    s.set_player_mana_pool(0, "2R");
    let card = move_to_hand(&mut s, "Darksteel Colossus");
    let definition = s.game().state[card].definition_id;
    cast(&mut s, "Seize the Spoils");
    select_card(&mut s, card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
    assert_ne!(now(&s, card), card);
    assert!(s
        .game()
        .state
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardRevealed { definition: d, .. } if *d == definition)));
}

#[test]
fn losing_indestructible_allows_destruction_and_losing_all_abilities_allows_death() {
    let mut s = five_color_setup(&["Darksteel Colossus", "Fumigate"]);
    let id = s.force_permanent_on_battlefield(1, "Darksteel Colossus");
    let card = card_of(&s, id);
    for (loss, zone) in [
        (None, ZoneType::Battlefield),
        (
            Some(Modification::LoseKeywords(Keywords::of(&[
                Keyword::Indestructible,
            ]))),
            ZoneType::Library,
        ),
        (Some(Modification::LoseAllAbilities), ZoneType::Graveyard),
    ] {
        let mut branch = s.clone();
        if let Some(loss) = loss {
            until_end_of_turn(&mut branch, id, loss);
        }
        cast(&mut branch, "Fumigate");
        settle(&mut branch);
        assert_eq!(zone_of(&branch, card), Some(zone));
    }
}

#[test]
fn colossus_survives_damage_but_shuffles_after_sacrifice_or_zero_toughness() {
    use crate::support::{
        inspect::permanent,
        play::{attack_with, bolt},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&[
        "Darksteel Colossus",
        "Treetop Snarespinner",
        "Lightning Bolt",
        "Blasphemous Edict",
        "Fumigate",
    ]);
    let colossus = s.force_permanent_on_battlefield(1, "Darksteel Colossus");
    let card = card_of(&s, colossus);
    let spinner = s.force_permanent_on_battlefield(0, "Treetop Snarespinner");
    clear_summoning_sickness(&mut s, spinner);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, spinner);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(permanent(&s, colossus).damage, 1);
    let mut destroy = s.clone();
    destroy.set_player_mana_pool(0, "3WW");
    cast(&mut destroy, "Fumigate");
    settle(&mut destroy);
    assert_eq!(zone_of(&destroy, card), Some(ZoneType::Battlefield));

    let mut damage = s.clone();
    until_end_of_turn(
        &mut damage,
        colossus,
        Modification::ModifyPt {
            power: 0.into(),
            toughness: (-7).into(),
        },
    );
    damage.set_player_mana_pool(0, "R");
    bolt(&mut damage, colossus);
    assert_eq!(permanent(&damage, colossus).damage, 4);
    assert_eq!(zone_of(&damage, card), Some(ZoneType::Battlefield));

    until_end_of_turn(
        &mut damage,
        colossus,
        Modification::ModifyPt {
            power: 0.into(),
            toughness: (-4).into(),
        },
    );
    damage.pass_priority();
    assert_eq!(zone_of(&damage, card), Some(ZoneType::Library));
    s.set_player_mana_pool(0, "3BB");
    cast(&mut s, "Blasphemous Edict");
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
}

/// Modular 1 counts +1/+1 counters as the Ravager last existed (CR 704.8,
/// 603.10a), /// and its sacrifice ability feeds the counter back onto itself.
#[test]
fn arcbound_ravager_grows_by_sacrifice_and_passes_its_counters_on_dying() {
    use crate::support::{
        game::set_counters,
        inspect::{card_of, counters, counters_of},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, target::Target},
    };
    let mut s = five_color_setup(&["Arcbound Ravager", "Darksteel Colossus", "Lightning Bolt"]);
    let ravager = s.force_permanent_on_battlefield(0, "Arcbound Ravager");
    let colossus = s.force_permanent_on_battlefield(0, "Darksteel Colossus");
    // Printed 0/0: it is a creature only through its entry counter.
    set_counters(&mut s, ravager, CounterKind::PlusOnePlusOne, 1);
    // Sacrificing the Colossus (it shuffles into the library) feeds the Ravager.
    let colossus_card = card_of(&s, colossus);
    activate(&mut s, ravager, 0);
    select_card(&mut s, colossus_card);
    settle(&mut s);
    assert_eq!(counters(&s, ravager), 2);
    let colossus = s.force_permanent_on_battlefield(0, "Darksteel Colossus");
    // A 2/2 dies to Bolt; its two +1/+1 counters were on it as it died.
    crate::support::play::bolt(&mut s, ravager);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.game().state.permanents[ravager].is_none());
    assert!(s.choose_target(Target::Permanent(colossus)));
    // "You may" is chosen as the ability resolves.
    crate::support::play::resolve_top(&mut s);
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, colossus, CounterKind::PlusOnePlusOne), 2);
}

/// 2020-08-07 ruling: it can target itself once animated.
#[test]
fn blinkmoth_nexus_flies_and_pumps_itself() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, animate_land, settle},
    };
    use managym::state::{card::Keyword, target::Target};

    let mut s = five_color_setup(&["Blinkmoth Nexus"]);
    let nexus = s.force_permanent_on_battlefield(0, "Blinkmoth Nexus");
    clear_summoning_sickness(&mut s, nexus);
    animate_land(&mut s, nexus, 0, "1");
    let view = s.game().characteristics(nexus);
    assert!(view.is_creature() && view.is_land() && view.types.is_artifact());
    assert!(view.has_subtype("Blinkmoth") && view.keywords.has(Keyword::Flying));
    assert_eq!(view.pt(), (1, 1));
    drop(view);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, nexus, 1);
    assert!(s.choose_target(Target::Permanent(nexus)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(nexus).pt(), (2, 2));
}

/// 2020-08-07 ruling: animating it again after it blocked leaves it blocking.
#[test]
fn blinkmoth_nexus_activated_after_blocking_stays_in_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{choose, pass_until, resolve_top},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };

    let mut s = five_color_setup(&["Blinkmoth Nexus", "Gray Ogre"]);
    let nexus = s.force_permanent_on_battlefield(0, "Blinkmoth Nexus");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    clear_summoning_sickness(&mut s, ogre);
    crate::support::play::attack_with(&mut s, ogre);
    // The defender holds priority second, so `activate`'s refresh won't do.
    let animate = |s: &mut crate::support::game::Scenario| {
        s.set_player_mana_pool(0, "1");
        s.pass_priority();
        choose(s, |a| {
            matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. }
                if *permanent == nexus)
        });
        resolve_top(s);
    };
    animate(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    animate(&mut s);
    s.advance_to_step(StepKind::PostcombatMain);
    assert!(s.game().state.permanents[nexus].is_none(), "dealt damage");
    s.assert_life(0, 20);
    assert_eq!(s.game().state.permanents[ogre].as_ref().unwrap().damage, 1);
}

#[test]
fn blinkmoth_nexus_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Blinkmoth Nexus", 0, "1");
}

/// Sword of Fire and Ice: +2/+2, and a connecting equipped creature has the
/// Sword deal 2 damage to any target and its controller draw a card.
#[test]
fn sword_of_fire_and_ice_pings_and_draws_when_the_equipped_creature_connects() {
    use crate::support::play::{attack_with, pass_until};
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = five_color_setup(&["Sword of Fire and Ice", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let sword = s.force_permanent_on_battlefield(0, "Sword of Fire and Ice");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    let hand_before = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 14);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1);
}

/// Protection from red and from blue: neither a red nor a blue spell can
/// target the equipped creature (CR 702.16b).
#[test]
fn sword_of_fire_and_ice_grants_protection_from_red_and_blue() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Sword of Fire and Ice",
        "Gray Ogre",
        "Lightning Bolt",
        "Unsummon",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sword = s.force_permanent_on_battlefield(0, "Sword of Fire and Ice");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    crate::support::play::cast_card(&mut s, bolt);
    assert!(
        !s.choose_target(Target::Permanent(ogre)),
        "a red spell cannot target it"
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    // Unsummon's only creature is the protected one, so it has no legal target.
    s.set_player_mana_pool(0, "U");
    let unsummon = move_to_hand(&mut s, "Unsummon");
    assert!(!crate::support::inspect::can_cast(&s, unsummon));
}

/// A trigger target that became illegal (hexproof) before resolution means the
/// ability does not resolve: no damage and no card drawn (CR 608.2b).
#[test]
fn sword_of_fire_and_ice_draws_nothing_when_its_target_became_illegal() {
    use crate::support::play::{attack_with, pass_until};
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = five_color_setup(&["Sword of Fire and Ice", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.game_mut().state.permanents[giant]
        .as_mut()
        .unwrap()
        .tapped = true;
    let sword = s.force_permanent_on_battlefield(0, "Sword of Fire and Ice");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let hand_before = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    until_end_of_turn(
        &mut s,
        giant,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before, "no card drawn");
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 0);
}

/// Set up Savage Beating (CR 702.42) during its caster's combat.
fn savage_beating_combat() -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[
        "Savage Beating",
        "Gray Ogre",
        "Mocking Sprite",
        "Thalia, Guardian of Thraben",
        "Omniscience",
        "Dualcaster Mage",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    settle(&mut s);
    (s, ogre)
}

#[test]
fn savage_beating_cannot_be_cast_outside_combat() {
    let mut s = five_color_setup(&["Savage Beating"]);
    let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
    s.set_player_mana_pool(0, "3RR1R");
    assert!(!castable(&mut s, card), "main phase");
}

#[test]
fn savage_beating_declining_entwine_chooses_one_bullet() {
    let (mut s, ogre) = savage_beating_combat();
    let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
    s.set_player_mana_pool(0, "3RR1R");
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
    assert!(permanent(&s, ogre).tapped, "no untap");
    assert!(s.game().state.turn.additional_combats().next().is_none());
}

#[test]
fn savage_beating_entwined_chooses_both_modes() {
    let (mut s, ogre) = savage_beating_combat();
    let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3RR1R");
    cast_card(&mut s, card);
    assert!(s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .instruction
        .contains("entwine"));
    s.assert_exact_restore(|line| {
        choose(line, |a| matches!(a, Action::PayCost { .. }));
        assert_eq!(top_spell(line).bound.chosen_modes().as_slice(), [0, 1]);
        settle(line);
    });
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
    assert!(!permanent(&s, ogre).tapped, "untapped");
    let combats = s.game().state.turn.additional_combats().collect::<Vec<_>>();
    assert_eq!(combats.len(), 1);
    assert!(!combats[0].follows_main());
}

/// CR 601.2f: apply increases and reductions after adding entwine.
#[test]
fn savage_beating_entwine_uses_the_modified_total_cost() {
    let (root, _) = savage_beating_combat();
    for (modifier, controller, short, exact, spent) in [
        ("Mocking Sprite", 0, "2RRR", "3RRR", 6),
        ("Thalia, Guardian of Thraben", 1, "4RRR", "5RRR", 8),
    ] {
        let mut s = root.clone();
        s.force_permanent_on_battlefield(controller, modifier);
        let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, short);
        cast_card(&mut s, card);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. })));

        let mut s = root.clone();
        s.force_permanent_on_battlefield(controller, modifier);
        let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, exact);
        cast_card(&mut s, card);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [0, 1]);
        assert_eq!(top_spell(&s).spent.mana().len(), spent);
    }
}

/// CR 118.9d: the free alternative cost still permits paying entwine manually.
#[test]
fn savage_beating_entwine_can_be_paid_manually_with_a_free_base_cast() {
    use crate::support::play::spend_named;
    use managym::flow::cast_permission::PlayRoute;

    let (mut s, _) = savage_beating_combat();
    s.force_permanent_on_battlefield(0, "Omniscience");
    let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.set_player_mana_pool(0, "1UR");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |a| {
        matches!(a, Action::CastSpell {
        object, route: Some(PlayRoute::Static { kind: None, .. }), ..
    } if *object == card)
    });
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_named(&mut s, |label| label == "Spend {C} (expires at step end)");
    assert_eq!(top_spell(&s).bound.chosen_modes().as_slice(), [0, 1]);
    assert_eq!(top_spell(&s).spent.mana().len(), 2);
}

/// CR 707.10: the copy retains both modes without a cast or a second payment.
#[test]
fn savage_beating_copy_retains_entwined_modes() {
    use crate::support::play::{cast_only, resolve_top, spend_colorless};
    use managym::state::game_object::Target;

    let (mut s, _) = savage_beating_combat();
    let card = force_new_card_in_hand(&mut s, 0, "Savage Beating");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "4RRR");
    cast_card(&mut s, card);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    let original = top_spell(&s).object;
    s.force_card_in_hand(1, "Dualcaster Mage");
    s.set_player_mana_pool(1, "1RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    cast_only(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::StackSpell(original)));
    resolve_top(&mut s);
    let copy = top_spell(&s);
    assert_ne!(copy.object, original);
    assert_eq!(copy.bound.chosen_modes().as_slice(), [0, 1]);
    settle(&mut s);
    assert_eq!(s.game().state.turn.additional_combats().count(), 2);
}

/// Skullclamp: equipping a 1-toughness creature gives +1/-1, so it dies to
/// state-based actions (CR 704.5f) and the attached trigger draws two cards.
#[test]
fn skullclamp_kills_an_x_one_creature_and_draws_two() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Skullclamp", "Llanowar Elves"]);
    let clamp = s.force_permanent_on_battlefield(0, "Skullclamp");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, clamp, 0);
    assert!(s.choose_target(Target::Permanent(elves)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

fn on_battlefield(s: &Scenario, card: managym::state::game_object::ObjectId) -> bool {
    zone_of(s, card) == Some(ZoneType::Battlefield)
}

#[test]
fn sundering_titan_enters_and_destroys_one_land_of_each_basic_land_type() {
    // CR 205.3i, CR 101.4: a dual land may be chosen for both of its types
    // when it is the only land of each, and absent types are skipped.
    let mut s = five_color_setup(&["Sundering Titan", "Stomping Ground"]);
    let own_plains = s.force_permanent_on_battlefield(0, "Plains");
    let dual = s.force_permanent_on_battlefield(1, "Stomping Ground");
    let swamp = s.force_permanent_on_battlefield(1, "Swamp");
    let cards = [own_plains, dual, swamp].map(|id| card_of(&s, id));
    cast(&mut s, "Sundering Titan");
    settle(&mut s);
    for card in cards {
        assert!(!on_battlefield(&s, card));
    }
}

#[test]
fn sundering_titan_lets_a_dual_land_be_chosen_for_both_types_while_another_survives() {
    // Ruling: the same land may be chosen for each of its basic land types.
    let mut s = five_color_setup(&["Sundering Titan", "Stomping Ground"]);
    let plains = s.force_permanent_on_battlefield(1, "Plains");
    let dual = s.force_permanent_on_battlefield(1, "Stomping Ground");
    let mountain = s.force_permanent_on_battlefield(1, "Mountain");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    let [plains, dual, mountain, forest] =
        [plains, dual, mountain, forest].map(|id| card_of(&s, id));
    cast(&mut s, "Sundering Titan");
    spend_colorless(&mut s);
    for _ in 0..6 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    let context = s
        .game()
        .decision_context(managym::state::game_object::PlayerId(0))
        .unwrap();
    assert!(
        context.instruction.contains("subtype Mountain"),
        "{}",
        context.instruction
    );
    // Mountain choice: the dual land or the Mountain.
    select_card(&mut s, mountain);
    // Forest choice: the dual land is still eligible.
    select_card(&mut s, dual);
    settle(&mut s);
    assert!(!on_battlefield(&s, plains));
    assert!(!on_battlefield(&s, mountain));
    assert!(!on_battlefield(&s, dual));
    assert!(on_battlefield(&s, forest));
}

#[test]
fn sundering_titan_leaving_the_battlefield_also_destroys_lands() {
    let mut s = five_color_setup(&["Sundering Titan", "Fumigate"]);
    s.force_permanent_on_battlefield(0, "Sundering Titan");
    let island = s.force_permanent_on_battlefield(1, "Island");
    let island = card_of(&s, island);
    cast(&mut s, "Fumigate");
    settle(&mut s);
    assert!(!on_battlefield(&s, island));
}

/// Sword of Light and Shadow: connecting gains 3 life and returns a creature
/// card from the graveyard.
#[test]
fn sword_of_light_and_shadow_gains_life_and_returns_a_creature() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        play::settle,
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Sword of Light and Shadow", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let sword = s.force_permanent_on_battlefield(0, "Sword of Light and Shadow");
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    settle(&mut s);
    s.assert_life(0, 23);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, giant)),
        Some(ZoneType::Hand)
    );
}

fn sword_of_light_and_shadow_attack(extra: &[&str]) -> (Scenario, PermanentId) {
    use managym::state::game_object::Target;
    let mut names = vec!["Sword of Light and Shadow", "Gray Ogre"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let sword = s.force_permanent_on_battlefield(0, "Sword of Light and Shadow");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    (s, ogre)
}

/// Sword of Light and Shadow: with no creature card to target you still gain 3 life.
#[test]
fn sword_of_light_and_shadow_gains_life_with_no_graveyard_target() {
    let (mut s, ogre) = sword_of_light_and_shadow_attack(&[]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(0, 23);
}

/// Sword of Light and Shadow: if the only target is gone on resolution the
/// life gain is skipped too.
#[test]
fn sword_of_light_and_shadow_fizzles_when_its_target_leaves_the_graveyard() {
    use crate::support::game::{move_card, plant_in_graveyard};
    use managym::state::game_object::Target;
    let (mut s, ogre) = sword_of_light_and_shadow_attack(&["Hill Giant"]);
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    let object = now(&s, giant);
    move_card(&mut s, object, ZoneType::Exile);
    settle(&mut s);
    s.assert_life(0, 20);
}

/// Sword of Light and Shadow: one of your creatures that dies to the same combat
/// damage is a legal target for the trigger.
#[test]
fn sword_of_light_and_shadow_targets_a_creature_killed_by_the_same_combat_damage() {
    use managym::state::game_object::Target;
    let (mut s, ogre) = sword_of_light_and_shadow_attack(&["Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    let giant_card = card_of(&s, giant);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with_group(&mut s, &[ogre, giant]);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    let dead = now(&s, giant_card);
    assert!(s.choose_target(Target::GraveyardCard(dead)));
    settle(&mut s);
    s.assert_life(0, 23);
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Hand));
}

/// Sundering Titan chooses and destroys in one resolution: no player gets
/// priority, and no mana ability is offered, between the choices.
#[test]
fn sundering_titan_offers_no_actions_between_choosing_and_destroying_lands() {
    let mut s = five_color_setup(&["Sundering Titan"]);
    let mountain = s.force_permanent_on_battlefield(1, "Mountain");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    s.force_permanent_on_battlefield(1, "Mountain");
    s.force_permanent_on_battlefield(1, "Forest");
    let [mountain, forest] = [mountain, forest].map(|id| card_of(&s, id));
    cast(&mut s, "Sundering Titan");
    spend_colorless(&mut s);
    for _ in 0..6 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    assert!(
        s.action_space()
            .actions
            .iter()
            .all(|a| matches!(a, Action::SelectCard { .. })),
        "{:?}",
        s.action_space()
    );
    select_card(&mut s, mountain);
    assert!(
        on_battlefield(&s, forest),
        "the destruction waits for every choice"
    );
    assert!(
        s.action_space()
            .actions
            .iter()
            .all(|a| matches!(a, Action::SelectCard { .. })),
        "{:?}",
        s.action_space()
    );
    select_card(&mut s, forest);
    settle(&mut s);
    assert!(!on_battlefield(&s, mountain) && !on_battlefield(&s, forest));
}

#[test]
fn skullclamp_draws_when_deed_destroys_it_with_its_wearer() {
    use crate::support::play::pay_rest;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Skullclamp", "Pernicious Deed", "Gray Ogre", "Hill Giant"]);
    let clamp = s.force_permanent_on_battlefield(0, "Skullclamp");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    let dead = [clamp, ogre, deed].map(|p| card_of(&s, p));
    let hand = s.zone_size(0, ZoneType::Hand);

    activate(&mut s, clamp, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, deed, 0);
    choose_mode(&mut s, 3);
    pay_rest(&mut s);
    settle(&mut s);
    for card in dead {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

#[test]
fn sundering_titan_destroys_one_of_each_basic_across_both_players() {
    let mut s = five_color_setup(&["Sundering Titan"]);
    let pairs = ["Swamp", "Forest", "Island", "Mountain", "Plains"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            [0, 1].map(|_| {
                let land = s.force_permanent_on_battlefield(usize::from(i >= 3), name);
                card_of(&s, land)
            })
        })
        .collect::<Vec<_>>();
    cast(&mut s, "Sundering Titan");
    settle(&mut s);
    for pair in pairs {
        let zones = pair.map(|card| zone_of(&s, card));
        assert!(zones.contains(&Some(ZoneType::Graveyard)));
        assert!(zones.contains(&Some(ZoneType::Battlefield)));
    }
}
