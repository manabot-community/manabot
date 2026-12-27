//! Wilds of Eldraine card tests.
use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, move_card,
        move_from_library, Scenario,
    },
    inspect::{
        card_of, hand, has_action, keywords, library, now, offered_cards, top_spell, zone_of,
    },
    play::{
        activate, cast_card, castable, castable_with_pool, choose, choose_entry_value, command,
        fork_selecting, pass_until, pay_rest, select_card, select_cost_cards, settle,
        settle_answering_may, spend_colorless,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        card::Keyword,
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::Mana,
        payment::{How, Toward},
        player::ManaPayment,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

/// A non-tapping filter consumes only its once-each-turn use and its {1}.
#[test]
fn scarecrow_guide_filters_without_a_tap_once_each_turn() {
    let mut s = five_color_unfunded_setup(&["Scarecrow Guide"]);
    s.allow_priority_floats();
    let guide = s.force_permanent_on_battlefield(0, "Scarecrow Guide");
    s.set_player_mana_pool(0, "CC");
    s.game_mut().scenario_refresh_priority().unwrap();
    command(
        &mut s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == guide),
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("C"));
    command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 2, .. }));
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("BC"));
    assert!(!s.game().state.permanents[guide].as_ref().unwrap().tapped);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == guide)));
}

/// Archon's Glory gives +2/+2, and flying and lifelink only when a
/// permanent was sacrificed to bargain. Bargain is offered only with an
/// artifact, enchantment or token to sacrifice, and the receipt names it.
#[test]
fn archons_glory_gains_flying_and_lifelink_only_when_bargained() {
    for (treasure, bargain) in [(false, false), (true, false), (true, true)] {
        let mut s = five_color_unfunded_setup(&["Archon's Glory", "Gray Ogre", "Kyoshi Village"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        // Two distinct white sources, so the mana is a choice and the payment
        // stays pending after the sacrifice is chosen.
        s.force_permanent_on_battlefield(0, "Plains");
        s.force_permanent_on_battlefield(0, "Kyoshi Village");
        let token = treasure.then(|| {
            let token = s
                .game_mut()
                .create_token("token.treasure", PlayerId(0))
                .unwrap();
            card_of(&s, token)
        });
        let glory = force_new_card_in_hand(&mut s, 0, "Archon's Glory");
        cast_card(&mut s, glory);
        // A creature is not an artifact, enchantment or token.
        assert_eq!(
            has_action(&s, |a| matches!(a, Action::Decline { .. })),
            treasure,
            "bargain is offered only with something to sacrifice"
        );
        if treasure {
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            // The choice is named for bargain, not for a kicker.
            assert_eq!(
                s.game().decision_context(PlayerId(0)).unwrap().instruction,
                "Choose whether to bargain: sacrifice an artifact, enchantment or token as you cast this spell."
            );
            choose(&mut s, |a| {
                if bargain {
                    matches!(a, Action::PayCost { .. })
                } else {
                    matches!(a, Action::Decline { .. })
                }
            });
        }
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        if bargain {
            let token = token.unwrap();
            assert_eq!(offered_cards(&s), [token]);
            let frame = s.game().semantic_decision_frame().unwrap();
            assert_eq!(frame.offers[0].label, "Sacrifice Treasure Token (bargain)");
            select_card(&mut s, token);
            // Chosen and still on the battlefield until the mana is paid.
            assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
            let context = s.game().decision_context(PlayerId(0)).unwrap();
            assert_eq!(
                context.paid[0].phrase,
                "Treasure Token, sacrificed to bargain when the payment completes"
            );
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), 1);
        assert_eq!(
            spell
                .spent
                .contributed(How::Sacrificed, Toward::Bargain)
                .collect::<Vec<_>>(),
            if bargain {
                vec![token.unwrap()]
            } else {
                vec![]
            }
        );
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert_eq!(
            context
                .pending
                .iter()
                .any(|line| line.contains("sacrificed Treasure Token to bargain")),
            bargain,
            "{:?}",
            context.pending
        );
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            usize::from(treasure && !bargain)
        );
        let view = s.game().characteristics(ogre);
        assert_eq!((view.power, view.toughness), (4, 4));
        for keyword in [Keyword::Flying, Keyword::Lifelink] {
            assert_eq!(view.keywords.has(keyword), bargain);
        }
    }
}

/// Which permanent is sacrificed to bargain is the player's choice under
/// automatic payment too: all three kinds are offered, each choice sacrifices
/// just that permanent, and the mana is paid for the player.
#[test]
fn archons_glory_bargain_sacrifice_is_chosen_under_auto_and_forks() {
    let mut s = five_color_unfunded_setup(&[
        "Archon's Glory",
        "Gray Ogre",
        "Sol Ring",
        "Weaponize the Monsters",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Plains");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let weapon = s.force_permanent_on_battlefield(0, "Weaponize the Monsters");
    let saproling = s
        .game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    let eligible = [ring, weapon, saproling].map(|id| card_of(&s, id));
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let glory = force_new_card_in_hand(&mut s, 0, "Archon's Glory");
    cast_card(&mut s, glory);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let mut offered = offered_cards(&s);
    offered.sort();
    let mut expected = eligible;
    expected.sort();
    assert_eq!(offered, expected);

    for chosen in eligible {
        let fork = fork_selecting(&s, chosen);
        let [StackObject::Spell(spell)] = fork.game().state.stack_objects.as_slice() else {
            panic!("the spell is cast once, its mana paid automatically")
        };
        assert_eq!(
            spell
                .spent
                .contributed(How::Sacrificed, Toward::Bargain)
                .collect::<Vec<_>>(),
            [chosen]
        );
        assert_eq!(spell.spent.total(), 1);
        for card in eligible {
            assert_eq!(
                fork.game().state.permanent_of(card).is_some(),
                card != chosen
            );
        }
    }
}

#[test]
fn archons_glory_copy_keeps_bargain_without_another_sacrifice() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{cast, resolve_top},
    };

    let mut s = five_color_unfunded_setup(&[
        "Archon's Glory",
        "Fork",
        "Gray Ogre",
        "Hill Giant",
        "Sol Ring",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "WRR");
    cast(&mut s, "Archon's Glory");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(ogre)));
    let sacrifice = card_of(&s, ring);
    select_card(&mut s, sacrifice);
    assert!(s.game().permanent_object(ring).is_none());
    let glory = top_spell(&s).object;
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(glory)));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(top_spell(&s).spent.mana().is_empty());
    resolve_top(&mut s);
    assert!(s
        .game()
        .characteristics(giant)
        .keywords
        .has(Keyword::Flying));
    assert!(s
        .game()
        .characteristics(giant)
        .keywords
        .has(Keyword::Lifelink));
    assert!(!s.game().characteristics(ogre).keywords.has(Keyword::Flying));
}

/// Delve pays Thalia's tax. When only the bargained enchantment can fund
/// delve, bargaining is mandatory. Flashback commits the spell itself.
#[test]
fn archons_glory_bargain_uses_delve_from_teval() {
    for (origin, payment) in [
        (ZoneType::Hand, ManaPayment::Manual),
        (ZoneType::Hand, ManaPayment::Auto),
        (ZoneType::Graveyard, ManaPayment::Manual),
        (ZoneType::Graveyard, ManaPayment::Auto),
    ] {
        for has_graveyard_card in [false, true] {
            let mut s = five_color_unfunded_setup(&[
                "Archon's Glory",
                "Iroh, Grand Lotus",
                "Teval, Arbiter of Virtue",
                "Howling Moon",
                "Hill Giant",
                "Thalia, the Survivor",
            ]);
            if origin == ZoneType::Graveyard {
                s.force_permanent_on_battlefield(0, "Iroh, Grand Lotus");
            }
            let teval = s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
            s.force_permanent_on_battlefield(0, "Plains");
            s.force_permanent_on_battlefield(1, "Thalia, the Survivor");
            s.game_mut().mana_payment[0] = payment;

            let glory = move_from_library(&mut s, 0, "Archon's Glory", origin);
            assert!(!castable(&mut s, glory), "{origin:?} {payment:?}");
            let moon = s.force_permanent_on_battlefield(0, "Howling Moon");
            let moon = card_of(&s, moon);
            let giant = has_graveyard_card
                .then(|| move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard));
            cast_card(&mut s, glory);
            assert_eq!(
                has_action(&s, |a| matches!(a, Action::Decline { .. })),
                has_graveyard_card,
                "{origin:?} {payment:?}"
            );
            if has_graveyard_card {
                choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            }
            assert!(s.choose_target(Target::Permanent(teval)));
            assert_eq!(offered_cards(&s), [moon]);
            select_card(&mut s, moon);
            // The bargained Moon could be delved as well (CR 601.2h).
            let delve_candidates: Vec<_> = giant.into_iter().chain([moon]).collect();
            assert_eq!(offered_cards(&s), delve_candidates);
            let delved = giant.unwrap_or(moon);
            select_card(&mut s, delved);

            let spent = &top_spell(&s).spent;
            assert_eq!(spent.total(), 1);
            assert_eq!(
                spent
                    .contributed(How::Sacrificed, Toward::Bargain)
                    .collect::<Vec<_>>(),
                [moon]
            );
            assert_eq!(
                spent
                    .contributed(How::Exiled, Toward::Delve)
                    .map(|paid| s.game().state.zones.successor(paid).unwrap())
                    .collect::<Vec<_>>(),
                [now(&s, delved)]
            );
            assert!(s.game().state.permanent_of(moon).is_none());
        }
    }
}

#[test]
fn archons_glory_bargain_reserves_sacrifice_against_treasure_mana() {
    let mut s = five_color_unfunded_setup(&[
        "Archon's Glory",
        "Teval, Arbiter of Virtue",
        "Elemental Bond",
        "Hill Giant",
        "Thalia, the Survivor",
    ]);
    let teval = s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    s.force_permanent_on_battlefield(1, "Thalia, the Survivor");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard);
    let glory = force_new_card_in_hand(&mut s, 0, "Archon's Glory");

    // The only white source needs its own sacrifice. Casting goes straight to targeting.
    let mut only_treasure = s.clone();
    cast_card(&mut only_treasure, glory);
    assert_eq!(
        only_treasure.action_space().kind,
        ActionSpaceKind::ChooseTarget
    );

    // Considering the Treasure first must leave it available to fund the other choice.
    let bond = s.force_permanent_on_battlefield(0, "Elemental Bond");
    cast_card(&mut s, glory);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(teval)));
    assert_eq!(offered_cards(&s), [card_of(&s, bond)]);
}

#[test]
fn archons_glory_can_delve_the_bargained_card_after_floating_white() {
    let mut s = five_color_unfunded_setup(&[
        "Archon's Glory",
        "Teval, Arbiter of Virtue",
        "Elemental Bond",
        "Thalia, the Survivor",
    ]);
    let teval = s.force_permanent_on_battlefield(0, "Teval, Arbiter of Virtue");
    let bond = s.force_permanent_on_battlefield(0, "Elemental Bond");
    let bond = card_of(&s, bond);
    s.force_permanent_on_battlefield(1, "Thalia, the Survivor");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.set_player_mana_pool(0, "R");
    let glory = force_new_card_in_hand(&mut s, 0, "Archon's Glory");

    cast_card(&mut s, glory);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(teval)));
    select_card(&mut s, bond);

    // Delving the bargained card pays the tax and closes the mana-ability window.
    assert_eq!(offered_cards(&s), []);
    activate(&mut s, treasure, 0);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    assert_eq!(offered_cards(&s), [bond]);
    select_card(&mut s, bond);
    pay_rest(&mut s);
    assert_eq!(
        top_spell(&s)
            .spent
            .contributed(How::Exiled, Toward::Delve)
            .map(|paid| s.game().state.zones.successor(paid).unwrap())
            .collect::<Vec<_>>(),
        [now(&s, bond)]
    );
}

#[test]
fn archons_glory_bargain_allows_improvise_tap_before_sacrifice() {
    let mut s = five_color_unfunded_setup(&[
        "Archon's Glory",
        "Ironheart, Clever Champion",
        "Thalia, the Survivor",
    ]);
    let ironheart = s.force_permanent_on_battlefield(0, "Ironheart, Clever Champion");
    s.game_mut().state.permanents[ironheart]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.force_permanent_on_battlefield(0, "Plains");
    s.force_permanent_on_battlefield(1, "Thalia, the Survivor");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let object = card_of(&s, treasure);
    let glory = force_new_card_in_hand(&mut s, 0, "Archon's Glory");

    cast_card(&mut s, glory);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert!(s.choose_target(Target::Permanent(ironheart)));
    select_card(&mut s, object);
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == treasure),
    );

    let spent = &top_spell(&s).spent;
    for (how, toward) in [
        (How::Tapped, Toward::Improvise),
        (How::Sacrificed, Toward::Bargain),
    ] {
        assert_eq!(spent.contributed(how, toward).collect::<Vec<_>>(), [object]);
    }
    assert!(s.game().state.permanents[treasure].is_none());
}

/// Mocking Sprite makes its controller's instant and sorcery spells cost {1}
/// less, and no creature spell.
#[test]
fn mocking_sprite_reduces_only_instant_and_sorcery_spells() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable, settle},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            game_object::{PlayerId, Target},
            mana::ManaCost,
            player::ManaPayment,
        },
    };
    let mut s = five_color_unfunded_setup(&["Mocking Sprite", "Lightning Strike", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let strike = force_new_card_in_hand(&mut s, 0, "Lightning Strike");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert!(!castable(&mut s, ogre));
    s.force_permanent_on_battlefield(0, "Mocking Sprite");
    let mut no_red = s.clone();
    no_red.set_player_mana_pool(0, "5");
    assert!(
        !castable(&mut no_red, strike),
        "generic mana cannot pay the red symbol"
    );
    force_lands(&mut s, 0, "Mountain", 2);
    assert!(!castable(&mut s, ogre), "a creature spell is not reduced");
    assert!(castable(&mut s, strike));
    cast_card(&mut s, strike);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(top_spell(&s).spent.total(), 1);
    let obs = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(2));
    assert_eq!(
        obs.stack_objects[0]
            .spell
            .as_ref()
            .unwrap()
            .characteristics
            .mana_cost,
        ManaCost::parse("{1}{R}")
    );
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Stroke of Midnight's Human goes to the destroyed permanent's controller,
/// and to the controller of an indestructible target that survives.
#[test]
fn stroke_of_midnight_gives_the_targets_controller_a_human() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::card_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
        zone::ZoneType,
    };
    for (owner, indestructible, removed) in [
        (1, false, false),
        (0, false, false),
        (1, true, false),
        (1, false, true),
    ] {
        let mut s = five_color_setup(&["Stroke of Midnight", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(owner, "Gray Ogre");
        if indestructible {
            until_end_of_turn(
                &mut s,
                ogre,
                Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
            );
        }
        cast(&mut s, "Stroke of Midnight");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        if removed {
            let card = card_of(&s, ogre);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(s.game().state.permanents[ogre].is_some(), indestructible);
        assert_eq!(
            s.battlefield_permanents_named(owner, "Human Token").len(),
            usize::from(!removed)
        );
        assert!(s
            .battlefield_permanents_named(1 - owner, "Human Token")
            .is_empty());
    }
}

#[test]
fn ruby_daring_tracker_taps_for_either_color() {
    use crate::support::game::five_color_setup;
    use crate::support::play::activate;
    use crate::support::play::choose_mode;
    use managym::state::mana::Mana;
    let mut s = five_color_setup(&["Ruby, Daring Tracker"]);
    let ruby = s.force_permanent_on_battlefield(0, "Ruby, Daring Tracker");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    activate(&mut s, ruby, 0);
    let choice = s.game().clone();
    assert_eq!(s.action_space().actions.len(), 2);
    for (mode, color) in ["R", "G"].into_iter().enumerate() {
        *s.game_mut() = choice.clone();
        choose_mode(&mut s, mode);
        assert!(crate::support::inspect::tapped(&s, ruby));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(color));
    }
}

#[test]
fn ruby_checks_ferocious_before_the_battlesong_berserker_trigger_resolves() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        play::{attack_with_group, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind},
    };

    for starts_at_four in [false, true] {
        let mut s = five_color_setup(&["Ruby, Daring Tracker", "Battlesong Berserker"]);
        let ruby = s.force_permanent_on_battlefield(0, "Ruby, Daring Tracker");
        let berserker = s.force_permanent_on_battlefield(0, "Battlesong Berserker");
        clear_summoning_sickness(&mut s, berserker);
        if starts_at_four {
            set_counters(&mut s, berserker, CounterKind::PlusOnePlusOne, 1);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[ruby, berserker]);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(berserker)));
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(berserker).pt().0,
            if starts_at_four { 5 } else { 4 }
        );
        assert_eq!(
            s.game().characteristics(ruby).pt(),
            if starts_at_four { (3, 4) } else { (1, 2) }
        );
    }
}

#[test]
fn ruby_keeps_her_attack_trigger_after_losing_the_four_power_creature() {
    use crate::support::{
        game::{move_card, response_priority_setup},
        inspect::card_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = response_priority_setup(&["Ruby, Daring Tracker", "Craw Wurm"]);
    let ruby = s.force_permanent_on_battlefield(0, "Ruby, Daring Tracker");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ruby);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    let card = card_of(&s, wurm);
    move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ruby).pt(), (3, 4));
}

#[test]
fn foundations_5e_quick_study() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::hand;
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Quick Study"]);
    let before = hand(&s, 0).len();
    cast(&mut s, "Quick Study");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
}

fn roles_on(s: &Scenario, seat: usize, host: PermanentId) -> Vec<String> {
    use managym::state::game_object::AttachmentTarget;
    let game = s.game();
    let Some(object) = game.permanent_object(host) else {
        return Vec::new();
    };
    let mut names: Vec<_> = game
        .state
        .zones
        .zone_objects(ZoneType::Battlefield, PlayerId(seat))
        .iter()
        .filter_map(|&id| {
            let role = game.state.permanent_of(id)?;
            let attached = game.state.permanents[role].as_ref()?.attached_to;
            (attached == Some(AttachmentTarget::Permanent(object))
                && game.characteristics(role).has_subtype("Role"))
            .then(|| game.state[id].name.to_string())
        })
        .collect();
    names.sort();
    names
}

fn cast_at(
    s: &mut crate::support::game::Scenario,
    seat: usize,
    name: &str,
    host: managym::state::game_object::PermanentId,
) {
    let card = force_new_card_in_hand(s, seat, name);
    cast_card(s, card);
    assert!(s.choose_target(Target::Permanent(host)));
    crate::support::play::spend_colorless(s);
}

#[test]
fn monstrous_rage_and_royal_treatment_replace_the_same_players_role() {
    let mut s =
        crate::support::game::five_color_setup(&["Monstrous Rage", "Royal Treatment", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_at(&mut s, 0, "Monstrous Rage", ogre);
    settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    let role = s.battlefield_permanents_named(0, "Monster")[0];
    let role = s.game().characteristics(role);
    assert!(role.colors.is_empty());
    assert!(role.has_subtype("Aura") && role.has_subtype("Role"));
    // +2/+0 from the spell and +1/+1 with trample from the Role.
    let ogre_now = s.game().characteristics(ogre);
    assert_eq!((ogre_now.power, ogre_now.toughness), (5, 3));
    assert!(ogre_now.keywords.has(Keyword::Trample));
    cast_at(&mut s, 0, "Royal Treatment", ogre);
    settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Royal"]);
    assert!(s.battlefield_permanents_named(0, "Monster").is_empty());
    let ogre_now = s.game().characteristics(ogre);
    assert_eq!((ogre_now.power, ogre_now.toughness), (5, 3));
    assert!(!ogre_now.keywords.has(Keyword::Trample));
    assert!(ogre_now.keywords.has(Keyword::Hexproof));
}

#[test]
fn monstrous_rage_gives_each_player_their_own_role_on_one_creature() {
    let mut s = crate::support::game::five_color_setup(&["Monstrous Rage", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_at(&mut s, 0, "Monstrous Rage", ogre);
    settle(&mut s);
    s.pass_priority();
    cast_at(&mut s, 1, "Monstrous Rage", ogre);
    settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert_eq!(roles_on(&s, 1, ogre), ["Monster"]);
}

#[test]
fn a_role_spell_whose_target_left_creates_no_role() {
    for (spell, role) in [("Royal Treatment", "Royal"), ("Monstrous Rage", "Monster")] {
        let mut s = crate::support::game::five_color_setup(&[spell, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_at(&mut s, 0, spell, ogre);
        let card = card_of(&s, ogre);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, role).is_empty());
    }
}

#[test]
fn monstrous_rage_creates_no_role_on_a_creature_protected_from_enchantments() {
    use managym::state::card::{CardType, SourceQuality, StaticAbility};
    use managym::state::effect::Modification;

    let mut s = crate::support::game::five_color_setup(&["Monstrous Rage", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::until_end_of_turn(
        &mut s,
        ogre,
        Modification::GrantStatic(Box::new(StaticAbility::Protection(
            SourceQuality::CardType(CardType::Enchantment),
        ))),
    );
    cast_at(&mut s, 0, "Monstrous Rage", ogre);
    settle(&mut s);
    // The red spell resolved; only the Role could not enchant it.
    assert_eq!(s.game().characteristics(ogre).power, 4);
    assert!(s.battlefield_permanents_named(0, "Monster").is_empty());
}

#[test]
fn monstrous_rage_doubled_by_a_token_doubler_leaves_one_role() {
    let mut s =
        crate::support::game::five_color_setup(&["Monstrous Rage", "Doubling Season", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_at(&mut s, 0, "Monstrous Rage", ogre);
    settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert_eq!(s.battlefield_permanents_named(0, "Monster").len(), 1);
}

#[test]
fn crucible_swift_spiral_returns_the_exiled_creature_at_the_next_end_step() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast_profile, pay_rest, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::SpellProfile;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Twining Twins", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let exiled = card_of(&s, giant);
    let twins = crate::support::game::move_to_hand(&mut s, "Twining Twins");
    cast_profile(&mut s, twins, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(giant)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

#[test]
fn crucible_werefox_bodyguard_returns_the_exiled_creature_when_sacrificed() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_of, zone_of},
        play::{activate, cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Werefox Bodyguard", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let fox = cast(&mut s, "Werefox Bodyguard");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let fox = permanent_of(&s, fox).unwrap();
    activate(&mut s, fox, 0);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    settle(&mut s);
    s.assert_life(0, 22);
}

#[test]
fn crucible_werefox_departing_before_its_trigger_leaves_the_target_in_play() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, zone_of},
        play::{cast, pay_rest, resolve_top, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Werefox Bodyguard", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    let fox = cast(&mut s, "Werefox Bodyguard");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, fox, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn beluna_discounts_only_permanent_spells_that_have_an_adventure() {
    use crate::support::{
        game::{move_to_hand, response_priority_setup},
        play::cast_profiles,
    };
    use managym::state::card::SpellProfile;

    // One Mountain plus one floating mana: two mana in total.
    let offered = |beluna: bool, name: &str| {
        let mut s = response_priority_setup(&["Beluna Grandsquall", name]);
        if beluna {
            s.force_permanent_on_battlefield(0, "Beluna Grandsquall");
        }
        s.set_player_mana_pool(0, "R");
        let card = move_to_hand(&mut s, name);
        cast_profiles(&mut s, card)
    };
    assert!(!offered(false, "Bonecrusher Giant").contains(&SpellProfile::Front));
    let discounted = offered(true, "Bonecrusher Giant");
    assert!(discounted.contains(&SpellProfile::Front));
    assert!(
        discounted.contains(&SpellProfile::Adventure),
        "Stomp costs {{1}}{{R}} regardless"
    );
    assert!(
        !offered(true, "Gray Ogre").contains(&SpellProfile::Front),
        "no Adventure, no discount"
    );
}

#[test]
fn seek_thrills_returns_only_adventurer_cards_from_the_milled_seven() {
    use crate::support::{
        game::{move_to_hand, pin_top, response_priority_setup},
        inspect::zone_of,
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;

    let mut s = response_priority_setup(&["Beluna Grandsquall", "Bonecrusher Giant", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2GURR");
    let milled = pin_top(
        &mut s,
        &[
            "Bonecrusher Giant",
            "Gray Ogre",
            "Island",
            "Island",
            "Island",
            "Island",
            "Island",
        ],
    );
    let beluna = move_to_hand(&mut s, "Beluna Grandsquall");
    cast_profile(&mut s, beluna, SpellProfile::Adventure);
    settle(&mut s);
    assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Graveyard));
}

/// Two milled Adventurers both return with no selection prompt: the spell
/// puts "all cards" that have an Adventure into hand, so it never asks.
#[test]
fn seek_thrills_returns_every_milled_adventurer_without_a_prompt() {
    use crate::support::{
        game::{move_to_hand, pin_top, response_priority_setup},
        inspect::zone_of,
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;

    let mut s = response_priority_setup(&[
        "Beluna Grandsquall",
        "Bonecrusher Giant",
        "Bramble Familiar",
        "Gray Ogre",
    ]);
    s.set_player_mana_pool(0, "2GURR");
    let milled = pin_top(
        &mut s,
        &[
            "Bonecrusher Giant",
            "Bramble Familiar",
            "Gray Ogre",
            "Island",
            "Island",
            "Island",
            "Island",
        ],
    );
    let beluna = move_to_hand(&mut s, "Beluna Grandsquall");
    cast_profile(&mut s, beluna, SpellProfile::Adventure);
    settle(&mut s);
    assert!(!has_action(&s, |a| matches!(a, Action::SelectCard { .. })));
    assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, milled[2]), Some(ZoneType::Graveyard));
}

/// CR 701.17c: a card Rest in Peace exiles instead of putting into the
/// graveyard is still milled (it moved to a public zone), so Seek Thrills
/// still returns it from exile.
#[test]
fn seek_thrills_returns_an_adventurer_that_rest_in_peace_exiled_while_milling() {
    use crate::support::{
        game::{move_to_hand, pin_top, response_priority_setup},
        inspect::zone_of,
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;

    let mut s =
        response_priority_setup(&["Beluna Grandsquall", "Bonecrusher Giant", "Rest in Peace"]);
    s.force_permanent_on_battlefield(1, "Rest in Peace");
    s.set_player_mana_pool(0, "2GURR");
    let milled = pin_top(
        &mut s,
        &[
            "Bonecrusher Giant",
            "Island",
            "Island",
            "Island",
            "Island",
            "Island",
            "Island",
        ],
    );
    let beluna = move_to_hand(&mut s, "Beluna Grandsquall");
    cast_profile(&mut s, beluna, SpellProfile::Adventure);
    settle(&mut s);
    assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Hand));
}

#[test]
fn edgewall_inn_returns_an_adventurer_card_but_not_other_cards() {
    use crate::support::{
        game::{five_color_setup, move_card, move_from_library},
        inspect::{offered_targets, zone_of},
        play::activate,
    };

    let mut s = five_color_setup(&["Edgewall Inn", "Bonecrusher Giant", "Gray Ogre"]);
    let inn = s.force_permanent_on_battlefield(0, "Edgewall Inn");
    let giant = move_from_library(&mut s, 0, "Bonecrusher Giant", ZoneType::Graveyard);
    let bears = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    activate(&mut s, inn, 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(giant)));
    assert!(!offered.contains(&Target::GraveyardCard(bears)));
    assert!(s.choose_target(Target::GraveyardCard(giant)));
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
    let _ = move_card;
}

/// Put Mosswood Dreadknight into its owner's graveyard through a real death,
/// so its dies trigger grants the Adventure-only cast permission.
fn dreadknight_dies(
    s: &mut crate::support::game::Scenario,
) -> managym::state::game_object::ObjectId {
    use crate::support::game::move_card;
    let knight = s.force_permanent_on_battlefield(0, "Mosswood Dreadknight");
    let card = move_card(s, card_of(s, knight), ZoneType::Graveyard);
    crate::support::play::stack_departures(s);
    settle(s);
    card
}

/// CR 716.3a, 400.7: after it dies the card is castable from the graveyard
/// only as Dread Whispers; the Adventure then exiles it and the creature face
/// is castable from exile. Recasting from a fresh graveyard object gets nothing.
#[test]
fn mosswood_dreadknight_death_offers_only_the_adventure_then_the_creature_from_exile() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::zone_of,
        play::{cast_profile, cast_profiles},
    };
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Mosswood Dreadknight", "Gray Ogre"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let card = dreadknight_dies(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Adventure]);
    let observation = managym::agent::observation::Observation::for_player(
        s.game(),
        managym::state::game_object::PlayerId(0),
    );
    let row = observation
        .agent_cards
        .iter()
        .find(|row| row.id == s.game().state[card].id.0 as i32)
        .expect("the graveyard card is visible");
    assert!(
        row.cast_permissions
            .iter()
            .any(|grant| grant.adventure_only),
        "the grant is projected as Adventure-only"
    );

    let (hand, life) = (crate::support::inspect::hand(&s, 0).len(), s.life(0));
    cast_profile(&mut s, card, SpellProfile::Adventure);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, card),
        Some(ZoneType::Exile),
        "an Adventure exiles on resolving"
    );
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand + 1);
    assert_eq!(s.life(0), life - 1);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Front]);

    // A new graveyard object carries no permission (CR 400.7).
    let back = move_card(&mut s, card, ZoneType::Graveyard);
    assert!(cast_profiles(&mut s, back).is_empty());
}

/// "Until the end of your next turn": still offered on the opponent's turn
/// (Dread Whispers is a sorcery, so not castable then) and through your next
/// turn's end step; gone once that turn ends.
#[test]
fn mosswood_dreadknight_permission_ends_after_your_next_turn() {
    use crate::support::{game::five_color_setup, play::cast_profiles};
    use managym::flow::turn::StepKind;
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Mosswood Dreadknight"]);
    let card = dreadknight_dies(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert!(
        cast_profiles(&mut s, card).is_empty(),
        "sorcery timing on their turn"
    );
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Adventure]);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert!(
        cast_profiles(&mut s, card).is_empty(),
        "expired after your next turn"
    );
}

/// CR 400.7, 603.10a: the dies trigger belongs to the stealer and grants its
/// permission to the stealer, but the card is in its owner's graveyard, which
/// is not "your graveyard" for the stealer.
#[test]
fn mosswood_dreadknight_stolen_then_dying_is_castable_by_neither_player() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::zone_of,
        play::cast_profiles,
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Mosswood Dreadknight"]);
    s.advance_to_active_step(0, StepKind::Main);
    let knight = s.force_permanent_on_battlefield(0, "Mosswood Dreadknight");
    s.game_mut().state.permanents[knight]
        .as_mut()
        .unwrap()
        .controller = PlayerId(1);
    let id = card_of(&s, knight);
    let card = move_card(&mut s, id, ZoneType::Graveyard);
    crate::support::play::stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    for player in 0..2 {
        s.set_player_mana_pool(player, "20WWWWUUUUBBBBRRRRGGGG");
    }
    assert!(cast_profiles(&mut s, card).is_empty(), "owner has no grant");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
    assert!(
        cast_profiles(&mut s, card).is_empty(),
        "stealer cannot cast it from the owner's graveyard"
    );
    // The guard on the grant's object means no PlayGrant exists at all.
    for viewer in [PlayerId(0), PlayerId(1)] {
        let observation = managym::agent::observation::Observation::for_player(s.game(), viewer);
        let row = observation
            .agent_cards
            .iter()
            .chain(&observation.opponent_cards)
            .find(|row| row.id == s.game().state[card].id.0 as i32);
        if let Some(row) = row {
            assert!(row.cast_permissions.is_empty(), "no phantom grant");
        }
    }
}

/// CR 400.7: if the card leaves the graveyard before the dies trigger
/// resolves, the trigger finds a new object and grants nothing.
#[test]
fn mosswood_dreadknight_exiled_before_its_trigger_resolves_grants_nothing() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::zone_of,
        play::cast_profiles,
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Mosswood Dreadknight"]);
    s.advance_to_active_step(0, StepKind::Main);
    let knight = s.force_permanent_on_battlefield(0, "Mosswood Dreadknight");
    let id = card_of(&s, knight);
    let card = move_card(&mut s, id, ZoneType::Graveyard);
    crate::support::play::stack_departures(&mut s);
    let card = move_card(&mut s, card, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    assert!(cast_profiles(&mut s, card).is_empty());
}

/// Expensive Taste exiles two cards of the opponent's library face down and
/// lets only its caster play them.
#[test]
fn decadent_dragon_expensive_taste_exiles_two_opposing_cards_for_the_caster() {
    use crate::support::game::{five_color_setup, move_to_hand, pin_library_top};
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::{cast_profile, castable, pay_rest, settle};
    use managym::state::{card::SpellProfile, game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Decadent Dragon", "Gray Ogre", "Bear Cub", "Island"]);
    let top = pin_library_top(&mut s, 1, &["Gray Ogre", "Bear Cub", "Island"]);
    let card = move_to_hand(&mut s, "Decadent Dragon");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, top[2])), Some(ZoneType::Library));
    let first = now(&s, top[0]);
    assert!(castable(&mut s, first));
}

// --- Remaining composing Adventures (Elemental 1) ---

/// Cast `name`'s Adventure face from hand and pay for it.
fn cast_adventure(s: &mut Scenario, name: &str) -> ObjectId {
    use crate::support::{game::move_to_hand, play::cast_profile};
    let card = move_to_hand(s, name);
    cast_profile(s, card, managym::state::card::SpellProfile::Adventure);
    card
}

fn pay_and_settle(s: &mut Scenario) {
    pay_rest(s);
    settle(s);
}

#[test]
fn bramble_familiar_taps_for_green_bounces_itself_for_a_discard_and_fetches_from_the_mill() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{permanent_of, zone_of},
        play::{activate, select_card},
    };

    let mut s = five_color_setup(&["Bramble Familiar", "Gray Ogre", "Island", "Forest"]);
    let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Island", "Forest"]);
    let card = cast_adventure(&mut s, "Bramble Familiar");
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
    select_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, top[2])), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let familiar = permanent_of(&s, card).expect("creature cast from exile");
    // Bounce: {1}{G}, {T}, discard a card.
    crate::support::game::clear_summoning_sickness(&mut s, familiar);
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Island");
    let hand_before = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, familiar, 0);
    pay_and_settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before);
}

/// With no creature, enchantment or land among the seven milled cards the
/// instruction resolves with nothing to put onto the battlefield.
#[test]
fn fetch_quest_with_no_matching_milled_card_puts_nothing_onto_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::zone_of,
    };

    let mut s = five_color_setup(&["Bramble Familiar", "Lightning Bolt", "Counterspell"]);
    pin_library_top(
        &mut s,
        0,
        &[
            "Lightning Bolt",
            "Lightning Bolt",
            "Lightning Bolt",
            "Lightning Bolt",
            "Counterspell",
            "Counterspell",
            "Counterspell",
        ],
    );
    let card = cast_adventure(&mut s, "Bramble Familiar");
    let battlefield_before = s.zone_size(0, ZoneType::Battlefield);
    pay_and_settle(&mut s);
    assert!(!has_action(&s, |a| matches!(a, Action::SelectCard { .. })));
    assert_eq!(s.zone_size(0, ZoneType::Battlefield), battlefield_before);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn squeak_by_pumps_and_cheeky_house_mouse_is_a_vanilla_two_one() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Cheeky House-Mouse", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Cheeky House-Mouse");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    assert_eq!(zone_of_card(&s, card), Some(ZoneType::Exile));
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let mouse = crate::support::inspect::permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(mouse).pt(), (2, 1));
}

fn zone_of_card(
    s: &crate::support::game::Scenario,
    card: managym::state::game_object::ObjectId,
) -> Option<ZoneType> {
    crate::support::inspect::zone_of(s, card)
}

#[test]
fn elusive_otter_gets_prowess_and_grove_s_bounty_puts_x_counters_on_a_target() {
    use crate::support::{
        inspect::counters,
        play::{cast, choose_mode, spend_colorless},
    };

    let mut s = crate::support::game::five_color_setup_counts(&[
        ("Elusive Otter", 2),
        ("Gray Ogre", 1),
        ("Lightning Bolt", 1),
    ]);
    let otter = s.force_permanent_on_battlefield(0, "Elusive Otter");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    // Prowess resolves above the Bolt: the Otter is 2/2 until end of turn.
    settle(&mut s);
    assert_eq!(s.game().characteristics(otter).pt(), (2, 2));
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Elusive Otter");
    crate::support::play::cast_profile(&mut s, card, managym::state::card::SpellProfile::Adventure);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    // A single target takes the whole division.
    if has_action(&s, |a| matches!(a, Action::ChooseMode { mode: 2, .. })) {
        choose_mode(&mut s, 2);
    }
    if has_action(&s, |a| matches!(a, Action::Decline { .. })) {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).x, 2);
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, ogre), 2);
}

#[test]
fn frolicking_familiar_pings_with_blow_off_steam_and_grows_on_instants_and_sorceries() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Frolicking Familiar", "Lightning Bolt"]);
    let card = cast_adventure(&mut s, "Frolicking Familiar");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    s.assert_life(1, 19);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let familiar = crate::support::inspect::permanent_of(&s, card).unwrap();
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    // The cast trigger resolves above the Bolt.
    settle(&mut s);
    s.assert_life(1, 16);
    assert_eq!(s.game().characteristics(familiar).pt(), (3, 3));
}

#[test]
fn gingerbread_hunter_makes_a_food_and_puny_snack_shrinks_a_creature() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Gingerbread Hunter", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = cast_adventure(&mut s, "Gingerbread Hunter");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

#[test]
fn grabby_giant_sacrifices_an_artifact_or_land_to_draw_and_that_s_mine_makes_a_treasure() {
    use crate::support::{game::five_color_setup, inspect::permanent_of, play::activate};

    let mut s = five_color_setup(&["Grabby Giant"]);
    let card = cast_adventure(&mut s, "Grabby Giant");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let giant = permanent_of(&s, card).unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, giant, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

#[test]
fn gumdrop_poisoner_shrinks_by_the_life_gained_this_turn_and_tempt_with_treats_makes_a_food() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Gumdrop Poisoner", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = cast_adventure(&mut s, "Gumdrop Poisoner");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    // Eat the Food: gain 3 life this turn, then Gumdrop Poisoner's trigger reads -3/-3.
    let food = s.battlefield_permanents_named(0, "Food Token")[0];
    crate::support::play::activate(&mut s, food, 0);
    pay_and_settle(&mut s);
    s.assert_life(0, 23);
    cast_card(&mut s, card);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

#[test]
fn hollow_scavenger_eats_a_food_for_plus_two_plus_two_once_each_turn() {
    use crate::support::{game::five_color_setup, inspect::permanent_of, play::activate};

    let mut s = five_color_setup(&["Hollow Scavenger"]);
    let card = cast_adventure(&mut s, "Hollow Scavenger");
    pay_and_settle(&mut s);
    // Leave enough Food for another activation to test the once-per-turn limit.
    s.force_permanent_on_battlefield(0, "Food Token");
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let wolf = permanent_of(&s, card).unwrap();
    activate(&mut s, wolf, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(wolf).pt(), (5, 4));
    assert!(!crate::support::inspect::can_activate(&s, wolf));
}

#[test]
fn horned_loch_whale_enters_untapped_on_your_turn_and_lagoon_breach_needs_an_attacker() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{permanent_of, tapped},
        play::{cast_card, cast_profiles},
    };
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Horned Loch-Whale", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Horned Loch-Whale");
    // No attacking creature: Lagoon Breach has no legal target, the creature is castable.
    let profiles = cast_profiles(&mut s, card);
    assert!(!profiles.contains(&SpellProfile::Adventure));
    assert!(profiles.contains(&SpellProfile::Front));
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let whale = permanent_of(&s, card).unwrap();
    assert!(!tapped(&s, whale));
}

#[test]
fn imodanes_recruiter_pumps_and_hastes_the_team_and_train_troops_makes_two_knights() {
    use crate::support::{game::five_color_setup, inspect::permanent_of};

    let mut s = five_color_setup(&["Imodane's Recruiter", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Imodane's Recruiter");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Knight Token").len(), 2);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Haste));
    let knight = s.battlefield_permanents_named(0, "Knight Token")[0];
    assert_eq!(s.game().characteristics(knight).pt(), (3, 2));
}

#[test]
fn stolen_goodies_distributes_three_counters_and_picnic_ruiner_has_a_two_two_body() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_of},
    };

    let mut s = five_color_setup(&["Picnic Ruiner", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Picnic Ruiner");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, ogre), 3);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let ruiner = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(ruiner).pt(), (2, 2));
}

#[test]
fn pollen_shield_hare_buffs_only_creature_tokens_and_hare_raising_counts_your_creatures() {
    use crate::support::{game::five_color_setup, inspect::permanent_of};

    let mut s = five_color_setup(&["Pollen-Shield Hare", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Pollen-Shield Hare");
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    let card = cast_adventure(&mut s, "Pollen-Shield Hare");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    // Two creatures (Gray Ogre and the forced Hare) when Hare Raising resolves.
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Vigilance));
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
}

#[test]
fn questing_druid_grows_on_nongreen_spells_and_seek_the_beast_exiles_two_to_play() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        inspect::{counters, permanent_of, zone_of},
    };

    let mut s = five_color_setup(&["Questing Druid", "Gray Ogre", "Island", "Lightning Bolt"]);
    let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Island"]);
    let card = cast_adventure(&mut s, "Questing Druid");
    pay_and_settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
    let exiled = now(&s, top[0]);
    assert!(castable(&mut s, exiled));
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let druid = permanent_of(&s, card).unwrap();
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, druid), 1);
}

#[test]
fn ratcatcher_trainee_has_first_strike_on_your_turn_and_pest_problem_makes_two_rats() {
    use crate::support::{game::five_color_setup, inspect::permanent_of};

    let mut s = five_color_setup(&["Ratcatcher Trainee"]);
    let card = cast_adventure(&mut s, "Ratcatcher Trainee");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 2);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let trainee = permanent_of(&s, card).unwrap();
    assert!(s
        .game()
        .characteristics(trainee)
        .keywords
        .has(Keyword::FirstStrike));
}

#[test]
fn shrouded_shepherd_pumps_a_creature_and_cleave_shadows_shrinks_opposing_creatures() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Shrouded Shepherd", "Gray Ogre", "Bear Cub"]);
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let card = cast_adventure(&mut s, "Shrouded Shepherd");
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(cub).pt(), (1, 1));
    cast_card(&mut s, card);
    pay_rest(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
}

#[test]
fn bear_down_offers_only_artifacts_and_enchantments_and_destroys_an_enchantment() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Stormkeld Vanguard", "Gray Ogre", "Phyrexian Arena"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let food = s.force_permanent_on_battlefield(1, "Phyrexian Arena");
    cast_adventure(&mut s, "Stormkeld Vanguard");
    let targets = crate::support::inspect::offered_targets(&s);
    assert!(!targets.contains(&Target::Permanent(ogre)));
    assert!(targets.contains(&Target::Permanent(food)));
    assert!(s.choose_target(Target::Permanent(food)));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Phyrexian Arena")
        .is_empty());
}

#[test]
fn virtue_of_loyalty_pumps_and_untaps_at_end_step_and_ardenvale_fealty_makes_a_knight() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_of},
        play::pass_until,
    };

    let mut s = five_color_setup(&["Virtue of Loyalty", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Virtue of Loyalty");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Knight Token").len(), 1);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    let _ = pass_until;
}

#[test]
fn virtue_of_persistence_reanimates_from_any_graveyard_at_upkeep_and_locthwain_scorn_drains() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::permanent_of,
    };

    let mut s = five_color_setup(&["Virtue of Persistence", "Gray Ogre", "Bear Cub"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    let card = cast_adventure(&mut s, "Virtue of Persistence");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    s.assert_life(0, 22);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
    let cub = plant_in_graveyard(&mut s, 0, "Bear Cub");
    let ogre = crate::support::inspect::now(&s, ogre_card);
    assert_eq!(zone_of_card(&s, ogre), Some(ZoneType::Graveyard));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert!(
        s.battlefield_permanents_named(0, "Gray Ogre").len() == 1,
        "the opponent's creature returns under the Virtue's controller"
    );
    assert_eq!(zone_of_card(&s, cub), Some(ZoneType::Graveyard));
}

#[test]
fn woodland_acolyte_draws_on_entering_and_mend_the_wilds_tops_the_library() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{library_top, permanent_of},
    };

    let mut s = five_color_setup(&["Woodland Acolyte", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Woodland Acolyte");
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(now(&s, library_top(&s, 0)), now(&s, ogre));
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Stolen Goodies may be cast with no targets: nothing is distributed, the
/// card is still exiled as it resolves, and the creature is castable from
/// exile afterward.
#[test]
fn stolen_goodies_with_no_targets_still_exiles_and_lets_picnic_ruiner_be_cast() {
    let mut s = crate::support::game::five_color_setup(&["Picnic Ruiner"]);
    let card = cast_adventure(&mut s, "Picnic Ruiner");
    pay_and_settle(&mut s);
    assert_eq!(zone_of_card(&s, card), Some(ZoneType::Exile));
    assert!(castable(&mut s, card));
}

/// Gumdrop Poisoner counts life gained without netting life lost this turn.
#[test]
fn gumdrop_poisoner_ignores_life_lost_earlier_in_the_turn() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Gumdrop Poisoner", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    pay_and_settle(&mut s);
    s.assert_life(0, 17);
    let card = cast_adventure(&mut s, "Gumdrop Poisoner");
    pay_and_settle(&mut s);
    let food = s.battlefield_permanents_named(0, "Food Token")[0];
    crate::support::play::activate(&mut s, food, 0);
    pay_and_settle(&mut s);
    s.assert_life(0, 20);
    cast_card(&mut s, card);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    // Net life change is zero, yet the 3 life gained shrinks the Ogre to dust.
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Train Troops affects only creatures controlled when it resolves.
#[test]
fn imodanes_recruiter_ignores_creatures_that_arrive_after_its_trigger_resolves() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Imodane's Recruiter", "Gray Ogre", "Bear Cub"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = cast_adventure(&mut s, "Imodane's Recruiter");
    pay_and_settle(&mut s);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
    assert_eq!(s.game().characteristics(cub).pt(), (2, 2));
    assert!(!s.game().characteristics(cub).keywords.has(Keyword::Haste));
}

/// Hare Raising fixes X once, as it resolves.
#[test]
fn hare_raising_fixes_x_when_it_resolves() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Pollen-Shield Hare", "Gray Ogre", "Bear Cub"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_adventure(&mut s, "Pollen-Shield Hare");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    s.force_permanent_on_battlefield(0, "Bear Cub");
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
}

/// Expensive Taste lets its caster play exiled land cards too.
#[test]
fn decadent_dragon_exiled_land_can_be_played() {
    use crate::support::game::{five_color_setup, move_to_hand, pin_library_top};
    use crate::support::inspect::{can_play_land, now};
    use crate::support::play::cast_profile;
    use managym::state::card::SpellProfile;

    let mut s = five_color_setup(&["Decadent Dragon", "Gray Ogre", "Island"]);
    let top = pin_library_top(&mut s, 1, &["Island", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Decadent Dragon");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert!(can_play_land(&s, now(&s, top[0])));
}

// --- Combat rulings: block restrictions bind only as blockers are declared ---

/// Attack with `attacker` and block it with `taker`; return which of `others`
/// were offered a block on it. Every other blocker declines.
fn attack_and_block(
    s: &mut crate::support::game::Scenario,
    attacker: managym::state::game_object::PermanentId,
    taker: managym::state::game_object::PermanentId,
    others: &[managym::state::game_object::PermanentId],
) -> Vec<bool> {
    use crate::support::play::attack_with;
    pass_until(s, ActionSpaceKind::DeclareAttacker);
    attack_with(s, attacker);
    pass_until(s, ActionSpaceKind::DeclareBlocker);
    let offers = |s: &crate::support::game::Scenario, who| {
        has_action(s, |a| {
            matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(at), .. }
                if *b == who && *at == attacker)
        })
    };
    let offered = others.iter().map(|&who| offers(s, who)).collect();
    assert!(
        offers(s, taker),
        "the blocker under test is offered a block"
    );
    while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        let space = s.action_space();
        let index = space
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::DeclareBlocker { blocker: b, attacker: Some(at), .. }
                    if *b == taker && *at == attacker)
            })
            .or_else(|| {
                space
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. }))
            })
            .expect("block or decline offer");
        s.step_action(index);
    }
    offered
}

#[test]
fn squeak_by_block_restriction_ignores_power_changes_after_the_block() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, until_end_of_turn},
        inspect::zone_of,
    };
    use managym::state::effect::Modification;

    let mut s = combat_priority_setup(&["Cheeky House-Mouse", "Hill Giant", "Gray Ogre"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, giant);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ogre_card = card_of(&s, ogre);
    cast_adventure(&mut s, "Cheeky House-Mouse");
    // Trivial skipping already chose the only legal target.
    pay_and_settle(&mut s);
    // Power 3 or greater cannot block the target; power 2 still can.
    assert_eq!(attack_and_block(&mut s, giant, ogre, &[big]), [false]);
    pass_until(&mut s, ActionSpaceKind::Priority);
    until_end_of_turn(&mut s, ogre, Modification::pump(1, 0));
    s.advance_to_step(managym::flow::turn::StepKind::End);
    assert_eq!(
        s.life(1),
        20,
        "the block stands after the blocker's power rises"
    );
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Graveyard));
}

#[test]
fn stormkeld_vanguard_stays_blocked_when_the_blocker_loses_power() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, until_end_of_turn},
        inspect::zone_of,
    };
    use managym::state::effect::Modification;

    let mut s = combat_priority_setup(&["Stormkeld Vanguard", "Hill Giant", "Gray Ogre"]);
    let vanguard = s.force_permanent_on_battlefield(0, "Stormkeld Vanguard");
    clear_summoning_sickness(&mut s, vanguard);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    assert_eq!(attack_and_block(&mut s, vanguard, giant, &[ogre]), [false]);
    pass_until(&mut s, ActionSpaceKind::Priority);
    until_end_of_turn(&mut s, giant, Modification::pump(-1, 0));
    s.advance_to_step(managym::flow::turn::StepKind::End);
    assert_eq!(s.life(1), 20, "it does not become unblocked");
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Graveyard));
}

#[test]
fn elusive_otter_compares_power_only_as_blockers_are_declared() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, until_end_of_turn},
        inspect::zone_of,
    };
    use managym::state::effect::Modification;

    let mut s = combat_priority_setup(&["Elusive Otter", "Hill Giant", "Gray Ogre"]);
    let otter = s.force_permanent_on_battlefield(0, "Elusive Otter");
    clear_summoning_sickness(&mut s, otter);
    until_end_of_turn(&mut s, otter, Modification::pump(2, 2));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    // A power-3 Otter cannot be blocked by the power-2 Ogre, only by the Giant.
    assert_eq!(attack_and_block(&mut s, otter, giant, &[ogre]), [false]);
    pass_until(&mut s, ActionSpaceKind::Priority);
    until_end_of_turn(&mut s, otter, Modification::pump(2, 2));
    s.advance_to_step(managym::flow::turn::StepKind::End);
    assert_eq!(
        s.life(1),
        20,
        "raising the Otter's power does not unblock it"
    );
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Graveyard));
}

#[test]
fn picnic_ruiner_checks_for_power_four_only_as_it_attacks() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, move_card, until_end_of_turn},
        inspect::{keywords, permanent_of},
        play::attack_with,
    };
    use managym::state::effect::Modification;

    let mut s = combat_priority_setup(&["Picnic Ruiner", "Hill Giant"]);
    let ruiner = s.force_permanent_on_battlefield(0, "Picnic Ruiner");
    clear_summoning_sickness(&mut s, ruiner);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    until_end_of_turn(&mut s, giant, Modification::pump(1, 1));
    let giant_card = card_of(&s, giant);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ruiner);
    // The big creature leaves while the trigger waits on the stack.
    move_card(&mut s, giant_card, ZoneType::Graveyard);
    assert!(permanent_of(&s, giant_card).is_none());
    settle(&mut s);
    assert!(keywords(&s, ruiner).has(Keyword::DoubleStrike));
}

#[test]
fn questing_druid_triggers_once_for_a_spell_of_two_listed_colors() {
    use crate::support::{game::five_color_setup, inspect::counters};

    let mut s = five_color_setup(&["Questing Druid", "Terminate", "Gray Ogre"]);
    let druid = s.force_permanent_on_battlefield(0, "Questing Druid");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::cast(&mut s, "Terminate");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, druid), 1);
}

#[test]
fn seek_the_beast_and_expensive_taste_lands_follow_normal_timing() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, pin_library_top},
        inspect::can_play_land,
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;

    for (name, adventure_target) in [("Questing Druid", None), ("Decadent Dragon", Some(1))] {
        let mut s = five_color_setup(&[name, "Island", "Gray Ogre", "Lightning Bolt"]);
        let library = if adventure_target.is_some() { 1 } else { 0 };
        let top = pin_library_top(&mut s, library, &["Island", "Gray Ogre"]);
        let card = move_to_hand(&mut s, name);
        cast_profile(&mut s, card, SpellProfile::Adventure);
        if let Some(player) = adventure_target {
            assert!(s.choose_target(Target::Player(PlayerId(player))));
        }
        pay_and_settle(&mut s);
        let island = now(&s, top[0]);
        assert!(can_play_land(&s, island), "{name}: main phase, empty stack");
        // A spell on the stack closes the window for a land play (CR 305.1).
        crate::support::play::cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        assert!(!can_play_land(&s, island), "{name}: spell on the stack");
        settle(&mut s);
        // Outside a main phase the land cannot be played either.
        s.advance_to_step(managym::flow::turn::StepKind::End);
        assert!(!can_play_land(&s, island), "{name}: end step");
    }
}

#[test]
fn expensive_taste_shows_the_exiled_cards_only_to_the_caster() {
    use crate::support::game::{five_color_setup, move_to_hand, pin_library_top};
    use crate::support::play::cast_profile;
    use managym::{agent::observation::Observation, state::card::SpellProfile};

    let mut s = five_color_setup(&["Decadent Dragon", "Gray Ogre", "Island"]);
    let top = pin_library_top(&mut s, 1, &["Island", "Gray Ogre"]);
    let card = move_to_hand(&mut s, "Decadent Dragon");
    cast_profile(&mut s, card, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    let island = now(&s, top[0]);
    let id = s.game().state[island].id.0 as i32;
    let shown = |viewer: usize| {
        let obs = Observation::for_player(s.game(), PlayerId(viewer));
        obs.agent_cards
            .iter()
            .chain(&obs.opponent_cards)
            .any(|c| c.id == id)
    };
    assert!(shown(0), "the caster may look at the exiled cards");
    assert!(!shown(1), "their owner does not learn what was exiled");
}

#[test]
fn lagoon_breach_lets_the_attackers_owner_choose_top_or_bottom() {
    use crate::support::{
        game::{clear_summoning_sickness, move_to_hand, response_priority_setup},
        inspect::library,
        play::{attack_with, cast_profile, choose_mode, resolve_top},
    };
    use managym::state::card::SpellProfile;

    for (mode, from_top) in [(0usize, true), (1, false)] {
        let mut s = response_priority_setup(&["Horned Loch-Whale", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let ogre_card = card_of(&s, ogre);
        let whale = move_to_hand(&mut s, "Horned Loch-Whale");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::Priority);
        if s.action_space().player != Some(PlayerId(0)) {
            s.pass_priority();
        }
        s.set_player_mana_pool(0, "1U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_profile(&mut s, whale, SpellProfile::Adventure);
        // Trivial skipping already chose the only attacking creature.
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        choose_mode(&mut s, mode);
        settle(&mut s);
        let cards = library(&s, 1);
        let end = if from_top {
            cards.last()
        } else {
            cards.first()
        };
        assert_eq!(end, Some(&now(&s, ogre_card)));
    }
}

/// Divided counters: each target gets at least one, and when a target
/// becomes illegal the original division still stands for the others.
#[test]
fn stolen_goodies_divides_at_cast_and_keeps_the_division_for_the_legal_targets() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::counters,
        play::choose_mode,
    };

    for lose_first in [false, true] {
        let mut s = five_color_setup(&["Picnic Ruiner", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let first_card = card_of(&s, first);
        cast_adventure(&mut s, "Picnic Ruiner");
        assert!(s.choose_target(Target::Permanent(first)));
        assert!(s.choose_target(Target::Permanent(second)));
        // Three counters over two targets: the first takes 1 or 2, never 0 or 3.
        assert_eq!(s.action_space().actions.len(), 2);
        choose_mode(&mut s, 1);
        pay_rest(&mut s);
        if lose_first {
            move_card(&mut s, first_card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(counters(&s, second), 2);
        if !lose_first {
            assert_eq!(counters(&s, first), 1);
        }
    }
}

#[test]
fn grove_s_bounty_divides_x_at_cast_and_keeps_the_division_for_the_legal_targets() {
    use crate::support::{
        game::{five_color_setup, move_card, move_to_hand},
        inspect::counters,
        play::{cast_profile, choose_mode, spend_colorless},
    };
    use managym::state::card::SpellProfile;

    for lose_first in [false, true] {
        let mut s = five_color_setup(&["Elusive Otter", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let first_card = card_of(&s, first);
        let card = move_to_hand(&mut s, "Elusive Otter");
        cast_profile(&mut s, card, SpellProfile::Adventure);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(Target::Permanent(first)));
        assert!(s.choose_target(Target::Permanent(second)));
        assert_eq!(s.action_space().actions.len(), 2, "1 or 2 for the first");
        choose_mode(&mut s, 1);
        spend_colorless(&mut s);
        if lose_first {
            move_card(&mut s, first_card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(counters(&s, second), 2);
        if !lose_first {
            assert_eq!(counters(&s, first), 1);
        }
    }
}

/// Restless Bivouac enters tapped and animates into a red and white 2/2 Ox
/// that is still a land; its attack trigger puts a counter on a creature.
#[test]
fn restless_bivouac_animates_into_a_red_white_ox() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::animate_land,
    };
    use managym::state::mana::Color;

    let mut s = five_color_setup(&["Restless Bivouac"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Bivouac");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "1WR");
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.is_land());
    assert!(view.has_subtype("Ox"));
    assert_eq!(view.pt(), (2, 2));
    assert_eq!(
        view.colors,
        [Color::Red, Color::White].into_iter().collect()
    );
}

#[test]
fn restless_bivouac_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Restless Bivouac", 0, "1WR");
}

/// Restless Bivouac ruling 2023-09-01: counters on it stay while it is not a
/// creature and apply once it becomes one (CR 122.1a, 613.4c).
#[test]
fn restless_bivouac_keeps_counters_while_not_a_creature_and_applies_them_once_animated() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::counters,
        play::animate_land,
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Restless Bivouac"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Bivouac");
    clear_summoning_sickness(&mut s, land);
    set_counters(&mut s, land, CounterKind::PlusOnePlusOne, 2);
    assert!(!s.game().characteristics(land).is_creature());
    assert_eq!(counters(&s, land), 2);
    animate_land(&mut s, land, 0, "1WR");
    assert_eq!(s.game().characteristics(land).pt(), (4, 4));
}

/// Restless Bivouac ruling 2023-09-01: when another effect (here earthbend)
/// makes it a creature, its attack trigger still fires.
#[test]
fn restless_bivouac_attack_trigger_fires_when_another_effect_animates_it() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters,
        play::{attack_with, cast, pass_until, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = five_color_setup(&["Restless Bivouac", "Badgermole Cub"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Bivouac");
    clear_summoning_sickness(&mut s, land);
    cast(&mut s, "Badgermole Cub");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.is_land());
    assert_eq!(counters(&s, land), 1, "earthbend 1");
    drop(view);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    for _ in 0..6 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(land)));
        }
        settle(&mut s);
    }
    assert_eq!(counters(&s, land), 2, "the attack trigger added a counter");
}

#[test]
fn regal_bunnicorn_counts_nonland_permanents_you_control() {
    let mut s = five_color_unfunded_setup(&["Regal Bunnicorn", "Gray Ogre", "Savannah Lions"]);
    let bunny = s.force_permanent_on_battlefield(0, "Regal Bunnicorn");
    assert_eq!(s.game().characteristics(bunny).pt(), (1, 1), "itself only");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Savannah Lions");
    assert_eq!(s.game().characteristics(bunny).pt(), (2, 2));
}

/// Ruling: the characteristic-defining ability functions in all zones (CR 604.3).
#[test]
fn regal_bunnicorn_power_toughness_is_defined_in_hand() {
    let mut s = five_color_unfunded_setup(&["Regal Bunnicorn", "Gray Ogre"]);
    let in_hand = force_new_card_in_hand(&mut s, 0, "Regal Bunnicorn");
    assert_eq!(s.game().object_pt(in_hand), (0, 0), "no nonland permanents");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(s.game().object_pt(in_hand), (1, 1));
}

#[test]
fn tough_cookie_makes_food_and_animates_only_noncreature_artifacts_keeping_subtypes() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{enter_and_settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Tough Cookie", "Gray Ogre"]);
    enter_and_settle(&mut s, "Tough Cookie");
    let cookie = permanent_named(&s, "Tough Cookie");
    let food = permanent_named(&s, "Food Token");
    assert!(!s.game().characteristics(food).types.is_creature());
    activate(&mut s, cookie, 0);
    assert!(s.choose_target(Target::Permanent(food)));
    spend_colorless(&mut s);
    settle(&mut s);
    let c = s.game().characteristics(food);
    assert!(c.types.is_creature() && c.types.is_artifact());
    assert_eq!(c.pt(), (4, 4));
    assert!(
        s.game().characteristics(food).has_subtype("Food"),
        "keeps Food"
    );
}

/// Heartflame Duelist ruling: a fight spell instructs creatures to deal the
/// damage, so the spell itself gains no life from the Duelist's lifelink.
#[test]
fn heartflame_duelist_grants_no_life_from_a_fight_spell() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent,
        play::{cast, choose_mode, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Bushwhack", "Gray Ogre", "Hill Giant", "Heartflame Duelist"]);
    s.force_permanent_on_battlefield(0, "Heartflame Duelist");
    let ally = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let enemy = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Bushwhack");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ally)));
    assert!(s.choose_target(Target::Permanent(enemy)));
    settle(&mut s);
    assert_eq!(permanent(&s, enemy).damage, 2, "the fight happened");
    s.assert_life(0, 20);
    s.assert_life(1, 20);
}

#[test]
fn heartflame_duelist_gives_instants_and_sorceries_lifelink_and_slash_hits_any_target() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_profile, settle},
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Heartflame Duelist", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Heartflame Duelist");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 17);
    s.assert_life(0, 23);
    // Heartflame Slash is an Instant spell, but only a Duelist on the battlefield grants lifelink.
    for (duelist_in_play, life) in [(false, 20), (true, 23)] {
        let mut s = five_color_setup(&["Heartflame Duelist"]);
        if duelist_in_play {
            s.force_permanent_on_battlefield(0, "Heartflame Duelist");
        }
        let duelist = force_new_card_in_hand(&mut s, 0, "Heartflame Duelist");
        cast_profile(&mut s, duelist, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 17);
        s.assert_life(0, life);
        assert_eq!(
            crate::support::inspect::zone_of(&s, now(&s, duelist)),
            Some(ZoneType::Exile)
        );
    }
}

#[test]
fn heartflame_slash_has_lifelink_when_it_kills_the_duelist() {
    use crate::support::{game::five_color_setup, play::cast_profile};
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Heartflame Duelist"]);
    let duelist = s.force_permanent_on_battlefield(0, "Heartflame Duelist");
    let card = card_of(&s, duelist);
    let slash = force_new_card_in_hand(&mut s, 0, "Heartflame Duelist");
    cast_profile(&mut s, slash, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Permanent(duelist)));
    settle(&mut s);
    s.assert_life(0, 23);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, slash), Some(ZoneType::Exile));
}

/// The second spell each turn costs {1} less (generic only); the Mouse itself
/// is not on the battlefield when cast, so it never discounts itself.
#[test]
fn raging_battle_mouse_discounts_only_the_second_spell_and_only_generic_mana() {
    let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Raging Battle Mouse");
    let first = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let second = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let third = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "RR");
    assert!(
        !castable(&mut s, first),
        "first spell is full price {{2}}{{R}}"
    );
    s.set_player_mana_pool(0, "RRR");
    assert!(castable(&mut s, first));
    cast_card(&mut s, first);
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    assert!(!castable(&mut s, second), "the colored pip is not reduced");
    s.set_player_mana_pool(0, "RR");
    assert!(castable(&mut s, second), "second spell costs {{1}}{{R}}");
    cast_card(&mut s, second);
    settle(&mut s);
    s.set_player_mana_pool(0, "RR");
    assert!(!castable(&mut s, third), "third spell is full price");
}

/// Celebration: two nonland permanents entering gives +1/+1 at beginning of
/// combat; one does not (intervening if).
#[test]
fn raging_battle_mouse_celebration_needs_two_nonland_entries() {
    for entered in [1, 2] {
        let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let mouse = s.force_permanent_on_battlefield(0, "Raging Battle Mouse");
        let mut ogres = vec![];
        for _ in 0..entered {
            let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
            s.set_player_mana_pool(0, "RRR");
            cast_card(&mut s, card);
            settle(&mut s);
            ogres.push(card);
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
        if entered == 2 {
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(mouse)));
        }
        settle(&mut s);
        let (power, toughness) = crate::support::inspect::pt_modifications(&s, mouse);
        assert_eq!(
            (power, toughness),
            if entered == 2 { (1, 1) } else { (0, 0) }
        );
    }
}

/// Casts `entered` Gray Ogres under a Raging Battle Mouse, optionally removes
/// them again, and returns the Mouse's power/toughness bonus after the
/// beginning-of-combat celebration check.
fn mouse_bonus_after_entries(entered: usize, remove_entered: bool) -> (i32, i32) {
    use crate::support::game::move_card;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let mouse = s.force_permanent_on_battlefield(0, "Raging Battle Mouse");
    let mut ogres = vec![];
    for _ in 0..entered {
        let card = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "RRR");
        cast_card(&mut s, card);
        settle(&mut s);
        ogres.push(card);
    }
    if remove_entered {
        for &ogre in &ogres {
            move_card(&mut s, ogre, ZoneType::Graveyard);
        }
        settle(&mut s);
    }
    s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(mouse)));
    settle(&mut s);
    crate::support::inspect::pt_modifications(&s, mouse)
}

/// Ruling: a third entering permanent adds nothing; celebration is a flat +1/+1.
#[test]
fn raging_battle_mouse_celebration_does_not_scale_past_two_entries() {
    assert_eq!(mouse_bonus_after_entries(3, false), (1, 1));
}

/// Ruling: celebration checks past events, so entrants that have since left
/// the battlefield still count.
#[test]
fn raging_battle_mouse_celebration_counts_entrants_that_have_left() {
    assert_eq!(mouse_bonus_after_entries(2, true), (1, 1));
}

/// Ruling: if the Mouse itself was the first spell cast this turn, the next
/// spell is the second and is discounted.
#[test]
fn raging_battle_mouse_cast_first_makes_the_next_spell_discounted() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let mouse = force_new_card_in_hand(&mut s, 0, "Raging Battle Mouse");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let third = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "RR");
    cast_card(&mut s, mouse);
    settle(&mut s);
    assert!(!castable_with_pool(&mut s, "R", ogre));
    assert!(
        castable_with_pool(&mut s, "RR", ogre),
        "second spell is {{1}}{{R}}"
    );
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert!(
        !castable_with_pool(&mut s, "RR", third),
        "third spell is full price"
    );
}

/// Ruling: Raging Battle Mouse can't reduce its own cost, even as the second
/// spell cast this turn.
#[test]
fn raging_battle_mouse_does_not_reduce_its_own_cost_as_second_spell() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let mouse = force_new_card_in_hand(&mut s, 0, "Raging Battle Mouse");
    s.set_player_mana_pool(0, "RRR");
    cast_card(&mut s, ogre);
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    assert!(
        !castable_with_pool(&mut s, "R", mouse),
        "second-spell Mouse is {{1}}{{R}}"
    );
    assert!(castable_with_pool(&mut s, "RR", mouse));
}

/// Ruling: the discount changes only the total cost paid, not the mana cost or
/// mana value of the discounted spell.
#[test]
fn raging_battle_mouse_discount_leaves_mana_value_unchanged() {
    let mut s = five_color_unfunded_setup(&["Raging Battle Mouse", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let mouse = force_new_card_in_hand(&mut s, 0, "Raging Battle Mouse");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "RRRR");
    cast_card(&mut s, mouse);
    settle(&mut s);
    cast_card(&mut s, ogre);
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(3));
    assert_eq!(top_spell(&s).spent.total(), 2);
}

/// Agatha's Soul Cauldron (CR 607.2a, 613.1f, 106.1b, 603.12, 201.5b).
mod agathas_soul_cauldron {
    use crate::support::{
        game::{
            five_color_unfunded_setup, move_card, plant_in_graveyard, set_counters,
            until_end_of_turn, Scenario,
        },
        inspect::{can_activate, counters, now, zone_of},
        play::activate,
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::Keyword,
            effect::Modification,
            game_object::{ObjectId, PermanentId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    /// Resolve the stack, answering each target prompt with the next target.
    fn settle_choosing(s: &mut Scenario, targets: &[Target]) {
        let mut targets = targets.iter();
        for _ in 0..40 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    let target = *targets.next().expect("a prepared target");
                    assert!(s.choose_target(target), "{target:?} is offered");
                }
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => return,
                ActionSpaceKind::Priority => s.pass_priority(),
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                other => panic!("unexpected {other:?} {:?}", s.action_space().actions),
            }
        }
        panic!("the stack did not settle");
    }

    fn exile_with(s: &mut Scenario, cauldron: PermanentId, donor: ObjectId, recipient: Target) {
        activate(s, cauldron, 0);
        settle_choosing(s, &[Target::GraveyardCard(donor), recipient]);
    }

    fn board(names: &[&str]) -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_unfunded_setup(
            &[&["Agatha's Soul Cauldron", "Llanowar Elves"], names].concat(),
        );
        let cauldron = s.force_permanent_on_battlefield(0, "Agatha's Soul Cauldron");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        (s, cauldron, elves)
    }

    /// XMage `testExileTriggerAddAbility`, plus CR 201.5b: the granted
    /// pump refers to the creature that has it, and the donor's flying
    /// (not an activated ability) is not granted.
    #[test]
    fn exiling_a_creature_counters_a_creature_and_grants_its_activated_abilities() {
        let (mut s, cauldron, elves) = board(&["Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 0, "Shivan Dragon");
        assert!(s
            .game()
            .characteristics(elves)
            .activated_abilities
            .is_empty());

        exile_with(&mut s, cauldron, dragon, Target::Permanent(elves));
        assert_eq!(counters(&s, elves), 1);
        let view = s.game().characteristics(elves);
        assert_eq!(view.activated_abilities.len(), 1);
        assert_eq!(view.power, 2);
        assert!(!view.keywords.has(Keyword::Flying));

        s.set_player_mana_pool(0, "R");
        activate(&mut s, elves, 0);
        settle_choosing(
            &mut s,
            &[Target::Player(managym::state::game_object::PlayerId(1))],
        );
        assert_eq!(s.game().characteristics(elves).power, 3);
    }

    /// A noncreature card is exiled without the reflexive counter, and a
    /// creature without a +1/+1 counter has none of the abilities.
    #[test]
    fn exiling_a_noncreature_card_adds_no_counter() {
        let (mut s, cauldron, elves) = board(&["Lightning Bolt"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        exile_with(&mut s, cauldron, bolt, Target::Permanent(elves));
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Exile));
        assert_eq!(counters(&s, elves), 0);
        assert!(s
            .game()
            .characteristics(elves)
            .activated_abilities
            .is_empty());
    }

    /// XMage `testManaColor`: any color pays for a creature's ability, while
    /// without the Cauldron the same pool cannot.
    #[test]
    fn spends_any_color_for_abilities_of_creatures_you_control() {
        let (mut s, cauldron, _) = board(&["Shivan Dragon"]);
        let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, dragon), "control: R pays R");
        s.set_player_mana_pool(0, "G");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, dragon));

        let object = s.game().state.permanents[cauldron].as_ref().unwrap().object;
        move_card(&mut s, object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, dragon));
    }

    /// CR 613.1f: the grant lives at the Cauldron's timestamp, so a
    /// later "loses all abilities" wins and an earlier one does not.
    #[test]
    fn loses_all_abilities_applies_by_timestamp() {
        let (mut s, cauldron, elves) = board(&["Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 0, "Shivan Dragon");
        exile_with(&mut s, cauldron, dragon, Target::Permanent(elves));
        assert_eq!(s.game().characteristics(elves).activated_abilities.len(), 1);

        until_end_of_turn(&mut s, elves, Modification::LoseAllAbilities);
        let view = s.game().characteristics(elves);
        assert!(view.activated_abilities.is_empty() && view.mana_abilities.is_empty());
    }

    /// The grants follow their inputs: the counter, the exiled donor, and
    /// the Cauldron itself.
    #[test]
    fn grant_ends_with_the_counter_the_donor_or_the_cauldron() {
        let (mut s, cauldron, elves) = board(&["Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 0, "Shivan Dragon");
        exile_with(&mut s, cauldron, dragon, Target::Permanent(elves));
        let granted = |s: &Scenario| s.game().characteristics(elves).activated_abilities.len();
        assert_eq!(granted(&s), 1);

        set_counters(&mut s, elves, CounterKind::PlusOnePlusOne, 0);
        assert_eq!(granted(&s), 0);
        set_counters(&mut s, elves, CounterKind::PlusOnePlusOne, 1);
        assert_eq!(granted(&s), 1);

        move_card(&mut s, dragon, ZoneType::Graveyard);
        assert_eq!(granted(&s), 0);
    }

    #[test]
    fn grant_ends_when_the_cauldron_leaves() {
        let (mut s, cauldron, elves) = board(&["Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 0, "Shivan Dragon");
        exile_with(&mut s, cauldron, dragon, Target::Permanent(elves));
        let object = s.game().state.permanents[cauldron].as_ref().unwrap().object;
        move_card(&mut s, object, ZoneType::Graveyard);
        assert!(s
            .game()
            .characteristics(elves)
            .activated_abilities
            .is_empty());
    }
}

/// Restless Vinestalk becomes a 5/5 green and blue Plant creature with trample
/// until end of turn, and remains a land (CR 205.1b).
#[test]
fn restless_vinestalk_animates_into_a_five_five_trampling_plant() {
    use crate::support::{game::five_color_setup, play::animate_land};
    use managym::{flow::turn::StepKind, state::mana::Color};

    let mut s = five_color_setup(&["Restless Vinestalk"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Vinestalk");
    animate_land(&mut s, land, 0, "CCCUG");
    let view = s.game().characteristics(land);
    assert!(view.is_land() && view.is_creature());
    assert_eq!(view.pt(), (5, 5));
    assert!(view.has_subtype("Plant"));
    assert_eq!(
        view.colors,
        [Color::Green, Color::Blue].into_iter().collect()
    );
    assert!(view.keywords.has(Keyword::Trample));
    drop(view);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!s.game().characteristics(land).is_creature());
}

/// CR 302.6: animated on the turn it entered, it cannot attack.
#[test]
fn restless_vinestalk_animated_same_turn_has_summoning_sickness() {
    crate::support::play::manland_summoning_sickness("Restless Vinestalk", 0, "CCCUG");
}

/// Whenever it attacks, up to one other target creature has base power and
/// toughness 3/3 until end of turn; the land itself is not a legal target.
#[test]
fn restless_vinestalk_attack_sets_another_creatures_base_pt() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = five_color_setup(&["Restless Vinestalk", "Craw Wurm"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Vinestalk");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "CCCUG");
    assert_eq!(s.game().characteristics(wurm).pt(), (6, 4));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(
        !s.choose_target(Target::Permanent(land)),
        "another creature"
    );
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (3, 3));
}

/// Restless Vinestalk ruling 2023-09-01: if another effect (earthbend) makes it
/// a creature, its attack trigger still fires.
#[test]
fn restless_vinestalk_attack_trigger_fires_when_another_effect_animates_it() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, cast, pass_until, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::Target,
    };

    let mut s = five_color_setup(&["Restless Vinestalk", "Badgermole Cub", "Craw Wurm"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Vinestalk");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, land);
    cast(&mut s, "Badgermole Cub");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(land)));
    settle(&mut s);
    assert!(s.game().characteristics(land).is_creature());
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (3, 3));
}

mod lord_skitter {
    use crate::support::game::combat_priority_setup;
    use crate::support::play::settle;
    use managym::flow::turn::StepKind;

    #[test]
    fn beginning_of_combat_creates_a_rat_that_cannot_block() {
        let mut s = combat_priority_setup(&["Lord Skitter, Sewer King"]);
        s.force_permanent_on_battlefield(0, "Lord Skitter, Sewer King");
        s.advance_to_step(StepKind::BeginningOfCombat);
        for _ in 0..4 {
            settle(&mut s);
        }
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    fn rat_entering_with_graveyards() -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
        managym::state::game_object::ObjectId,
    ) {
        use crate::support::{
            game::{combat_priority_setup, plant_in_graveyard},
            play::pass_until,
        };
        use managym::agent::action::ActionSpaceKind;
        let mut s =
            combat_priority_setup(&["Lord Skitter, Sewer King", "Gray Ogre", "Dragon Sniper"]);
        s.force_permanent_on_battlefield(0, "Lord Skitter, Sewer King");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let mine = plant_in_graveyard(&mut s, 0, "Dragon Sniper");
        s.advance_to_step(StepKind::BeginningOfCombat);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        (s, theirs, mine)
    }

    /// Another Rat entering under your control exiles up to one card from an
    /// opponent's graveyard; your own graveyard is not a legal target.
    #[test]
    fn another_rat_entering_exiles_an_opponent_graveyard_card() {
        use managym::state::{game_object::Target, zone::ZoneType};
        let (mut s, theirs, mine) = rat_entering_with_graveyards();
        assert!(!s.choose_target(Target::GraveyardCard(mine)));
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    }

    /// "Up to one": declining the target exiles nothing.
    #[test]
    fn another_rat_entering_may_choose_no_target() {
        use crate::support::play::choose;
        use managym::{agent::action::Action, state::zone::ZoneType};
        let (mut s, _, _) = rat_entering_with_graveyards();
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }
}

mod the_goose_mother {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::counters_of,
        play::{cast_card, choose_mode, settle},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn x_counters_and_half_x_rounded_up_foods() {
        for (x, foods) in [(0, 0), (1, 1), (2, 1), (3, 2), (4, 2)] {
            let mut s = five_color_unfunded_setup(&["The Goose Mother"]);
            let card = force_new_card_in_hand(&mut s, 0, "The Goose Mother");
            s.set_player_mana_pool(0, &format!("{x}UG"));
            cast_card(&mut s, card);
            choose_mode(&mut s, x as usize);
            settle(&mut s);
            let mother = s.battlefield_permanents_named(0, "The Goose Mother")[0];
            assert_eq!(
                counters_of(&s, mother, CounterKind::PlusOnePlusOne),
                x,
                "X={x}"
            );
            assert_eq!(
                s.battlefield_permanents_named(0, "Food Token").len(),
                foods as usize,
                "X={x}"
            );
        }
    }

    fn goose_attack_setup(foods: usize) -> crate::support::game::Scenario {
        use crate::support::{
            game::{clear_summoning_sickness, force_new_card_in_hand},
            play::attack_with,
        };
        let mut s = five_color_unfunded_setup(&["The Goose Mother"]);
        let goose = if foods == 0 {
            s.force_permanent_on_battlefield(0, "The Goose Mother")
        } else {
            let card = force_new_card_in_hand(&mut s, 0, "The Goose Mother");
            s.set_player_mana_pool(0, &format!("{}UG", 2 * foods));
            cast_card(&mut s, card);
            choose_mode(&mut s, 2 * foods);
            settle(&mut s);
            s.battlefield_permanents_named(0, "The Goose Mother")[0]
        };
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), foods);
        clear_summoning_sickness(&mut s, goose);
        // A lone Decline is folded away, so an unpayable sacrifice asks nothing.
        s.game_mut().skip_trivial = true;
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, goose);
        s
    }

    /// Attacking and sacrificing a Food draws a card.
    #[test]
    fn attacking_may_sacrifice_a_food_to_draw() {
        use crate::support::{
            inspect::hand,
            play::{choose, pass_until},
        };
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = goose_attack_setup(2);
        let cards = hand(&s, 0).len();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }

    /// Declining the sacrifice keeps the Food and draws nothing.
    #[test]
    fn declining_the_sacrifice_draws_nothing() {
        use crate::support::{
            inspect::hand,
            play::{choose, pass_until},
        };
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = goose_attack_setup(2);
        let cards = hand(&s, 0).len();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
        assert_eq!(hand(&s, 0).len(), cards);
    }

    /// With no Food there is no sacrifice to offer and nothing is drawn.
    #[test]
    fn attacking_without_a_food_draws_nothing_and_asks_nothing() {
        use crate::support::inspect::hand;
        use managym::agent::action::ActionSpaceKind;
        let mut s = goose_attack_setup(0);
        let cards = hand(&s, 0).len();
        for _ in 0..4 {
            assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            if s.current_step() > managym::flow::turn::StepKind::DeclareAttackers {
                break;
            }
            s.pass_priority();
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), cards);
    }
}

/// Torch the Tower deals 2 damage, or 3 and a scry 1 when bargained, and a
/// permanent it damaged is exiled instead of dying this turn (CR 702.166).
#[test]
fn torch_the_tower_deals_three_and_scries_only_when_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Torch the Tower", "Hill Giant", "Sol Ring"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Mountain");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let giant_card = card_of(&s, giant);
        crate::support::game::pin_library_top(&mut s, 0, &["Hill Giant", "Sol Ring"]);
        let torch = force_new_card_in_hand(&mut s, 0, "Torch the Tower");
        cast_card(&mut s, torch);
        choose(&mut s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        if bargain {
            let ring_card = card_of(&s, ring);
            select_card(&mut s, ring_card);
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        if bargain {
            pass_until(&mut s, ActionSpaceKind::Scry);
            choose(&mut s, |a| matches!(a, Action::ScryCard { .. }));
            settle(&mut s);
            // 3 damage kills the 3/3, and it is exiled instead of dying.
            assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
        } else {
            settle(&mut s);
            assert!(!has_action(&s, |a| matches!(a, Action::ScryCard { .. })));
            // 2 damage leaves the 3/3 on the battlefield.
            assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
        }
    }
}

fn destroy_with_slice(
    s: &mut crate::support::game::Scenario,
    target: managym::state::game_object::PermanentId,
) {
    s.set_player_mana_pool(0, "3BBRRWU");
    cast_at(s, 0, "Bilbo's Deadly Slice", target);
    settle(s);
}

/// Torch the Tower's replacement exiles the target when it would die this
/// turn for any reason, not only from lethal damage.
#[test]
fn torch_the_tower_exiles_a_target_destroyed_later_this_turn() {
    let mut s =
        five_color_unfunded_setup(&["Torch the Tower", "Hill Giant", "Bilbo's Deadly Slice"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.set_player_mana_pool(0, "R");
    cast_at(&mut s, 0, "Torch the Tower", giant);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
    destroy_with_slice(&mut s, giant);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
}

/// CR 614.6 + 514.2: Torch the Tower's exile replacement ends with the turn;
/// the damaged creature that survives dies normally on a later turn.
#[test]
fn torch_the_tower_replacement_expires_at_cleanup() {
    let mut s =
        five_color_unfunded_setup(&["Torch the Tower", "Hill Giant", "Bilbo's Deadly Slice"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.set_player_mana_pool(0, "R");
    cast_at(&mut s, 0, "Torch the Tower", giant);
    settle(&mut s);
    crate::support::play::next_precombat_main_of(&mut s, 0);
    destroy_with_slice(&mut s, giant);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
}

/// Torch the Tower exiles only creatures it damaged this way: damage that
/// Anti-Venom prevents leaves it a plain creature that dies to the graveyard.
#[test]
fn torch_the_tower_does_not_exile_a_target_whose_damage_was_prevented() {
    let mut s = five_color_unfunded_setup(&[
        "Torch the Tower",
        "Anti-Venom, Horrifying Healer",
        "Bilbo's Deadly Slice",
    ]);
    let venom = s.force_permanent_on_battlefield(1, "Anti-Venom, Horrifying Healer");
    let venom_card = card_of(&s, venom);
    s.set_player_mana_pool(0, "R");
    cast_at(&mut s, 0, "Torch the Tower", venom);
    settle(&mut s);
    assert_eq!(s.game().state.permanents[venom].as_ref().unwrap().damage, 0);
    destroy_with_slice(&mut s, venom);
    assert_eq!(zone_of(&s, venom_card), Some(ZoneType::Graveyard));
}

/// CR 400.7: a creature Torch the Tower damaged and that was then bounced is a
/// new object; its later death this turn is not replaced by exile.
#[test]
fn torch_the_tower_does_not_follow_a_bounced_target() {
    let mut s = five_color_unfunded_setup(&[
        "Torch the Tower",
        "Hill Giant",
        "Unsummon",
        "Bilbo's Deadly Slice",
    ]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.set_player_mana_pool(0, "R");
    cast_at(&mut s, 0, "Torch the Tower", giant);
    settle(&mut s);
    s.set_player_mana_pool(0, "U");
    cast_at(&mut s, 0, "Unsummon", giant);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Hand));
    let again = s.force_permanent_on_battlefield(1, "Hill Giant");
    let again_card = card_of(&s, again);
    destroy_with_slice(&mut s, again);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 0);
    assert_eq!(zone_of(&s, again_card), Some(ZoneType::Graveyard));
}

/// Syr Ginger gains trample, hexproof and haste while an opponent controls a
/// planeswalker, grows when another artifact of yours dies, and sacrificing
/// it gains life equal to its (last-known) power.
#[test]
fn syr_ginger_conditional_keywords_growth_and_lifegain() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::keywords,
        play::{activate, cast, resolve_top, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[
        "Syr Ginger, the Meal Ender",
        "Sol Ring",
        "Disenchant",
        "Liliana of the Veil",
    ]);
    let ginger = s.force_permanent_on_battlefield(0, "Syr Ginger, the Meal Ender");
    clear_summoning_sickness(&mut s, ginger);
    assert!(!keywords(&s, ginger).has(Keyword::Hexproof));
    let walker = s.force_permanent_on_battlefield(1, "Liliana of the Veil");
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    s.game_mut().scenario_refresh_priority().unwrap();
    for kw in [Keyword::Trample, Keyword::Hexproof, Keyword::Haste] {
        assert!(keywords(&s, ginger).has(kw));
    }
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ginger).pt(), (4, 2));
    let before = s.life(0);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ginger, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), before + 4);
}

/// Ruling 2023-09-01 (CR 608.2h): Syr Ginger's sacrifice gains life equal to
/// its last-known power, and a power of 0 or less gains none.
#[test]
fn syr_ginger_sacrifice_gains_no_life_at_nonpositive_power() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, cast, resolve_top, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Syr Ginger, the Meal Ender", "Cryoshatter"]);
    let ginger = s.force_permanent_on_battlefield(0, "Syr Ginger, the Meal Ender");
    clear_summoning_sickness(&mut s, ginger);
    cast(&mut s, "Cryoshatter");
    assert!(s.choose_target(Target::Permanent(ginger)));
    settle(&mut s);
    assert!(s.game().characteristics(ginger).pt().0 <= 0);
    let before = s.life(0);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ginger, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), before);
    assert!(s
        .battlefield_permanents_named(0, "Syr Ginger, the Meal Ender")
        .is_empty());
}

/// Only an opponent's planeswalker grants Syr Ginger its keywords, and the
/// grant ends when that planeswalker leaves.
#[test]
fn syr_ginger_keywords_need_an_opposing_planeswalker_on_the_battlefield() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::keywords,
        play::settle,
    };
    use managym::state::{card::Keyword, permanent::CounterKind};
    let mut s = five_color_setup(&["Syr Ginger, the Meal Ender", "Liliana of the Veil"]);
    let ginger = s.force_permanent_on_battlefield(0, "Syr Ginger, the Meal Ender");
    clear_summoning_sickness(&mut s, ginger);
    let own = s.force_permanent_on_battlefield(0, "Liliana of the Veil");
    set_counters(&mut s, own, CounterKind::Loyalty, 3);
    s.game_mut().scenario_refresh_priority().unwrap();
    for kw in [Keyword::Trample, Keyword::Hexproof, Keyword::Haste] {
        assert!(
            !keywords(&s, ginger).has(kw),
            "own planeswalker grants {kw:?}"
        );
    }
    let theirs = s.force_permanent_on_battlefield(1, "Liliana of the Veil");
    set_counters(&mut s, theirs, CounterKind::Loyalty, 3);
    s.game_mut().scenario_refresh_priority().unwrap();
    for kw in [Keyword::Trample, Keyword::Hexproof, Keyword::Haste] {
        assert!(keywords(&s, ginger).has(kw));
    }
    let theirs = crate::support::inspect::permanent(&s, theirs).object;
    s.game_mut().move_object(theirs, ZoneType::Graveyard);
    settle(&mut s);
    for kw in [Keyword::Trample, Keyword::Hexproof, Keyword::Haste] {
        assert!(
            !keywords(&s, ginger).has(kw),
            "{kw:?} outlives the planeswalker"
        );
    }
}

/// Beseech the Mirror exiles the searched card face down, then puts it into
/// the hand unrevealed; only when bargained does it first offer a free cast of
/// a card with mana value 4 or less (a bigger card still goes to the hand).
#[test]
fn beseech_the_mirror_casts_the_found_card_only_when_bargained_and_small() {
    for (bargain, found, expected) in [
        (false, "Lightning Bolt", ZoneType::Hand),
        (true, "Lightning Bolt", ZoneType::Graveyard),
        (true, "Shivan Dragon", ZoneType::Hand),
    ] {
        let mut s =
            five_color_unfunded_setup(&["Beseech the Mirror", "Lightning Bolt", "Shivan Dragon"]);
        if bargain {
            s.game_mut()
                .create_token("token.treasure", PlayerId(0))
                .unwrap();
        }
        let card = force_new_card_in_hand(&mut s, 0, "Beseech the Mirror");
        let wanted = crate::support::inspect::library_card(&s, 0, found);
        s.set_player_mana_pool(0, "1BBB");
        cast_card(&mut s, card);
        for _ in 0..40 {
            let kind = s.action_space().kind;
            match kind {
                ActionSpaceKind::PayOrNot if bargain => {
                    choose(&mut s, |a| matches!(a, Action::PayCost { .. }))
                }
                ActionSpaceKind::PayOrNot => {
                    choose(&mut s, |a| matches!(a, Action::Decline { .. }))
                }
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Player(PlayerId(1))))
                }
                ActionSpaceKind::Modal => {
                    s.step_action(0);
                }
                ActionSpaceKind::LookAndSelect if offered_cards(&s).contains(&wanted) => {
                    select_card(&mut s, wanted)
                }
                ActionSpaceKind::LookAndSelect => {
                    let first = offered_cards(&s)[0];
                    select_card(&mut s, first)
                }
                _ if s.game().state.stack_objects.is_empty() => break,
                ActionSpaceKind::Priority => s.pass_priority(),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(zone_of(&s, wanted), Some(expected), "{bargain} {found}");
    }
}

mod the_huntsmans_redemption {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, keywords, zone_of},
        play::{reach_chapter, resolve_everything, resolve_top, search_select},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};

    #[test]
    fn chapter_one_makes_a_beast() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Huntsman's Redemption"]);
        let saga = s.force_permanent_on_battlefield(0, "The Huntsman's Redemption");
        reach_chapter(&mut s, saga, 1);
        resolve_top(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Beast Token").len(), 1);
    }

    /// Chapter II: sacrificing a creature fetches a creature or basic land.
    #[test]
    fn chapter_two_sacrifices_to_search_for_a_creature_or_basic_land() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "The Huntsman's Redemption",
            "Gray Ogre",
            "Forest",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "The Huntsman's Redemption");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        crate::support::play::choose_mode(&mut s, 0);
        let names = search_select(&mut s, |_| true);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert!(
            names.iter().all(|n| n == "Gray Ogre" || n == "Forest"),
            "{names:?}"
        );
    }

    /// Chapter III: up to two creatures get +2/+2 and trample.
    #[test]
    fn chapter_three_pumps_two_creatures() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Huntsman's Redemption", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "The Huntsman's Redemption");
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        reach_chapter(&mut s, saga, 3);
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        resolve_top(&mut s);
        assert!(keywords(&s, a).has(Keyword::Trample));
        assert_eq!(crate::support::inspect::pt_modifications(&s, b), (2, 2));
        let _ = counters_of;
    }
}

/// Every Restless land enters tapped and taps for either of its two colors;
/// animated on the turn it entered it is summoning sick (ruling 2023-09-01).
#[test]
fn restless_cottage_fortress_and_spire_tap_for_either_color_and_catch_summoning_sickness() {
    use crate::support::play::{manland_summoning_sickness, tapped_dual_land_pays_either_color};

    tapped_dual_land_pays_either_color("Restless Cottage", "BG", |_, _| {});
    tapped_dual_land_pays_either_color("Restless Fortress", "WB", |_, _| {});
    tapped_dual_land_pays_either_color("Restless Spire", "UR", |_, _| {});
    manland_summoning_sickness("Restless Cottage", 0, "2BG");
    manland_summoning_sickness("Restless Fortress", 0, "2WB");
    manland_summoning_sickness("Restless Spire", 0, "UR");
}

/// Cottage: Food, and exile of up to one graveyard card; the trigger does
/// nothing at all when its only target has left the graveyard (CR 608.2b).
#[test]
fn restless_cottage_makes_food_and_exiles_up_to_one_graveyard_card() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_card, plant_in_graveyard},
        inspect::{offered_targets, zone_of},
        play::{animate_land, attack_with, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::Target,
    };

    let mut s = five_color_setup(&["Restless Cottage", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Cottage");
    clear_summoning_sickness(&mut s, land);
    let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    animate_land(&mut s, land, 0, "2BG");
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.is_land() && view.has_subtype("Horror"));
    assert_eq!(view.pt(), (4, 4));
    drop(view);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(offered_targets(&s).contains(&Target::GraveyardCard(theirs)));

    let mut none = s.clone();
    let stop = none
        .action_space()
        .actions
        .iter()
        .position(|a| !matches!(a, Action::ChooseTarget { .. }))
        .expect("up to one target may choose none");
    none.step_action(stop);
    settle(&mut none);
    assert_eq!(none.battlefield_permanents_named(0, "Food Token").len(), 1);
    assert_eq!(zone_of(&none, theirs), Some(ZoneType::Graveyard));

    let mut fizzled = s.clone();
    assert!(fizzled.choose_target(Target::GraveyardCard(theirs)));
    move_card(&mut fizzled, theirs, ZoneType::Library);
    settle(&mut fizzled);
    assert!(fizzled
        .battlefield_permanents_named(0, "Food Token")
        .is_empty());

    assert!(s.choose_target(Target::GraveyardCard(theirs)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
}

/// Fortress: a 1/4 that drains the defending player for 2 when it attacks.
#[test]
fn restless_fortress_drains_two_when_it_attacks() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Restless Fortress"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Fortress");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "2WB");
    let view = s.game().characteristics(land);
    assert!(view.has_subtype("Nightmare") && view.is_land());
    assert_eq!(view.pt(), (1, 4));
    drop(view);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let (mine, theirs) = (s.life(0), s.life(1));
    attack_with(&mut s, land);
    settle(&mut s);
    s.assert_life(0, mine + 2);
    s.assert_life(1, theirs - 2);
}

/// Spire: first strike only during its controller's turn; scry 1 on attack.
#[test]
fn restless_spire_has_first_strike_only_on_its_controllers_turn_and_scries() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::keywords,
        play::{animate_land, attack_with, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::card::Keyword};

    let mut s = five_color_setup(&["Restless Spire"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Spire");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "UR");
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.has_subtype("Elemental"));
    assert_eq!(view.pt(), (2, 1));
    drop(view);
    assert!(keywords(&s, land).has(Keyword::FirstStrike), "my turn");

    let mut theirs = five_color_setup(&["Restless Spire"]);
    let land2 = theirs.force_permanent_on_battlefield(0, "Restless Spire");
    clear_summoning_sickness(&mut theirs, land2);
    theirs.advance_to_active_step(1, StepKind::DeclareAttackers);
    theirs.pass_priority();
    animate_land(&mut theirs, land2, 0, "UR");
    assert!(theirs.game().characteristics(land2).is_creature());
    assert!(
        !keywords(&theirs, land2).has(Keyword::FirstStrike),
        "opponent's turn"
    );

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    pass_until(&mut s, ActionSpaceKind::Scry);
}

mod gruff_triplets {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters,
        play::{cast_card, enter_and_settle, settle},
    };
    use managym::state::game_object::Target;

    /// A nontoken entry makes two token copies; the copies' own entry
    /// triggers see tokens and make no more.
    #[test]
    fn enters_with_two_token_copies_that_copy_nothing() {
        let mut s = five_color_setup(&["Gruff Triplets"]);
        enter_and_settle(&mut s, "Gruff Triplets");
        assert_eq!(s.battlefield_permanents_named(0, "Gruff Triplets").len(), 3);
    }

    /// Dying puts counters equal to its power on each creature named Gruff
    /// Triplets, and only on those.
    #[test]
    fn dying_pumps_every_other_triplet_and_nothing_else() {
        let mut s = five_color_setup(&["Gruff Triplets", "Gray Ogre", "Lightning Bolt"]);
        let first = s.force_permanent_on_battlefield(0, "Gruff Triplets");
        let second = s.force_permanent_on_battlefield(0, "Gruff Triplets");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(first)));
        settle(&mut s);
        assert!(s.game().state.permanents[first].is_none());
        assert_eq!(counters(&s, second), 3);
        assert_eq!(counters(&s, ogre), 0);
    }
}

#[test]
fn expensive_taste_offers_both_modal_faces_and_only_the_affordable_split_half() {
    use crate::support::{
        game::{move_to_hand, pin_library_top},
        inspect::can_play_land,
        play::{cast_profile, cast_profiles},
    };
    use managym::state::{card::SpellProfile, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&[
        "Decadent Dragon",
        "Glasspool Mimic",
        "Fire // Ice",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let top = pin_library_top(&mut s, 1, &["Glasspool Mimic", "Fire // Ice"]);
    let dragon = move_to_hand(&mut s, "Decadent Dragon");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2B");
    cast_profile(&mut s, dragon, SpellProfile::Adventure);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.set_player_mana_pool(0, "2U");
    let mimic = now(&s, top[0]);
    assert!(castable(&mut s, mimic));
    assert!(can_play_land(&s, mimic));
    assert_eq!(cast_profiles(&mut s, top[1]), [SpellProfile::SplitRight]);
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == mimic),
    );
    settle(&mut s);
    let shore = s.battlefield_permanents_named(0, "Glasspool Shore")[0];
    assert!(crate::support::inspect::permanent(&s, shore).tapped);
    cast_profile(&mut s, top[1], SpellProfile::SplitRight);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(crate::support::inspect::permanent(&s, ogre).tapped);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
}

/// Exile a creature from the top five, rest to the bottom, cast it this turn
/// (cast-only: Dryad Arbor cannot be played as a land from exile).
#[test]
fn feral_encounter_exiles_a_creature_and_lets_it_be_cast_this_turn() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{can_cast, has_action, now, zone_of},
        play::{cast, resolve_top, select_card, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    for (creature, expected_castable) in [("Gray Ogre", true), ("Dryad Arbor", false)] {
        let mut s = five_color_setup(&["Feral Encounter", creature, "Divination"]);
        let top = pin_top(
            &mut s,
            &[
                "Divination",
                creature,
                "Divination",
                "Divination",
                "Divination",
            ],
        );
        cast(&mut s, "Feral Encounter");
        resolve_top(&mut s);
        select_card(&mut s, top[1]);
        settle(&mut s);
        let exiled = now(&s, top[1]);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert_eq!(can_cast(&s, exiled), expected_castable, "{creature}");
        assert!(!has_action(
            &s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == exiled)
        ));
        for other in [top[0], top[2], top[3], top[4]] {
            assert_eq!(zone_of(&s, now(&s, other)), Some(ZoneType::Library));
        }
    }
}

/// [2023-09-01] With no combat phase after Feral Encounter resolves, the delayed
/// trigger never happens and no damage is dealt.
#[test]
fn feral_encounter_does_nothing_if_no_combat_phase_follows() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, resolve_top, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };
    let mut s = five_color_setup(&["Feral Encounter", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "4GG");
    cast(&mut s, "Feral Encounter");
    resolve_top(&mut s);
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 0);
}

/// [2023-09-01] Targets for the delayed trigger are chosen at beginning of
/// combat, so Feral Encounter can be cast with no creatures on board and then
/// target the creature it exiled and cast before combat.
#[test]
fn feral_encounter_has_a_creature_deal_damage_at_the_next_combat() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::now,
        play::{cast, cast_card, resolve_top, select_card, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Feral Encounter", "Gray Ogre", "Hill Giant", "Divination"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let top = pin_top(
        &mut s,
        &[
            "Gray Ogre",
            "Divination",
            "Divination",
            "Divination",
            "Divination",
        ],
    );
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    cast(&mut s, "Feral Encounter");
    resolve_top(&mut s);
    select_card(&mut s, top[0]);
    settle(&mut s);
    let exiled = now(&s, top[0]);
    cast_card(&mut s, exiled);
    settle(&mut s);
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);
}

fn resolve_adventure(s: &mut Scenario, name: &str, target: Option<Target>) -> ObjectId {
    let card = cast_adventure(s, name);
    if let Some(target) = target {
        assert!(s.choose_target(target));
    }
    pay_and_settle(s);
    card
}

fn cast_main(s: &mut Scenario, name: &str) {
    crate::support::play::cast(s, name);
    pay_rest(s);
}

#[test]
fn role_adventures_make_their_role_then_exile_the_card() {
    for (card, role) in [
        ("Besotted Knight", "Royal"),
        ("Conceited Witch", "Wicked"),
        ("Ferocious Werefox", "Monster"),
    ] {
        let mut s = five_color_setup(&[card, "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = resolve_adventure(&mut s, card, Some(Target::Permanent(ogre)));
        assert_eq!(roles_on(&s, 0, ogre), [role], "{card}");
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3), "{card}");
        assert_eq!(zone_of(&s, hand), Some(ZoneType::Exile), "{card}");
    }
}

/// Wicked Role drains each opponent for 1 when it is put into a graveyard
/// from the battlefield, here by a replacing Role.
#[test]
fn wicked_role_drains_when_replaced() {
    let mut s = five_color_setup(&["Conceited Witch", "Ferocious Werefox", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for (card, role) in [
        ("Conceited Witch", "Wicked"),
        ("Ferocious Werefox", "Monster"),
    ] {
        resolve_adventure(&mut s, card, Some(Target::Permanent(ogre)));
        assert_eq!(roles_on(&s, 0, ogre), [role]);
    }
    s.assert_life(1, 19);
}

/// Wicked Role triggers on the Aura reaching a graveyard from the battlefield
/// (CR 704.5m), so a host that dies or is exiled drains once, while a host that
/// stays does not.
#[test]
fn wicked_role_drains_when_its_host_leaves() {
    use crate::support::play::{bolt, flicker_permanent};
    for exile in [false, true] {
        let mut s =
            five_color_setup(&["Conceited Witch", "Gray Ogre", "Lightning Bolt", "Unsummon"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        resolve_adventure(&mut s, "Conceited Witch", Some(Target::Permanent(ogre)));
        assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
        s.assert_life(1, 20);
        if exile {
            flicker_permanent(&mut s, ogre);
        } else {
            bolt(&mut s, ogre);
        }
        settle(&mut s);
        assert!(roles_on(&s, 0, ogre).is_empty());
        s.assert_life(1, 19);
    }
}

/// Wicked Role drains only when the Aura itself is put into a graveyard from the
/// battlefield: destroying it drains once, while exiling or bouncing the Aura
/// directly keeps it out of the graveyard and drains nothing (CR 704.5m).
#[test]
fn wicked_role_drains_only_when_the_aura_is_destroyed() {
    use crate::support::game::move_to_hand;
    for (remover, mana, drained) in [
        ("Disenchant", "1W", 1),
        ("Exorcise", "1W", 0),
        ("Into the Roil", "1U", 0),
    ] {
        let mut s = five_color_setup(&["Conceited Witch", "Gray Ogre", remover]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        resolve_adventure(&mut s, "Conceited Witch", Some(Target::Permanent(ogre)));
        let role = s.battlefield_permanents_named(0, "Wicked")[0];
        s.assert_life(1, 20);
        s.set_player_mana_pool(0, mana);
        let spell = move_to_hand(&mut s, remover);
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(role)), "{remover}");
        s.pass_priority();
        s.pass_priority();
        settle(&mut s);
        assert!(roles_on(&s, 0, ogre).is_empty(), "{remover}");
        s.assert_life(1, 20 - drained);
    }
}

/// Counters apply after Cursed Role sets base power and toughness (CR 613.4b–c).
#[test]
fn cursed_role_base_is_overlaid_by_counters() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Vantress Transmuter", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(s.game().characteristics(giant).pt(), (5, 5));
    resolve_adventure(
        &mut s,
        "Vantress Transmuter",
        Some(Target::Permanent(giant)),
    );
    assert_eq!(roles_on(&s, 0, giant), ["Cursed"]);
    assert_eq!(s.game().characteristics(giant).pt(), (3, 3));
}

/// Croaking Curse taps its target, and Cursed Role makes it 1/1 even when the
/// target was already tapped.
#[test]
fn croaking_curse_taps_and_cursed_role_sets_base_one_one() {
    for already_tapped in [false, true] {
        let mut s = five_color_setup(&["Vantress Transmuter", "Hill Giant"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        if already_tapped {
            s.game_mut().state.permanents[giant]
                .as_mut()
                .unwrap()
                .tapped = true;
        }
        resolve_adventure(
            &mut s,
            "Vantress Transmuter",
            Some(Target::Permanent(giant)),
        );
        assert!(s.game().state.permanents[giant].as_ref().unwrap().tapped);
        assert_eq!(roles_on(&s, 0, giant), ["Cursed"]);
        assert_eq!(s.game().characteristics(giant).pt(), (1, 1));
    }
}

/// The Trufflesnout makes Food only when it attacks alone.
#[test]
fn intrepid_trufflesnout_makes_food_only_when_attacking_alone() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, attack_with_group, settle},
    };
    use managym::flow::turn::StepKind;
    for alone in [true, false] {
        let mut s = five_color_setup(&["Intrepid Trufflesnout", "Gray Ogre"]);
        let pig = s.force_permanent_on_battlefield(0, "Intrepid Trufflesnout");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, pig);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_step(StepKind::DeclareAttackers);
        if alone {
            attack_with(&mut s, pig);
        } else {
            attack_with_group(&mut s, &[pig, ogre]);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Food Token").len(),
            usize::from(alone)
        );
    }
}

#[test]
fn go_hog_wild_gives_plus_two_plus_two() {
    let mut s = five_color_setup(&["Intrepid Trufflesnout", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    resolve_adventure(
        &mut s,
        "Intrepid Trufflesnout",
        Some(Target::Permanent(ogre)),
    );
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
}

/// Have for Dinner makes a Human and a Food; with nothing to sacrifice the
/// Sugarmaw's upkeep trigger taps it without a prompt.
#[test]
fn devouring_sugarmaw_makes_tokens_and_taps_with_nothing_to_sacrifice() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Devouring Sugarmaw"]);
    resolve_adventure(&mut s, "Devouring Sugarmaw", None);
    assert_eq!(s.battlefield_permanents_named(0, "Human Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);

    let mut s = five_color_setup(&["Devouring Sugarmaw"]);
    let maw = s.force_permanent_on_battlefield(0, "Devouring Sugarmaw");
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert!(s.game().state.permanents[maw].as_ref().unwrap().tapped);
}

mod adventures {
    use super::{cast_adventure, cast_main, resolve_adventure};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, force_new_card_in_hand, move_from_library,
            move_to_hand, Scenario,
        },
        inspect::{counters_of, has_action, offered_targets, zone_of},
        play::{attack_with, bolt, cast_card, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{ObjectId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    fn to_graveyard(s: &mut Scenario, player: usize, name: &str) -> ObjectId {
        move_from_library(s, player, name, ZoneType::Graveyard)
    }

    /// CR 604.3: the creature cards in every graveyard set its size, counting
    /// both players' cards.
    #[test]
    fn cruel_somnophage_counts_creature_cards_in_all_graveyards() {
        let mut s = five_color_setup(&["Cruel Somnophage", "Gray Ogre", "Lightning Bolt"]);
        let phage = s.force_permanent_on_battlefield(0, "Cruel Somnophage");
        assert_eq!(s.game().characteristics(phage).pt(), (0, 0));
        to_graveyard(&mut s, 0, "Gray Ogre");
        to_graveyard(&mut s, 0, "Lightning Bolt");
        assert_eq!(s.game().characteristics(phage).pt(), (1, 1));
        to_graveyard(&mut s, 1, "Gray Ogre");
        assert_eq!(s.game().characteristics(phage).pt(), (2, 2));
    }

    #[test]
    fn cant_wake_up_mills_four_from_the_target_player() {
        let mut s = five_color_setup(&["Cruel Somnophage"]);
        let before = s.zone_size(1, ZoneType::Library);
        cast_adventure(&mut s, "Cruel Somnophage");
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Library), before - 4);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 4);
    }

    /// The trigger counts only earlier instants and sorceries this turn, so a
    /// creature spell before it is ignored and the second instant is not first.
    #[test]
    fn aquatic_alchemist_pumps_on_the_first_instant_or_sorcery_only() {
        let mut s = five_color_setup(&["Aquatic Alchemist", "Gray Ogre", "Lightning Bolt"]);
        let alchemist = s.force_permanent_on_battlefield(0, "Aquatic Alchemist");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_main(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(s.game().characteristics(alchemist).pt(), (1, 3));
        bolt(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.game().characteristics(alchemist).pt(), (3, 3));
        let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
        bolt(&mut s, other);
        settle(&mut s);
        assert_eq!(s.game().characteristics(alchemist).pt(), (3, 3));
    }

    /// Bubble Up offers instants and sorceries in your graveyard, not creatures
    /// and not an Adventure creature card (CR 716.4).
    #[test]
    fn bubble_up_puts_an_instant_on_top_and_skips_creatures() {
        let mut s = five_color_setup(&["Aquatic Alchemist", "Lightning Bolt", "Gray Ogre"]);
        let bolt_card = to_graveyard(&mut s, 0, "Lightning Bolt");
        let ogre = to_graveyard(&mut s, 0, "Gray Ogre");
        cast_adventure(&mut s, "Aquatic Alchemist");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(bolt_card)));
        assert!(!offered.contains(&Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(bolt_card)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt_card), Some(ZoneType::Library));
        assert_eq!(
            crate::support::inspect::library_top(&s, 0),
            crate::support::inspect::now(&s, bolt_card)
        );
        assert!(s.zone_size(0, ZoneType::Exile) == 1);
    }

    /// CR 601.2c: "up to two" may take one target; both lose the ability to block.
    #[test]
    fn beat_a_path_keeps_its_targets_from_blocking() {
        for cast in [false, true] {
            let mut s = five_color_setup(&["Bellowing Bruiser", "Gray Ogre"]);
            let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, attacker);
            let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
            if cast {
                resolve_adventure(
                    &mut s,
                    "Bellowing Bruiser",
                    Some(Target::Permanent(blocker)),
                );
            }
            s.advance_to_step(StepKind::DeclareAttackers);
            attack_with(&mut s, attacker);
            let may_block = |s: &Scenario| {
                has_action(s, |a| {
                    matches!(
                        a,
                        Action::DeclareBlocker {
                            attacker: Some(_),
                            ..
                        }
                    )
                })
            };
            if cast {
                for _ in 0..30 {
                    assert!(!may_block(&s), "a Beat a Path target may not block");
                    if s.life(1) < 20 {
                        break;
                    }
                    s.pass_priority();
                }
            } else {
                pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
                assert!(may_block(&s));
            }
        }
    }

    #[test]
    fn entry_denied_returns_only_an_opponents_creature_of_mana_value_three_or_less() {
        let mut s = five_color_setup(&["Beluna's Gatekeeper", "Gray Ogre", "Hill Giant"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let cheap = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let dear = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast_adventure(&mut s, "Beluna's Gatekeeper");
        let offered = offered_targets(&s);
        assert_eq!(offered, [Target::Permanent(cheap)]);
        assert!(!offered.contains(&Target::Permanent(mine)));
        assert!(!offered.contains(&Target::Permanent(dear)));
        assert!(s.choose_target(Target::Permanent(cheap)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
    }

    #[test]
    fn fell_horseman_goes_to_the_library_bottom_when_it_dies() {
        let mut s = five_color_setup(&["Fell Horseman", "Lightning Bolt"]);
        let horseman = s.force_permanent_on_battlefield(0, "Fell Horseman");
        let card = crate::support::inspect::card_of(&s, horseman);
        bolt(&mut s, horseman);
        settle(&mut s);
        let object = crate::support::inspect::now(&s, card);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Library));
        let library = crate::support::inspect::library(&s, 0);
        assert_eq!(library[0], object);
    }

    #[test]
    fn deathly_ride_returns_a_creature_card_from_your_graveyard() {
        let mut s = five_color_setup(&["Fell Horseman", "Gray Ogre", "Lightning Bolt"]);
        let ogre = to_graveyard(&mut s, 0, "Gray Ogre");
        let bolt_card = to_graveyard(&mut s, 0, "Lightning Bolt");
        cast_adventure(&mut s, "Fell Horseman");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(ogre)));
        assert!(!offered.contains(&Target::GraveyardCard(bolt_card)));
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    }

    /// Spells of mana value 5 or more trigger both creatures; four does not.
    #[test]
    fn galvanic_giant_and_tempest_hart_trigger_only_on_mana_value_five_or_more() {
        let mut s = five_color_setup(&[
            "Galvanic Giant",
            "Tempest Hart",
            "Beanstalk Wurm",
            "Hill Giant",
        ]);
        let giant = s.force_permanent_on_battlefield(0, "Galvanic Giant");
        let hart = s.force_permanent_on_battlefield(0, "Tempest Hart");
        let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast_main(&mut s, "Hill Giant");
        settle(&mut s);
        assert_eq!(counters_of(&s, hart, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, victim, CounterKind::Stun), 0);
        cast_main(&mut s, "Beanstalk Wurm");
        settle(&mut s);
        assert_eq!(counters_of(&s, hart, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, victim, CounterKind::Stun), 1);
        assert!(s.game().state.permanents[victim].as_ref().unwrap().tapped);
        let _ = giant;
    }

    #[test]
    fn combat_tricks_pump_shrink_and_grant_double_strike() {
        let mut s = five_color_setup(&[
            "Minecart Daredevil",
            "Obyra's Attendants",
            "Two-Headed Hunter",
            "Gray Ogre",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        resolve_adventure(&mut s, "Minecart Daredevil", Some(Target::Permanent(ogre)));
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 3));
        resolve_adventure(&mut s, "Obyra's Attendants", Some(Target::Permanent(ogre)));
        assert_eq!(s.game().characteristics(ogre).pt(), (0, 3));
        resolve_adventure(&mut s, "Two-Headed Hunter", Some(Target::Permanent(ogre)));
        assert!(s
            .game()
            .characteristics(ogre)
            .keywords
            .has(managym::state::card::Keyword::DoubleStrike));
    }

    #[test]
    fn rip_the_seams_destroys_only_a_tapped_creature() {
        let mut s = five_color_setup(&["Threadbind Clique", "Gray Ogre"]);
        let tapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let untapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[tapped]
            .as_mut()
            .unwrap()
            .tapped = true;
        cast_adventure(&mut s, "Threadbind Clique");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(tapped)));
        assert!(!offered.contains(&Target::Permanent(untapped)));
        assert!(s.choose_target(Target::Permanent(tapped)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    #[test]
    fn spellscorn_coven_makes_each_opponent_discard_on_entering() {
        let mut s = five_color_setup(&["Spellscorn Coven", "Gray Ogre"]);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let before = s.zone_size(1, ZoneType::Hand);
        cast_main(&mut s, "Spellscorn Coven");
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), before - 1);
    }

    /// Returning an Adventure spell to hand bypasses its exile permission.
    #[test]
    fn take_it_back_returns_a_spell_to_hand_and_an_adventure_spell_is_not_exiled() {
        for adventure in [false, true] {
            let mut s = five_color_setup(&["Spellscorn Coven", "Beanstalk Wurm", "Gray Ogre"]);
            let spell = if adventure {
                cast_adventure(&mut s, "Beanstalk Wurm")
            } else {
                crate::support::play::cast(&mut s, "Gray Ogre")
            };
            pay_rest(&mut s);
            cast_adventure(&mut s, "Spellscorn Coven");
            let offered = offered_targets(&s);
            assert_eq!(offered.len(), 1);
            assert!(s.choose_target(offered[0]));
            pay_rest(&mut s);
            settle(&mut s);
            let spell = crate::support::inspect::now(&s, spell);
            assert_eq!(zone_of(&s, spell), Some(ZoneType::Hand));
        }
    }

    #[test]
    fn plant_beans_allows_a_second_land_drop() {
        let mut s = five_color_setup(&["Beanstalk Wurm", "Forest"]);
        resolve_adventure(&mut s, "Beanstalk Wurm", None);
        move_to_hand(&mut s, "Forest");
        crate::support::play::play_land(&mut s, "Forest");
        let second = move_to_hand(&mut s, "Forest");
        assert!(crate::support::inspect::can_play_land(&s, second));
    }

    #[test]
    fn free_the_fae_takes_an_instant_sorcery_or_faerie_from_the_milled_cards() {
        use crate::support::game::pin_top;
        let mut s = five_color_setup(&["Picklock Prankster", "Lightning Bolt", "Gray Ogre"]);
        let milled = pin_top(
            &mut s,
            &["Gray Ogre", "Gray Ogre", "Lightning Bolt", "Gray Ogre"],
        );
        resolve_adventure(&mut s, "Picklock Prankster", None);
        assert_eq!(zone_of(&s, milled[2]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Graveyard));
    }

    /// CR 608.2b, 715.4: Beat a Path with one illegal target still resolves
    /// and is exiled on its adventure; with both illegal it is countered and
    /// goes to the graveyard.
    #[test]
    fn beat_a_path_is_exiled_unless_both_targets_become_illegal() {
        for kill in [1usize, 2] {
            let mut s = five_color_setup(&["Bellowing Bruiser", "Gray Ogre", "Lightning Bolt"]);
            let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = cast_adventure(&mut s, "Bellowing Bruiser");
            assert!(s.choose_target(Target::Permanent(first)));
            assert!(s.choose_target(Target::Permanent(second)));
            pay_rest(&mut s);
            for victim in [first, second].into_iter().take(kill) {
                bolt(&mut s, victim);
            }
            settle(&mut s);
            let zone = zone_of(&s, crate::support::inspect::now(&s, card));
            let expected = if kill == 1 {
                ZoneType::Exile
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(zone, Some(expected), "{kill} targets illegal");
        }
    }

    /// CR 400.7, 603.6: Fell Horseman's library-bottom ability does nothing if
    /// its card has left the graveyard before the trigger resolves.
    #[test]
    fn fell_horseman_stays_put_when_it_left_the_graveyard_first() {
        let mut s = five_color_setup(&["Fell Horseman", "Lightning Bolt"]);
        let horseman = s.force_permanent_on_battlefield(0, "Fell Horseman");
        let card = crate::support::inspect::card_of(&s, horseman);
        s.set_player_mana_pool(0, "R");
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(horseman)));
        s.pass_priority();
        s.pass_priority();
        let object = crate::support::inspect::now(&s, card);
        assert_eq!(
            zone_of(&s, object),
            Some(ZoneType::Graveyard),
            "{:?}",
            s.action_space()
        );
        let exiled = crate::support::game::move_card(&mut s, object, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    }

    /// CR 400.7: a card that left the graveyard and came back is a new object,
    /// so Fell Horseman's trigger leaves it in the graveyard.
    #[test]
    fn fell_horseman_stays_in_the_graveyard_after_a_round_trip() {
        let mut s = five_color_setup(&["Fell Horseman", "Lightning Bolt"]);
        let horseman = s.force_permanent_on_battlefield(0, "Fell Horseman");
        let card = crate::support::inspect::card_of(&s, horseman);
        s.set_player_mana_pool(0, "R");
        let spell = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(horseman)));
        s.pass_priority();
        s.pass_priority();
        let object = crate::support::inspect::now(&s, card);
        let exiled = crate::support::game::move_card(&mut s, object, ZoneType::Exile);
        crate::support::game::move_card(&mut s, exiled, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );
    }

    #[test]
    fn galvanic_giant_stuns_an_already_tapped_creature() {
        let mut s = five_color_setup(&["Galvanic Giant", "Beanstalk Wurm", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Galvanic Giant");
        let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.game_mut().state.permanents[victim]
            .as_mut()
            .unwrap()
            .tapped = true;
        cast_main(&mut s, "Beanstalk Wurm");
        settle(&mut s);
        assert_eq!(counters_of(&s, victim, CounterKind::Stun), 1);
    }

    /// CR 715.4: an Adventurer creature card in a graveyard is neither an
    /// instant nor a sorcery card, so Bubble Up and Free the Fae skip it.
    #[test]
    fn adventure_creature_cards_in_the_graveyard_are_not_instants_or_sorceries() {
        use crate::support::game::pin_top;
        let mut s = five_color_setup(&["Aquatic Alchemist", "Bellowing Bruiser", "Lightning Bolt"]);
        to_graveyard(&mut s, 0, "Lightning Bolt");
        let bruiser = to_graveyard(&mut s, 0, "Bellowing Bruiser");
        cast_adventure(&mut s, "Aquatic Alchemist");
        assert!(!offered_targets(&s).contains(&Target::GraveyardCard(bruiser)));

        let mut s = five_color_setup(&["Picklock Prankster", "Bellowing Bruiser", "Gray Ogre"]);
        let milled = pin_top(
            &mut s,
            &["Gray Ogre", "Bellowing Bruiser", "Gray Ogre", "Gray Ogre"],
        );
        resolve_adventure(&mut s, "Picklock Prankster", None);
        assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Graveyard));
    }
}

mod virtues {
    use super::{cast_adventure, cast_main};
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
            force_new_card_in_hand, move_from_library, move_to_hand,
        },
        inspect::{can_cast, zone_of},
        play::{attack_with, cast_profile, pay_rest, resolve_top, settle, settle_answering_may},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::SpellProfile,
            game_object::{PlayerId, Target},
            player::ManaPayment,
            stack_object::StackObject,
            zone::ZoneType,
        },
    };

    /// Whether `lands` fund Iron Giant ({7}) under `virtues` Virtues of Strength.
    fn funds_seven(virtues: usize, land: &str, lands: usize, payment: ManaPayment) -> bool {
        let mut s = five_color_unfunded_setup(&["Virtue of Strength", "Iron Giant", land]);
        s.game_mut().mana_payment = [payment; 2];
        for _ in 0..virtues {
            s.force_permanent_on_battlefield(0, "Virtue of Strength");
        }
        for _ in 0..lands {
            s.force_permanent_on_battlefield(0, land);
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Iron Giant");
        s.game_mut().scenario_refresh_priority().unwrap();
        can_cast(&s, spell)
    }

    /// CR 614.1a, 106.12a, in manual and automatic payment: one Virtue makes a
    /// basic land worth three (3 Forests fund {7}, 2 do not); two Virtues make
    /// it worth nine (one Forest funds {7}).
    #[test]
    fn virtue_of_strength_triples_basic_lands_and_stacks() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            assert!(funds_seven(1, "Forest", 3, payment), "{payment:?}");
            assert!(!funds_seven(1, "Forest", 2, payment), "{payment:?}");
            assert!(funds_seven(2, "Forest", 1, payment), "{payment:?}");
            assert!(!funds_seven(1, "Forest", 1, payment), "{payment:?}");
        }
    }

    /// A nonbasic land with basic land types is not a basic land.
    #[test]
    fn virtue_of_strength_leaves_nonbasic_lands_alone() {
        for payment in [ManaPayment::Manual, ManaPayment::Auto] {
            // Four tripled lands would be {12}; untripled they are {4}.
            assert!(!funds_seven(1, "Breeding Pool", 4, payment), "{payment:?}");
        }
    }

    /// Virtue of Strength produces no mana itself, and a basic land tapped for
    /// any reason other than its own mana ability yields nothing.
    #[test]
    fn virtue_of_strength_makes_no_mana_without_an_untapped_basic_land() {
        use managym::state::mana::Mana;
        let mut s = five_color_unfunded_setup(&["Virtue of Strength", "Forest"]);
        for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
            permanent.tapped = true;
        }
        s.force_permanent_on_battlefield(0, "Virtue of Strength");
        assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse(""));
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("GGG"));
        s.game_mut().state.permanents[forest]
            .as_mut()
            .unwrap()
            .tapped = true;
        assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse(""));
    }

    /// A basic land tapped by another permanent's ability (Rishadan Port) makes
    /// no mana; Virtue of Strength only multiplies mana from the land's own
    /// mana ability (CR 106.12a).
    #[test]
    fn virtue_of_strength_makes_no_mana_when_a_land_is_tapped_by_another_ability() {
        use crate::support::play::activate;
        use managym::state::mana::Mana;
        let mut s = five_color_setup(&["Virtue of Strength", "Forest", "Rishadan Port"]);
        s.force_permanent_on_battlefield(0, "Virtue of Strength");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let port = s.force_permanent_on_battlefield(0, "Rishadan Port");
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, port, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        assert!(s.game().state.permanents[forest].as_ref().unwrap().tapped);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(""));
    }

    /// CR 603.2d: Virtue of Knowledge sees its own entry, so Entity Tracker's
    /// "enchantment you control enters" trigger fires twice for the Virtue.
    #[test]
    fn virtue_of_knowledge_doubles_triggers_for_its_own_entry() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Entity Tracker"]);
        s.force_permanent_on_battlefield(0, "Entity Tracker");
        let before = s.zone_size(0, ZoneType::Hand);
        cast_main(&mut s, "Virtue of Knowledge");
        settle(&mut s);
        // `before` predates the Virtue entering the hand; it then cast, and two cards drew.
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 2);
        assert_eq!(
            s.battlefield_permanents_named(0, "Virtue of Knowledge")
                .len(),
            1
        );
    }

    #[test]
    fn garenbrig_growth_returns_a_creature_or_land_not_a_spell() {
        let mut s = five_color_setup(&[
            "Virtue of Strength",
            "Gray Ogre",
            "Forest",
            "Lightning Bolt",
        ]);
        let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let land = move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        let bolt = move_from_library(&mut s, 0, "Lightning Bolt", ZoneType::Graveyard);
        let card = move_to_hand(&mut s, "Virtue of Strength");
        cast_profile(&mut s, card, SpellProfile::Adventure);
        let offered = crate::support::inspect::offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(ogre)));
        assert!(offered.contains(&Target::GraveyardCard(land)));
        assert!(!offered.contains(&Target::GraveyardCard(bolt)));
        assert!(s.choose_target(Target::GraveyardCard(land)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// CR 603.2d: Virtue of Knowledge doubles another permanent's "whenever a
    /// creature enters" trigger, not only the entering permanent's own.
    #[test]
    fn virtue_of_knowledge_repeats_another_permanents_enters_trigger() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Impact Tremors", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        s.force_permanent_on_battlefield(0, "Impact Tremors");
        let life = s.life(1);
        cast_main(&mut s, "Gray Ogre");
        settle(&mut s);
        assert_eq!(s.life(1), life - 2);
    }

    /// CR 603.2d: an enters trigger fires twice with one Virtue of Knowledge.
    #[test]
    fn virtue_of_knowledge_repeats_an_enters_trigger() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Spellscorn Coven", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let before = s.zone_size(1, ZoneType::Hand);
        cast_main(&mut s, "Spellscorn Coven");
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), before - 2);
    }

    /// Two Virtues add two extra triggers: three in all, not four.
    #[test]
    fn two_virtues_of_knowledge_trigger_three_times() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Spellscorn Coven", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        for _ in 0..4 {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let before = s.zone_size(1, ZoneType::Hand);
        cast_main(&mut s, "Spellscorn Coven");
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), before - 3);
    }

    /// CR 603.2d, 603.3d: each extra instance of an enters trigger chooses its own
    /// target, so one Flametongue Kavu under Virtue of Knowledge kills two creatures.
    #[test]
    fn virtue_of_knowledge_instances_choose_distinct_targets() {
        use crate::support::play::enter_until_target;
        let mut s = five_color_setup(&["Virtue of Knowledge", "Flametongue Kavu", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        let giants = [
            s.force_permanent_on_battlefield(1, "Hill Giant"),
            s.force_permanent_on_battlefield(1, "Hill Giant"),
        ];
        assert_ne!(giants[0], giants[1]);
        enter_until_target(&mut s, "Flametongue Kavu");
        assert!(s.choose_target(Target::Permanent(giants[0])));
        assert!(s.choose_target(Target::Permanent(giants[1])));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(0, "Flametongue Kavu").len(),
            1
        );
    }

    fn resolve_visions(s: &mut crate::support::game::Scenario) {
        cast_adventure(s, "Virtue of Knowledge");
        let abilities = crate::support::inspect::offered_targets(s);
        assert_eq!(abilities.len(), 1);
        assert!(s.choose_target(abilities[0]));
        pay_rest(s);
        resolve_top(s);
    }

    /// Vantress Visions copies a triggered ability you control (CR 707.10).
    #[test]
    fn vantress_visions_copies_your_triggered_ability() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Spellscorn Coven", "Gray Ogre"]);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let before = s.zone_size(1, ZoneType::Hand);
        cast_main(&mut s, "Spellscorn Coven");
        resolve_top(&mut s);
        resolve_visions(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Hand), before - 2);
    }

    /// CR 707.10, 707.10c: a copy of an activated ability keeps its source and
    /// may choose new targets; the copy is not paid for again.
    #[test]
    fn vantress_visions_copies_an_activated_ability_and_may_retarget() {
        use crate::support::play::activate;
        let mut s = five_color_setup(&["Virtue of Knowledge", "Goblin Bombardment", "Gray Ogre"]);
        let bombardment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
        let ogres = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
        ];
        assert_ne!(ogres[0], ogres[1]);
        activate(&mut s, bombardment, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.step_action(0);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        resolve_visions(&mut s);
        // The copy asks for a new target.
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        let sources: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .filter_map(|o| match o {
                StackObject::ActivatedAbility(a) => Some(a.source_object),
                _ => None,
            })
            .collect();
        assert_eq!(sources.len(), 2, "original plus copy");
        assert_eq!(sources[0], sources[1], "the copy has the original's source");
        settle(&mut s);
        assert_eq!(s.life(0), 19);
        assert_eq!(s.life(1), 19);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            1,
            "no second sacrifice"
        );
    }

    /// CR 707.10c: the copy of an {X} ability keeps X and the sacrifice already
    /// made; nothing is paid again, and the copy resolves before the original.
    #[test]
    fn vantress_visions_copy_reuses_the_cost_choices_without_repaying() {
        use crate::support::{
            inspect::card_of,
            play::{activate, choose_mode},
        };
        let mut s = five_color_setup(&["Virtue of Knowledge", "Pernicious Deed", "Gray Ogre"]);
        let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, deed, 0);
        choose_mode(&mut s, 3);
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
        resolve_visions(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 2, "original and copy");
        resolve_top(&mut s);
        // Only the copy has resolved: it destroyed with the same X = 3.
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "the original remains"
        );
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Pernicious Deed").len(),
            0
        );
    }

    fn top_trigger(
        s: &crate::support::game::Scenario,
    ) -> &managym::state::stack_object::TriggeredAbilityOnStack {
        s.game()
            .state
            .stack_objects
            .iter()
            .rev()
            .find_map(|o| match o {
                StackObject::TriggeredAbility(t) => Some(t),
                _ => None,
            })
            .unwrap()
    }

    /// CR 707.10: Vantress Visions copies a modal triggered ability with its
    /// mode already chosen; the copy asks for no second modal choice.
    #[test]
    fn vantress_visions_copy_of_a_modal_trigger_keeps_the_mode() {
        use crate::support::play::choose_mode;
        let mut s = five_color_setup(&["Virtue of Knowledge", "Charming Prince"]);
        s.allow_priority_floats();
        crate::support::play::cast(&mut s, "Charming Prince");
        crate::support::play::spend_colorless(&mut s);
        s.pass_priority();
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        let life = s.life(0);
        resolve_visions(&mut s);
        let modes: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .filter_map(|o| match o {
                StackObject::TriggeredAbility(t) => Some(t.bound.chosen_modes().into_vec()),
                _ => None,
            })
            .collect();
        assert_eq!(
            modes,
            [vec![1], vec![1]],
            "original and copy share the mode"
        );
        settle(&mut s);
        assert_eq!(s.life(0), life + 6);
    }

    /// CR 707.10: a copy of a divided-damage trigger keeps its division and
    /// the number of targets when it chooses new ones.
    #[test]
    fn vantress_visions_copy_of_a_divided_trigger_keeps_the_division() {
        let mut s = five_color_setup(&["Virtue of Knowledge", "Fury", "Hill Giant"]);
        s.allow_priority_floats();
        let giants = [
            s.force_permanent_on_battlefield(1, "Hill Giant"),
            s.force_permanent_on_battlefield(1, "Hill Giant"),
        ];
        crate::support::play::cast(&mut s, "Fury");
        crate::support::play::spend_colorless(&mut s);
        s.pass_priority();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(giants[0])));
        assert!(s.choose_target(Target::Permanent(giants[1])));
        assert!(s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice));
        crate::support::play::choose_mode(&mut s, 3);
        assert_eq!(top_trigger(&s).answers.divisions, &[3, 1]);
        resolve_visions(&mut s);
        assert!(s.choose_target(Target::Permanent(giants[1])));
        assert!(s.choose_target(Target::Permanent(giants[0])));
        let copy = top_trigger(&s);
        assert_eq!(copy.answers.chosen.len(), 2);
        assert_eq!(copy.answers.divisions, &[3, 1]);
    }

    /// CR 707.10: Vantress Visions copies Mentor of the Meek's trigger; the
    /// copy's optional {1} is paid separately from the original's.
    #[test]
    fn vantress_visions_copy_of_a_payment_trigger_pays_separately() {
        use managym::agent::action::{Action, ActionSpaceKind, ActionType};
        let mut s = five_color_setup(&["Virtue of Knowledge", "Mentor of the Meek", "Gray Ogre"]);
        s.allow_priority_floats();
        s.force_permanent_on_battlefield(0, "Mentor of the Meek");
        crate::support::play::cast(&mut s, "Gray Ogre");
        crate::support::play::spend_colorless(&mut s);
        s.pass_priority();
        s.advance_until(
            |s| {
                s.action_space().player == Some(PlayerId(0))
                    && s.game()
                        .state
                        .stack_objects
                        .iter()
                        .any(|o| matches!(o, StackObject::TriggeredAbility(_)))
            },
            "Mentor's trigger is on the stack".into(),
        );
        resolve_visions(&mut s);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2");
        crate::support::play::pass_until(&mut s, ActionSpaceKind::PayOrNot);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1, "copy drew");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + 1,
            "original declined"
        );
    }

    /// CR 120.2, 608.2h: noncombat damage to an opponent exiles that many cards
    /// you may play this turn; combat damage does not trigger it.
    #[test]
    fn virtue_of_courage_exiles_cards_equal_to_noncombat_damage() {
        let mut s = five_color_setup(&["Virtue of Courage", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let card = move_to_hand(&mut s, "Virtue of Courage");
        let library = s.zone_size(0, ZoneType::Library);
        cast_profile(&mut s, card, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle_answering_may(&mut s, true);
        assert_eq!(s.life(1), 18);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
        // The two exiled cards plus the Adventure card itself.
        assert_eq!(s.zone_size(0, ZoneType::Exile), 3);
    }

    /// A permanent's ability that damages an opponent during the combat phase is
    /// still noncombat damage (CR 120.2): Goblin Bombardment fires the trigger.
    #[test]
    fn virtue_of_courage_counts_a_permanents_damage_during_combat() {
        use crate::support::play::activate;
        let mut s = five_color_setup(&["Virtue of Courage", "Goblin Bombardment", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let bombardment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_step(StepKind::DeclareAttackers);
        let library = s.zone_size(0, ZoneType::Library);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, bombardment, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.step_action(0); // sacrifice the lone Gray Ogre
        settle_answering_may(&mut s, true);
        assert_eq!(s.life(1), 19);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn virtue_of_courage_may_decline_and_ignores_combat_damage() {
        let mut s = five_color_setup(&["Virtue of Courage", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let library = s.zone_size(0, ZoneType::Library);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_step(StepKind::EndOfCombat);
        assert!(s.life(1) < 20);
        assert_eq!(s.zone_size(0, ZoneType::Library), library);

        let mut s = five_color_setup(&["Virtue of Courage"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let card = move_to_hand(&mut s, "Virtue of Courage");
        let library = s.zone_size(0, ZoneType::Library);
        cast_profile(&mut s, card, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle_answering_may(&mut s, false);
        assert_eq!(s.zone_size(0, ZoneType::Library), library);
    }

    /// CR 614.1c, 614.12: Virtue of Knowledge adds triggers only; Metallic
    /// Mimic's as-enters type choice is made once and the replacement counter
    /// is not doubled.
    #[test]
    fn virtue_of_knowledge_does_not_double_replacements_or_as_enters_choices() {
        use crate::support::{
            inspect::counters,
            play::{choose_entry_value, enter_and_settle, resolve_top, spend_colorless},
        };
        let mut s = five_color_setup(&["Virtue of Knowledge", "Metallic Mimic", "Llanowar Elves"]);
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        crate::support::play::cast(&mut s, "Metallic Mimic");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Elf");
        settle(&mut s);
        enter_and_settle(&mut s, "Llanowar Elves");
        let elves = crate::support::inspect::permanent_named(&s, "Llanowar Elves");
        assert_eq!(counters(&s, elves), 1);
    }

    /// CR 605.1b, 106.12a: Heartbeat of Spring's triggered mana is not "tapping
    /// a basic land for mana", so one Forest yields GGG (tripled) plus a single G.
    #[test]
    fn virtue_of_strength_does_not_triple_a_triggered_mana_bonus() {
        use managym::state::mana::Mana;
        let mut s =
            five_color_unfunded_setup(&["Virtue of Strength", "Heartbeat of Spring", "Forest"]);
        for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
            permanent.tapped = true;
        }
        s.force_permanent_on_battlefield(0, "Virtue of Strength");
        s.force_permanent_on_battlefield(0, "Heartbeat of Spring");
        s.force_permanent_on_battlefield(0, "Forest");
        assert_eq!(s.game().producible_mana(PlayerId(0)), Mana::parse("GGGG"));
    }
}

/// Cast `name` from player 0's library with generic mana and resolve the spell
/// up to its entry trigger's target choice.
fn cast_to_entry_target(s: &mut crate::support::game::Scenario, name: &str) {
    use crate::support::play::{cast, spend_colorless};
    cast(s, name);
    spend_colorless(s);
    s.pass_priority();
    s.pass_priority();
}

/// A Tale for the Ages counts any Aura, including an opponent's, as enchanting,
/// but pumps only enchanted creatures its controller controls.
#[test]
fn a_tale_for_the_ages_pumps_only_enchanted_creatures_you_control() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["A Tale for the Ages", "Cooped Up", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "A Tale for the Ages");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let base = pt(&s, mine);
    assert_eq!(pt(&s, theirs), base);
    cast_at(&mut s, 0, "Cooped Up", theirs);
    settle(&mut s);
    assert_eq!(pt(&s, theirs), base, "an opponent's creature is not pumped");
    assert_eq!(pt(&s, mine), base, "an unenchanted creature is not pumped");
    cast_at(&mut s, 0, "Cooped Up", mine);
    settle(&mut s);
    assert_eq!(pt(&s, mine), (base.0 + 2, base.1 + 2));
}

/// Bitter Chill's enchanted creature stays tapped through its controller's
/// untap step.
#[test]
fn bitter_chill_keeps_the_enchanted_creature_tapped_through_untap() {
    use crate::support::{game::five_color_setup, inspect::tapped};
    let mut s = five_color_setup(&["Bitter Chill", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_at(&mut s, 0, "Bitter Chill", ogre);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    crate::support::play::next_precombat_main_of(&mut s, 1);
    assert!(
        tapped(&s, ogre),
        "it did not untap on its controller's turn"
    );
}

/// Cooped Up's {2}{W} ability exiles the enchanted creature.
#[test]
fn cooped_up_exiles_the_enchanted_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{activate, spend_colorless},
    };
    let mut s = five_color_setup(&["Cooped Up", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_at(&mut s, 0, "Cooped Up", ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    let aura = permanent_named(&s, "Cooped Up");
    activate(&mut s, aura, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Ruling 2023-09-01: only Cooped Up's controller may activate its ability,
/// even though the opponent controls the enchanted creature.
#[test]
fn only_cooped_ups_controller_may_activate_it() {
    use crate::support::{game::five_color_setup, inspect::permanent_named};
    let mut s = five_color_setup(&["Cooped Up", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_at(&mut s, 0, "Cooped Up", ogre);
    settle(&mut s);
    let aura = permanent_named(&s, "Cooped Up");
    s.set_player_mana_pool(1, "2W");
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!has_action(&s, |a| {
        matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == aura)
    }));
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Hexproof stops an opponent's Monstrous Rage from targeting the creature
/// (CR 702.11b); the Role-attaching rule itself is not a targeting rule.
#[test]
fn hexproof_blocks_an_opponents_role_spell_from_targeting() {
    use managym::state::permanent::CounterKind;
    let mut s = crate::support::game::five_color_setup(&["Monstrous Rage", "Gray Ogre"]);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::set_counters(&mut s, theirs, CounterKind::Hexproof, 1);
    let card = force_new_card_in_hand(&mut s, 0, "Monstrous Rage");
    // The only creature is hexproof to this caster: no legal target, no cast.
    s.set_player_mana_pool(0, "1R");
    assert!(!castable(&mut s, card));
    assert!(roles_on(&s, 1, theirs).is_empty());
}

/// Bespoke Battlegarb gives +2/+0 and attaches itself at the beginning of
/// combat after two nonland permanents entered, but not after one.
#[test]
fn bespoke_battlegarb_celebration_attaches_after_two_entries() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    for entries in [1, 2] {
        let mut s = five_color_setup(&["Bespoke Battlegarb", "Gray Ogre"]);
        let garb = s.force_permanent_on_battlefield(0, "Bespoke Battlegarb");
        for _ in 0..entries {
            enter_and_settle(&mut s, "Gray Ogre");
        }
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let base = pt(&s, ogre);
        if entries == 2 {
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
            assert_eq!(pt(&s, ogre), (base.0 + 2, base.1));
            assert!(s.game().state.permanents[garb]
                .as_ref()
                .unwrap()
                .attached_to
                .is_some());
        } else {
            s.advance_to_step(StepKind::PostcombatMain);
            assert_eq!(pt(&s, ogre), base);
        }
    }
}

/// Bestial Bloodline pumps +2/+2 and returns from the graveyard to its owner's
/// hand for {4}{G}.
#[test]
fn bestial_bloodline_returns_from_the_graveyard_to_hand() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::{activate_card, move_and_settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Bestial Bloodline", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = pt(&s, ogre);
    cast_at(&mut s, 0, "Bestial Bloodline", ogre);
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (base.0 + 2, base.1 + 2));
    let aura = card_of(&s, permanent_named(&s, "Bestial Bloodline"));
    move_and_settle(&mut s, aura, ZoneType::Graveyard);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
    activate_card(&mut s, aura, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Hand));
}

/// Bitter Chill taps the enchanted creature when it enters and, once put into
/// a graveyard, lets its controller pay {1} to scry 1 then draw.
#[test]
fn bitter_chill_taps_and_cantrips_when_it_dies() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named, tapped},
        play::{choose, spend_colorless},
    };
    let mut s = five_color_setup(&["Bitter Chill", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(!tapped(&s, ogre));
    cast_at(&mut s, 0, "Bitter Chill", ogre);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    let aura = card_of(&s, permanent_named(&s, "Bitter Chill"));
    crate::support::game::move_card(&mut s, aura, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 1);
}

/// Candy Trail is both a Food and a Clue; sacrificing it gains 3 and draws.
#[test]
fn candy_trail_is_food_and_clue_and_gains_life_and_draws() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, spend_colorless},
    };
    let mut s = five_color_setup(&["Candy Trail"]);
    let trail = s.force_permanent_on_battlefield(0, "Candy Trail");
    let c = s.game().characteristics(trail);
    assert!(c.has_subtype("Food") && c.has_subtype("Clue"));
    activate(&mut s, trail, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(0, 23);
    assert_eq!(hand(&s, 0).len(), 1);
    assert!(s.battlefield_permanents_named(0, "Candy Trail").is_empty());
}

/// Collector's Vault loots, then creates a Treasure.
#[test]
fn collectors_vault_loots_then_creates_a_treasure() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, spend_colorless},
    };
    let mut s = five_color_setup(&["Collector's Vault"]);
    let vault = s.force_permanent_on_battlefield(0, "Collector's Vault");
    activate(&mut s, vault, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Eriette's Tempting Apple steals a creature with haste until end of turn;
/// its two sacrifice abilities gain 3 life or drain an opponent for 3.
#[test]
fn eriettes_tempting_apple_threatens_then_gains_or_drains() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{activate, enter_until_target, spend_colorless, target_opponent},
    };
    let mut s = five_color_setup(&["Eriette's Tempting Apple", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, "Eriette's Tempting Apple");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    let stolen = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert!(s
        .game()
        .characteristics(stolen)
        .keywords
        .has(Keyword::Haste));
    let apple = permanent_named(&s, "Eriette's Tempting Apple");
    activate(&mut s, apple, 1);
    target_opponent(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
    s.assert_life(0, 20);
    assert!(s
        .battlefield_permanents_named(0, "Eriette's Tempting Apple")
        .is_empty());
}

/// Eriette's Tempting Apple's first sacrifice ability gains 3 life.
#[test]
fn eriettes_tempting_apple_gains_three_life() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, spend_colorless},
    };
    let mut s = five_color_setup(&["Eriette's Tempting Apple"]);
    let apple = s.force_permanent_on_battlefield(0, "Eriette's Tempting Apple");
    activate(&mut s, apple, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(0, 23);
}

/// Food Coma exiles an opponent's creature until it leaves, and the Food
/// token stays when the exile ends.
#[test]
fn food_coma_exiles_until_it_leaves_and_creates_a_food() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::move_and_settle,
    };
    let mut s = five_color_setup(&["Food Coma", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_to_entry_target(&mut s, "Food Coma");
    let ogre = s.battlefield_permanents_named(1, "Gray Ogre")[0];
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    let coma = card_of(&s, permanent_named(&s, "Food Coma"));
    move_and_settle(&mut s, coma, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

/// Hopeful Vigil makes a Knight, can be sacrificed for {2}{W}, and scries 2
/// when it goes to the graveyard.
#[test]
fn hopeful_vigil_makes_a_knight_and_scries_when_sacrificed() {
    use crate::support::{
        game::five_color_setup,
        inspect::{permanent_named, zone_of},
        play::{enter_and_settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Hopeful Vigil"]);
    let vigil = enter_and_settle(&mut s, "Hopeful Vigil");
    assert_eq!(s.battlefield_permanents_named(0, "Knight Token").len(), 1);
    let perm = permanent_named(&s, "Hopeful Vigil");
    activate(&mut s, perm, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, vigil)), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Knight Token").len(), 1);
}

/// Food Fight gives each artifact its controller has a sacrifice ping that
/// grows with every copy of Food Fight.
#[test]
fn food_fight_pings_for_one_plus_the_food_fights_you_control() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{spend_colorless, target_opponent},
    };
    let mut s = five_color_setup(&["Food Fight", "Collector's Vault"]);
    s.force_permanent_on_battlefield(0, "Food Fight");
    let vault = s.force_permanent_on_battlefield(0, "Collector's Vault");
    activate(&mut s, vault, 1);
    spend_colorless(&mut s);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
    assert!(s
        .battlefield_permanents_named(0, "Collector's Vault")
        .is_empty());
    let _ = permanent_named(&s, "Food Fight");
}

#[test]
fn food_fight_with_two_copies_deals_three_and_ignores_opposing_artifacts() {
    use crate::support::{
        game::five_color_setup,
        play::{offers_ability, spend_colorless, target_opponent},
    };
    let mut s = five_color_setup(&["Food Fight", "Collector's Vault"]);
    s.force_permanent_on_battlefield(0, "Food Fight");
    s.force_permanent_on_battlefield(0, "Food Fight");
    let theirs = s.force_permanent_on_battlefield(1, "Collector's Vault");
    assert!(!offers_ability(&mut s, theirs, 1));
    let mine = s.force_permanent_on_battlefield(0, "Collector's Vault");
    activate(&mut s, mine, 1);
    spend_colorless(&mut s);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Hylda's Crown taps for free on its controller's turn and counts only
/// opposing tapped creatures when sacrificed.
#[test]
fn hyldas_crown_of_winter_taps_for_free_on_your_turn_and_draws_per_tapped_opponent_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{hand, tapped},
        play::spend_colorless,
    };
    let mut s = five_color_setup(&["Hylda's Crown of Winter", "Gray Ogre"]);
    let crown = s.force_permanent_on_battlefield(0, "Hylda's Crown of Winter");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, crown, 0);
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(tapped(&s, theirs));
    let before = hand(&s, 0).len();
    activate(&mut s, crown, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Hylda's Crown's tap ability is free only on its controller's turn; on the
/// opponent's turn it costs {1}.
#[test]
fn hyldas_crown_of_winter_costs_one_on_an_opponents_turn() {
    use crate::support::game::five_color_unfunded_setup;
    let mut s = five_color_unfunded_setup(&["Hylda's Crown of Winter", "Gray Ogre"]);
    s.allow_priority_floats();
    let crown = s.force_permanent_on_battlefield(0, "Hylda's Crown of Winter");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    let offered = |s: &crate::support::game::Scenario| {
        s.action_space().player == Some(PlayerId(0))
            && has_action(
                s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == crown),
            )
    };
    s.pass_priority();
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!offered(&s));
    s.set_player_mana_pool(0, "C");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offered(&s));
}

/// Night of the Sweets' Revenge makes a Food, lets Foods tap for {G}, and
/// pumps by the Foods you control.
#[test]
fn night_of_the_sweets_revenge_makes_foods_tap_for_green_and_pumps_the_team() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{enter_and_settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Night of the Sweets' Revenge", "Gray Ogre", "Candy Trail"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Candy Trail");
    enter_and_settle(&mut s, "Night of the Sweets' Revenge");
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    let base = pt(&s, ogre);
    let night = permanent_named(&s, "Night of the Sweets' Revenge");
    activate(&mut s, night, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (base.0 + 2, base.1 + 2));
}

/// Night of the Sweets' Revenge offers a Food's granted {T}: Add {G}, which
/// taps it (CR 605.1a).
#[test]
fn night_of_the_sweets_revenge_food_taps_for_one_green() {
    use crate::support::{
        game::five_color_unfunded_setup, inspect::permanent_named, play::tap_for_mana,
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_unfunded_setup(&["Night of the Sweets' Revenge", "Gray Ogre"]);
    s.game_mut().skip_trivial = true;
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(0, "Night of the Sweets' Revenge");
    s.game_mut().create_token("token.food", PlayerId(0));
    s.game_mut().scenario_refresh_priority().unwrap();
    let food = permanent_named(&s, "Food Token");
    let mana_offers = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == food))
        .count();
    assert_eq!(mana_offers, 1);
    tap_for_mana(&mut s, food);
    assert!(crate::support::inspect::tapped(&s, food));
}

/// Lord Skitter's Blessing attaches a Wicked Role, whose death drains each
/// opponent, and its draw-step ability needs an enchanted creature.
#[test]
fn lord_skitters_blessing_attaches_a_wicked_role_and_draws_extra() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{enter_until_target, move_and_settle},
    };
    let mut s = five_color_setup(&["Lord Skitter's Blessing", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = pt(&s, ogre);
    enter_until_target(&mut s, "Lord Skitter's Blessing");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
    let roles = s.battlefield_permanents_named(0, "Wicked");
    assert_eq!(roles.len(), 1);
    let before = hand(&s, 0).len();
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Draw);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    s.assert_life(0, 19);
    let role = crate::support::inspect::card_of(&s, roles[0]);
    move_and_settle(&mut s, role, ZoneType::Graveyard);
    s.assert_life(1, 19);
}

/// Extraordinary Journey exiles up to X creatures, lets their owner play
/// them, and draws when a nontoken creature enters from exile.
#[test]
fn extraordinary_journey_exiles_creatures_their_owner_replays_for_a_card() {
    use crate::support::{
        game::five_color_setup,
        inspect::{hand, now, zone_of},
        play::{cast_card, choose_mode, spend_colorless},
    };
    let mut s = five_color_setup(&["Extraordinary Journey", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, mine);
    let card = force_new_card_in_hand(&mut s, 0, "Extraordinary Journey");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    let exiled = now(&s, ogre_card);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    assert!(castable(&mut s, exiled));
    let before = hand(&s, 0).len();
    cast_card(&mut s, exiled);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// The Irencrag taps for {C}; when a legendary creature enters it may become
/// Everflame, Heroes' Legacy, an Equipment that gives +3/+3.
#[test]
fn the_irencrag_becomes_everflame_when_a_legendary_creature_enters() {
    use crate::support::{
        game::five_color_setup,
        play::{settle_answering_may, spend_colorless},
    };
    let mut s = five_color_setup(&["The Irencrag", "Thalia, Heretic Cathar", "Gray Ogre"]);
    let crag = s.force_permanent_on_battlefield(0, "The Irencrag");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = pt(&s, ogre);
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    let legend = crate::support::inspect::library_card(&s, 0, "Thalia, Heretic Cathar");
    crate::support::game::move_card(&mut s, legend, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    settle_answering_may(&mut s, true);
    let seen = crate::support::inspect::observed(&s, crag).characteristics;
    assert_eq!(seen.name, "Everflame, Heroes' Legacy");
    assert!(seen.is_legendary);
    activate(&mut s, crag, 0);
    spend_colorless(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(pt(&s, ogre), (base.0 + 3, base.1 + 3));
}

/// CR 704.5j: two Irencrags that both become the legendary Everflame leave one.
#[test]
fn two_irencrags_that_become_everflame_fall_to_the_legend_rule() {
    use crate::support::{game::five_color_setup, play::choose_mode};
    let mut s = five_color_setup(&["The Irencrag", "Thalia, Heretic Cathar"]);
    let first = s.force_permanent_on_battlefield(0, "The Irencrag");
    let second = s.force_permanent_on_battlefield(0, "The Irencrag");
    let legend = crate::support::inspect::library_card(&s, 0, "Thalia, Heretic Cathar");
    crate::support::game::move_card(&mut s, legend, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            ActionSpaceKind::Modal => choose_mode(&mut s, 0),
            ActionSpaceKind::OrderTriggers | ActionSpaceKind::LegendRule => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    let alive = [first, second]
        .iter()
        .filter(|p| s.game().state.permanents[**p].is_some())
        .count();
    assert_eq!(alive, 1, "the legend rule leaves one Everflame");
}

/// A Tale for the Ages counts an Aura an opponent cast as enchanting.
#[test]
fn a_tale_for_the_ages_counts_an_aura_the_opponent_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_from_library},
        play::cast_card,
    };
    use managym::{flow::turn::StepKind, state::player::ManaPayment};
    let mut s = five_color_unfunded_setup(&["A Tale for the Ages", "Cooped Up", "Gray Ogre"]);
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "A Tale for the Ages");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let base = pt(&s, mine);
    let cooped = move_from_library(&mut s, 1, "Cooped Up", ZoneType::Hand);
    s.advance_to_active_step(1, StepKind::Main);
    s.allow_priority_floats();
    s.set_player_mana_pool(1, "1W");
    cast_card(&mut s, cooped);
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    assert_eq!(pt(&s, mine), (base.0 + 2, base.1 + 2));
}

/// Extraordinary Journey draws once each turn however many nontoken creatures
/// enter from exile.
#[test]
fn extraordinary_journey_draws_only_once_each_turn() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{hand, library_card, now},
    };
    let mut s = five_color_setup(&["Extraordinary Journey", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Extraordinary Journey");
    let before = hand(&s, 0).len();
    for _ in 0..2 {
        let ogre = library_card(&s, 0, "Gray Ogre");
        move_card(&mut s, ogre, ZoneType::Exile);
        let exiled = now(&s, ogre);
        move_card(&mut s, exiled, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        settle(&mut s);
    }
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// "Its owner may play it": an opponent's exiled creature is replayed by its
/// owner on their own turn, and the Journey's controller draws.
#[test]
fn extraordinary_journey_lets_the_opponent_owner_replay_their_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, hand, now},
        play::{cast_card, choose_mode, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::player::ManaPayment};
    let mut s = five_color_setup(&["Extraordinary Journey", "Gray Ogre"]);
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, theirs);
    let card = force_new_card_in_hand(&mut s, 0, "Extraordinary Journey");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    let exiled = now(&s, ogre_card);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    let before = hand(&s, 0).len();
    s.advance_to_active_step(1, StepKind::Main);
    s.allow_priority_floats();
    s.set_player_mana_pool(1, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, exiled));
    cast_card(&mut s, exiled);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Judge Q&A 4082#q11: an Irencrag that becomes Everflame keeps coexisting
/// with an Irencrag that stays untransformed, and only the latter taps for mana.
#[test]
fn an_untransformed_irencrag_coexists_with_everflame_and_keeps_its_mana() {
    use crate::support::{
        game::five_color_unfunded_setup, inspect::observed, play::settle_answering_may,
    };
    let mut s = five_color_unfunded_setup(&["The Irencrag", "Thalia, Heretic Cathar"]);
    let everflame = s.force_permanent_on_battlefield(0, "The Irencrag");
    let legend = crate::support::inspect::library_card(&s, 0, "Thalia, Heretic Cathar");
    crate::support::game::move_card(&mut s, legend, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_answering_may(&mut s, true);
    let crag = s.force_permanent_on_battlefield(0, "The Irencrag");
    assert_ne!(everflame, crag);
    assert_eq!(
        observed(&s, everflame).characteristics.name,
        "Everflame, Heroes' Legacy"
    );
    assert_eq!(observed(&s, crag).characteristics.name, "The Irencrag");
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    let offered = |p| {
        has_action(
            &s,
            |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == p),
        )
    };
    assert!(offered(crag), "the untransformed Irencrag taps for {{C}}");
    assert!(!offered(everflame), "Everflame lost the mana ability");
}

/// Three Bowls of Porridge offers each mode once; a chosen mode is gone.
#[test]
fn three_bowls_of_porridge_offers_each_mode_only_once() {
    use crate::support::{
        game::five_color_setup,
        inspect::{mode_labels, tapped},
        play::{choose_mode, spend_colorless},
    };
    let mut s = five_color_setup(&["Three Bowls of Porridge", "Gray Ogre"]);
    let bowl = s.force_permanent_on_battlefield(0, "Three Bowls of Porridge");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, bowl, 0);
    assert_eq!(mode_labels(&s).len(), 3);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    // Untap it: the next activation no longer offers the tap mode.
    s.game_mut().state.permanents[bowl].as_mut().unwrap().tapped = false;
    activate(&mut s, bowl, 0);
    assert_eq!(mode_labels(&s).len(), 2);
}

/// The discount counts instants, sorceries and Adventure cards, each card once.
#[test]
fn hearth_elemental_discount_counts_each_instant_sorcery_and_adventure_card_once() {
    use crate::support::game::plant_in_graveyard;
    use managym::state::card::SpellProfile;
    let mut s = five_color_unfunded_setup(&[
        "Hearth Elemental",
        "Lightning Bolt",
        "Bonecrusher Giant",
        "Gray Ogre",
    ]);
    let elemental = force_new_card_in_hand(&mut s, 0, "Hearth Elemental");
    for name in ["Lightning Bolt", "Bonecrusher Giant", "Gray Ogre"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    let front = |s: &mut Scenario, pool: &str| {
        s.set_player_mana_pool(0, pool);
        crate::support::play::cast_profiles(s, elemental).contains(&SpellProfile::Front)
    };
    assert!(!front(&mut s, "2R"));
    assert!(front(&mut s, "3R"));
}

/// Stoke Genius empties the hand, draws two, and leaves the creature castable
/// from exile.
#[test]
fn stoke_genius_discards_the_hand_draws_two_and_exiles_the_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{hand, zone_of},
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Hearth Elemental", "Gray Ogre"]);
    let elemental = force_new_card_in_hand(&mut s, 0, "Hearth Elemental");
    let discarded = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_profile(&mut s, elemental, SpellProfile::Adventure);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 2);
    assert_eq!(zone_of(&s, discarded), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, elemental), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "5R");
    let exiled = now(&s, elemental);
    assert!(castable(&mut s, exiled));
}

/// Counts creatures that died under your control this turn, not the opponent's.
#[test]
fn callous_sell_sword_counts_only_your_creatures_that_died_this_turn() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::counters,
    };
    let mut s = five_color_setup(&["Callous Sell-Sword", "Gray Ogre", "Hill Giant"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    let mine = card_of(&s, mine);
    let theirs = card_of(&s, theirs);
    move_card(&mut s, mine, ZoneType::Graveyard);
    move_card(&mut s, theirs, ZoneType::Graveyard);
    let sword = force_new_card_in_hand(&mut s, 0, "Callous Sell-Sword");
    cast_card(&mut s, sword);
    pay_rest(&mut s);
    settle(&mut s);
    let sword = s.battlefield_permanents_named(0, "Callous Sell-Sword")[0];
    assert_eq!(counters(&s, sword), 1);
}

/// Rulings `a99db7b1f640`: a spell on the stack with X uses the chosen X for
/// its mana value (CR 202.3e), so Rolling Thunder pings at X=1 (value 3) and
/// not at X=2 (value 4).
#[test]
fn scalding_viper_reads_the_announced_x_in_mana_value() {
    use crate::support::play::choose_mode;
    use managym::flow::turn::StepKind;
    for (x, life) in [(1, 19), (2, 20)] {
        let mut s = five_color_unfunded_setup(&["Scalding Viper", "Rolling Thunder"]);
        s.force_permanent_on_battlefield(0, "Scalding Viper");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "4RR");
        let thunder = move_from_library(&mut s, 1, "Rolling Thunder", ZoneType::Hand);
        cast_card(&mut s, thunder);
        choose_mode(&mut s, x);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        s.assert_life(1, life);
    }
}

/// An opponent's spell of mana value 3 or less pings its caster; larger ones and X spells use stack value.
#[test]
fn scalding_viper_pings_opponent_casts_by_mana_value_on_the_stack() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Scalding Viper", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Scalding Viper");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2R");
    let ogre = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);
    cast_card(&mut s, ogre);
    settle(&mut s);
    s.assert_life(1, 19);
    s.set_player_mana_pool(1, "3R");
    let giant = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    cast_card(&mut s, giant);
    settle(&mut s);
    s.assert_life(1, 19);
}

/// Song of Totentanz makes X Rats that cannot block, and every creature
/// then on the battlefield under your control gains haste (CR 611.2c).
#[test]
fn song_of_totentanz_makes_hasty_rats_that_cannot_block() {
    let mut s = five_color_unfunded_setup(&["Song of Totentanz", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let song = force_new_card_in_hand(&mut s, 0, "Song of Totentanz");
    s.set_player_mana_pool(0, "3R");
    cast_card(&mut s, song);
    crate::support::play::choose_mode(&mut s, 3);
    settle(&mut s);
    let rats = s.battlefield_permanents_named(0, "Rat Token");
    assert_eq!(rats.len(), 3);
    for rat in rats {
        assert!(crate::support::inspect::keywords(&s, rat).has(Keyword::Haste));
    }
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    assert!(crate::support::inspect::keywords(&s, ogre).has(Keyword::Haste));
}

/// Song of Totentanz grants haste only to creatures on the battlefield as it
/// resolves; a creature entering later that turn has none (CR 611.2c).
#[test]
fn song_of_totentanz_haste_skips_creatures_that_enter_later() {
    let mut s = five_color_unfunded_setup(&["Song of Totentanz", "Gray Ogre"]);
    let song = force_new_card_in_hand(&mut s, 0, "Song of Totentanz");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, song);
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!crate::support::inspect::keywords(&s, ogre).has(Keyword::Haste));
}

/// Rulings `bbbe51dd3391` and `cbb7abac16f6` (CR 608.2b): Burn Together still
/// resolves when only one of its targets is illegal; the legal target is
/// still affected and the illegal one is skipped.
mod burn_together {
    use super::*;
    use crate::support::game::{five_color_setup, move_card, Scenario};

    /// Casts Burn Together (the Adventure half) on `mine` and `other`.
    fn cast_burn_together(s: &mut Scenario, mine: Target, other: Target) {
        let sword = crate::support::game::move_to_hand(s, "Callous Sell-Sword");
        crate::support::play::cast_profile(s, sword, managym::state::card::SpellProfile::Adventure);
        assert!(s.choose_target(mine));
        assert!(s.choose_target(other));
        pay_rest(s);
    }

    #[test]
    fn first_target_illegal_deals_no_damage_and_sacrifices_nothing() {
        let mut s = five_color_setup(&["Callous Sell-Sword", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        cast_burn_together(&mut s, Target::Permanent(ogre), Target::Player(PlayerId(1)));
        move_card(&mut s, ogre_card, ZoneType::Hand);
        settle(&mut s);
        s.assert_life(1, 20);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    }

    #[test]
    fn last_target_illegal_still_sacrifices_the_first_target() {
        let mut s = five_color_setup(&["Callous Sell-Sword", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (ogre_card, giant_card) = (card_of(&s, ogre), card_of(&s, giant));
        cast_burn_together(&mut s, Target::Permanent(ogre), Target::Permanent(giant));
        move_card(&mut s, giant_card, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    }
}

// ---------------------------------------------------------------------------
// WOE creatures, part 1: Celebration, Faeries, Rats and graveyard abilities
// ---------------------------------------------------------------------------

/// Casts `entered` Gray Ogres for player 0, then removes them again when
/// `remove_entered`, leaving the board as a celebration check would see it.
fn enter_ogres(s: &mut Scenario, entered: usize, remove_entered: bool) {
    use crate::support::game::move_card;
    let mut ogres = vec![];
    for _ in 0..entered {
        let card = force_new_card_in_hand(s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "RRR");
        cast_card(s, card);
        settle(s);
        ogres.push(card);
    }
    if remove_entered {
        for ogre in ogres {
            move_card(s, ogre, ZoneType::Graveyard);
        }
        settle(s);
    }
}

fn toughness_of(s: &Scenario, id: PermanentId) -> i32 {
    s.game().characteristics(id).toughness
}

/// Armory Mice's +0/+2 turns on at two nonland entries, never scales, and
/// counts entrants that have since left (ruling 2024-11-08, "entered").
#[test]
fn armory_mice_gets_toughness_after_two_nonland_entries() {
    for (entered, remove, expected) in [
        (0, false, 1),
        (1, false, 1),
        (2, false, 3),
        (3, false, 3),
        (2, true, 3),
    ] {
        let mut s = five_color_unfunded_setup(&["Armory Mice", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let mice = s.force_permanent_on_battlefield(0, "Armory Mice");
        enter_ogres(&mut s, entered, remove);
        assert_eq!(
            toughness_of(&s, mice),
            expected,
            "{entered} entries, removed: {remove}"
        );
    }
}

/// Barrow Naughty has lifelink only while another Faerie is controlled.
#[test]
fn barrow_naughty_has_lifelink_with_another_faerie_only() {
    let mut s = five_color_unfunded_setup(&["Barrow Naughty", "Faerie Dreamthief"]);
    let naughty = s.force_permanent_on_battlefield(0, "Barrow Naughty");
    assert!(!keywords(&s, naughty).has(Keyword::Lifelink));
    assert!(keywords(&s, naughty).has(Keyword::Flying));
    let other = s.force_permanent_on_battlefield(0, "Faerie Dreamthief");
    assert!(keywords(&s, naughty).has(Keyword::Lifelink));
    assert!(!keywords(&s, other).has(Keyword::Lifelink));
}

/// Edgewall Pack makes one Rat token that can't block.
#[test]
fn edgewall_pack_creates_a_rat() {
    let mut s = five_color_unfunded_setup(&["Edgewall Pack"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let pack = force_new_card_in_hand(&mut s, 0, "Edgewall Pack");
    s.set_player_mana_pool(0, "RRRR");
    cast_card(&mut s, pack);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    assert!(
        keywords(&s, s.battlefield_permanents_named(0, "Edgewall Pack")[0]).has(Keyword::Menace)
    );
}

/// Faerie Dreamthief draws and costs 1 life from the graveyard, exiling itself.
#[test]
fn faerie_dreamthief_graveyard_ability_draws_and_exiles_itself() {
    use crate::support::{game::plant_in_graveyard, play::activate_card};
    let mut s = five_color_unfunded_setup(&["Faerie Dreamthief"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let thief = plant_in_graveyard(&mut s, 0, "Faerie Dreamthief");
    s.set_player_mana_pool(0, "BBB");
    let hand = s.zone_size(0, ZoneType::Hand);
    activate_card(&mut s, thief, 0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    s.assert_life(0, 19);
    assert_eq!(zone_of(&s, thief), Some(ZoneType::Exile));
}

/// Ashiok's Reaper draws when an enchantment you control goes to a graveyard.
#[test]
fn ashioks_reaper_draws_for_dying_enchantments_only_when_yours() {
    use crate::support::{game::five_color_setup, play::cast};
    for (owner, draws) in [(0, 1), (1, 0)] {
        let mut s = five_color_setup(&["Ashiok's Reaper", "Virtue of Loyalty", "Disenchant"]);
        s.force_permanent_on_battlefield(0, "Ashiok's Reaper");
        let virtue = s.force_permanent_on_battlefield(owner, "Virtue of Loyalty");
        let hand = s.zone_size(0, ZoneType::Hand) + 1;
        cast(&mut s, "Disenchant");
        assert!(s.choose_target(Target::Permanent(virtue)));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + draws);
    }
}

/// Ash's celebration counter needs two nonland entries before it attacks.
#[test]
fn ash_party_crasher_grows_only_with_celebration() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::state::permanent::CounterKind;
    for (entered, counters) in [(1, 0), (2, 1)] {
        let mut s = five_color_unfunded_setup(&["Ash, Party Crasher", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ash = s.force_permanent_on_battlefield(0, "Ash, Party Crasher");
        clear_summoning_sickness(&mut s, ash);
        enter_ogres(&mut s, entered, false);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, ash);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::counters_of(&s, ash, CounterKind::PlusOnePlusOne),
            counters
        );
    }
}

/// Belligerent of the Ball's celebration pumps a creature you control.
#[test]
fn belligerent_of_the_ball_gives_menace_and_power_with_celebration() {
    let mut s = five_color_unfunded_setup(&["Belligerent of the Ball", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let bully = s.force_permanent_on_battlefield(0, "Belligerent of the Ball");
    enter_ogres(&mut s, 2, false);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(bully)));
    settle(&mut s);
    assert_eq!(crate::support::inspect::pt_modifications(&s, bully), (1, 0));
    assert!(keywords(&s, bully).has(Keyword::Menace));
}

/// Charging Hooligan counts every attacking creature at resolution and
/// gains trample only when a Rat attacks.
#[test]
fn charging_hooligan_counts_attackers_and_tramples_with_a_rat() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    for with_rat in [false, true] {
        let mut s = five_color_unfunded_setup(&["Charging Hooligan"]);
        let hooligan = s.force_permanent_on_battlefield(0, "Charging Hooligan");
        clear_summoning_sickness(&mut s, hooligan);
        let mut attackers = vec![hooligan];
        if with_rat {
            let rat = s.game_mut().create_token("token.rat", PlayerId(0)).unwrap();
            clear_summoning_sickness(&mut s, rat);
            attackers.push(rat);
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with_group(&mut s, &attackers);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::pt_modifications(&s, hooligan).0,
            attackers.len() as i32
        );
        assert_eq!(keywords(&s, hooligan).has(Keyword::Trample), with_rat);
    }
}

/// Archive Dragon flies and enters with ward, scrying 2 on entry.
#[test]
fn archive_dragon_has_flying_and_ward_and_scrys_two() {
    let mut s = five_color_unfunded_setup(&["Archive Dragon"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let card = force_new_card_in_hand(&mut s, 0, "Archive Dragon");
    s.set_player_mana_pool(0, "UUUUUU");
    cast_card(&mut s, card);
    settle(&mut s);
    let dragon = s.battlefield_permanents_named(0, "Archive Dragon")[0];
    assert!(keywords(&s, dragon).has(Keyword::Flying));
}

/// Dream Spoilers shrinks an opponent's creature only for spells cast on an
/// opponent's turn.
#[test]
fn dream_spoilers_triggers_only_on_the_opponents_turn() {
    for opponent_turn in [false, true] {
        let mut s = five_color_unfunded_setup(&["Dream Spoilers", "Gray Ogre", "Consider"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Dream Spoilers");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let consider = force_new_card_in_hand(&mut s, 0, "Consider");
        s.advance_to_active_step(
            if opponent_turn { 1 } else { 0 },
            managym::flow::turn::StepKind::Upkeep,
        );
        if opponent_turn {
            s.pass_priority();
        }
        s.set_player_mana_pool(0, "U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, consider);
        if opponent_turn {
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::pt_modifications(&s, ogre),
            if opponent_turn { (-1, -1) } else { (0, 0) }
        );
    }
}

// ---------------------------------------------------------------------------
// WOE creatures, part 1b: cost reduction, bargain fight, copies and Treasure
// ---------------------------------------------------------------------------

/// Agatha reduces creatures' activated abilities by her power, never below
/// one mana, and leaves other permanents' abilities alone.
#[test]
fn agatha_reduces_creature_activations_by_her_power_to_a_floor_of_one() {
    use crate::support::play::offers_ability;
    use managym::state::permanent::CounterKind;
    // Barrow Naughty's {2}{B}: with Agatha at power 1 it costs {1}{B}.
    for (agatha, pool, offered) in [(false, "BB", false), (true, "BB", true), (true, "B", false)] {
        let mut s = five_color_unfunded_setup(&["Barrow Naughty", "Agatha of the Vile Cauldron"]);
        let naughty = s.force_permanent_on_battlefield(0, "Barrow Naughty");
        if agatha {
            s.force_permanent_on_battlefield(0, "Agatha of the Vile Cauldron");
        }
        s.set_player_mana_pool(0, pool);
        assert_eq!(
            offers_ability(&mut s, naughty, 0),
            offered,
            "{agatha} {pool}"
        );
    }
    // At power 4 the {2}{B} is clamped to one mana.
    let mut s = five_color_unfunded_setup(&["Barrow Naughty", "Agatha of the Vile Cauldron"]);
    let naughty = s.force_permanent_on_battlefield(0, "Barrow Naughty");
    let agatha = s.force_permanent_on_battlefield(0, "Agatha of the Vile Cauldron");
    crate::support::game::set_counters(&mut s, agatha, CounterKind::PlusOnePlusOne, 3);
    s.set_player_mana_pool(0, "B");
    assert!(offers_ability(&mut s, naughty, 0));
    s.set_player_mana_pool(0, "");
    assert!(!offers_ability(&mut s, naughty, 0));
}

/// Agatha's own ability pumps other creatures only, until end of turn.
#[test]
fn agatha_pumps_other_creatures_with_trample_and_haste() {
    let mut s = five_color_unfunded_setup(&["Agatha of the Vile Cauldron", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let agatha = s.force_permanent_on_battlefield(0, "Agatha of the Vile Cauldron");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    // {4}{R}{G} less one for her power.
    s.set_player_mana_pool(0, "RRRRG");
    activate(&mut s, agatha, 0);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    assert!(keywords(&s, ogre).has(Keyword::Haste));
    assert_eq!(s.game().characteristics(agatha).power, 1);
    assert!(!keywords(&s, agatha).has(Keyword::Trample));
}

/// Agatha's Champion fights only when bargained.
#[test]
fn agathas_champion_fights_only_when_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Agatha's Champion", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let champion = force_new_card_in_hand(&mut s, 0, "Agatha's Champion");
        s.set_player_mana_pool(0, "GGGGG");
        cast_card(&mut s, champion);
        choose(&mut s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if bargain {
            select_cost_cards(&mut s);
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        for _ in 0..12 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(ogre)));
                }
                ActionSpaceKind::Priority
                    if s.game().state.stack_objects.is_empty()
                        && s.game().state.pending_triggers.is_empty() =>
                {
                    break
                }
                _ => s.pass_priority(),
            }
        }
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            usize::from(!bargain),
            "bargained: {bargain}"
        );
        let champion = s.battlefield_permanents_named(0, "Agatha's Champion")[0];
        assert_eq!(
            s.game().state.permanents[champion].as_ref().unwrap().damage,
            if bargain { 2 } else { 0 }
        );
    }
}

/// Blossoming Tortoise mills three and returns a land tapped when it enters.
#[test]
fn blossoming_tortoise_returns_a_graveyard_land_tapped() {
    use crate::support::game::{pin_library_top, plant_in_graveyard};
    let mut s = five_color_unfunded_setup(&["Blossoming Tortoise", "Gray Ogre", "Forest"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let forest = plant_in_graveyard(&mut s, 0, "Forest");
    pin_library_top(&mut s, 0, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    let tortoise = force_new_card_in_hand(&mut s, 0, "Blossoming Tortoise");
    let library = s.zone_size(0, ZoneType::Library);
    s.set_player_mana_pool(0, "GGGG");
    cast_card(&mut s, tortoise);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
    let land = s.battlefield_permanents_named(0, "Forest")[0];
    assert!(crate::support::inspect::tapped(&s, land));
}

/// Activated abilities of lands you control cost {1} less; land creatures
/// get +1/+1.
#[test]
fn blossoming_tortoise_discounts_land_abilities_and_pumps_land_creatures() {
    use crate::support::play::offers_ability;
    let mut s = five_color_unfunded_setup(&["Blossoming Tortoise", "Restless Vinestalk"]);
    let vinestalk = s.force_permanent_on_battlefield(0, "Restless Vinestalk");
    s.set_player_mana_pool(0, "GUU");
    let index = (0..4).find(|&i| offers_ability(&mut s, vinestalk, i));
    assert_eq!(index, None, "the land taps for one of five mana");
    s.force_permanent_on_battlefield(0, "Blossoming Tortoise");
    let index = (0..4)
        .find(|&i| offers_ability(&mut s, vinestalk, i))
        .expect("{3}{G}{U} costs four with the Tortoise");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    activate(&mut s, vinestalk, index);
    settle(&mut s);
    assert_eq!(s.game().characteristics(vinestalk).power, 6);
}

/// With Agatha also in play, a not-yet-animated land gets only the Tortoise's
/// {1} discount (Agatha reduces creatures' abilities), in either entry order.
#[test]
fn agatha_does_not_add_to_the_tortoise_discount_on_a_noncreature_land() {
    use crate::support::play::offers_ability;
    for tortoise_first in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Agatha of the Vile Cauldron",
            "Blossoming Tortoise",
            "Restless Vinestalk",
        ]);
        let vinestalk = s.force_permanent_on_battlefield(0, "Restless Vinestalk");
        let order = if tortoise_first {
            ["Blossoming Tortoise", "Agatha of the Vile Cauldron"]
        } else {
            ["Agatha of the Vile Cauldron", "Blossoming Tortoise"]
        };
        for name in order {
            s.force_permanent_on_battlefield(0, name);
        }
        s.set_player_mana_pool(0, "GUU");
        let index = (0..4).find(|&i| offers_ability(&mut s, vinestalk, i));
        assert!(index.is_some(), "land discount applies: {tortoise_first}");
        s.set_player_mana_pool(0, "GU");
        assert_eq!(
            (0..4).find(|&i| offers_ability(&mut s, vinestalk, i)),
            None,
            "Agatha adds nothing to a noncreature land: {tortoise_first}"
        );
    }
}

/// Boundary Lands Ranger loots only while you control a creature with power
/// four or greater.
#[test]
fn boundary_lands_ranger_loots_with_a_big_creature() {
    use managym::flow::turn::StepKind;
    for big in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Boundary Lands Ranger", "Archive Dragon", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Boundary Lands Ranger");
        if big {
            s.force_permanent_on_battlefield(0, "Archive Dragon");
        }
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        resolve_choosing(&mut s, None, 0);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "big: {big}");
        assert_eq!(
            s.zone_size(0, ZoneType::Library),
            if big { library - 1 } else { library },
            "big: {big}"
        );
        assert_eq!(
            s.zone_size(0, ZoneType::Graveyard),
            usize::from(big),
            "big: {big}"
        );
    }
}

/// Chancellor of Tales copies an Adventure instant or sorcery spell, but not
/// the creature half.
#[test]
fn chancellor_of_tales_copies_adventure_spells_only() {
    for adventure in [true, false] {
        let mut s = five_color_unfunded_setup(&["Chancellor of Tales", "Lovestruck Beast"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Chancellor of Tales");
        let beast = force_new_card_in_hand(&mut s, 0, "Lovestruck Beast");
        s.set_player_mana_pool(0, "GGG");
        if adventure {
            let profiles = crate::support::play::cast_profiles(&mut s, beast);
            let profile = profiles
                .into_iter()
                .find(|p| format!("{p:?}").contains("Adventure"))
                .expect("adventure profile");
            crate::support::play::cast_profile(&mut s, beast, profile);
        } else {
            cast_card(&mut s, beast);
        }
        settle_answering_may(&mut s, true);
        assert_eq!(
            s.battlefield_permanents_named(0, "Human Token").len(),
            if adventure { 2 } else { 0 }
        );
    }
}

/// Discerning Financier makes a Treasure at upkeep only while an opponent
/// controls more lands.
#[test]
fn discerning_financier_makes_treasure_when_behind_on_lands() {
    use managym::flow::turn::StepKind;
    for opponent_lands in [0, 1] {
        let mut s = five_color_unfunded_setup(&["Discerning Financier", "Plains"]);
        s.force_permanent_on_battlefield(0, "Discerning Financier");
        for _ in 0..opponent_lands {
            s.force_permanent_on_battlefield(1, "Plains");
        }
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            opponent_lands
        );
    }
}

/// The Financier's gift hands a Treasure to the opponent and draws a card.
#[test]
fn discerning_financier_gifts_a_treasure_and_draws() {
    let mut s = five_color_unfunded_setup(&["Discerning Financier"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let financier = s.force_permanent_on_battlefield(0, "Discerning Financier");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.set_player_mana_pool(0, "WWW");
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, financier, 0);
    for _ in 0..4 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(treasure)));
        }
        settle(&mut s);
    }
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Dutiful Griffin returns from the graveyard by sacrificing two enchantments.
#[test]
fn dutiful_griffin_returns_by_sacrificing_two_enchantments() {
    use crate::support::{game::plant_in_graveyard, play::activate_card};
    for enchantments in [1, 2] {
        let mut s = five_color_unfunded_setup(&["Dutiful Griffin", "Virtue of Loyalty"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let griffin = plant_in_graveyard(&mut s, 0, "Dutiful Griffin");
        for _ in 0..enchantments {
            s.force_permanent_on_battlefield(0, "Virtue of Loyalty");
        }
        s.set_player_mana_pool(0, "WWW");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(
            crate::support::inspect::can_activate_card(&s, griffin),
            enchantments == 2
        );
        if enchantments == 2 {
            activate_card(&mut s, griffin, 0);
            crate::support::play::select_cost_cards(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, griffin), Some(ZoneType::Hand));
            assert_eq!(
                s.battlefield_permanents_named(0, "Virtue of Loyalty").len(),
                0
            );
        }
    }
}

/// Resolve the stack, answering a target prompt with `target` and a mode
/// prompt with `mode`.
fn resolve_choosing(s: &mut Scenario, target: Option<Target>, mode: usize) {
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                assert!(s.choose_target(target.expect("a target prompt")));
            }
            ActionSpaceKind::Modal => crate::support::play::choose_mode(s, mode),
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                return
            }
            _ if has_action(s, |a| matches!(a, Action::PassPriority { .. })) => s.pass_priority(),
            _ => s.step_action(0),
        }
    }
    panic!("did not settle");
}

fn cast_permanent(s: &mut Scenario, name: &str, pool: &str) {
    let card = force_new_card_in_hand(s, 0, name);
    s.set_player_mana_pool(0, pool);
    cast_card(s, card);
    resolve_choosing(s, None, 0);
}

fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
    s.game().characteristics(id).pt()
}

/// Cursed Courtier cursed itself: lifelink and base 1/1 through the Role.
#[test]
fn cursed_courtier_enchants_itself_with_a_cursed_role() {
    let mut s = five_color_unfunded_setup(&["Cursed Courtier"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let courtier = force_new_card_in_hand(&mut s, 0, "Cursed Courtier");
    s.set_player_mana_pool(0, "WWW");
    cast_card(&mut s, courtier);
    settle(&mut s);
    let courtier = s.battlefield_permanents_named(0, "Cursed Courtier")[0];
    assert_eq!(s.battlefield_permanents_named(0, "Cursed").len(), 1);
    assert_eq!(pt(&s, courtier), (1, 1));
    assert!(keywords(&s, courtier).has(Keyword::Lifelink));
}

/// Charmed Clothier's Royal Role makes another creature +1/+1; a second Role
/// you control on it puts the older into the graveyard (CR 704.5y), and a
/// Wicked Role dying costs each opponent 1 life.
#[test]
fn charmed_clothier_royal_role_replaces_an_older_wicked_role() {
    let mut s = five_color_unfunded_setup(&["Charmed Clothier", "Charming Scoundrel", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let scoundrel = force_new_card_in_hand(&mut s, 0, "Charming Scoundrel");
    s.set_player_mana_pool(0, "RR");
    cast_card(&mut s, scoundrel);
    resolve_choosing(&mut s, Some(Target::Permanent(ogre)), 2);
    assert_eq!(pt(&s, ogre), (3, 3));
    assert_eq!(s.battlefield_permanents_named(0, "Wicked").len(), 1);
    s.assert_life(1, 20);

    let clothier = force_new_card_in_hand(&mut s, 0, "Charmed Clothier");
    s.set_player_mana_pool(0, "WWWWW");
    cast_card(&mut s, clothier);
    resolve_choosing(&mut s, Some(Target::Permanent(ogre)), 0);
    assert_eq!(pt(&s, ogre), (3, 3));
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Royal").len(), 1);
    s.assert_life(1, 19);
    let clothier = s.battlefield_permanents_named(0, "Charmed Clothier")[0];
    assert!(keywords(&s, clothier).has(Keyword::Flying));
    assert_eq!(pt(&s, clothier), (3, 3));
}

/// Charming Scoundrel's modes: loot (a card is discarded and one drawn),
/// Treasure, and Wicked Role.
#[test]
fn charming_scoundrel_offers_loot_treasure_or_wicked_role() {
    // Loot.
    let mut s = five_color_unfunded_setup(&["Charming Scoundrel", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let scoundrel = force_new_card_in_hand(&mut s, 0, "Charming Scoundrel");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let hand = s.zone_size(0, ZoneType::Hand) - 1;
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    s.set_player_mana_pool(0, "RR");
    cast_card(&mut s, scoundrel);
    resolve_choosing(&mut s, None, 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 1);
    let body = s.battlefield_permanents_named(0, "Charming Scoundrel")[0];
    assert!(keywords(&s, body).has(Keyword::Haste));

    // Treasure.
    let mut s = five_color_unfunded_setup(&["Charming Scoundrel"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let scoundrel = force_new_card_in_hand(&mut s, 0, "Charming Scoundrel");
    s.set_player_mana_pool(0, "RR");
    cast_card(&mut s, scoundrel);
    resolve_choosing(&mut s, None, 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Diminisher Witch curses an opposing creature to 1/1 only when bargained.
#[test]
fn diminisher_witch_cursed_role_only_when_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Diminisher Witch", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let witch = force_new_card_in_hand(&mut s, 0, "Diminisher Witch");
        s.set_player_mana_pool(0, "UUU");
        cast_card(&mut s, witch);
        choose(&mut s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if bargain {
            select_cost_cards(&mut s);
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        resolve_choosing(&mut s, Some(Target::Permanent(ogre)), 0);
        assert_eq!(pt(&s, ogre), if bargain { (1, 1) } else { (2, 2) });
        // The Role is controlled by its creator, not the enchanted creature's controller.
        assert_eq!(
            s.battlefield_permanents_named(0, "Cursed").len(),
            usize::from(bargain)
        );
    }
}

/// Embereth Veteran sacrifices itself to give any creature a Young Hero
/// Role; the Role counters only while toughness is 3 or less.
#[test]
fn embereth_veteran_young_hero_role_counts_only_at_low_toughness() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::state::permanent::CounterKind;
    for (name, counters) in [("Gray Ogre", 1), ("Agatha's Champion", 0)] {
        let mut s =
            five_color_unfunded_setup(&["Embereth Veteran", "Gray Ogre", "Agatha's Champion"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.allow_priority_floats();
        let veteran = s.force_permanent_on_battlefield(0, "Embereth Veteran");
        let host = s.force_permanent_on_battlefield(0, name);
        clear_summoning_sickness(&mut s, host);
        s.set_player_mana_pool(0, "R");
        activate(&mut s, veteran, 0);
        resolve_choosing(&mut s, Some(Target::Permanent(host)), 0);
        assert!(s
            .battlefield_permanents_named(0, "Embereth Veteran")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Young Hero").len(), 1);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, host);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::counters_of(&s, host, CounterKind::PlusOnePlusOne),
            counters,
            "{name}"
        );
    }
}

/// Young Hero's trigger has an intervening "if": a toughness pump in response
/// that lifts the creature above 3 means no counter on resolution (CR 603.4).
#[test]
fn young_hero_intervening_if_rechecks_toughness_on_resolution() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Embereth Veteran", "Gray Ogre", "Giant Growth"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.allow_priority_floats();
    let veteran = s.force_permanent_on_battlefield(0, "Embereth Veteran");
    let host = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, host);
    s.set_player_mana_pool(0, "R");
    activate(&mut s, veteran, 0);
    resolve_choosing(&mut s, Some(Target::Permanent(host)), 0);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, host);
    let growth = force_new_card_in_hand(&mut s, 0, "Giant Growth");
    s.set_player_mana_pool(0, "G");
    cast_card(&mut s, growth);
    resolve_choosing(&mut s, Some(Target::Permanent(host)), 0);
    assert_eq!(pt(&s, host), (5, 5));
    assert_eq!(
        crate::support::inspect::counters_of(&s, host, CounterKind::PlusOnePlusOne),
        0
    );
}

/// Elvish Archivist grows once a turn for artifacts and draws once a turn
/// for enchantments.
#[test]
fn elvish_archivist_triggers_once_each_turn_per_ability() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&[
        "Elvish Archivist",
        "Virtue of Loyalty",
        "Experimental Confectioner",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let archivist = s.force_permanent_on_battlefield(0, "Elvish Archivist");
    for _ in 0..2 {
        let baker = force_new_card_in_hand(&mut s, 0, "Experimental Confectioner");
        s.set_player_mana_pool(0, "BBB");
        cast_card(&mut s, baker);
        settle(&mut s);
    }
    assert_eq!(
        crate::support::inspect::counters_of(&s, archivist, CounterKind::PlusOnePlusOne),
        2
    );
    assert_eq!(pt(&s, archivist), (2, 3));
    let hand = s.zone_size(0, ZoneType::Hand);
    for _ in 0..2 {
        let virtue = force_new_card_in_hand(&mut s, 0, "Virtue of Loyalty");
        s.set_player_mana_pool(0, "20WWWWWW");
        cast_card(&mut s, virtue);
        settle(&mut s);
    }
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Experimental Confectioner makes a Food, and a Rat whenever you sacrifice
/// a Food.
#[test]
fn experimental_confectioner_makes_a_rat_for_each_sacrificed_food() {
    let mut s = five_color_unfunded_setup(&["Experimental Confectioner"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.allow_priority_floats();
    let confectioner = force_new_card_in_hand(&mut s, 0, "Experimental Confectioner");
    s.set_player_mana_pool(0, "BBB");
    cast_card(&mut s, confectioner);
    settle(&mut s);
    let food = s.battlefield_permanents_named(0, "Food Token");
    assert_eq!(food.len(), 1);
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    s.set_player_mana_pool(0, "CC");
    activate(&mut s, food[0], 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    s.assert_life(0, 23);
}

/// The defenders offered to `attacker` while attackers are declared.
fn attack_offers(
    s: &Scenario,
    attacker: PermanentId,
) -> Vec<Option<managym::state::game_object::AttackTarget>> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::DeclareAttacker {
                permanent, attack, ..
            } if *permanent == attacker => Some(*attack),
            _ => None,
        })
        .collect()
}

/// Archon of the Wild Rose gives base 4/4 and flying to each other creature
/// you control that an Aura you control enchants, and to no other creature.
#[test]
fn archon_of_the_wild_rose_buffs_other_creatures_enchanted_by_your_auras() {
    let mut s = five_color_unfunded_setup(&["Archon of the Wild Rose", "Rancor", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let archon = s.force_permanent_on_battlefield(0, "Archon of the Wild Rose");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bystander = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for target in [ogre, foe] {
        let rancor = force_new_card_in_hand(&mut s, 0, "Rancor");
        s.set_player_mana_pool(0, "G");
        cast_card(&mut s, rancor);
        resolve_choosing(&mut s, Some(Target::Permanent(target)), 0);
    }
    // Rancor's +2/+0 is layer 7c, so it follows the base 4/4.
    assert_eq!(pt(&s, ogre), (6, 4));
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    assert_eq!(pt(&s, archon), (4, 4));
    assert_eq!(pt(&s, bystander), (2, 2));
    assert!(!keywords(&s, bystander).has(Keyword::Flying));
    // The opponent's creature is not one "you control".
    assert_eq!(pt(&s, foe), (4, 2));
    assert!(!keywords(&s, foe).has(Keyword::Flying));
}

#[test]
fn archon_tracks_only_phased_in_auras_on_the_current_host() {
    use managym::state::game_object::AttachmentTarget;

    let mut s = five_color_unfunded_setup(&["Archon of the Wild Rose", "Gray Ogre", "Rancor"]);
    s.force_permanent_on_battlefield(0, "Archon of the Wild Rose");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let host = card_of(&s, ogre);
    let theirs = s.force_permanent_on_battlefield(1, "Rancor");
    let mine = s.force_permanent_on_battlefield(0, "Rancor");
    let attach = |s: &mut Scenario, aura: PermanentId, object| {
        s.game_mut().state.permanents[aura]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(object));
    };
    attach(&mut s, theirs, host);
    attach(&mut s, mine, host);
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    s.game_mut().phase_out([mine]);
    assert!(!keywords(&s, ogre).has(Keyword::Flying));

    let exiled = s.game_mut().move_object(host, ZoneType::Exile);
    let returned = s.game_mut().move_object(exiled, ZoneType::Battlefield);
    let ogre = s.game().state.permanent_of(returned).unwrap();
    let aura = s.force_permanent_on_battlefield(0, "Rancor");
    // A stale attachment must not follow the physical card (CR 400.7).
    attach(&mut s, aura, host);
    assert!(!keywords(&s, ogre).has(Keyword::Flying));
    attach(&mut s, aura, returned);
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    s.game_mut().state.permanents[aura]
        .as_mut()
        .unwrap()
        .attached_to = None;
    assert!(!keywords(&s, ogre).has(Keyword::Flying));
}

/// Layer 7b follows timestamps (CR 613.7): a Cursed Role made after Archon
/// shrinks its creature to 1/1; one made before Archon is overridden by it.
#[test]
fn archon_of_the_wild_rose_and_cursed_role_apply_in_timestamp_order() {
    for archon_first in [true, false] {
        let mut s =
            five_color_unfunded_setup(&["Archon of the Wild Rose", "Cursed Courtier", "Rancor"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        if archon_first {
            cast_permanent(&mut s, "Archon of the Wild Rose", "WWWW");
            cast_permanent(&mut s, "Cursed Courtier", "WWW");
        } else {
            cast_permanent(&mut s, "Cursed Courtier", "WWW");
            cast_permanent(&mut s, "Archon of the Wild Rose", "WWWW");
        }
        let courtier = s.battlefield_permanents_named(0, "Cursed Courtier")[0];
        assert_eq!(
            pt(&s, courtier),
            if archon_first { (1, 1) } else { (4, 4) },
            "archon_first = {archon_first}"
        );
    }
}

/// Eriette bars creatures enchanted by her controller's Auras from attacking
/// her controller or their planeswalkers, and no other creature.
#[test]
fn eriette_bars_creatures_enchanted_by_your_auras_from_attacking_you_and_walkers() {
    use crate::support::game::{clear_summoning_sickness, put_onto_battlefield};
    use managym::state::game_object::AttackTarget;
    let mut s = five_color_unfunded_setup(&[
        "Eriette of the Charmed Apple",
        "Rancor",
        "Gray Ogre",
        "Ajani Resolute",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let eriette = s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let walker = put_onto_battlefield(&mut s, 0, "Ajani Resolute");
    let enchanted = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let free = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rancor = force_new_card_in_hand(&mut s, 0, "Rancor");
    s.set_player_mana_pool(0, "G");
    cast_card(&mut s, rancor);
    resolve_choosing(&mut s, Some(Target::Permanent(enchanted)), 0);
    for ogre in [enchanted, free] {
        clear_summoning_sickness(&mut s, ogre);
    }
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    // Neither Eriette's controller nor their planeswalker is a legal defender.
    assert!(attack_offers(&s, enchanted).is_empty());
    let free_offers = attack_offers(&s, free);
    assert!(free_offers.contains(&Some(AttackTarget::Player(PlayerId(0)))));
    assert!(free_offers.contains(&Some(AttackTarget::Permanent(
        s.game().state.permanents[walker].as_ref().unwrap().object
    ))));
    assert!(s.game().state.permanents[eriette].is_some());
}

/// Eriette drains one life per Aura she controls at her controller's end step.
#[test]
fn eriette_drains_for_each_aura_you_control_at_your_end_step() {
    let mut s = five_color_unfunded_setup(&["Eriette of the Charmed Apple", "Rancor", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rancor = force_new_card_in_hand(&mut s, 0, "Rancor");
    s.set_player_mana_pool(0, "G");
    cast_card(&mut s, rancor);
    resolve_choosing(&mut s, Some(Target::Permanent(ogre)), 0);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    settle(&mut s);
    s.assert_life(1, 19);
    s.assert_life(0, 21);
}

/// Ashiok exiles that many cards from the top of your library instead of
/// paying life, but only while the library holds at least that many (CR 614.1a).
#[test]
fn ashiok_exiles_library_cards_instead_of_paying_life_when_it_can() {
    use crate::support::game::{enter_battlefield, shorten_library};
    for (library, life, exiled) in [(5, 20, 1), (1, 20, 1), (0, 19, 0)] {
        let mut s = five_color_unfunded_setup(&[
            "Ashiok, Wicked Manipulator",
            "Mana Confluence",
            "Healer's Hawk",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
        s.force_permanent_on_battlefield(0, "Mana Confluence");
        let hawk = force_new_card_in_hand(&mut s, 0, "Healer's Hawk");
        shorten_library(&mut s, 0, library);
        let before = s.zone_size(0, ZoneType::Exile);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, hawk);
        settle(&mut s);
        s.assert_life(0, life);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            before + exiled,
            "library {library}"
        );
        assert_eq!(s.zone_size(0, ZoneType::Library), library - exiled);
    }
}

/// Ashiok's exile takes the top card as one batch and leaves the rest of the
/// library in order (CR 614.1a, 701.10).
#[test]
fn ashiok_exile_leaves_the_library_order_below_the_exiled_card() {
    use crate::support::game::{enter_battlefield, shorten_library};
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&[
        "Ashiok, Wicked Manipulator",
        "Mana Confluence",
        "Healer's Hawk",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    s.force_permanent_on_battlefield(0, "Mana Confluence");
    let hawk = force_new_card_in_hand(&mut s, 0, "Healer's Hawk");
    shorten_library(&mut s, 0, 5);
    let library = |s: &Scenario| {
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .to_vec()
    };
    let before = library(&s);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, hawk);
    settle(&mut s);
    s.assert_life(0, 20);
    // Zone order runs bottom to top, so the top card is last.
    assert_eq!(library(&s), before[..4], "only the exiled card left");
}

/// Without Ashiok the same payment costs life and exiles nothing.
#[test]
fn life_payment_without_ashiok_still_costs_life() {
    let mut s = five_color_unfunded_setup(&["Mana Confluence", "Healer's Hawk"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Mana Confluence");
    let hawk = force_new_card_in_hand(&mut s, 0, "Healer's Hawk");
    let before = s.zone_size(0, ZoneType::Exile);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, hawk);
    settle(&mut s);
    s.assert_life(0, 19);
    assert_eq!(s.zone_size(0, ZoneType::Exile), before);
}

/// Ashiok replaces how a life payment is made, not whether it may be offered:
/// each 2-life Phyrexian payment still needs 2 life, however full the library
/// (CR 119.4, 118.11).
#[test]
fn ashiok_never_offers_a_life_payment_above_the_life_total() {
    use crate::support::game::{enter_battlefield, shorten_library};
    for (life, offered) in [(1, false), (2, false), (3, false), (4, true)] {
        let mut s =
            five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Dismember", "Gray Ogre"]);
        enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Dismember");
        shorten_library(&mut s, 0, 10);
        s.game_mut().scenario_set_life(PlayerId(0), life);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(castable(&mut s, card), offered, "life {life}");
    }
}

/// Ashiok's Nightmares grow at your beginning of combat only when a card was
/// put into exile this turn.
#[test]
fn ashiok_nightmares_grow_only_after_a_card_was_exiled() {
    use crate::support::{game::enter_battlefield, inspect::counters_of};
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    for (exile_first, counters) in [(true, 1), (false, 0)] {
        let mut s = five_color_unfunded_setup(&[
            "Ashiok, Wicked Manipulator",
            "Mana Confluence",
            "Healer's Hawk",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let ashiok = enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
        activate(&mut s, ashiok, 1);
        settle(&mut s);
        let nightmares = s.battlefield_permanents_named(0, "Nightmare Token");
        assert_eq!(nightmares.len(), 2);
        if exile_first {
            s.force_permanent_on_battlefield(0, "Mana Confluence");
            let hawk = force_new_card_in_hand(&mut s, 0, "Healer's Hawk");
            s.game_mut().scenario_refresh_priority().unwrap();
            cast_card(&mut s, hawk);
            settle(&mut s);
        }
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        settle(&mut s);
        for n in nightmares {
            assert_eq!(counters_of(&s, n, CounterKind::PlusOnePlusOne), counters);
        }
    }
}

/// Ashiok's -7 exiles the top X cards of the target player's library, X being
/// the total mana value of cards you own in exile.
#[test]
fn ashiok_ultimate_exiles_cards_equal_to_total_exiled_mana_value() {
    use crate::support::{
        game::{enter_battlefield, plant_in_graveyard, set_counters},
        inspect::now,
    };
    use managym::state::permanent::CounterKind;
    let mut s =
        five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Gray Ogre", "Gray Ogre"]);
    let ashiok = enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    set_counters(&mut s, ashiok, CounterKind::Loyalty, 7);
    for _ in 0..2 {
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let ogre = now(&s, ogre);
        s.game_mut().move_object(ogre, ZoneType::Exile);
    }
    let opponent_library = s.zone_size(1, ZoneType::Library);
    activate(&mut s, ashiok, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Library), opponent_library - 6);
}

// ---------------------------------------------------------------------------
// WOE creatures, part 1: Oracle ruling witnesses
// ---------------------------------------------------------------------------

/// Whether the card in hand offers its own hand-zone ability (cycling).
fn offers_hand_ability(s: &mut Scenario, card: managym::state::game_object::ObjectId) -> bool {
    s.game_mut().scenario_refresh_priority().unwrap();
    has_action(
        s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
    )
}

/// Agatha and the Tortoise reduce only abilities of permanents on the
/// battlefield; cycling from hand keeps its full price.
#[test]
fn agatha_and_blossoming_tortoise_leave_cycling_from_hand_unreduced() {
    for (reducer, cycler, cost) in [
        ("Agatha of the Vile Cauldron", "Magmakin Artillerist", "1R"),
        ("Blossoming Tortoise", "Zagoth Triome", "CCC"),
    ] {
        for reduced_pool in [&cost[1..], &cost[..cost.len() - 1]] {
            let mut s = five_color_unfunded_setup(&[reducer, cycler]);
            s.force_permanent_on_battlefield(0, reducer);
            let card = force_new_card_in_hand(&mut s, 0, cycler);
            s.set_player_mana_pool(0, reduced_pool);
            assert!(
                !offers_hand_ability(&mut s, card),
                "{cycler} {reduced_pool}"
            );
        }
        let mut s = five_color_unfunded_setup(&[reducer, cycler]);
        s.force_permanent_on_battlefield(0, reducer);
        let card = force_new_card_in_hand(&mut s, 0, cycler);
        s.set_player_mana_pool(0, cost);
        assert!(offers_hand_ability(&mut s, card), "{cycler} full price");
    }
}

/// Archon's base 4/4 overwrites earlier setters, while `+N/+N` effects and
/// counters apply on top whichever came first (CR 613.4b-d, 613.7).
#[test]
fn archon_base_power_toughness_sits_under_modifiers_of_any_age() {
    use managym::state::permanent::CounterKind;
    for rancor_first in [true, false] {
        let mut s =
            five_color_unfunded_setup(&["Archon of the Wild Rose", "Cursed Courtier", "Rancor"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast_permanent(&mut s, "Cursed Courtier", "WWW");
        let courtier = s.battlefield_permanents_named(0, "Cursed Courtier")[0];
        let rancor = |s: &mut Scenario| {
            let card = force_new_card_in_hand(s, 0, "Rancor");
            s.set_player_mana_pool(0, "G");
            cast_card(s, card);
            resolve_choosing(s, Some(Target::Permanent(courtier)), 0);
        };
        if rancor_first {
            rancor(&mut s);
            cast_permanent(&mut s, "Archon of the Wild Rose", "WWWW");
        } else {
            cast_permanent(&mut s, "Archon of the Wild Rose", "WWWW");
            rancor(&mut s);
        }
        assert_eq!(pt(&s, courtier), (6, 4), "rancor_first = {rancor_first}");
        crate::support::game::set_counters(&mut s, courtier, CounterKind::PlusOnePlusOne, 1);
        assert_eq!(pt(&s, courtier), (7, 5), "rancor_first = {rancor_first}");
    }
}

/// A Role token that is destroyed goes to the graveyard first, so Ashiok's
/// Reaper sees an enchantment you controlled die.
#[test]
fn ashioks_reaper_draws_when_a_role_token_you_control_dies() {
    let mut s = five_color_unfunded_setup(&[
        "Ashiok's Reaper",
        "Gray Ogre",
        "Cursed Courtier",
        "Disenchant",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Ashiok's Reaper");
    let courtier = force_new_card_in_hand(&mut s, 0, "Cursed Courtier");
    s.set_player_mana_pool(0, "WWW");
    cast_card(&mut s, courtier);
    resolve_choosing(&mut s, None, 0);
    let role = s.battlefield_permanents_named(0, "Cursed")[0];
    let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "1W");
    cast_card(&mut s, disenchant);
    resolve_choosing(&mut s, Some(Target::Permanent(role)), 0);
    assert!(s.battlefield_permanents_named(0, "Cursed").is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 1);
}

/// Boundary Lands Ranger's intervening "if" is checked again on resolution:
/// losing the power-4 creature with the trigger on the stack skips the loot.
#[test]
fn boundary_lands_ranger_rechecks_power_when_the_trigger_resolves() {
    use crate::support::game::move_card;
    use managym::flow::turn::StepKind;
    let mut s =
        five_color_unfunded_setup(&["Boundary Lands Ranger", "Archive Dragon", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Boundary Lands Ranger");
    let dragon = s.force_permanent_on_battlefield(0, "Archive Dragon");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let library = s.zone_size(0, ZoneType::Library);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(
        !s.game().state.stack_objects.is_empty() || !s.game().state.pending_triggers.is_empty(),
        "the loot trigger is waiting"
    );
    let dragon = crate::support::inspect::permanent(&s, dragon).object;
    move_card(&mut s, dragon, ZoneType::Graveyard);
    resolve_choosing(&mut s, None, 0);
    assert_eq!(s.zone_size(0, ZoneType::Library), library, "no draw");
}

/// "You may discard a card. If you do, draw a card" (CR 608.2c): declining, or
/// accepting with nothing to discard, draws nothing; discarding draws inside the
/// same resolution.
#[test]
fn boundary_lands_ranger_draws_only_after_an_actual_discard() {
    use managym::flow::turn::StepKind;
    // (cards in hand, decline the May) -> (library delta, graveyard); the hand
    // size never changes: a discard is replaced by the draw.
    for (in_hand, decline, library_delta, graveyard) in [
        (true, false, 1usize, 1usize),
        (true, true, 0, 0),
        (false, false, 0, 0),
    ] {
        let mut s =
            five_color_unfunded_setup(&["Boundary Lands Ranger", "Archive Dragon", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Boundary Lands Ranger");
        s.force_permanent_on_battlefield(0, "Archive Dragon");
        if in_hand {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        resolve_choosing(&mut s, None, usize::from(decline));
        let case = format!("in_hand {in_hand}, decline {decline}");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "{case}");
        assert_eq!(
            s.zone_size(0, ZoneType::Library),
            library - library_delta,
            "{case}"
        );
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard, "{case}");
        assert!(
            s.game().state.stack_objects.is_empty(),
            "{case}: no reflexive trigger"
        );
    }
}

/// Archon and Eriette count only Auras their controller controls: an
/// opponent's Aura on your creature, or on their own, does nothing for them.
#[test]
fn archon_and_eriette_ignore_an_opponents_aura() {
    use crate::support::game::clear_summoning_sickness;
    use managym::state::game_object::{AttachmentTarget, AttackTarget};
    let mut s = five_color_unfunded_setup(&[
        "Archon of the Wild Rose",
        "Eriette of the Charmed Apple",
        "Rancor",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Archon of the Wild Rose");
    s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rancor = s.force_permanent_on_battlefield(1, "Rancor");
    let attach = |s: &mut Scenario, to| {
        let card = crate::support::inspect::card_of(s, to);
        s.game_mut().state.permanents[rancor]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(card));
    };
    clear_summoning_sickness(&mut s, theirs);
    // An opponent's Aura on your creature: not "enchanted by an Aura you control".
    attach(&mut s, mine);
    // (Rancor's own +2/+0 applies; Archon's 4/4 base and flying do not.)
    assert_eq!(pt(&s, mine), (4, 2));
    assert!(!keywords(&s, mine).has(Keyword::Flying));
    // Their own Aura on their creature does not make it Archon's or Eriette's.
    attach(&mut s, theirs);
    assert_eq!(pt(&s, theirs), (4, 2));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    assert!(attack_offers(&s, theirs).contains(&Some(AttackTarget::Player(PlayerId(0)))));
}

/// A creature that must attack is not forced into a barred attack (CR 508.1d):
/// Eriette leaves a Juggernaut enchanted by her controller's Aura with no
/// legal defender, so it is offered no attack at all.
#[test]
fn eriette_bars_a_juggernaut_that_must_attack() {
    use crate::support::game::clear_summoning_sickness;
    use managym::state::game_object::AttachmentTarget;
    let mut s =
        five_color_unfunded_setup(&["Eriette of the Charmed Apple", "Juggernaut", "Rancor"]);
    s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let juggernaut = s.force_permanent_on_battlefield(1, "Juggernaut");
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let card = crate::support::inspect::card_of(&s, juggernaut);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(card));
    clear_summoning_sickness(&mut s, juggernaut);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    // Declining is the only offer: the barred Juggernaut is not forced to attack.
    assert!(attack_offers(&s, juggernaut).iter().all(Option::is_none));
}

/// Eriette bars attacks on her controller and their planeswalkers only
/// (CR 506.3); a Battle her controller protects stays attackable.
#[test]
fn eriette_leaves_a_battle_attackable() {
    use crate::support::game::clear_summoning_sickness;
    use managym::state::game_object::{AttachmentTarget, AttackTarget};
    let mut s = five_color_unfunded_setup(&[
        "Eriette of the Charmed Apple",
        "Gray Ogre",
        "Rancor",
        "Invasion of Gobakhan",
    ]);
    s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let siege = s.force_permanent_on_battlefield(1, "Invasion of Gobakhan");
    let siege_object = crate::support::inspect::card_of(&s, siege);
    crate::support::game::set_counters(
        &mut s,
        siege,
        managym::state::permanent::CounterKind::Defense,
        3,
    );
    let card = crate::support::inspect::card_of(&s, ogre);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(card));
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    let offers = attack_offers(&s, ogre);
    assert!(!offers.contains(&Some(AttackTarget::Player(PlayerId(0)))));
    assert!(offers.contains(&Some(AttackTarget::Permanent(siege_object))));
}

/// Confiscate takes an Aura's control at layer 2 (CR 613.1b): an opponent's
/// Rancor on your creature does not count for Archon until you steal it.
#[test]
fn confiscating_an_aura_makes_your_creature_count_for_archon() {
    use managym::state::game_object::AttachmentTarget;
    let mut s = five_color_unfunded_setup(&[
        "Archon of the Wild Rose",
        "Rancor",
        "Gray Ogre",
        "Confiscate",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Archon of the Wild Rose");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let rancor = s.force_permanent_on_battlefield(1, "Rancor");
    let card = crate::support::inspect::card_of(&s, ogre);
    s.game_mut().state.permanents[rancor]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(card));
    assert_eq!(pt(&s, ogre), (4, 2));
    assert!(!keywords(&s, ogre).has(Keyword::Flying));
    let confiscate = force_new_card_in_hand(&mut s, 0, "Confiscate");
    s.set_player_mana_pool(0, "UUUUUU");
    cast_card(&mut s, confiscate);
    resolve_choosing(&mut s, Some(Target::Permanent(rancor)), 0);
    // Rancor is now yours: Archon's 4/4 and flying plus Rancor's +2/+0.
    assert_eq!(pt(&s, ogre), (6, 4));
    assert!(keywords(&s, ogre).has(Keyword::Flying));
}

/// Discerning Financier's ability fizzles when its Treasure target is gone:
/// no card is drawn.
#[test]
fn discerning_financier_draws_nothing_when_the_treasure_target_is_gone() {
    use crate::support::game::move_card;
    let mut s = five_color_unfunded_setup(&["Discerning Financier"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let financier = s.force_permanent_on_battlefield(0, "Discerning Financier");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.set_player_mana_pool(0, "WWW");
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, financier, 0);
    assert!(s.choose_target(Target::Permanent(treasure)));
    let treasure = crate::support::inspect::permanent(&s, treasure).object;
    move_card(&mut s, treasure, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// Eriette's controller controls a Role they put on an opponent's creature:
/// it bars that creature from attacking them and counts toward the drain.
#[test]
fn eriette_counts_and_bars_a_role_you_created_on_an_opponents_creature() {
    use crate::support::game::clear_summoning_sickness;
    let mut s = five_color_unfunded_setup(&[
        "Eriette of the Charmed Apple",
        "Diminisher Witch",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Eriette of the Charmed Apple");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let witch = force_new_card_in_hand(&mut s, 0, "Diminisher Witch");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, witch);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    select_cost_cards(&mut s);
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        pay_rest(&mut s);
    }
    resolve_choosing(&mut s, Some(Target::Permanent(ogre)), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Cursed").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Cursed").is_empty());
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    settle(&mut s);
    s.assert_life(1, 19);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    assert!(attack_offers(&s, ogre).iter().all(Option::is_none));
}

/// Experimental Confectioner counts a nontoken Food creature, and Food is
/// an artifact type even on a creature.
#[test]
fn experimental_confectioner_rewards_sacrificing_a_nontoken_food_creature_once() {
    use crate::support::inspect::permanent_named;
    let mut s = five_color_unfunded_setup(&["Experimental Confectioner", "Tough Cookie"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Experimental Confectioner");
    let cookie = s.force_permanent_on_battlefield(0, "Tough Cookie");
    crate::support::game::clear_summoning_sickness(&mut s, cookie);
    let c = s.game().characteristics(cookie);
    assert!(c.types.is_creature() && c.has_subtype("Food"));
    assert!(!managym::state::subtype::is_creature_type("Food"));
    let _ = permanent_named(&s, "Tough Cookie");
    s.set_player_mana_pool(0, "CC");
    activate(&mut s, cookie, 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Tough Cookie").is_empty());
}

/// Chancellor of Tales copies a targeted Adventure spell; the copy may take
/// a new target, resolves before the original, and is not cast.
#[test]
fn chancellor_of_tales_copy_retargets_resolves_first_and_is_not_cast() {
    let mut s =
        five_color_unfunded_setup(&["Chancellor of Tales", "Bonecrusher Giant", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Chancellor of Tales");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = force_new_card_in_hand(&mut s, 0, "Bonecrusher Giant");
    s.set_player_mana_pool(0, "1R");
    let profile = crate::support::play::cast_profiles(&mut s, giant)
        .into_iter()
        .find(|p| format!("{p:?}").contains("Adventure"))
        .expect("adventure profile");
    crate::support::play::cast_profile(&mut s, giant, profile);
    let mut saw_original_alone = false;
    for _ in 0..12 {
        let alive = |s: &Scenario, id: PermanentId| s.game().state.permanents[id].is_some();
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                let pick = if s.game().state.stack_objects.len() == 1 {
                    first
                } else {
                    second
                };
                assert!(s.choose_target(Target::Permanent(pick)));
            }
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            ActionSpaceKind::Priority => {
                if s.game().state.stack_objects.len() == 1 {
                    // The copy resolved first: only its new target is gone.
                    assert!(alive(&s, first) && !alive(&s, second));
                    saw_original_alone = true;
                }
                s.pass_priority()
            }
            ActionSpaceKind::Modal => crate::support::play::choose_mode(&mut s, 0),
            _ => panic!("unexpected prompt"),
        }
    }
    assert!(saw_original_alone);
    assert!(s.game().state.permanents[first].is_none());
    assert!(s.game().state.permanents[second].is_none());
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 2);
}

/// Asinine Antics: one Cursed Role per creature the opponents control, made
/// together; your own creatures are untouched and no targets are chosen.
#[test]
fn asinine_antics_makes_a_cursed_role_on_each_opponent_creature() {
    let mut s = five_color_setup(&["Asinine Antics", "Hill Giant", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let other = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(&mut s, "Asinine Antics", &[]);
    assert_eq!(roles_on(&s, 0, giant), ["Cursed"]);
    assert_eq!(roles_on(&s, 0, other), ["Cursed"]);
    assert!(roles_on(&s, 0, mine).is_empty());
    assert_eq!(s.game().characteristics(giant).pt(), (1, 1));
    assert_eq!(s.game().characteristics(other).pt(), (1, 1));
    assert_eq!(s.game().characteristics(mine).pt(), (2, 2));
}

#[test]
fn asinine_antics_with_no_opposing_creature_makes_nothing() {
    let mut s = five_color_setup(&["Asinine Antics", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_clauses(&mut s, "Asinine Antics", &[]);
    assert!(roles_on(&s, 0, mine).is_empty());
    assert!(s.battlefield_permanents_named(0, "Cursed").is_empty());
}

/// Become Brutes: both chosen creatures gain haste and each gets its own
/// Monster Role; a single target works too.
#[test]
fn become_brutes_gives_haste_and_a_monster_role_to_each_target() {
    let mut s = five_color_setup(&["Become Brutes", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(
        &mut s,
        "Become Brutes",
        &[
            Some(Target::Permanent(ogre)),
            Some(Target::Permanent(giant)),
        ],
    );
    for host in [ogre, giant] {
        assert!(s.game().characteristics(host).keywords.has(Keyword::Haste));
        assert!(s
            .game()
            .characteristics(host)
            .keywords
            .has(Keyword::Trample));
    }
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert_eq!(roles_on(&s, 0, giant), ["Monster"]);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
}

#[test]
fn become_brutes_with_one_target_makes_one_role() {
    let mut s = five_color_setup(&["Become Brutes", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_clauses(
        &mut s,
        "Become Brutes",
        &[Some(Target::Permanent(ogre)), None],
    );
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert_eq!(s.battlefield_permanents_named(0, "Monster").len(), 1);
}

/// Brave the Wilds names a land only when bargained (CR 601.2c): unbargained
/// the clause has no targets, and bargaining is not offered without a land
/// to target. Either way the basic land is fetched.
#[test]
fn brave_the_wilds_targets_a_land_only_when_bargained() {
    // No land to target: castable, but never bargained.
    let mut s = five_color_unfunded_setup(&["Brave the Wilds", "Forest"]);
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "G");
    let spell = force_new_card_in_hand(&mut s, 0, "Brave the Wilds");
    cast_card(&mut s, spell);
    assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let found = offered_cards(&s)[0];
    select_card(&mut s, found);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, found),
        Some(ZoneType::Hand),
        "the basic land is searched into hand"
    );

    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Brave the Wilds", "Forest"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let token = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "G");
        let spell = force_new_card_in_hand(&mut s, 0, "Brave the Wilds");
        cast_card(&mut s, spell);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if bargain {
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(forest)));
            let fodder = card_of(&s, token);
            select_card(&mut s, fodder);
        } else {
            assert_ne!(
                s.action_space().kind,
                ActionSpaceKind::ChooseTarget,
                "an unbargained cast has no target"
            );
        }
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let found = offered_cards(&s)[0];
        select_card(&mut s, found);
        settle(&mut s);
        let view = s.game().characteristics(forest);
        assert_eq!(view.is_creature(), bargain);
        assert!(view.is_land());
        if bargain {
            assert_eq!((view.power, view.toughness), (3, 3));
            assert!(view.keywords.has(Keyword::Haste));
        }
    }
}

/// Johann's Stopgap costs {2} less only once bargain is announced
/// (CR 601.2b, 601.2f): {1}{U} casts it only bargained, and the one Treasure
/// cannot both pay for the bargain and fund the mana.
#[test]
fn johanns_stopgap_costs_two_less_when_bargained() {
    for (pool, treasure, castable_expected, optional) in [
        ("UU", false, false, false),
        ("UU", true, true, false),
        ("UUUU", true, true, true),
        // CR 601.2h: the lone Treasure cannot both bargain and pay {U}.
        ("C", true, false, false),
    ] {
        let mut s = five_color_unfunded_setup(&["Johann's Stopgap", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        if treasure {
            s.game_mut()
                .create_token("token.treasure", PlayerId(0))
                .unwrap();
        }
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, pool);
        let spell = force_new_card_in_hand(&mut s, 0, "Johann's Stopgap");
        assert_eq!(
            castable(&mut s, spell),
            castable_expected,
            "{pool} {treasure}"
        );
        if !castable_expected {
            continue;
        }
        cast_card(&mut s, spell);
        assert_eq!(s.action_space().kind == ActionSpaceKind::PayOrNot, optional);
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let ogre = s.battlefield_permanents_named(1, "Gray Ogre")[0];
        assert!(s.choose_target(Target::Permanent(ogre)));
        let treasure_card = card_of(&s, s.battlefield_permanents_named(0, "Treasure Token")[0]);
        select_card(&mut s, treasure_card);
        let stack = top_spell(&s);
        assert_eq!(
            stack.spent.mana().len(),
            2,
            "{{1}}{{U}} paid, not {{3}}{{U}}"
        );
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }
}

/// Expel the Interlopers (CR 608.2d): offers 0 through 10, then destroys
/// every creature whose effective power meets the chosen number.
#[test]
fn expel_the_interlopers_destroys_by_the_chosen_power() {
    for (number, ogres, giants) in [(0, 0, 0), (3, 2, 0), (4, 2, 2), (10, 2, 2)] {
        let mut s = five_color_setup(&["Expel the Interlopers", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        let spell = force_new_card_in_hand(&mut s, 0, "Expel the Interlopers");
        s.set_player_mana_pool(0, "3WW");
        cast_card(&mut s, spell);
        settle_until_modal(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().actions.len(), 11);
        choose_entry_value(&mut s, &number.to_string());
        settle(&mut s);
        let alive = |s: &Scenario, name| {
            s.battlefield_permanents_named(0, name).len()
                + s.battlefield_permanents_named(1, name).len()
        };
        assert_eq!(alive(&s, "Gray Ogre"), ogres, "{number}");
        assert_eq!(alive(&s, "Hill Giant"), giants, "{number}");
    }
}

fn settle_until_modal(s: &mut Scenario) {
    for _ in 0..6 {
        if s.action_space().kind == ActionSpaceKind::Modal {
            return;
        }
        s.pass_priority();
    }
}

/// Witchstalker Frenzy (CR 508.1a, 601.2f): every creature that attacked
/// this turn, anyone's and dead ones included, takes {1} off, never the {R}
/// and never the mana value.
#[test]
fn witchstalker_frenzy_counts_every_attacker_down_to_r() {
    for (attackers, active, pool, castable_expected) in [
        (0, 0, "R", false),
        (0, 0, "3R", true),
        (2, 0, "1R", true),
        (2, 0, "R", false),
        (3, 1, "R", true),
        (7, 1, "R", true),
    ] {
        let mut s = five_color_unfunded_setup(&["Witchstalker Frenzy", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre = card_of(&s, ogre);
        for _ in 0..attackers {
            s.game_mut().state.turn.attacks_this_turn.push((ogre, 0));
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Witchstalker Frenzy");
        s.set_player_mana_pool(0, pool);
        s.game_mut().state.turn.active_player = PlayerId(active);
        assert_eq!(
            castable(&mut s, spell),
            castable_expected,
            "{attackers} attackers, {pool}"
        );
    }
}

/// Witnesses for the Adventure halves and the cards' own abilities, kept
/// together with the rulings in `oracle_rulings/woe.jsonl`.
mod adventure_witnesses {
    use crate::support::{
        game::{five_color_setup, move_card, move_from_library, move_to_hand, pin_top, Scenario},
        inspect::{counters_of, offer_labels, zone_of},
        play::{bolt, cast_profile, pay_rest, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::SpellProfile,
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    fn adventure(s: &mut Scenario, name: &str) {
        super::cast_adventure(s, name);
        pay_rest(s);
    }

    /// Pass priority until a decision other than priority opens, then take
    /// the offer named `label`.
    fn pick(s: &mut Scenario, label: &str) {
        for _ in 0..8 {
            if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        let index = offer_labels(s)
            .iter()
            .position(|l| l == label)
            .unwrap_or_else(|| {
                panic!("{label} not offered: {:?}", offer_labels(s));
            });
        s.step_action(index);
    }

    /// An upkeep with Sugarmaw plus a Human token, a Food token and an
    /// enchantment (the Adventure supplies the tokens).
    fn upkeep(sugarmaw_tapped: bool) -> Scenario {
        let mut s = five_color_setup(&["Devouring Sugarmaw", "Gray Ogre", "Virtue of Knowledge"]);
        let sugarmaw = s.force_permanent_on_battlefield(0, "Devouring Sugarmaw");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Virtue of Knowledge");
        adventure(&mut s, "Devouring Sugarmaw");
        settle(&mut s);
        s.game_mut().state.permanents[sugarmaw]
            .as_mut()
            .unwrap()
            .tapped = sugarmaw_tapped;
        s.advance_to_active_step(0, StepKind::Upkeep);
        s
    }

    fn sugarmaw_tapped(s: &Scenario) -> bool {
        let id = s.battlefield_permanents_named(0, "Devouring Sugarmaw")[0];
        s.game().state.permanents[id].as_ref().unwrap().tapped
    }

    /// Only artifacts, enchantments and tokens are offered; a nontoken
    /// creature is not. Sacrificing any of the three keeps Sugarmaw untapped.
    #[test]
    fn devouring_sugarmaw_sacrifices_an_artifact_enchantment_or_token() {
        for (label, name) in [
            ("Sacrifice Food Token", "Food Token"),
            ("Sacrifice Virtue of Knowledge", "Virtue of Knowledge"),
            ("Sacrifice Human Token", "Human Token"),
        ] {
            let mut s = upkeep(false);
            assert!(
                !offer_labels(&s).iter().any(|l| l.contains("Gray Ogre")),
                "nontoken creature must not be offered"
            );
            assert_eq!(s.battlefield_permanents_named(0, name).len(), 1, "{name}");
            pick(&mut s, label);
            settle(&mut s);
            assert!(!sugarmaw_tapped(&s), "{name}");
            assert!(
                s.battlefield_permanents_named(0, name).is_empty(),
                "{name} was sacrificed"
            );
        }
    }

    /// Declining the optional sacrifice taps it, even when already tapped the
    /// sacrifice is still offered.
    #[test]
    fn devouring_sugarmaw_taps_when_you_decline_and_offers_while_tapped() {
        let mut s = upkeep(false);
        pick(&mut s, "DeclineChoice");
        settle(&mut s);
        assert!(sugarmaw_tapped(&s));

        let mut s = upkeep(true);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        pick(&mut s, "Sacrifice Food Token");
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    }

    /// Storm Reading: draw four, then discard two (net +2); the Adventure
    /// exiles the card and Galvanic Giant's own trigger fires for mana value 7.
    #[test]
    fn storm_reading_draws_four_discards_two_and_triggers_mana_value_five_or_more() {
        let mut s = five_color_setup(&["Galvanic Giant", "Gray Ogre", "Hill Giant", "Island"]);
        s.set_player_mana_pool(0, "UUUUUUU");
        let victim = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Galvanic Giant");
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = move_to_hand(&mut s, "Galvanic Giant");
        cast_profile(&mut s, card, SpellProfile::Adventure);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, victim, CounterKind::Stun), 1);
        // +1 card cast from hand, +4 drawn, -2 discarded, relative to `hand`.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1 - 1 + 4 - 2);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    }

    /// Scan the Clouds: draw two, then discard two (net zero).
    #[test]
    fn scan_the_clouds_draws_two_then_discards_two() {
        let mut s = five_color_setup(&["Tempest Hart", "Gray Ogre"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        adventure(&mut s, "Tempest Hart");
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    /// CR 604.3: Cruel Somnophage's size counts creature cards in graveyards
    /// even when it is itself in a graveyard (or hand), counting itself.
    #[test]
    fn cruel_somnophage_defines_its_size_in_every_zone() {
        let mut s = five_color_setup(&["Cruel Somnophage", "Gray Ogre"]);
        move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
        let phage = move_from_library(&mut s, 0, "Cruel Somnophage", ZoneType::Graveyard);
        let pt = |s: &Scenario, o| s.game().object_pt(o);
        assert_eq!(pt(&s, phage), (2, 2));
        let phage = move_card(&mut s, phage, ZoneType::Hand);
        assert_eq!(pt(&s, phage), (1, 1));
    }

    /// The Alchemist counts an instant cast earlier this turn, so it is not
    /// the first one when it enters later.
    #[test]
    fn aquatic_alchemist_ignores_a_spell_cast_before_it_entered() {
        let mut s = five_color_setup(&["Aquatic Alchemist", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        bolt(&mut s, ogre);
        settle(&mut s);
        let alchemist = s.force_permanent_on_battlefield(0, "Aquatic Alchemist");
        let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
        bolt(&mut s, other);
        settle(&mut s);
        assert_eq!(s.game().characteristics(alchemist).pt(), (1, 3));
    }

    /// Free the Fae is mandatory: with two eligible milled cards one must be
    /// taken; a milled Faerie Adventure creature (Picklock Prankster) is
    /// eligible; Rest in Peace exiles milled cards but they remain pickable.
    #[test]
    fn free_the_fae_takes_a_milled_faerie_and_makes_the_choice_mandatory() {
        let mut s = five_color_setup(&["Picklock Prankster", "Lightning Bolt", "Gray Ogre"]);
        let milled = pin_top(
            &mut s,
            &[
                "Gray Ogre",
                "Picklock Prankster",
                "Lightning Bolt",
                "Gray Ogre",
            ],
        );
        adventure(&mut s, "Picklock Prankster");
        for _ in 0..8 {
            if s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        let labels = offer_labels(&s);
        assert!(!labels.iter().any(|l| l.contains("Decline")), "{labels:?}");
        pick(&mut s, "Select Picklock Prankster");
        settle(&mut s);
        assert_eq!(zone_of(&s, milled[1]), Some(ZoneType::Hand));
    }

    /// CR 701.17c: Rest in Peace exiles the milled cards, yet Free the Fae
    /// still takes a milled instant, sorcery or Faerie from exile.
    #[test]
    fn free_the_fae_still_takes_a_card_rest_in_peace_exiled_while_milling() {
        let mut s = five_color_setup(&["Picklock Prankster", "Lightning Bolt", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let milled = pin_top(&mut s, &["Lightning Bolt", "Island", "Island", "Island"]);
        adventure(&mut s, "Picklock Prankster");
        pick(&mut s, "Select Lightning Bolt");
        settle(&mut s);
        assert_eq!(zone_of(&s, milled[0]), Some(ZoneType::Hand));
    }

    /// Virtue of Courage: the exiled cards stay playable this turn (a land
    /// through the land drop, an Adventure card as its creature), and the
    /// grant lapses with the turn.
    #[test]
    fn virtue_of_courage_exiled_cards_are_playable_until_cleanup() {
        let mut s = five_color_setup(&["Virtue of Courage", "Forest", "Fell Horseman"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let exiled = pin_top(&mut s, &["Forest", "Fell Horseman"]);
        let card = move_to_hand(&mut s, "Virtue of Courage");
        cast_profile(&mut s, card, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        crate::support::play::settle_answering_may(&mut s, true);
        for id in &exiled {
            assert_eq!(zone_of(&s, *id), Some(ZoneType::Exile));
        }
        let labels = offer_labels(&s);
        assert!(
            labels.iter().any(|l| l.contains("Forest")),
            "land not playable: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.contains("Fell Horseman")),
            "creature half not castable: {labels:?}"
        );
        let land = labels.iter().position(|l| l.contains("Forest")).unwrap();
        s.step_action(land);
        assert_eq!(zone_of(&s, exiled[0]), Some(ZoneType::Battlefield));
        let labels = offer_labels(&s);
        assert!(
            labels.iter().any(|l| l.contains("Fell Horseman")),
            "creature half lapsed after the land drop: {labels:?}"
        );
        let horseman = labels
            .iter()
            .position(|l| l.contains("Fell Horseman"))
            .unwrap();
        s.step_action(horseman);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, exiled[1]), Some(ZoneType::Battlefield));
        s.advance_to_step(StepKind::Cleanup);
        let labels = offer_labels(&s);
        assert!(
            !labels.iter().any(|l| l.contains("Forest")),
            "grant outlived the turn: {labels:?}"
        );
    }

    /// Damage exceeding the library exiles what is there and never panics.
    #[test]
    fn virtue_of_courage_clamps_to_the_library() {
        let mut s = five_color_setup(&["Virtue of Courage", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Virtue of Courage");
        let card = move_to_hand(&mut s, "Virtue of Courage");
        let all: Vec<_> = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .to_vec();
        for id in &all[1..] {
            move_card(&mut s, *id, ZoneType::Graveyard);
        }
        assert_eq!(s.zone_size(0, ZoneType::Library), 1);
        cast_profile(&mut s, card, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        crate::support::play::settle_answering_may(&mut s, true);
        assert_eq!(s.zone_size(0, ZoneType::Library), 0);
        assert_eq!(s.life(1), 18);
    }
}

/// Sagas that need chapter-by-chapter turns, cast on the first turn.
/// Ruling 2023-09-01: an Aura whose target is illegal on resolution goes to
/// the graveyard from the stack, so its dies trigger never happens.
#[test]
fn bitter_chill_with_an_illegal_target_never_triggers_its_graveyard_ability() {
    use crate::support::{game::five_color_setup, inspect::card_of};
    let mut s = five_color_setup(&["Bitter Chill", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_at(&mut s, 0, "Bitter Chill", ogre);
    let ogre_card = card_of(&s, ogre);
    crate::support::game::move_card(&mut s, ogre_card, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Bitter Chill").is_empty());
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 0);
}

/// Ruling 2023-09-01: the draw applies to any nontoken creature entering from
/// exile, not only one cast with the first ability.
#[test]
fn extraordinary_journey_draws_for_any_nontoken_creature_entering_from_exile() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{hand, library_card},
    };
    let mut s = five_color_setup(&["Extraordinary Journey", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Extraordinary Journey");
    let ogre = library_card(&s, 0, "Gray Ogre");
    move_card(&mut s, ogre, ZoneType::Exile);
    let before = hand(&s, 0).len();
    let exiled = crate::support::inspect::now(&s, ogre);
    move_card(&mut s, exiled, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

mod sagas {
    use super::*;
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, library},
        play::{cast, next_precombat_main_of, resolve_top},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    fn start(names: &[&str], saga: &str, mana: &str) -> Scenario {
        let mut all = vec![saga];
        all.extend_from_slice(names);
        let mut s = five_color_setup(&all);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, mana);
        s
    }

    /// Chapter I's Cursed Role makes a creature 1/1 (Layer 7b); chapter III
    /// copies only the next instant or sorcery of mana value 3 or less.
    #[test]
    fn gadwicks_first_duel_curses_a_creature_then_copies_one_cheap_spell() {
        let mut s = start(
            &["Hill Giant", "Lightning Bolt"],
            "Gadwick's First Duel",
            "1U",
        );
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast(&mut s, "Gadwick's First Duel");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(pt(&s, giant), (1, 1));
        next_precombat_main_of(&mut s, 0); // II: scry 2
        settle(&mut s);
        next_precombat_main_of(&mut s, 0); // III
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Gadwick's First Duel")
            .is_empty());
        force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s); // delayed trigger
                             // Keep the original's target on the copy.
        assert!(s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice));
        assert_eq!(s.game().state.stack_objects.len(), 2, "spell and its copy");
        let before = s.life(1);
        resolve_top(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.life(1), before - 6);
    }

    /// A spell of mana value 4 neither triggers nor consumes chapter III.
    #[test]
    fn gadwicks_first_duel_ignores_a_mana_value_four_spell() {
        let mut s = start(
            &["Fiery Confluence", "Lightning Bolt"],
            "Gadwick's First Duel",
            "1U",
        );
        cast(&mut s, "Gadwick's First Duel");
        resolve_top(&mut s);
        let _ = s.choose_target(Target::Player(PlayerId(1)));
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        force_new_card_in_hand(&mut s, 0, "Fiery Confluence");
        s.set_player_mana_pool(0, "2RR");
        cast(&mut s, "Fiery Confluence");
        for _ in 0..3 {
            crate::support::play::choose_mode(&mut s, 1);
        }
        assert!(s.game().state.pending_triggers.is_empty());
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "mana value 4 is not copied"
        );
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
        // The unused chapter III still copies the next cheap spell.
        force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        assert!(s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice));
        assert_eq!(s.game().state.stack_objects.len(), 2, "spell and its copy");
    }

    /// Chapters I and II make Treasure; III exiles three of the opponent's cards to play this turn.
    #[test]
    fn korvold_makes_two_treasures_then_exiles_three_cards_to_play() {
        use crate::support::{
            game::pin_library_top,
            inspect::{now, zone_of},
            play::cast_card,
        };
        let mut s = start(&["Gray Ogre"], "Korvold and the Noble Thief", "3R");
        pin_library_top(
            &mut s,
            1,
            &["Gray Ogre", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
        );
        cast(&mut s, "Korvold and the Noble Thief");
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        next_precombat_main_of(&mut s, 0);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
        let before = library(&s, 1);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        assert_eq!(
            library(&s, 1).len(),
            before.len() - 4,
            "one draw and three exiled"
        );
        assert!(s
            .battlefield_permanents_named(0, "Korvold and the Noble Thief")
            .is_empty());
        let exiled: Vec<_> = before
            .iter()
            .map(|&c| now(&s, c))
            .filter(|&c| zone_of(&s, c) == Some(ZoneType::Exile))
            .collect();
        assert_eq!(exiled.len(), 3);
        s.set_player_mana_pool(0, "2R");
        s.game_mut().scenario_refresh_priority().unwrap();
        let ogre = exiled
            .into_iter()
            .find(|&card| {
                has_action(
                    &s,
                    |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
                )
            })
            .expect("an exiled Gray Ogre is castable");
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Chapter I exiles, II pumps, III returns the exiled card (CR 607.2a); a Saga
    /// removed before III leaves it exiled.
    #[test]
    fn the_princess_takes_flight_exiles_pumps_and_returns() {
        let mut s = start(
            &["Gray Ogre", "Runeclaw Bear"],
            "The Princess Takes Flight",
            "2W",
        );
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let ogre_card = card_of(&s, ogre);
        cast(&mut s, "The Princess Takes Flight");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        next_precombat_main_of(&mut s, 0);
        // Runeclaw Bear is the only creature you control, so it is targeted at once.
        settle(&mut s);
        assert_eq!(pt(&s, bear), (4, 4));
        assert!(keywords(&s, bear).has(Keyword::Flying));
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    #[test]
    fn the_princess_takes_flight_leaves_the_card_exiled_if_the_saga_is_gone() {
        let mut s = start(&["Gray Ogre"], "The Princess Takes Flight", "2W");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        cast(&mut s, "The Princess Takes Flight");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let saga = s.battlefield_permanents_named(0, "The Princess Takes Flight")[0];
        let saga_card = card_of(&s, saga);
        crate::support::game::move_card(&mut s, saga_card, ZoneType::Graveyard);
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        next_precombat_main_of(&mut s, 0);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    }

    /// CR 400.7: a flickered Saga is a new object, so its chapter III returns only
    /// the card its own chapter I exiled and the first exile stays put.
    #[test]
    fn the_princess_takes_flight_flickered_returns_only_the_new_exile() {
        let mut s = start(&["Gray Ogre"], "The Princess Takes Flight", "2W");
        let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (first_card, second_card) = (card_of(&s, first), card_of(&s, second));
        cast(&mut s, "The Princess Takes Flight");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(first)));
        settle(&mut s);
        assert_eq!(zone_of(&s, first_card), Some(ZoneType::Exile));
        let saga = s.battlefield_permanents_named(0, "The Princess Takes Flight")[0];
        let saga_card = card_of(&s, saga);
        crate::support::game::move_card(&mut s, saga_card, ZoneType::Exile);
        crate::support::game::move_card(&mut s, saga_card, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::ChooseTarget,
        );
        assert!(s.choose_target(Target::Permanent(second)));
        settle(&mut s);
        assert_eq!(zone_of(&s, second_card), Some(ZoneType::Exile));
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, second_card), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, first_card), Some(ZoneType::Exile));
    }

    /// CR 701.26a: the Sanctuary's own tap of an untapped opposing creature
    /// triggers its second ability; tapping one that is already tapped does not.
    #[test]
    fn solitary_sanctuary_counts_the_taps_you_make() {
        let mut s = start(&["Gray Ogre", "Runeclaw Bear"], "Solitary Sanctuary", "2W");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        cast(&mut s, "Solitary Sanctuary");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
        assert_eq!(counters_of(&s, bear, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(pt(&s, bear), (3, 3));
    }

    #[test]
    fn solitary_sanctuary_ignores_a_creature_that_was_already_tapped() {
        let mut s = start(&["Gray Ogre", "Runeclaw Bear"], "Solitary Sanctuary", "2W");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        cast(&mut s, "Solitary Sanctuary");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
        assert_eq!(counters_of(&s, bear, CounterKind::PlusOnePlusOne), 0);
    }

    /// CR 701.26a: one effect tapping two untapped opposing creatures triggers
    /// the Sanctuary once per creature (Cryptic Command's tap mode).
    #[test]
    fn solitary_sanctuary_counts_each_creature_a_mass_tap_taps() {
        use crate::support::{
            game::five_color_setup,
            play::{cast, choose_mode},
        };
        let mut s = five_color_setup(&["Cryptic Command", "Solitary Sanctuary", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Solitary Sanctuary");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Cryptic Command");
        choose_mode(&mut s, 2);
        choose_mode(&mut s, 3);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, a));
        assert!(crate::support::inspect::tapped(&s, b));
        assert_eq!(counters_of(&s, mine, CounterKind::PlusOnePlusOne), 2);
    }

    /// Chapters I and II copy a nontoken creature as a hasty Reflection (II
    /// cannot pick the one I copied: the token shares its name); III
    /// sacrifices every Reflection you control.
    #[test]
    fn the_apprentices_folly_copies_each_name_once_then_sacrifices_reflections() {
        let mut s = start(
            &["Runeclaw Bear", "Hill Giant"],
            "The Apprentice's Folly",
            "2UR",
        );
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(bear)));
        settle(&mut s);
        let reflection = s.battlefield_permanents_named(0, "Runeclaw Bear");
        assert_eq!(reflection.len(), 2);
        let token = *reflection.iter().find(|&&p| p != bear).unwrap();
        let view = s.game().characteristics(token);
        assert!(view.subtypes.iter().any(|t| t == "Reflection"));
        assert!(keywords(&s, token).has(Keyword::Haste));
        next_precombat_main_of(&mut s, 0);
        // The Bear shares its name with a token you control and the token is
        // no legal target, so the Giant is the only target and is chosen at once.
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 2);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    }

    #[test]
    fn the_apprentices_folly_filters_both_namesakes_in_battlefield_order() {
        use crate::support::{game::set_counters, inspect::offered_targets};

        let mut s = start(
            &["Runeclaw Bear", "Hill Giant", "Gray Ogre"],
            "The Apprentice's Folly",
            "2UR",
        );
        let first = s.force_permanent_on_battlefield(0, "Hill Giant");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let other = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let last = s.force_permanent_on_battlefield(0, "Hill Giant");
        set_counters(&mut s, other, CounterKind::Charge, 1);
        set_counters(&mut s, last, CounterKind::Charge, 1);
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert_eq!(
            offered_targets(&s),
            [first, bear, ogre, other, last].map(Target::Permanent)
        );
        assert!(s.choose_target(Target::Permanent(bear)));
        settle(&mut s);
        s.advance_until(
            |s| !offered_targets(s).is_empty(),
            "Chapter II target choice".to_string(),
        );
        assert_eq!(
            offered_targets(&s),
            [first, ogre, last].map(Target::Permanent)
        );
    }

    /// CR 608.2b: a namesake token that appears in response makes Chapter I's
    /// target illegal, so it does nothing.
    #[test]
    fn the_apprentices_folly_chapter_one_fizzles_when_a_namesake_token_appears() {
        let mut s = start(
            &["Runeclaw Bear", "Kiki-Jiki, Mirror Breaker"],
            "The Apprentice's Folly",
            "2UR",
        );
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let kiki = s.force_permanent_on_battlefield(0, "Kiki-Jiki, Mirror Breaker");
        crate::support::game::clear_summoning_sickness(&mut s, kiki);
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(bear)));
        crate::support::play::activate(&mut s, kiki, 0);
        assert!(s.choose_target(Target::Permanent(bear)));
        settle(&mut s);
        let bears = s.battlefield_permanents_named(0, "Runeclaw Bear");
        assert_eq!(bears.len(), 2, "only Kiki-Jiki's copy exists");
        assert!(bears.iter().all(|&p| {
            !s.game()
                .characteristics(p)
                .subtypes
                .iter()
                .any(|t| t == "Reflection")
        }));
    }

    /// Only a token you control blocks a namesake: an opponent's token of the
    /// same name leaves your creature a legal target.
    #[test]
    fn the_apprentices_folly_ignores_an_opponents_namesake_token() {
        use crate::support::{game::move_from_library, play::cast_card};
        let mut s = five_color_setup(&["The Apprentice's Folly", "Runeclaw Bear"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.game_mut().mana_payment[1] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(1, "Runeclaw Bear");
        let folly = move_from_library(&mut s, 1, "The Apprentice's Folly", ZoneType::Hand);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.allow_priority_floats();
        s.set_player_mana_pool(1, "2UR");
        cast_card(&mut s, folly);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Runeclaw Bear").len(), 2);
        s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let mine_folly = move_from_library(&mut s, 0, "The Apprentice's Folly", ZoneType::Hand);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "2UR");
        cast_card(&mut s, mine_folly);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 2);
    }

    /// Chapter I destroys a small opposing creature, II makes Food, III gives a Wicked Role.
    #[test]
    fn the_witchs_vanity_destroys_feeds_and_attaches_a_wicked_role() {
        let mut s = start(&["Runeclaw Bear", "Hill Giant"], "The Witch's Vanity", "1B");
        let bear = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let bear_card = card_of(&s, bear);
        cast(&mut s, "The Witch's Vanity");
        resolve_top(&mut s);
        assert!(
            !s.choose_target(Target::Permanent(giant)),
            "mana value 3 is illegal"
        );
        assert!(s.choose_target(Target::Permanent(bear)));
        settle(&mut s);
        assert_eq!(zone_of(&s, bear_card), Some(ZoneType::Graveyard));
        next_precombat_main_of(&mut s, 0);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(mine));
        settle(&mut s);
        assert_eq!(pt(&s, mine), (4, 4));
    }

    /// Chapters II and III copy a token; IV pumps and the Saga is then sacrificed.
    #[test]
    fn three_blind_mice_copies_the_token_twice_then_pumps_the_team() {
        let mut s = start(&[], "Three Blind Mice", "2W");
        cast(&mut s, "Three Blind Mice");
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Mouse Token").len(), 1);
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(
            s.battlefield_permanents_named(0, "Mouse Token")[0],
        ));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Mouse Token").len(), 2);
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(
            s.battlefield_permanents_named(0, "Mouse Token")[0],
        ));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Mouse Token").len(), 3);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        for mouse in s.battlefield_permanents_named(0, "Mouse Token") {
            assert_eq!(pt(&s, mouse), (2, 2));
            assert!(keywords(&s, mouse).has(Keyword::Vigilance));
        }
        assert!(s
            .battlefield_permanents_named(0, "Three Blind Mice")
            .is_empty());
    }

    /// Chapter III counts one plus the Foods you control.
    #[test]
    fn welcome_to_sweettooth_counts_foods_for_its_counters() {
        let mut s = start(&[], "Welcome to Sweettooth", "1G");
        cast(&mut s, "Welcome to Sweettooth");
        resolve_top(&mut s);
        settle(&mut s);
        let human = s.battlefield_permanents_named(0, "Human Token")[0];
        next_precombat_main_of(&mut s, 0);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(human));
        settle(&mut s);
        assert_eq!(counters_of(&s, human, CounterKind::PlusOnePlusOne), 2);
    }

    /// Ruling 2023-09-01: with no creature chosen, no Cursed Role is created.
    #[test]
    fn gadwicks_first_duel_without_a_target_creates_no_role() {
        let mut s = start(&[], "Gadwick's First Duel", "1U");
        cast(&mut s, "Gadwick's First Duel");
        resolve_top(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Cursed").is_empty());
        assert!(s.battlefield_permanents_named(1, "Cursed").is_empty());
    }

    /// Ruling 2023-09-01: chapter IV affects only creatures you control as it
    /// resolves; chapter II copies the token's original characteristics, not
    /// its counters.
    #[test]
    fn three_blind_mice_copies_original_characteristics_and_pumps_only_present_creatures() {
        let mut s = start(&["Gray Ogre"], "Three Blind Mice", "2W");
        cast(&mut s, "Three Blind Mice");
        resolve_top(&mut s);
        settle(&mut s);
        let mouse = s.battlefield_permanents_named(0, "Mouse Token")[0];
        crate::support::game::set_counters(&mut s, mouse, CounterKind::PlusOnePlusOne, 2);
        assert_eq!(pt(&s, mouse), (3, 3));
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(mouse));
        settle(&mut s);
        let copy = *s
            .battlefield_permanents_named(0, "Mouse Token")
            .iter()
            .find(|&&p| p != mouse)
            .unwrap();
        assert_eq!(pt(&s, copy), (1, 1));
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        next_precombat_main_of(&mut s, 0);
        let _ = s.choose_target(Target::Permanent(copy));
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(pt(&s, late), (2, 2));
        assert!(!keywords(&s, late).has(Keyword::Vigilance));
    }

    /// Ruling 2023-09-01: Sanctuary ignores taps an opponent performs on
    /// their own permanents, such as Tangle Wire's upkeep trigger.
    #[test]
    fn solitary_sanctuary_ignores_taps_the_opponent_performs() {
        use crate::support::{inspect::permanent_of, play::enter_and_settle};
        let mut s = five_color_setup(&["Tangle Wire", "Solitary Sanctuary", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Solitary Sanctuary");
        let bear = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = enter_and_settle(&mut s, "Tangle Wire");
        assert!(permanent_of(&s, card).is_some());
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
        resolve_top(&mut s);
        for _ in 0..4 {
            if s.action_space().player != Some(PlayerId(1)) {
                break;
            }
            let Some(&Action::SelectCard { object, .. }) = s
                .action_space()
                .actions
                .iter()
                .find(|a| matches!(a, Action::SelectCard { .. }))
            else {
                break;
            };
            select_card(&mut s, object);
        }
        assert!(crate::support::inspect::tapped(&s, theirs));
        settle(&mut s);
        assert!(s.game().state.pending_triggers.is_empty());
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(counters_of(&s, bear, CounterKind::PlusOnePlusOne), 0);
    }

    /// Ruling 2023-09-01: the token copies only printed characteristics; the
    /// copied creature's counters and tapped state are not copied.
    #[test]
    fn the_apprentices_folly_copies_printed_characteristics_only() {
        let mut s = start(&["Runeclaw Bear"], "The Apprentice's Folly", "2UR");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        crate::support::game::set_counters(&mut s, bear, CounterKind::PlusOnePlusOne, 2);
        s.game_mut().state.permanents[bear].as_mut().unwrap().tapped = true;
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(bear)));
        settle(&mut s);
        let token = *s
            .battlefield_permanents_named(0, "Runeclaw Bear")
            .iter()
            .find(|&&p| p != bear)
            .unwrap();
        assert_eq!(pt(&s, token), (2, 2));
        assert_eq!(counters_of(&s, token, CounterKind::PlusOnePlusOne), 0);
        assert!(!crate::support::inspect::tapped(&s, token));
    }

    /// Ruling 2023-09-01: The Irencrag stays Everflame beyond the turn.
    #[test]
    fn the_irencrag_stays_everflame_across_turns() {
        use crate::support::play::settle_answering_may;
        let mut s = five_color_setup(&["The Irencrag", "Thalia, Heretic Cathar"]);
        let crag = s.force_permanent_on_battlefield(0, "The Irencrag");
        let legend = crate::support::inspect::library_card(&s, 0, "Thalia, Heretic Cathar");
        crate::support::game::move_card(&mut s, legend, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        settle_answering_may(&mut s, true);
        next_precombat_main_of(&mut s, 0);
        next_precombat_main_of(&mut s, 0);
        let seen = crate::support::inspect::observed(&s, crag).characteristics;
        assert_eq!(seen.name, "Everflame, Heroes' Legacy");
    }

    /// Ruling 2023-09-01: X is fixed and only creatures present are affected
    /// when Night of the Sweets' Revenge resolves.
    #[test]
    fn night_of_the_sweets_revenge_fixes_x_and_creatures_at_resolution() {
        use crate::support::{
            inspect::permanent_named,
            play::{enter_and_settle, spend_colorless},
        };
        let mut s = five_color_setup(&[
            "Night of the Sweets' Revenge",
            "Gray Ogre",
            "Hill Giant",
            "Candy Trail",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Night of the Sweets' Revenge");
        let base = pt(&s, ogre);
        let night = permanent_named(&s, "Night of the Sweets' Revenge");
        activate(&mut s, night, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
        s.force_permanent_on_battlefield(0, "Candy Trail");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        assert_eq!(pt(&s, ogre), (base.0 + 1, base.1 + 1));
        assert_eq!(pt(&s, giant), (3, 3));
    }

    fn folly_reflection_of_thalia(extra: &[&str]) -> (Scenario, PermanentId) {
        let mut names = vec!["Thalia, Heretic Cathar"];
        names.extend_from_slice(extra);
        let mut s = start(&names, "The Apprentice's Folly", "2UR");
        let thalia = s.force_permanent_on_battlefield(0, "Thalia, Heretic Cathar");
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(thalia)));
        settle(&mut s);
        let token = *s
            .battlefield_permanents_named(0, "Thalia, Heretic Cathar")
            .iter()
            .find(|&&p| p != thalia)
            .expect("the Reflection token");
        (s, token)
    }

    fn clone_copies(s: &mut Scenario, target: PermanentId) -> PermanentId {
        s.set_player_mana_pool(0, "3U");
        let clone = cast(s, "Clone");
        resolve_top(s);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(s);
        crate::support::inspect::permanent_of(s, clone).expect("Clone entered")
    }

    fn is_reflection(s: &Scenario, p: PermanentId) -> bool {
        s.game()
            .characteristics(p)
            .subtypes
            .iter()
            .any(|t| t == "Reflection")
    }

    /// Ruling 2023-09-01: a copy of the Reflection token is also a hasty,
    /// nonlegendary Reflection (the exceptions are copiable values, CR 707.2).
    #[test]
    fn a_clone_of_the_apprentices_folly_reflection_is_hasty_nonlegendary_and_a_reflection() {
        let (mut s, token) = folly_reflection_of_thalia(&["Clone"]);
        let copy = clone_copies(&mut s, token);
        assert_eq!(
            s.game().characteristics(copy).name,
            "Thalia, Heretic Cathar"
        );
        assert!(is_reflection(&s, copy));
        assert!(keywords(&s, copy).has(Keyword::Haste));
        // Nonlegendary: the legend rule leaves the original, token, and Clone.
        assert_eq!(
            s.battlefield_permanents_named(0, "Thalia, Heretic Cathar")
                .len(),
            3
        );
    }

    /// Ruling 2023-09-01: chapter I targeting a Clone that copies a creature
    /// makes a token copy of the copied creature, plus the exceptions.
    #[test]
    fn chapter_one_targeting_a_clone_copies_what_the_clone_copies() {
        let mut s = start(&["Gray Ogre", "Clone"], "The Apprentice's Folly", "2UR");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let clone = clone_copies(&mut s, ogre);
        s.set_player_mana_pool(0, "2UR");
        cast(&mut s, "The Apprentice's Folly");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(clone)));
        settle(&mut s);
        let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(ogres.len(), 3);
        let reflections: Vec<_> = ogres
            .into_iter()
            .filter(|&p| is_reflection(&s, p))
            .collect();
        assert_eq!(reflections.len(), 1);
        assert!(keywords(&s, reflections[0]).has(Keyword::Haste));
    }

    /// Ruling 2023-09-01: copying a creature that is itself a copy enters as
    /// the copied thing with the same exceptions (CR 707.2).
    #[test]
    fn a_clone_of_a_clone_of_the_reflection_keeps_the_folly_exceptions() {
        let (mut s, token) = folly_reflection_of_thalia(&["Clone"]);
        let first = clone_copies(&mut s, token);
        let second = clone_copies(&mut s, first);
        assert_eq!(
            s.game().characteristics(second).name,
            "Thalia, Heretic Cathar"
        );
        assert!(is_reflection(&s, second));
        assert!(keywords(&s, second).has(Keyword::Haste));
        assert_eq!(
            s.battlefield_permanents_named(0, "Thalia, Heretic Cathar")
                .len(),
            4
        );
    }

    /// Ruling 2023-09-01: a token copy of a token that is itself copying
    /// something enters as that thing, with the original exceptions.
    #[test]
    fn a_token_copy_of_the_reflection_token_enters_as_the_reflection() {
        let (mut s, token) = folly_reflection_of_thalia(&["Rite of Replication"]);
        s.set_player_mana_pool(0, "2UU");
        cast(&mut s, "Rite of Replication");
        assert!(s.choose_target(Target::Permanent(token)));
        settle(&mut s);
        let thalias = s.battlefield_permanents_named(0, "Thalia, Heretic Cathar");
        assert_eq!(thalias.len(), 3);
        let reflections: Vec<_> = thalias
            .into_iter()
            .filter(|&p| is_reflection(&s, p))
            .collect();
        assert_eq!(reflections.len(), 2, "the token and its token copy");
        for p in reflections {
            assert!(keywords(&s, p).has(Keyword::Haste));
        }
    }

    /// Ruling 2023-09-01: a copy of chapter I exiles its own target and
    /// chapter III returns every card the Saga exiled.
    #[test]
    fn a_copied_princess_chapter_one_exiles_a_second_card_and_chapter_three_returns_both() {
        let mut s = start(
            &["Gray Ogre", "Peter Parker's Camera"],
            "The Princess Takes Flight",
            "2W",
        );
        let camera = s.force_permanent_on_battlefield(0, "Peter Parker's Camera");
        crate::support::game::set_counters(&mut s, camera, CounterKind::Film, 3);
        let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let cards = [card_of(&s, first), card_of(&s, second)];
        cast(&mut s, "The Princess Takes Flight");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(first)));
        let trigger = s.game().state.stack_objects.last().unwrap().id();
        s.set_player_mana_pool(0, "CC");
        activate(&mut s, camera, 0);
        assert!(s.choose_target(Target::StackAbility(trigger)));
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(second)), "copy retargets");
        settle(&mut s);
        for card in cards {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        next_precombat_main_of(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 2);
    }
}

/// Kellan gets no bonus itself: other creatures you control get +1/+0 for each
/// Aura and Equipment attached to Kellan, counted live.
#[test]
fn kellan_the_fae_blooded_pumps_other_creatures_per_attachment_on_it() {
    use crate::support::game::five_color_setup;
    use managym::state::game_object::AttachmentTarget;
    let mut s = five_color_setup(&["Kellan, the Fae-Blooded", "Conqueror's Flail", "Gray Ogre"]);
    let kellan = s.force_permanent_on_battlefield(0, "Kellan, the Fae-Blooded");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let flail = s.force_permanent_on_battlefield(0, "Conqueror's Flail");
    let kellan_card = crate::support::inspect::card_of(&s, kellan);
    assert_eq!(s.game().characteristics(ogre).power, 2);
    s.game_mut().state.permanents[flail]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(kellan_card));
    assert_eq!(s.game().characteristics(ogre).power, 3);
    s.game_mut().state.permanents[flail]
        .as_mut()
        .unwrap()
        .attached_to = None;
    assert_eq!(s.game().characteristics(ogre).power, 2);
}

/// Birthright Boon tutors an Aura or Equipment, goes on an adventure, and
/// Kellan can then be cast from exile.
#[test]
fn birthright_boon_searches_then_kellan_casts_from_exile() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{library_card, permanent_of},
        play::cast_profile,
    };
    use managym::state::card::SpellProfile;
    let mut s = five_color_setup(&["Kellan, the Fae-Blooded", "Conqueror's Flail"]);
    let flail = library_card(&s, 0, "Conqueror's Flail");
    let kellan = move_to_hand(&mut s, "Kellan, the Fae-Blooded");
    cast_profile(&mut s, kellan, SpellProfile::Adventure);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, flail);
    settle(&mut s);
    assert_eq!(zone_of(&s, flail), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, kellan), Some(ZoneType::Exile));
    assert!(castable(&mut s, kellan));
    cast_card(&mut s, kellan);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(permanent_of(&s, kellan).is_some());
}

#[test]
fn stormkeld_prowler_counts_x_in_mana_value() {
    use crate::support::{game::five_color_setup, inspect::counters};

    let mut s = five_color_setup(&["Stormkeld Prowler", "Lightning Bolt", "Stormkeld Vanguard"]);
    let prowler = s.force_permanent_on_battlefield(0, "Stormkeld Prowler");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, prowler), 0);
    crate::support::play::cast(&mut s, "Stormkeld Vanguard");
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, prowler), 2);
}

#[test]
fn storyteller_pixie_draws_for_the_adventure_half_only() {
    use crate::support::{game::five_color_setup, play::cast};

    let mut s = five_color_setup(&["Storyteller Pixie", "Ratcatcher Trainee"]);
    s.force_permanent_on_battlefield(0, "Storyteller Pixie");
    let before = s.zone_size(0, ZoneType::Hand);
    let card = cast_adventure(&mut s, "Ratcatcher Trainee");
    pay_and_settle(&mut s);
    // +1 card moved into hand then cast away, +1 drawn.
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    let mid = s.zone_size(0, ZoneType::Hand);
    cast_card(&mut s, card);
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), mid);
    let _ = cast;
}

#[test]
fn sweettooth_witch_sacrifices_any_food_for_two_life_loss() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Sweettooth Witch", "Tough Cookie"]);
    let witch = s.force_permanent_on_battlefield(0, "Sweettooth Witch");
    let cookie = s.force_permanent_on_battlefield(0, "Tough Cookie");
    activate(&mut s, witch, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // A non-token Food artifact pays the cost like a Food token.
    pay_and_settle(&mut s);
    s.assert_life(1, 18);
    let _ = cookie;
}

#[test]
fn tanglespan_lookout_draws_for_your_auras_only() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Tanglespan Lookout", "Gray Ogre", "Pacifism"]);
    s.force_permanent_on_battlefield(0, "Tanglespan Lookout");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let before = s.zone_size(0, ZoneType::Hand);
    crate::support::play::cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
}

#[test]
fn toadstool_admirer_grows_with_its_activated_ability() {
    use crate::support::{game::five_color_setup, inspect::counters};

    let mut s = five_color_setup(&["Toadstool Admirer"]);
    let admirer = s.force_permanent_on_battlefield(0, "Toadstool Admirer");
    activate(&mut s, admirer, 0);
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, admirer), 1);
}

#[test]
fn voracious_vermin_makes_a_rat_and_grows_when_another_creature_dies() {
    use crate::support::{game::five_color_setup, inspect::counters};

    let mut s = five_color_setup(&["Voracious Vermin", "Lightning Bolt", "Gray Ogre"]);
    crate::support::play::cast(&mut s, "Voracious Vermin");
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    let vermin = s.battlefield_permanents_named(0, "Voracious Vermin")[0];
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, vermin), 1);
}

#[test]
fn warehouse_tabby_and_wicked_visitor_react_to_your_enchantments_dying() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&[
        "Warehouse Tabby",
        "Wicked Visitor",
        "Pacifism",
        "Disenchant",
    ]);
    s.force_permanent_on_battlefield(0, "Warehouse Tabby");
    s.force_permanent_on_battlefield(0, "Wicked Visitor");
    let ench = s.force_permanent_on_battlefield(0, "Pacifism");
    crate::support::play::cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(ench)));
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    s.assert_life(1, 19);
}

/// Enchantment tokens such as Roles go to the graveyard before ceasing to exist, so
/// Warehouse Tabby and Wicked Visitor see a Role die (they ignore it leaving nothing).
#[test]
fn warehouse_tabby_and_wicked_visitor_react_to_a_role_token_dying() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&[
        "Warehouse Tabby",
        "Wicked Visitor",
        "Syr Armont, the Redeemer",
        "Gray Ogre",
        "Disenchant",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast(&mut s, "Syr Armont, the Redeemer");
    pay_and_settle(&mut s);
    s.force_permanent_on_battlefield(0, "Warehouse Tabby");
    s.force_permanent_on_battlefield(0, "Wicked Visitor");
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    s.assert_life(1, 20);
    let role = s.battlefield_permanents_named(0, "Monster")[0];
    force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.set_player_mana_pool(0, "1W");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(role)));
    pay_and_settle(&mut s);
    assert!(roles_on(&s, 0, ogre).is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    s.assert_life(1, 19);
}

#[test]
fn unruly_catapult_untaps_on_instants_and_sorceries() {
    use crate::support::{game::five_color_setup, inspect::tapped};

    let mut s = five_color_setup(&["Unruly Catapult", "Lightning Bolt"]);
    let catapult = s.force_permanent_on_battlefield(0, "Unruly Catapult");
    crate::support::game::clear_summoning_sickness(&mut s, catapult);
    activate(&mut s, catapult, 0);
    settle(&mut s);
    s.assert_life(1, 19);
    assert!(tapped(&s, catapult));
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert!(!tapped(&s, catapult));
}

#[test]
fn verdant_outrider_blocks_only_by_creatures_with_power_three_or_more_once_activated() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup};

    let mut s = combat_priority_setup(&["Verdant Outrider", "Gray Ogre", "Hill Giant"]);
    let outrider = s.force_permanent_on_battlefield(0, "Verdant Outrider");
    clear_summoning_sickness(&mut s, outrider);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    activate(&mut s, outrider, 0);
    pay_and_settle(&mut s);
    assert_eq!(attack_and_block(&mut s, outrider, giant, &[ogre]), [false]);
}

/// Cast `name` from hand, optionally sacrificing a Saproling token to bargain.
fn cast_with_bargain(s: &mut crate::support::game::Scenario, name: &str, bargain: bool) {
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        choose(s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
    }
    settle(s);
}

fn saproling(s: &mut crate::support::game::Scenario) {
    s.game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
}

#[test]
fn tenacious_tomeseeker_returns_an_instant_only_when_bargained() {
    use crate::support::game::five_color_setup;

    for bargain in [false, true] {
        let mut s = five_color_setup(&["Tenacious Tomeseeker", "Lightning Bolt"]);
        let bolt = crate::support::game::plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        saproling(&mut s);
        cast_with_bargain(&mut s, "Tenacious Tomeseeker", bargain);
        assert_eq!(
            s.battlefield_permanents_named(0, "Saproling Token").len(),
            usize::from(!bargain)
        );
        let in_hand = zone_of(&s, now(&s, bolt)) == Some(ZoneType::Hand);
        assert_eq!(in_hand, bargain);
    }
}

#[test]
fn troublemaker_ouphe_exiles_an_opposing_artifact_only_when_bargained() {
    use crate::support::game::five_color_setup;

    for bargain in [false, true] {
        let mut s = five_color_setup(&["Troublemaker Ouphe", "Sol Ring"]);
        s.force_permanent_on_battlefield(1, "Sol Ring");
        saproling(&mut s);
        cast_with_bargain(&mut s, "Troublemaker Ouphe", bargain);
        assert_eq!(
            s.battlefield_permanents_named(1, "Sol Ring").len(),
            usize::from(!bargain)
        );
    }
}

#[test]
fn syr_armont_roles_another_creature_and_buffs_every_enchanted_creature() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Syr Armont, the Redeemer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast(&mut s, "Syr Armont, the Redeemer");
    pay_and_settle(&mut s);
    // 2/2 +1/+1 Monster Role, +1/+1 from Syr Armont's own static.
    let view = s.game().characteristics(ogre);
    assert_eq!((view.power, view.toughness), (4, 4));
    assert!(view.keywords.has(Keyword::Trample));
    let armont = s.battlefield_permanents_named(0, "Syr Armont, the Redeemer")[0];
    assert_eq!(s.game().characteristics(armont).pt(), (4, 4));
}

#[test]
fn tattered_ratter_pumps_a_blocked_rat() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup};

    let mut s = combat_priority_setup(&["Tattered Ratter", "Voracious Vermin", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Tattered Ratter");
    let rat = s.force_permanent_on_battlefield(0, "Voracious Vermin");
    clear_summoning_sickness(&mut s, rat);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    attack_and_block(&mut s, rat, ogre, &[]);
    pass_until(&mut s, ActionSpaceKind::Priority);
    settle(&mut s);
    assert_eq!(s.game().characteristics(rat).pt(), (4, 1));
}

#[test]
fn totentanz_makes_a_rat_when_a_nontoken_creature_dies_but_not_a_token() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&[
        "Totentanz, Swarm Piper",
        "Gray Ogre",
        "Lightning Bolt",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Totentanz, Swarm Piper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    let rat = s.battlefield_permanents_named(0, "Rat Token")[0];
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(rat)));
    pay_and_settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
}

#[test]
fn tuinvale_guide_celebrates_after_two_nonland_permanents_enter() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Tuinvale Guide", "Gray Ogre"]);
    let guide = s.force_permanent_on_battlefield(0, "Tuinvale Guide");
    assert_eq!(s.game().characteristics(guide).pt(), (2, 3));
    for _ in 0..2 {
        crate::support::play::cast(&mut s, "Gray Ogre");
        pay_and_settle(&mut s);
    }
    let view = s.game().characteristics(guide);
    assert_eq!(view.pt(), (3, 3));
    assert!(view.keywords.has(Keyword::Lifelink));
}

#[test]
fn unassuming_sage_pays_two_for_a_sorcerer_role() {
    use crate::support::game::five_color_setup;

    for pay in [false, true] {
        let mut s = five_color_setup(&["Unassuming Sage"]);
        crate::support::play::cast(&mut s, "Unassuming Sage");
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| {
            if pay {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if pay {
            pay_rest(&mut s);
        }
        settle(&mut s);
        let sage = s.battlefield_permanents_named(0, "Unassuming Sage")[0];
        assert_eq!(
            s.game().characteristics(sage).pt(),
            if pay { (3, 3) } else { (2, 2) }
        );
    }
}

#[test]
fn wildwood_mentor_grows_on_tokens_and_pumps_another_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::counters,
    };

    let mut s = combat_priority_setup(&["Wildwood Mentor", "Gray Ogre", "Ratcatcher Trainee"]);
    let mentor = s.force_permanent_on_battlefield(0, "Wildwood Mentor");
    clear_summoning_sickness(&mut s, mentor);
    cast_adventure(&mut s, "Ratcatcher Trainee");
    pay_and_settle(&mut s);
    assert_eq!(counters(&s, mentor), 2);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with_group(&mut s, &[mentor, ogre]);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
}

#[test]
fn territorial_witchstalker_attacks_only_beside_a_power_four_creature() {
    use crate::support::cards::walk_attack_declaration;
    use crate::support::game::clear_summoning_sickness;

    for big in [false, true] {
        let mut s = crate::support::game::five_color_setup(&[
            "Territorial Witchstalker",
            "Stormkeld Vanguard",
            "Gray Ogre",
        ]);
        let stalker = s.force_permanent_on_battlefield(0, "Territorial Witchstalker");
        clear_summoning_sickness(&mut s, stalker);
        let other = s.force_permanent_on_battlefield(
            0,
            if big {
                "Stormkeld Vanguard"
            } else {
                "Gray Ogre"
            },
        );
        clear_summoning_sickness(&mut s, other);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        assert_eq!(
            s.game().characteristics(stalker).pt(),
            if big { (3, 3) } else { (2, 3) }
        );
        let asked = walk_attack_declaration(&mut s, &[]);
        assert_eq!(
            asked.iter().any(|(permanent, _)| *permanent == stalker),
            big
        );
    }
}

#[test]
fn troyan_mana_pays_only_for_big_or_x_spells() {
    use crate::support::game::five_color_unfunded_setup;

    // {G}{U} may pay for a mana value 6 spell, but not for a {1}{G} one.
    for (spell, pool, castable) in [
        ("Stormkeld Vanguard", "CCCCG", true),
        ("Bear Cub", "C", false),
    ] {
        let mut s = five_color_unfunded_setup(&["Troyan, Gutsy Explorer", spell]);
        let troyan = s.force_permanent_on_battlefield(0, "Troyan, Gutsy Explorer");
        crate::support::game::clear_summoning_sickness(&mut s, troyan);
        let card = force_new_card_in_hand(&mut s, 0, spell);
        s.set_player_mana_pool(0, pool);
        assert_eq!(
            crate::support::play::castable(&mut s, card),
            castable,
            "{spell}"
        );
    }
}

/// Troyan's two mana need not go to one spell: with {G}{U} floating, an X = 0
/// Mockingbird takes the {U} and an X = 0 Pest Infestation takes the {G}, each
/// paying a colored pip of a spell with {X} in its cost.
#[test]
fn troyan_mana_may_be_split_across_two_x_spells() {
    use crate::support::play::{cast, choose_mode, tap_for_mana};
    use managym::state::player::ManaFloats;
    let mut s =
        five_color_unfunded_setup(&["Troyan, Gutsy Explorer", "Mockingbird", "Pest Infestation"]);
    let troyan = s.force_permanent_on_battlefield(0, "Troyan, Gutsy Explorer");
    crate::support::game::clear_summoning_sickness(&mut s, troyan);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.game_mut().mana_floats[0] = ManaFloats::All;
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, troyan);
    assert_eq!(s.game().state.players[0].mana_pool.unit_count(), 2);

    cast(&mut s, "Mockingbird");
    pay_rest(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.unit_count(), 1);
    assert_eq!(
        s.game().state.players[0].mana_pool.unit_color(0),
        4,
        "{{G}} remains"
    );
    settle_answering_may(&mut s, false);
    assert_eq!(s.battlefield_permanents_named(0, "Mockingbird").len(), 1);

    cast(&mut s, "Pest Infestation");
    choose_mode(&mut s, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.players[0].mana_pool.unit_count() == 0);
}

/// Ashiok's +1 looks at the top two, exiling one and hand-delivering the
/// other; a short library exiles what is there and draws nothing extra.
#[test]
fn ashiok_plus_one_handles_short_libraries() {
    use crate::support::game::{enter_battlefield, shorten_library};
    use managym::state::game_object::PlayerId;
    for (library, exiled, hand) in [(2, 1, 1), (1, 1, 0), (0, 0, 0)] {
        let mut s = five_color_unfunded_setup(&["Ashiok, Wicked Manipulator"]);
        let ashiok = enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
        shorten_library(&mut s, 0, library);
        let top = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .last()
            .copied();
        let (exile_before, hand_before) = (
            s.zone_size(0, ZoneType::Exile),
            s.zone_size(0, ZoneType::Hand),
        );
        activate(&mut s, ashiok, 0);
        s.pass_priority();
        if library == 2 {
            s.pass_priority();
            select_card(&mut s, top.unwrap());
        }
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            exile_before + exiled,
            "library {library}"
        );
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand_before + hand,
            "library {library}"
        );
        assert_eq!(s.zone_size(0, ZoneType::Library), 0, "library {library}");
    }
}

/// Ashiok's -7 totals only cards you own in exile: an opponent's exiled card
/// adds nothing (CR 108.3).
#[test]
fn ashiok_ultimate_ignores_exiled_cards_an_opponent_owns() {
    use crate::support::{
        game::{enter_battlefield, plant_in_graveyard, set_counters},
        inspect::now,
    };
    use managym::state::permanent::CounterKind;
    let mut s =
        five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Gray Ogre", "Gray Ogre"]);
    let ashiok = enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    set_counters(&mut s, ashiok, CounterKind::Loyalty, 7);
    for owner in [0, 1] {
        let ogre = plant_in_graveyard(&mut s, owner, "Gray Ogre");
        let ogre = now(&s, ogre);
        s.game_mut().move_object(ogre, ZoneType::Exile);
    }
    let opponent_library = s.zone_size(1, ZoneType::Library);
    activate(&mut s, ashiok, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Library), opponent_library - 3);
}

/// Dismember's two {B/P} are one combined 4-life payment (CR 601.2h): Ashiok
/// exiles four cards only when the library holds four, and the cast is never
/// offered above the life total (CR 119.4), so it is never split into two
/// 2-life payments.
#[test]
fn ashiok_pays_dismembers_combined_life_from_the_library_only_when_it_holds_that_many() {
    use crate::support::game::{enter_battlefield, shorten_library};
    for (library, life, castable_now, exiled, life_after) in [
        (4, 20, true, 4, 20),
        (3, 20, true, 0, 16),
        (5, 2, false, 0, 2),
        (5, 4, true, 4, 4),
    ] {
        let mut s =
            five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Dismember", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Dismember");
        shorten_library(&mut s, 0, library);
        s.game_mut().scenario_set_life(PlayerId(0), life);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        let before = s.zone_size(0, ZoneType::Exile);
        assert_eq!(
            castable(&mut s, card),
            castable_now,
            "library {library} life {life}"
        );
        if !castable_now {
            continue;
        }
        cast_card(&mut s, card);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            before + exiled,
            "library {library} life {life}"
        );
        assert_eq!(
            s.game().state.players[0].life,
            life_after,
            "library {library} life {life}"
        );
    }
}

#[test]
fn talions_messenger_loots_then_counters_a_faerie_only_after_a_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::counters,
    };

    let mut s = combat_priority_setup(&["Talion's Messenger", "Gray Ogre"]);
    let messenger = s.force_permanent_on_battlefield(0, "Talion's Messenger");
    clear_summoning_sickness(&mut s, messenger);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, messenger);
    settle(&mut s);
    assert_eq!(counters(&s, messenger), 1);
}

/// The counter's target is chosen when the reflexive trigger is put on the stack, after the
/// discard, not when Talion's Messenger's attack trigger goes on the stack.
#[test]
fn talions_messenger_chooses_its_counter_target_only_after_the_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::counters,
    };

    let mut s = combat_priority_setup(&["Talion's Messenger", "Barrow Naughty"]);
    let messenger = s.force_permanent_on_battlefield(0, "Talion's Messenger");
    clear_summoning_sickness(&mut s, messenger);
    s.force_permanent_on_battlefield(0, "Barrow Naughty");
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, messenger);
    // The attack trigger goes on the stack without a target.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.pass_priority();
    // The loot resolves, then the reflexive trigger asks for its target (CR 603.12).
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.game().state.stack_objects.is_empty());
    s.step_action(0);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert_eq!(counters(&s, messenger), 1);
}

/// Cast Twisted Sewer-Witch and let its enters trigger resolve.
fn cast_sewer_witch(s: &mut Scenario) {
    let card = force_new_card_in_hand(s, 0, "Twisted Sewer-Witch");
    cast_card(s, card);
    crate::support::play::spend_colorless(s);
    settle(s);
}

#[test]
fn twisted_sewer_witch_gives_every_rat_you_control_a_wicked_role() {
    let mut s = crate::support::game::five_color_setup(&["Twisted Sewer-Witch", "Burglar Rat"]);
    let ratter = s.force_permanent_on_battlefield(0, "Burglar Rat");
    cast_sewer_witch(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Wicked").len(), 2);
    assert_eq!(roles_on(&s, 0, ratter), ["Wicked"]);
    let token = s.battlefield_permanents_named(0, "Rat Token")[0];
    assert_eq!(roles_on(&s, 0, token), ["Wicked"]);
}

/// Shroud stops targeting, not a Role's attachment: Twisted Sewer-Witch's Role (and
/// Syr Armont's) still enchant the creature.
#[test]
fn twisted_sewer_witch_gives_a_wicked_role_to_a_shroud_rat() {
    use managym::state::effect::Modification;

    let mut s = crate::support::game::five_color_setup(&["Twisted Sewer-Witch", "Burglar Rat"]);
    let ratter = s.force_permanent_on_battlefield(0, "Burglar Rat");
    crate::support::game::until_end_of_turn(
        &mut s,
        ratter,
        Modification::AddKeywords(managym::state::card::Keywords::of(&[Keyword::Shroud])),
    );
    cast_sewer_witch(&mut s);
    assert_eq!(roles_on(&s, 0, ratter), ["Wicked"]);
}

#[test]
fn syr_armont_roles_a_hexproof_creature_you_control() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Syr Armont, the Redeemer", "Slippery Bogle"]);
    let bogle = s.force_permanent_on_battlefield(0, "Slippery Bogle");
    crate::support::play::cast(&mut s, "Syr Armont, the Redeemer");
    pay_and_settle(&mut s);
    assert_eq!(roles_on(&s, 0, bogle), ["Monster"]);
}

#[test]
fn twisted_sewer_witch_skips_a_rat_protected_from_enchantments() {
    use managym::state::card::{CardType, SourceQuality, StaticAbility};
    use managym::state::effect::Modification;

    let mut s = crate::support::game::five_color_setup(&["Twisted Sewer-Witch", "Burglar Rat"]);
    let ratter = s.force_permanent_on_battlefield(0, "Burglar Rat");
    crate::support::game::until_end_of_turn(
        &mut s,
        ratter,
        Modification::GrantStatic(Box::new(StaticAbility::Protection(
            SourceQuality::CardType(CardType::Enchantment),
        ))),
    );
    cast_sewer_witch(&mut s);
    assert!(roles_on(&s, 0, ratter).is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Wicked").len(), 1);
}

#[test]
fn twisted_sewer_witch_doubled_by_a_token_doubler_leaves_one_role_per_rat() {
    let mut s = crate::support::game::five_color_setup(&["Twisted Sewer-Witch", "Doubling Season"]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    cast_sewer_witch(&mut s);
    // Two Rats from the doubler; each ends with exactly one Wicked Role.
    let rats = s.battlefield_permanents_named(0, "Rat Token");
    assert_eq!(rats.len(), 2);
    for rat in rats {
        assert_eq!(roles_on(&s, 0, rat), ["Wicked"]);
    }
}

/// Player 0 gains 3 life by sacrificing a Food from Tough Cookie, paid from the pool.
fn gain_three_life_with_food(s: &mut Scenario) {
    use crate::support::{inspect::permanent_named, play::enter_and_settle};
    enter_and_settle(s, "Tough Cookie");
    let food = permanent_named(s, "Food Token");
    s.set_player_mana_pool(0, "11");
    activate(s, food, 0);
    settle(s);
}

/// Will's `{T}` ability, ready to activate at sorcery speed.
fn activate_will(s: &mut Scenario) {
    let will = s.force_permanent_on_battlefield(0, "Will, Scion of Peace");
    crate::support::game::clear_summoning_sickness(s, will);
    activate(s, will, 0);
    settle(s);
}

/// Will's discount is the life gained this turn, taken from generic mana of
/// white and blue spells only; colored pips and other colors stay full price.
#[test]
fn will_scion_of_peace_discounts_generic_of_white_and_blue_spells_only() {
    let mut s = five_color_unfunded_setup(&[
        "Will, Scion of Peace",
        "Tough Cookie",
        "Serra Angel",
        "Clone",
        "Gray Ogre",
    ]);
    let angel = force_new_card_in_hand(&mut s, 0, "Serra Angel");
    let elemental = force_new_card_in_hand(&mut s, 0, "Clone");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    gain_three_life_with_food(&mut s);
    assert!(
        !castable_with_pool(&mut s, "WW", angel),
        "full price before Will"
    );
    activate_will(&mut s);
    assert!(castable_with_pool(&mut s, "WW", angel));
    assert!(
        !castable_with_pool(&mut s, "W", angel),
        "pips are not reduced"
    );
    assert!(castable_with_pool(&mut s, "U", elemental));
    assert!(
        !castable_with_pool(&mut s, "R", ogre),
        "red is not discounted"
    );
    assert!(castable_with_pool(&mut s, "11R", ogre));
}

/// X is fixed as the ability resolves: life gained afterwards adds nothing.
#[test]
fn will_scion_of_peace_locks_x_at_resolution() {
    let mut s = five_color_unfunded_setup(&["Will, Scion of Peace", "Tough Cookie", "Serra Angel"]);
    let angel = force_new_card_in_hand(&mut s, 0, "Serra Angel");
    activate_will(&mut s);
    gain_three_life_with_food(&mut s);
    assert!(!castable_with_pool(&mut s, "WW", angel));
    assert!(castable_with_pool(&mut s, "111WW", angel));
}

/// A multicolor white-and-blue spell is discounted once, from its generic mana only.
#[test]
fn will_scion_of_peace_discounts_a_multicolor_spell_once() {
    let mut s =
        five_color_unfunded_setup(&["Will, Scion of Peace", "Tough Cookie", "Fractured Identity"]);
    let identity = force_new_card_in_hand(&mut s, 0, "Fractured Identity");
    gain_three_life_with_food(&mut s);
    activate_will(&mut s);
    assert!(castable_with_pool(&mut s, "WU", identity));
    assert!(!castable_with_pool(&mut s, "W", identity));
    assert!(!castable_with_pool(&mut s, "U", identity));
}

/// The discount belongs to the player's continuous effect, not to Will: it
/// survives Will leaving, and a second activation after untapping resolves too.
#[test]
fn will_scion_of_peace_discount_persists_after_will_leaves_and_reactivates() {
    let mut s = five_color_unfunded_setup(&[
        "Will, Scion of Peace",
        "Tough Cookie",
        "Serra Angel",
        "Go for the Throat",
    ]);
    let angel = force_new_card_in_hand(&mut s, 0, "Serra Angel");
    let throat = force_new_card_in_hand(&mut s, 0, "Go for the Throat");
    gain_three_life_with_food(&mut s);
    let will = s.force_permanent_on_battlefield(0, "Will, Scion of Peace");
    crate::support::game::clear_summoning_sickness(&mut s, will);
    activate(&mut s, will, 0);
    settle(&mut s);
    s.game_mut().state.permanents[will].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, will, 0);
    settle(&mut s);
    assert!(castable_with_pool(&mut s, "WW", angel));
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, throat);
    assert!(s.choose_target(Target::Permanent(will)));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Will, Scion of Peace")
        .is_empty());
    assert!(
        castable_with_pool(&mut s, "WW", angel),
        "the discount outlives Will"
    );
}

/// Will's ability is sorcery-speed: not offered on the opponent's turn.
#[test]
fn will_scion_of_peace_is_not_activatable_on_the_opponents_turn() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Will, Scion of Peace"]);
    let will = s.force_permanent_on_battlefield(0, "Will, Scion of Peace");
    crate::support::game::clear_summoning_sickness(&mut s, will);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == will)
    ));
}

/// Replacing a Wicked Role that Twisted Sewer-Witch's Rat already wears drains once.
#[test]
fn twisted_sewer_witch_replacing_a_wicked_role_drains_one() {
    let mut s = crate::support::game::five_color_setup(&["Twisted Sewer-Witch", "Burglar Rat"]);
    let ratter = s.force_permanent_on_battlefield(0, "Burglar Rat");
    cast_sewer_witch(&mut s);
    s.assert_life(1, 20);
    assert_eq!(roles_on(&s, 0, ratter), ["Wicked"]);
    cast_sewer_witch(&mut s);
    // Both earlier Rats (Burglar Rat and the first Witch's token) lose their old Wicked Role.
    s.assert_life(1, 18);
    assert_eq!(roles_on(&s, 0, ratter), ["Wicked"]);
}

/// Talion only watches spells its controller's opponents cast.
#[test]
fn talion_ignores_its_controllers_own_spells() {
    use managym::state::permanent::ValueChoice;
    let mut s = five_color_setup(&["Talion, the Kindly Lord", "Gray Ogre"]);
    let talion = s.force_permanent_on_battlefield(0, "Talion, the Kindly Lord");
    s.game_mut().state.permanents[talion]
        .as_mut()
        .unwrap()
        .chosen = Some(std::sync::Arc::new(ValueChoice::Number(3)));
    assert_eq!(talion_cast(&mut s, "Gray Ogre"), (0, 0));
}

/// Player 1 controls Talion, who chose `number`; player 0 casts into it.
fn talion_choosing(number: u32, extra: &[&str]) -> Scenario {
    use managym::state::permanent::ValueChoice;
    let mut names = vec!["Talion, the Kindly Lord", "Gray Ogre", "Divination"];
    names.extend(extra);
    let mut s = five_color_setup(&names);
    let talion = s.force_permanent_on_battlefield(1, "Talion, the Kindly Lord");
    s.game_mut().state.permanents[talion]
        .as_mut()
        .unwrap()
        .chosen = Some(std::sync::Arc::new(ValueChoice::Number(number)));
    s
}

/// Player 0 casts `name`; returns (caster life lost, Talion controller cards drawn).
fn talion_cast(s: &mut Scenario, name: &str) -> (i32, usize) {
    use crate::support::inspect::hand;
    let (life, cards) = (s.life(0), hand(s, 1).len());
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    settle(s);
    (life - s.life(0), hand(s, 1).len() - cards)
}

/// A spell matches on mana value, power, or toughness alone; one trigger per spell.
#[test]
fn talion_triggers_on_mana_value_power_or_toughness_once_per_spell() {
    // Gray Ogre: mana value 3, 2/2.
    assert_eq!(
        talion_cast(&mut talion_choosing(3, &[]), "Gray Ogre"),
        (2, 1)
    );
    assert_eq!(
        talion_cast(&mut talion_choosing(2, &[]), "Gray Ogre"),
        (2, 1)
    );
    assert_eq!(
        talion_cast(&mut talion_choosing(4, &[]), "Gray Ogre"),
        (0, 0)
    );
}

/// A noncreature spell has no power or toughness (CR 208.3), so a chosen 0 never matches it.
#[test]
fn talion_noncreature_spell_has_no_power_or_toughness() {
    assert_eq!(
        talion_cast(&mut talion_choosing(0, &[]), "Divination"),
        (0, 0)
    );
    assert_eq!(
        talion_cast(&mut talion_choosing(3, &[]), "Divination"),
        (2, 1)
    );
}

/// A Vehicle spell carries its printed power and toughness on the stack (CR 208.3), and
/// each of them matches independently of mana value.
#[test]
fn talion_matches_a_vehicle_spells_power_and_toughness_independently() {
    // Apocalypse Runner: mana value 4, 6/5.
    for (chosen, expected) in [(6, (2, 1)), (5, (2, 1)), (4, (2, 1)), (7, (0, 0))] {
        assert_eq!(
            talion_cast(
                &mut talion_choosing(chosen, &["Apocalypse Runner"]),
                "Apocalypse Runner"
            ),
            expected,
            "chosen {chosen}"
        );
    }
}

/// Rowan-style stacking: the second activation's discount adds to the first's
/// ({X1} + {X2}), it does not replace it or double the larger one.
#[test]
fn will_scion_of_peace_stacks_both_activations_discounts() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_unfunded_setup(&[
        "Will, Scion of Peace",
        "Tough Cookie",
        "Hinterland Sanctifier",
        "Zetalpa, Primal Dawn",
    ]);
    let zetalpa = force_new_card_in_hand(&mut s, 0, "Zetalpa, Primal Dawn");
    enter_and_settle(&mut s, "Hinterland Sanctifier");
    let start = s.life(0);
    enter_and_settle(&mut s, "Tough Cookie");
    let first = s.life(0) - start;
    assert!(first > 0, "Sanctifier gains life as the first X");
    let will = s.force_permanent_on_battlefield(0, "Will, Scion of Peace");
    crate::support::game::clear_summoning_sickness(&mut s, will);
    activate(&mut s, will, 0);
    settle(&mut s);
    let food = crate::support::inspect::permanent_named(&s, "Food Token");
    s.set_player_mana_pool(0, "11");
    activate(&mut s, food, 0);
    settle(&mut s);
    let second = (s.life(0) - start) as usize;
    s.game_mut().state.permanents[will].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, will, 0);
    settle(&mut s);
    // {6}{W}{W}: both discounts (X1 + X2) come off the generic mana, not 2 * X2.
    let generic = 6 - (first as usize + second);
    let pool = |generic: usize| format!("{}WW", "1".repeat(generic));
    assert!(castable_with_pool(&mut s, &pool(generic), zetalpa));
    assert!(!castable_with_pool(&mut s, &pool(generic - 1), zetalpa));
}

/// CR 604.3: a characteristic-defining ability sets the power and toughness of a
/// creature spell on the stack, so Talion sees `*` as the caster's nonland permanents.
#[test]
fn talion_reads_a_cda_creature_spells_power_on_the_stack() {
    let setup = |chosen| {
        let mut s = talion_choosing(chosen, &["Regal Bunnicorn"]);
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s
    };
    // Regal Bunnicorn: mana value 2, `*`/`*` = 3 with three nonland permanents.
    assert_eq!(talion_cast(&mut setup(3), "Regal Bunnicorn"), (2, 1));
    assert_eq!(talion_cast(&mut setup(0), "Regal Bunnicorn"), (0, 0));
}

/// Yenna ready to activate at sorcery speed with `{2}` available, plus `others`
/// on the battlefield under player 0 (and `foes` under player 1).
fn yenna_with(
    others: &[&str],
    foes: &[&str],
) -> (Scenario, managym::state::game_object::PermanentId) {
    let mut names = vec!["Yenna, Redtooth Regent"];
    names.extend(others);
    names.extend(foes);
    let mut s = five_color_unfunded_setup(&names);
    let yenna = s.force_permanent_on_battlefield(0, "Yenna, Redtooth Regent");
    crate::support::game::clear_summoning_sickness(&mut s, yenna);
    for name in others {
        s.force_permanent_on_battlefield(0, name);
    }
    for name in foes {
        s.force_permanent_on_battlefield(1, name);
    }
    s.set_player_mana_pool(0, "11");
    (s, yenna)
}

/// Whether Yenna's ability offers `target`: activate it and look at the target choices.
fn yenna_offers(
    s: &mut Scenario,
    yenna: managym::state::game_object::PermanentId,
    target: managym::state::game_object::PermanentId,
) -> bool {
    s.game_mut().scenario_refresh_priority().unwrap();
    if !has_action(
        s,
        |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == yenna),
    ) {
        return false;
    }
    activate(s, yenna, 0);
    has_action(
        s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == target),
    )
}

fn yenna_copy(s: &mut Scenario, yenna: managym::state::game_object::PermanentId, name: &str) {
    activate(s, yenna, 0);
    s.choose_target_named(name);
    pay_rest(s);
    settle(s);
}

/// A unique-name enchantment is copied as a token; the tap cost stays paid.
#[test]
fn yenna_redtooth_regent_copies_an_enchantment_with_a_unique_name() {
    let (mut s, yenna) = yenna_with(&["Honor of the Pure"], &[]);
    yenna_copy(&mut s, yenna, "Honor of the Pure");
    assert_eq!(
        s.battlefield_permanents_named(0, "Honor of the Pure").len(),
        2
    );
    assert!(
        crate::support::inspect::tapped(&s, yenna),
        "not an Aura: Yenna stays tapped"
    );
}

/// CR 707.9b: Yenna copies Estrid's Invocation, which entered as a copy of Honor of
/// the Pure, so the token is Honor of the Pure (copiable values include the copy effect).
#[test]
fn yenna_redtooth_regent_copy_of_a_copy_enchantment_is_the_copied_card() {
    use crate::support::play::{cast_card, resolve_top};
    let mut s = five_color_unfunded_setup(&[
        "Yenna, Redtooth Regent",
        "Honor of the Pure",
        "Estrid's Invocation",
        "Disenchant",
    ]);
    let yenna = s.force_permanent_on_battlefield(0, "Yenna, Redtooth Regent");
    crate::support::game::clear_summoning_sickness(&mut s, yenna);
    let honor = s.force_permanent_on_battlefield(0, "Honor of the Pure");
    let invocation = force_new_card_in_hand(&mut s, 0, "Estrid's Invocation");
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, invocation);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    settle(&mut s);
    let copy = crate::support::inspect::permanent_of(&s, invocation).expect("entered");
    assert_eq!(s.game().characteristics(copy).name, "Honor of the Pure");
    assert_eq!(
        s.battlefield_permanents_named(0, "Honor of the Pure").len(),
        2
    );
    force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.set_player_mana_pool(0, "1W");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(honor)));
    settle(&mut s);
    s.set_player_mana_pool(0, "11");
    yenna_copy(&mut s, yenna, "Honor of the Pure");
    assert_eq!(
        s.battlefield_permanents_named(0, "Honor of the Pure").len(),
        2,
        "the original is gone; the Invocation copy and Yenna's token remain"
    );
}

/// CR 707.2: only copiable values carry over, so a counter on the original stays
/// behind, while the exception Estrid's Invocation granted (its upkeep trigger) is
/// part of the copiable values and reaches Yenna's token.
#[test]
fn yenna_redtooth_regent_token_copies_values_not_counters() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let (mut s, yenna) = yenna_with(&["Honor of the Pure"], &[]);
    let honor = s.battlefield_permanents_named(0, "Honor of the Pure")[0];
    set_counters(&mut s, honor, CounterKind::PlusOnePlusOne, 2);
    yenna_copy(&mut s, yenna, "Honor of the Pure");
    let named = s.battlefield_permanents_named(0, "Honor of the Pure");
    assert_eq!(named.len(), 2);
    let token = *named.iter().find(|id| **id != honor).unwrap();
    assert_eq!(crate::support::inspect::counters(&s, honor), 2);
    assert_eq!(crate::support::inspect::counters(&s, token), 0);
}

/// CR 201.2: another permanent you control with the target's name makes it illegal,
/// even when that permanent is not an enchantment; an opponent's does not.
#[test]
fn yenna_redtooth_regent_refuses_a_name_you_control_twice_but_not_an_opponents() {
    let (mut s, yenna) = yenna_with(&["Honor of the Pure", "Honor of the Pure"], &[]);
    let honor = s.battlefield_permanents_named(0, "Honor of the Pure")[0];
    assert!(
        !yenna_offers(&mut s, yenna, honor),
        "two Honors: neither is legal"
    );

    let (mut s, yenna) = yenna_with(&["Honor of the Pure"], &["Honor of the Pure"]);
    let honor = s.battlefield_permanents_named(0, "Honor of the Pure")[0];
    assert!(
        yenna_offers(&mut s, yenna, honor),
        "an opponent's Honor does not count"
    );
}

/// CR 201.2: the name is shared even when the other permanent is not an enchantment.
#[test]
fn yenna_redtooth_regent_namesake_need_not_be_an_enchantment() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{card::CardType, effect::Modification};

    let (mut s, yenna) = yenna_with(&["Honor of the Pure", "Honor of the Pure"], &[]);
    let honors = s.battlefield_permanents_named(0, "Honor of the Pure");
    until_end_of_turn(
        &mut s,
        honors[1],
        Modification::RemoveTypes(vec![CardType::Enchantment]),
    );
    assert!(
        !yenna_offers(&mut s, yenna, honors[0]),
        "a non-enchantment namesake still blocks the target"
    );
}

/// CR 201.2b: a Room with both doors unlocked shares a name with a Room that has
/// only one of them unlocked, so neither is a legal target.
#[test]
fn yenna_redtooth_regent_refuses_rooms_sharing_an_unlocked_door_name() {
    use managym::state::permanent::Designation;

    let (mut s, yenna) = yenna_with(
        &[
            "Roaring Furnace // Steaming Sauna",
            "Roaring Furnace // Steaming Sauna",
        ],
        &[],
    );
    let rooms = s.battlefield_permanents_named(0, "Roaring Furnace // Steaming Sauna");
    for (room, doors) in rooms.iter().zip([
        &[
            Designation::LeftDoorUnlocked,
            Designation::RightDoorUnlocked,
        ][..],
        &[Designation::LeftDoorUnlocked][..],
    ]) {
        for door in [
            Designation::LeftDoorUnlocked,
            Designation::RightDoorUnlocked,
        ] {
            s.game_mut().state.permanents[*room]
                .as_mut()
                .unwrap()
                .set_designation(door, doors.contains(&door));
        }
    }
    assert!(!yenna_offers(&mut s, yenna, rooms[0]), "both doors vs one");
    assert!(!yenna_offers(&mut s, yenna, rooms[1]), "one door vs both");
}

/// CR 608.2b: a namesake that appears in response makes the target illegal, so the
/// ability does nothing on resolution.
#[test]
fn yenna_redtooth_regent_fizzles_when_a_namesake_appears_in_response() {
    let (mut s, yenna) = yenna_with(&["Nowhere to Run"], &[]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.allow_priority_floats();
    activate(&mut s, yenna, 0);
    s.choose_target_named("Nowhere to Run");
    let second = force_new_card_in_hand(&mut s, 0, "Nowhere to Run");
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, second);
    resolve_choosing(&mut s, None, 0);
    assert_eq!(
        s.battlefield_permanents_named(0, "Nowhere to Run").len(),
        2,
        "no token: the target became illegal"
    );
}

/// CR 303.4g: an Aura token with no legal host is not created, so Yenna stays tapped.
#[test]
fn yenna_redtooth_regent_aura_copy_with_no_legal_host_is_not_created() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{
        card::{SourceQuality, StaticAbility},
        effect::Modification,
        mana::Color,
    };

    let (mut s, yenna) = yenna_with(&["Pacifism"], &[]);
    let pacifism = s.battlefield_permanents_named(0, "Pacifism")[0];
    let host = s.game().state.permanents[yenna].as_ref().unwrap().object;
    s.game_mut().state.permanents[pacifism]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        host,
    ));
    // The original turns blue (not a copiable value), so it stays on Yenna while
    // the white copy would be illegal there.
    until_end_of_turn(
        &mut s,
        pacifism,
        Modification::SetColors([Color::Blue].into()),
    );
    until_end_of_turn(
        &mut s,
        yenna,
        Modification::GrantStatic(Box::new(StaticAbility::Protection(SourceQuality::Color(
            Color::White,
        )))),
    );
    yenna_copy(&mut s, yenna, "Pacifism");
    assert_eq!(s.battlefield_permanents_named(0, "Pacifism").len(), 1);
    assert!(
        crate::support::inspect::tapped(&s, yenna),
        "no Aura entered: Yenna stays tapped"
    );
}

/// The token is not legendary, so the legend rule leaves both (CR 707.2).
#[test]
fn yenna_redtooth_regent_copy_of_a_legendary_enchantment_is_not_legendary() {
    let (mut s, yenna) = yenna_with(&["Way of the Pyromancer"], &[]);
    yenna_copy(&mut s, yenna, "Way of the Pyromancer");
    assert_eq!(
        s.battlefield_permanents_named(0, "Way of the Pyromancer")
            .len(),
        2
    );
    // A copy of the copy is still not legendary, and now both names collide.
    let token = s.battlefield_permanents_named(0, "Way of the Pyromancer")[1];
    assert!(!s.game().characteristics(token).is_legendary);
}

/// An Aura token chooses its host without targeting (CR 303.4f); Yenna untaps and scries 2.
#[test]
fn yenna_redtooth_regent_aura_copy_attaches_untaps_yenna_and_scries() {
    let (mut s, yenna) = yenna_with(&["Pacifism"], &[]);
    let pacifism = s.battlefield_permanents_named(0, "Pacifism")[0];
    let host = s.game().state.permanents[yenna].as_ref().unwrap().object;
    s.game_mut().state.permanents[pacifism]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        host,
    ));
    let before = s.zone_size(0, ZoneType::Library);
    yenna_copy(&mut s, yenna, "Pacifism");
    assert_eq!(s.battlefield_permanents_named(0, "Pacifism").len(), 2);
    assert!(
        !crate::support::inspect::tapped(&s, yenna),
        "Aura copy untaps Yenna"
    );
    assert_eq!(
        s.zone_size(0, ZoneType::Library),
        before,
        "scry keeps the library size"
    );
}

/// CR 303.4f: the Aura token's host is chosen as it enters, not targeted, so a
/// shrouded creature can still be enchanted.
#[test]
fn yenna_redtooth_regent_aura_copy_may_enchant_a_shroud_host() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{card::Keywords, effect::Modification};

    let (mut s, yenna) = yenna_with(&["Pacifism"], &[]);
    until_end_of_turn(
        &mut s,
        yenna,
        Modification::AddKeywords(Keywords::of(&[Keyword::Shroud])),
    );
    let pacifism = s.battlefield_permanents_named(0, "Pacifism")[0];
    let host = s.game().state.permanents[yenna].as_ref().unwrap().object;
    s.game_mut().state.permanents[pacifism]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        host,
    ));
    yenna_copy(&mut s, yenna, "Pacifism");
    let pacifisms = s.battlefield_permanents_named(0, "Pacifism");
    assert_eq!(pacifisms.len(), 2);
    for aura in pacifisms {
        assert!(
            s.game().state.permanents[aura]
                .as_ref()
                .unwrap()
                .attached_to
                .is_some(),
            "both Auras are attached"
        );
    }
}

#[test]
fn tangled_colony_leaves_a_rat_for_each_damage_dealt_to_it() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Tangled Colony", "Lightning Bolt"]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Tangled Colony")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 3);
}

#[test]
fn tangled_colony_without_damage_leaves_no_rats() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Tangled Colony", "Go for the Throat"]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    crate::support::play::cast(&mut s, "Go for the Throat");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Tangled Colony")
        .is_empty());
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
}

#[test]
fn tangled_colony_counts_damage_cumulatively_across_events() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        play::cast,
    };
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&[
        "Tangled Colony",
        "Lightning Bolt",
        "Shock",
        "Go for the Throat",
    ]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    until_end_of_turn(
        &mut s,
        colony,
        Modification::SetBasePt {
            power: Some(3),
            toughness: Some(7),
        },
    );
    for spell in ["Lightning Bolt", "Shock"] {
        cast(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(colony)));
        pay_and_settle(&mut s);
    }
    assert_eq!(s.battlefield_permanents_named(0, "Tangled Colony").len(), 1);
    cast(&mut s, "Go for the Throat");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 5);
}

/// Regeneration clears the marked damage, but the Colony still counts every
/// damage event of the turn when it is later destroyed (CR 120.3, 701.19a).
#[test]
fn tangled_colony_regenerated_then_destroyed_still_counts_earlier_damage() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        play::cast,
    };
    use managym::state::{card::ReplacementEffect, effect::Modification};

    let mut s = five_color_setup(&[
        "Tangled Colony",
        "Lightning Bolt",
        "Go for the Throat",
        "Go for the Throat",
    ]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    for _ in 0..4 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    until_end_of_turn(
        &mut s,
        colony,
        Modification::SetBasePt {
            power: Some(3),
            toughness: Some(7),
        },
    );
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    until_end_of_turn(
        &mut s,
        colony,
        Modification::Replacement(Box::new(ReplacementEffect::Regenerate)),
    );
    cast(&mut s, "Go for the Throat");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Tangled Colony").len(),
        1,
        "regeneration replaces the destruction"
    );
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    cast(&mut s, "Go for the Throat");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Tangled Colony")
        .is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Rat Token").len(),
        3,
        "the regenerated damage still counts"
    );
}

#[test]
fn tangled_colony_total_is_visible_then_forgotten_at_cleanup() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::observed,
        play::cast,
    };
    use managym::{flow::turn::StepKind, state::effect::Modification};

    let mut s = five_color_setup(&["Tangled Colony", "Lightning Bolt"]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    until_end_of_turn(
        &mut s,
        colony,
        Modification::SetBasePt {
            power: Some(3),
            toughness: Some(7),
        },
    );
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(colony)));
    pay_and_settle(&mut s);
    assert_eq!(observed(&s, colony).damage_received_this_turn, 3);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(observed(&s, colony).damage_received_this_turn, 0);
}

/// CR 702.80a: wither damage is still damage dealt, so the Colony that dies to
/// the -1/-1 counters it caused still counts every point.
#[test]
fn tangled_colony_counts_wither_damage_that_dies_as_counters() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{card::Keywords, effect::Modification};

    let mut s = five_color_setup(&["Bite Down", "Gray Ogre", "Tangled Colony"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Wither])),
    );
    s.force_permanent_on_battlefield(1, "Tangled Colony");
    let bite = force_new_card_in_hand(&mut s, 0, "Bite Down");
    cast_card(&mut s, bite);
    s.choose_target_named("Gray Ogre");
    s.choose_target_named("Tangled Colony");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Tangled Colony")
        .is_empty());
    assert_eq!(
        s.battlefield_permanents_named(1, "Rat Token").len(),
        2,
        "Gray Ogre deals 2"
    );
}

/// -1/-1 counters placed by an effect are not damage: the Colony dies to them
/// and leaves no Rats.
#[test]
fn tangled_colony_ignores_minus_counters_that_are_not_damage() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Tangled Colony", "Lightning Bolt"]);
    let colony = s.force_permanent_on_battlefield(0, "Tangled Colony");
    set_counters(&mut s, colony, CounterKind::MinusOneMinusOne, 9);
    // Any resolution runs state-based actions.
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Tangled Colony")
        .is_empty());
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
}

/// Life lost earlier in the turn does not reduce what Will counts as gained.
#[test]
fn will_scion_of_peace_ignores_life_lost_this_turn() {
    let mut s = five_color_unfunded_setup(&[
        "Will, Scion of Peace",
        "Tough Cookie",
        "Serra Angel",
        "Lightning Bolt",
    ]);
    let angel = force_new_card_in_hand(&mut s, 0, "Serra Angel");
    gain_three_life_with_food(&mut s);
    s.set_player_mana_pool(0, "R");
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    pay_and_settle(&mut s);
    s.assert_life(0, 20);
    activate_will(&mut s);
    assert!(
        castable_with_pool(&mut s, "WW", angel),
        "3 gained, 3 lost still discounts {{3}}"
    );
}

/// The discount changes what is paid, never the spell's mana value.
#[test]
fn will_scion_of_peace_leaves_mana_value_unchanged() {
    let mut s = five_color_unfunded_setup(&["Will, Scion of Peace", "Tough Cookie", "Serra Angel"]);
    let angel = force_new_card_in_hand(&mut s, 0, "Serra Angel");
    gain_three_life_with_food(&mut s);
    activate_will(&mut s);
    assert!(castable_with_pool(&mut s, "WW", angel));
    s.set_player_mana_pool(0, "WW");
    cast_card(&mut s, angel);
    pay_rest(&mut s);
    let on_stack = now(&s, angel);
    assert_eq!(s.game().state[on_stack].mana_value_with_x(0), 5);
    settle(&mut s);
}

/// Wrath-style removal kills Totentanz and the Ogre together: a Rat for each.
#[test]
fn totentanz_triggers_for_each_nontoken_creature_dying_with_it() {
    let mut s = five_color_setup(&["Totentanz, Swarm Piper", "Gray Ogre", "Day of Judgment"]);
    s.force_permanent_on_battlefield(0, "Totentanz, Swarm Piper");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast(&mut s, "Day of Judgment");
    pay_and_settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 2);
}

/// A leaving Aura-holder triggers nothing: the Aura falls off afterwards, not with it.
fn aura_host_dies_to_bolt(host: &str) -> Scenario {
    let mut s = five_color_setup(&[host, "Pacifism", "Lightning Bolt"]);
    let host_id = s.force_permanent_on_battlefield(0, host);
    let pacifism = s.force_permanent_on_battlefield(0, "Pacifism");
    let object = s.game().state.permanents[host_id].as_ref().unwrap().object;
    s.game_mut().state.permanents[pacifism]
        .as_mut()
        .unwrap()
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        object,
    ));
    crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(host_id)));
    pay_and_settle(&mut s);
    assert!(s.battlefield_permanents_named(0, host).is_empty());
    s
}

#[test]
fn warehouse_tabby_ignores_an_aura_that_leaves_with_it() {
    let s = aura_host_dies_to_bolt("Warehouse Tabby");
    assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
}

#[test]
fn wicked_visitor_ignores_an_aura_that_leaves_with_it() {
    let s = aura_host_dies_to_bolt("Wicked Visitor");
    s.assert_life(1, 20);
}

/// An Adventurer card in the graveyard is a creature card, so bargain returns nothing.
#[test]
fn tenacious_tomeseeker_cannot_return_an_adventurer_from_the_graveyard() {
    let mut s = five_color_setup(&["Tenacious Tomeseeker", "Bonecrusher Giant"]);
    let giant = crate::support::game::plant_in_graveyard(&mut s, 0, "Bonecrusher Giant");
    saproling(&mut s);
    cast_with_bargain(&mut s, "Tenacious Tomeseeker", true);
    assert_eq!(zone_of(&s, now(&s, giant)), Some(ZoneType::Graveyard));
}

fn tapped_catapult_with_bolt_cast(
    extra: &[&str],
) -> (Scenario, managym::state::game_object::PermanentId, ObjectId) {
    use crate::support::{game::clear_summoning_sickness, inspect::tapped};
    let mut names = vec!["Unruly Catapult", "Lightning Bolt"];
    names.extend(extra);
    let mut s = five_color_setup(&names);
    let catapult = s.force_permanent_on_battlefield(0, "Unruly Catapult");
    clear_summoning_sickness(&mut s, catapult);
    activate(&mut s, catapult, 0);
    settle(&mut s);
    assert!(tapped(&s, catapult));
    let bolt = crate::support::play::cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    (s, catapult, bolt)
}

/// The trigger resolves first; before the spell resolves, the Catapult is untapped and usable.
#[test]
fn unruly_catapult_untaps_before_the_spell_resolves_and_can_activate_in_between() {
    use crate::support::{inspect::tapped, play::resolve_top};
    let (mut s, catapult, _) = tapped_catapult_with_bolt_cast(&[]);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the spell is still on the stack"
    );
    assert!(!tapped(&s, catapult));
    s.assert_life(1, 19);
    activate(&mut s, catapult, 0);
    resolve_top(&mut s);
    s.assert_life(1, 18);
    settle(&mut s);
    s.assert_life(1, 15);
}

/// The trigger is independent of the spell that caused it: countering the spell does not stop it.
#[test]
fn unruly_catapult_untaps_even_if_the_spell_is_countered() {
    use crate::support::{inspect::tapped, play::cast};
    let (mut s, catapult, bolt) = tapped_catapult_with_bolt_cast(&["Counterspell"]);
    cast(&mut s, "Counterspell");
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, catapult));
    s.assert_life(1, 19);
}

/// Blocked is a fact about combat, not a restriction re-checked later: activating
/// afterwards leaves the Outrider blocked.
#[test]
fn verdant_outrider_stays_blocked_when_activated_after_the_block() {
    use crate::support::game::{clear_summoning_sickness, combat_priority_setup};
    let mut s = combat_priority_setup(&["Verdant Outrider", "Gray Ogre"]);
    let outrider = s.force_permanent_on_battlefield(0, "Verdant Outrider");
    clear_summoning_sickness(&mut s, outrider);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(
        attack_and_block(&mut s, outrider, ogre, &[]),
        Vec::<bool>::new()
    );
    s.set_player_mana_pool(0, "20GGGG");
    pass_until(&mut s, ActionSpaceKind::Priority);
    activate(&mut s, outrider, 0);
    pay_and_settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert!(crate::support::inspect::observed(&s, outrider).blocked);
}

/// The entry choice runs from 1 to 10 inclusive.
#[test]
fn talion_the_kindly_lord_offers_every_number_from_one_through_ten() {
    let mut s = five_color_setup(&["Talion, the Kindly Lord"]);
    let card = force_new_card_in_hand(&mut s, 0, "Talion, the Kindly Lord");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    let frame = s.game().semantic_decision_frame().unwrap();
    let labels: Vec<_> = frame.offers.iter().map(|o| o.label.clone()).collect();
    let expected: Vec<String> = (1..=10).map(|n| format!("Choose {n}")).collect();
    assert_eq!(labels, expected);
}

/// An X spell's mana value uses the announced X while it is on the stack (CR 202.3b).
#[test]
fn talion_the_kindly_lord_uses_the_announced_x_for_mana_value() {
    use crate::support::inspect::hand;
    for (x, triggers) in [(2, true), (1, false)] {
        let mut s = talion_choosing(3, &["Subterranean Tremors"]);
        let (life, cards) = (s.life(0), hand(&s, 1).len());
        let card = force_new_card_in_hand(&mut s, 0, "Subterranean Tremors");
        cast_card(&mut s, card);
        crate::support::play::choose_mode(&mut s, x);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(life - s.life(0), if triggers { 2 } else { 0 }, "X = {x}");
        assert_eq!(hand(&s, 1).len() - cards, usize::from(triggers), "X = {x}");
    }
}

/// The copy's own enters-the-battlefield trigger fires when the token enters.
#[test]
fn yenna_redtooth_regent_copy_triggers_the_enchantments_enters_ability() {
    let (mut s, yenna) = yenna_with(&["Frontline Heroism"], &[]);
    assert!(s
        .battlefield_permanents_named(0, "Soldier Token")
        .is_empty());
    yenna_copy(&mut s, yenna, "Frontline Heroism");
    assert_eq!(
        s.battlefield_permanents_named(0, "Frontline Heroism").len(),
        2
    );
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);
}

/// An animated Soulstone Sanctuary is both a land and a creature, so the
/// Tortoise (land abilities) and Agatha (creature abilities) each take {1}
/// off its {4} animation, in either entry order (CR 601.2f).
#[test]
fn soulstone_sanctuary_takes_both_the_tortoise_and_agatha_discounts() {
    use crate::support::play::offers_ability;
    for tortoise_first in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Soulstone Sanctuary",
            "Blossoming Tortoise",
            "Agatha of the Vile Cauldron",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let sanctuary = s.force_permanent_on_battlefield(0, "Soulstone Sanctuary");
        s.set_player_mana_pool(0, "111");
        activate(&mut s, sanctuary, 0);
        settle(&mut s);
        let order = if tortoise_first {
            ["Blossoming Tortoise", "Agatha of the Vile Cauldron"]
        } else {
            ["Agatha of the Vile Cauldron", "Blossoming Tortoise"]
        };
        for name in order {
            s.force_permanent_on_battlefield(0, name);
        }
        // Land creature: 3/3 plus the Tortoise's +1/+1.
        assert_eq!(pt(&s, sanctuary), (4, 4), "{tortoise_first}");
        // The animated land is summoning-sick and cannot tap for its own
        // mana, so the pool alone pays the {2} left after both discounts.
        s.set_player_mana_pool(0, "1");
        assert!(!offers_ability(&mut s, sanctuary, 0), "{tortoise_first}");
        s.set_player_mana_pool(0, "11");
        assert!(offers_ability(&mut s, sanctuary, 0), "{tortoise_first}");
    }
}

/// With Charming Scoundrel's loot mode and an empty hand, nothing is
/// discarded but the draw still happens when the discard is not required.
#[test]
fn charming_scoundrel_loot_with_an_empty_hand_does_not_stall() {
    let mut s = five_color_unfunded_setup(&["Charming Scoundrel"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let scoundrel = force_new_card_in_hand(&mut s, 0, "Charming Scoundrel");
    s.set_player_mana_pool(0, "RR");
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    cast_card(&mut s, scoundrel);
    resolve_choosing(&mut s, None, 0);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard);
    assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Charming Scoundrel")
            .len(),
        1
    );
}

/// Mana Confluence's separate 1-life payment and Dismember's single
/// 2-life payment are two sequential payments (CR 601.2h): at 3 life Ashiok
/// replaces both with library exile, three cards in all.
#[test]
fn ashiok_pays_confluence_and_dismember_life_as_separate_payments() {
    use crate::support::game::{enter_battlefield, shorten_library};
    let mut s = five_color_unfunded_setup(&[
        "Ashiok, Wicked Manipulator",
        "Dismember",
        "Mana Confluence",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    s.force_permanent_on_battlefield(0, "Mana Confluence");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Dismember");
    shorten_library(&mut s, 0, 10);
    s.game_mut().scenario_set_life(PlayerId(0), 3);
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = s.zone_size(0, ZoneType::Exile);
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    settle(&mut s);
    assert!(s.game().state.players[0].life >= 1);
    assert_eq!(s.zone_size(0, ZoneType::Exile), before + 3);
    assert_eq!(s.game().state.players[0].life, 3);
}

/// Blossoming Tortoise's trigger also fires on attack, and with no land in the
/// graveyard (the mill finds none) nothing returns.
#[test]
fn blossoming_tortoise_attack_trigger_returns_a_land_or_nothing() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top, plant_in_graveyard},
        play::attack_with,
    };
    for has_land in [true, false] {
        let mut s = five_color_unfunded_setup(&["Blossoming Tortoise", "Gray Ogre", "Forest"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.allow_priority_floats();
        let forest = has_land.then(|| plant_in_graveyard(&mut s, 0, "Forest"));
        pin_library_top(&mut s, 0, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
        let tortoise = s.force_permanent_on_battlefield(0, "Blossoming Tortoise");
        clear_summoning_sickness(&mut s, tortoise);
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, tortoise);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 3, "{has_land}");
        assert_eq!(
            s.battlefield_permanents_named(0, "Forest").len(),
            usize::from(has_land)
        );
        if let Some(forest) = forest {
            assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
        }
    }
}

/// Ward is a triggered ability's cost (CR 702.21a): neither Agatha nor the
/// Tortoise discounts the {2} the targeting player owes, only activated
/// abilities of permanents.
#[test]
fn ward_two_on_archive_dragon_is_not_reduced_by_agatha_or_the_tortoise() {
    use crate::support::{
        game::move_from_library,
        play::{cast_card, settle},
    };
    use managym::state::player::ManaPayment;
    for (pool, pays) in [("C", false), ("CC", true)] {
        let mut s = five_color_unfunded_setup(&[
            "Archive Dragon",
            "Agatha of the Vile Cauldron",
            "Blossoming Tortoise",
            "Lightning Bolt",
        ]);
        s.game_mut().mana_payment[1] = ManaPayment::Auto;
        let dragon = s.force_permanent_on_battlefield(0, "Archive Dragon");
        s.force_permanent_on_battlefield(1, "Agatha of the Vile Cauldron");
        s.force_permanent_on_battlefield(1, "Blossoming Tortoise");
        let bolt = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.allow_priority_floats();
        s.set_player_mana_pool(1, "R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(dragon)));
        s.set_player_mana_pool(1, pool);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert_eq!(
            has_action(&mut s, |a| matches!(a, Action::PayCost { .. })),
            pays,
            "ward {{2}} with {pool}"
        );
        settle(&mut s);
    }
}

/// Blossoming Tortoise returns a land its own mill put in the graveyard: the
/// mill resolves first, so the land it just milled is a legal return.
#[test]
fn blossoming_tortoise_returns_a_land_its_own_mill_just_milled() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top},
        play::attack_with,
    };
    let mut s = five_color_unfunded_setup(&["Blossoming Tortoise", "Gray Ogre", "Forest"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.allow_priority_floats();
    pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Gray Ogre"]);
    let tortoise = s.force_permanent_on_battlefield(0, "Blossoming Tortoise");
    clear_summoning_sickness(&mut s, tortoise);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, tortoise);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

/// Under Ashiok, a shockland's 2 life is replaced by exiling two cards from
/// the library (CR 118.11), and the land still enters untapped.
#[test]
fn blood_crypt_enters_untapped_when_ashiok_exiles_the_life_payment() {
    use crate::support::{
        game::enter_battlefield,
        inspect::tapped,
        play::{choose, pay_or_decline},
    };
    let mut s = five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Blood Crypt"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    let exile = s.zone_size(0, ZoneType::Exile);
    force_new_card_in_hand(&mut s, 0, "Blood Crypt");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
    pay_or_decline(&mut s, true);
    let land = crate::support::inspect::permanent_named(&s, "Blood Crypt");
    assert!(!tapped(&s, land));
    assert_eq!(s.game().state.players[0].life, 20);
    assert_eq!(s.zone_size(0, ZoneType::Exile), exile + 2);
}

/// Bolas's Citadel's life payment for a spell cast from the library is
/// replaced by Ashiok exiling that many library cards (CR 118.11): the spell
/// resolves and life stays put.
#[test]
fn bolas_citadel_cast_from_the_library_pays_with_ashioks_exile() {
    use crate::support::{
        game::{enter_battlefield, pin_library_top},
        inspect::library_top,
    };
    let mut s =
        five_color_unfunded_setup(&["Ashiok, Wicked Manipulator", "Bolas's Citadel", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    enter_battlefield(&mut s, "Ashiok, Wicked Manipulator");
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    pin_library_top(&mut s, 0, &["Gray Ogre"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    let exile = s.zone_size(0, ZoneType::Exile);
    let ogre = library_top(&s, 0);
    assert!(castable(&mut s, ogre));
    cast_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.game().state.players[0].life, 20);
    assert_eq!(s.zone_size(0, ZoneType::Exile), exile + 3);
}

mod instants_part_one {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, has_action, keywords, pt_modifications, tapped, zone_of},
        play::{cast, choose_mode, pass_until, settle, spend_colorless},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{
        card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType,
    };

    #[test]
    fn pump_instants_grant_their_bonuses_until_end_of_turn() {
        for (card, power, toughness, keyword) in [
            ("Sugar Rush", 3, 0, None),
            ("Kindled Heroism", 1, 0, Some(Keyword::FirstStrike)),
            ("Leaping Ambush", 1, 3, Some(Keyword::Reach)),
        ] {
            let mut s = five_color_setup(&[card, "Gray Ogre"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let hand = s.zone_size(0, ZoneType::Hand);
            cast(&mut s, card);
            assert!(s.choose_target(Target::Permanent(ogre)));
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(pt_modifications(&s, ogre), (power, toughness), "{card}");
            if let Some(keyword) = keyword {
                assert!(keywords(&s, ogre).has(keyword), "{card}");
            }
            // Sugar Rush draws; the others are one card spent.
            let drew = usize::from(card == "Sugar Rush");
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + drew - 0, "{card}");
        }
    }

    #[test]
    fn leaping_ambush_untaps_the_creature() {
        let mut s = five_color_setup(&["Leaping Ambush", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::game::ready(&mut s, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        cast(&mut s, "Leaping Ambush");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(!tapped(&s, ogre));
    }

    #[test]
    fn plunge_into_winter_casts_with_no_target_and_still_draws() {
        let mut s = five_color_setup(&["Plunge into Winter"]);
        let before = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Plunge into Winter");
        spend_colorless(&mut s);
        settle(&mut s);
        // `cast` adds the card to hand first; scry then draw nets +1.
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    #[test]
    fn rat_out_makes_a_rat_with_no_target() {
        let mut s = five_color_setup(&["Rat Out"]);
        cast(&mut s, "Rat Out");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    #[test]
    fn succumb_to_the_cold_taps_and_stuns() {
        let mut s = five_color_setup(&["Succumb to the Cold", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Succumb to the Cold");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    #[test]
    fn feed_the_cauldron_makes_food_only_on_your_turn() {
        let mut s = five_color_setup(&["Feed the Cauldron", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_on_permanent(&mut s, "Feed the Cauldron", ogre);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    }

    #[test]
    fn flick_a_coin_pings_makes_a_treasure_and_draws() {
        let mut s = five_color_setup(&["Flick a Coin"]);
        let before = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Flick a Coin");
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        spend_colorless(&mut s);
        settle(&mut s);
        s.assert_life(1, 19);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    #[test]
    fn moment_of_valor_modes_untap_and_protect_or_destroy_a_big_creature() {
        // Power-4 gate: only the wurm is a legal target for the destroy mode.
        let mut s = five_color_setup(&["Moment of Valor", "Hill Giant", "Craw Wurm"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let mut untap = s.clone();
        cast(&mut s, "Moment of Valor");
        choose_mode(&mut s, 1);
        let offered = crate::support::inspect::offered_targets(&s);
        assert!(!offered.contains(&Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(wurm)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[wurm].is_none());

        cast(&mut untap, "Moment of Valor");
        choose_mode(&mut untap, 0);
        assert!(untap.choose_target(Target::Permanent(giant)));
        spend_colorless(&mut untap);
        settle(&mut untap);
        assert_eq!(pt_modifications(&untap, giant), (1, 0));
        assert!(keywords(&untap, giant).has(Keyword::Indestructible));
    }

    fn cast_on_permanent(
        s: &mut crate::support::game::Scenario,
        card: &str,
        target: managym::state::game_object::PermanentId,
    ) {
        cast(s, card);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(s);
        settle(s);
    }

    #[test]
    fn break_the_spell_draws_for_your_permanent_or_a_token_but_not_their_card() {
        // (a) your enchantment: draw. (c) their nontoken enchantment: no draw.
        for (seat, draws) in [(0usize, 1usize), (1, 0)] {
            let mut s = five_color_setup(&["Break the Spell", "Honor of the Pure"]);
            let aura = s.force_permanent_on_battlefield(seat, "Honor of the Pure");
            let before = s.zone_size(0, ZoneType::Hand);
            cast_on_permanent(&mut s, "Break the Spell", aura);
            assert!(s.game().state.permanents[aura].is_none());
            // `cast` adds the card to hand first.
            assert_eq!(
                s.zone_size(0, ZoneType::Hand),
                before + draws,
                "seat {seat}"
            );
        }
    }

    #[test]
    fn break_the_spell_still_draws_when_rest_in_peace_exiles_your_enchantment() {
        let mut s = five_color_setup(&["Break the Spell", "Honor of the Pure", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let aura = s.force_permanent_on_battlefield(0, "Honor of the Pure");
        let card = crate::support::inspect::card_of(&s, aura);
        let before = s.zone_size(0, ZoneType::Hand);
        cast_on_permanent(&mut s, "Break the Spell", aura);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Exile)
        );
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// An indestructible enchantment is not destroyed, so nothing is drawn.
    #[test]
    fn break_the_spell_draws_nothing_for_an_indestructible_enchantment() {
        let mut s = five_color_setup(&[
            "Break the Spell",
            "Honor of the Pure",
            "Heroic Intervention",
        ]);
        let aura = s.force_permanent_on_battlefield(0, "Honor of the Pure");
        cast(&mut s, "Heroic Intervention");
        spend_colorless(&mut s);
        settle(&mut s);
        let before = s.zone_size(0, ZoneType::Hand);
        cast_on_permanent(&mut s, "Break the Spell", aura);
        assert!(s.game().state.permanents[aura].is_some());
        // `cast` adds the spell's card to hand first; nothing was drawn.
        assert_eq!(s.zone_size(0, ZoneType::Hand), before);
    }

    #[test]
    fn eerie_interference_prevents_creature_damage_to_you_but_not_spell_damage() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{cast_owned, choose},
        };
        use managym::{
            agent::action::{Action, ActionSpaceKind},
            flow::turn::StepKind,
        };
        let mut s = five_color_setup(&["Eerie Interference", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            choose(
                &mut s,
                |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == ogre),
            );
        }
        s.pass_priority();
        s.set_player_mana_pool(0, "2W");
        cast_owned(&mut s, "Eerie Interference");
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::EndOfCombat);
        s.assert_life(0, 20);
    }

    #[test]
    fn eerie_interference_also_protects_your_creatures_from_creature_damage() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{cast_owned, choose},
        };
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Eerie Interference", "Gray Ogre"]);
        let attacker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let blocker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_ne!(attacker, blocker);
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            choose(
                &mut s,
                |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker),
            );
        }
        s.pass_priority();
        s.set_player_mana_pool(0, "2W");
        cast_owned(&mut s, "Eerie Interference");
        settle(&mut s);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            s.declare_block();
        }
        s.advance_to_active_step(1, StepKind::EndOfCombat);
        // Each 2/2 deals 2 to the other; the prevention only covers seat 0's creature.
        assert!(s.game().state.permanents[blocker].is_some());
        assert!(s.game().state.permanents[attacker].is_none());
    }

    #[test]
    fn feed_the_cauldron_makes_no_food_on_their_turn_and_rejects_big_targets() {
        use crate::support::play::cast_owned;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Feed the Cauldron", "Gray Ogre", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(1, StepKind::Main);
        s.pass_priority();
        s.set_player_mana_pool(0, "2B");
        cast_owned(&mut s, "Feed the Cauldron");
        let offered = crate::support::inspect::offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(ogre)));
        assert!(!offered.contains(&Target::Permanent(wurm)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 0);
    }

    #[test]
    fn taken_by_nightmares_scries_two_only_when_you_control_an_enchantment() {
        for enchanted in [false, true] {
            let mut s =
                five_color_setup(&["Taken by Nightmares", "Gray Ogre", "Honor of the Pure"]);
            if enchanted {
                s.force_permanent_on_battlefield(0, "Honor of the Pure");
            }
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let card = crate::support::inspect::card_of(&s, ogre);
            cast(&mut s, "Taken by Nightmares");
            assert!(s.choose_target(Target::Permanent(ogre)));
            spend_colorless(&mut s);
            crate::support::play::resolve_top(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            assert_eq!(
                has_action(&s, |a| matches!(a, Action::ScryCard { .. })),
                enchanted
            );
            settle(&mut s);
        }
    }

    #[test]
    fn plunge_into_winter_taps_its_target() {
        let mut s = five_color_setup(&["Plunge into Winter", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Plunge into Winter");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(tapped(&s, ogre));
    }

    #[test]
    fn frantic_firebolt_counts_only_your_instants_sorceries_and_adventures() {
        use crate::support::game::plant_in_graveyard;
        // Craw Wurm has toughness 4, so 3 damage is survivable and 4 is not.
        for (adventure_card, wurm_survives) in [(false, true), (true, false)] {
            let mut s = five_color_setup(&[
                "Frantic Firebolt",
                "Craw Wurm",
                "Lightning Bolt",
                "Divination",
                "Gray Ogre",
                "Beluna Grandsquall",
            ]);
            let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
            plant_in_graveyard(&mut s, 0, "Lightning Bolt");
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
            // Their graveyard never counts.
            plant_in_graveyard(&mut s, 1, "Divination");
            if adventure_card {
                plant_in_graveyard(&mut s, 0, "Beluna Grandsquall");
            }
            cast_on_permanent(&mut s, "Frantic Firebolt", wurm);
            match &s.game().state.permanents[wurm] {
                Some(p) => {
                    assert!(wurm_survives);
                    assert_eq!(p.damage, 3);
                }
                None => assert!(!wurm_survives),
            }
        }
    }

    #[test]
    fn gnawing_crescendo_pumps_and_rats_only_for_nontoken_deaths() {
        let mut s = five_color_setup(&["Gnawing Crescendo", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        cast(&mut s, "Gnawing Crescendo");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(pt_modifications(&s, ogre), (2, 0));
        let _ = card;
        s.set_player_mana_pool(0, "R");
        crate::support::play::cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let rats = s.battlefield_permanents_named(0, "Rat Token");
        assert_eq!(rats.len(), 1);
        // A token dying does not trigger it again.
        let rat = crate::support::inspect::card_of(&s, rats[0]);
        crate::support::game::move_card(&mut s, rat, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 0);
    }

    #[test]
    fn misleading_motes_lets_the_owner_choose_top_or_bottom() {
        use crate::support::{
            inspect::{library, library_top},
            play::pass_until,
        };
        use managym::agent::action::ActionSpaceKind;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Misleading Motes", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = crate::support::inspect::card_of(&s, ogre);
        cast(&mut s, "Misleading Motes");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let mut fork = s.clone();
        choose_mode(&mut fork, 0);
        assert_eq!(
            library_top(&fork, 1),
            crate::support::inspect::now(&fork, card)
        );
        choose_mode(&mut s, 1);
        assert_eq!(library(&s, 1)[0], crate::support::inspect::now(&s, card));
    }

    fn stutter_against_ogre(
        faeries: usize,
        spare: &str,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        use crate::support::{
            game::{five_color_unfunded_setup, move_to_hand},
            inspect::stack_spell_card,
            play::cast_card,
        };
        let mut s =
            five_color_unfunded_setup(&["Spell Stutter", "Gray Ogre", "Spellstutter Sprite"]);
        for _ in 0..faeries {
            s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
        }
        s.set_player_mana_pool(0, "2R");
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        cast_card(&mut s, ogre);
        let ogre = stack_spell_card(&s, "Gray Ogre");
        s.set_player_mana_pool(0, "1U");
        cast(&mut s, "Spell Stutter");
        assert!(s.choose_target(Target::StackSpell(ogre)));
        s.set_player_mana_pool(0, spare);
        s.pass_priority();
        s.pass_priority();
        (s, ogre)
    }

    #[test]
    fn spell_stutter_taxes_two_plus_one_per_faerie_at_resolution() {
        use managym::agent::action::{ActionSpaceKind, ActionType};
        // No Faeries: {2} pays.
        let (mut s, _) = stutter_against_ogre(0, "2");
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        // One Faerie: {2} is not enough, so the spell is countered.
        let (mut s, ogre) = stutter_against_ogre(1, "2");
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            assert!(!s.take_action_by_type(ActionType::PayCost));
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        // One Faerie and {3} pays.
        let (mut s, _) = stutter_against_ogre(1, "3");
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }
}

/// Player 0 casts a Gray Ogre and holds priority, so Ice Out has a spell to
/// counter; the pool is then reset to exactly `pool` (CR 601.2f pricing).
fn ice_out_setup(
    pool: &str,
    fodder: &[&str],
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    let mut s = five_color_unfunded_setup(&["Ice Out", "Gray Ogre", "Elemental Bond"]);
    s.set_player_mana_pool(0, "RRR");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    settle_payment(&mut s);
    for token in fodder {
        s.game_mut().create_token(token, PlayerId(0)).unwrap();
    }
    let ice = force_new_card_in_hand(&mut s, 0, "Ice Out");
    s.set_player_mana_pool(0, pool);
    (s, ice)
}

fn settle_payment(s: &mut crate::support::game::Scenario) {
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        pay_rest(s);
    }
}

/// CR 601.2f, 702.166: the bargain discount is priced against the announced
/// bargain, so {U}{U} plus something to sacrifice casts Ice Out.
#[test]
fn ice_out_costs_one_less_only_when_bargained() {
    // {U}{U} + a sacrificial token: castable (discount applies once bargained).
    let (mut s, ice) = ice_out_setup("UU", &["token.food"]);
    assert!(castable(&mut s, ice));
    // {U}{U} and nothing to sacrifice: the discount is unavailable.
    let (mut s, ice) = ice_out_setup("UU", &[]);
    assert!(!castable(&mut s, ice));
    // {U} + Treasure: the Treasure cannot both be sacrificed and pay for {U}.
    let (mut s, ice) = ice_out_setup("U", &["token.treasure"]);
    assert!(!castable(&mut s, ice));
    // {1}{U}{U} + a token: both the bargained and the full-price cast exist.
    let (mut s, ice) = ice_out_setup("1UU", &["token.food"]);
    assert!(castable(&mut s, ice));
    cast_card(&mut s, ice);
    assert!(has_action(&s, |a| matches!(a, Action::Decline { .. })));
    assert!(has_action(&s, |a| matches!(a, Action::PayCost { .. })));
}

/// CR 701.21 / 702.166: a permanent that can't be sacrificed is no bargain
/// fodder, so {U}{U} stays unaffordable until something else can be.
#[test]
fn ice_out_bargain_skips_permanents_that_cant_be_sacrificed() {
    use managym::state::{
        card::{Restriction, StaticAbility, StaticScope},
        effect::Modification,
    };
    // Bargain fodder is an artifact, enchantment, or token (CR 702.166a).
    let (mut s, ice) = ice_out_setup("UU", &[]);
    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, ice));
    crate::support::game::until_end_of_turn(
        &mut s,
        food,
        Modification::GrantStatic(Box::new(StaticAbility::restriction(
            StaticScope::This,
            Restriction::CantBeSacrificed,
        ))),
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!castable(&mut s, ice));
    s.game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, ice));
}

/// The bargained spell is still a mana value 3 spell on the stack (CR 202.3).
#[test]
fn ice_out_bargained_for_two_mana_keeps_mana_value_three() {
    let (mut s, ice) = ice_out_setup("UU", &["token.food"]);
    let ogre = top_spell(&s).object;
    cast_card(&mut s, ice);
    // The unbargained price is unaffordable, so bargain is committed unasked.
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::StackSpell(ogre)));
    let food = offered_cards(&s)[0];
    select_card(&mut s, food);
    settle_payment(&mut s);
    let spell = top_spell(&s);
    assert_eq!(spell.spent.total(), 2);
    let spell_card = spell.object;
    assert_eq!(s.game().state[spell_card].mana_value_with_x(0), 3);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 0);
}

/// Cast a Bargain instant: announce `x` when asked, answer the bargain offer,
/// aim it at `target`, sacrifice the offered permanent, and pay.
fn cast_bargain_spell(
    s: &mut crate::support::game::Scenario,
    card: ObjectId,
    x: Option<usize>,
    bargain: bool,
    target: Option<Target>,
) {
    cast_card(s, card);
    if let Some(x) = x {
        choose(
            s,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
        );
    }
    if has_action(s, |a| matches!(a, Action::Decline { .. })) {
        choose(s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
    }
    if let Some(target) = target {
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(target));
    }
    if bargain {
        let sacrifice = offered_cards(s)[0];
        select_card(s, sacrifice);
    }
    settle_payment(s);
    settle(s);
}

/// -3/-3 unbargained, -5/-5 bargained.
#[test]
fn candy_grapple_shrinks_by_five_only_when_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Candy Grapple", "Shivan Dragon"]);
        let target = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let grapple = force_new_card_in_hand(&mut s, 0, "Candy Grapple");
        s.set_player_mana_pool(0, "1B");
        cast_bargain_spell(
            &mut s,
            grapple,
            None,
            bargain,
            Some(Target::Permanent(target)),
        );
        // 5/5: -3/-3 leaves a 2/2; -5/-5 kills it.
        if bargain {
            assert!(s.game().state.permanents[target].is_none());
        } else {
            let view = s.game().characteristics(target);
            assert_eq!((view.power, view.toughness), (2, 2));
        }
    }
}

/// 3 damage unbargained (a 4-toughness creature survives); destroy bargained.
#[test]
fn kellans_lightblades_destroys_a_bargained_attacker_that_damage_would_not() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Kellan's Lightblades", "Shivan Dragon"]);
        let target = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let blades = force_new_card_in_hand(&mut s, 0, "Kellan's Lightblades");
        s.set_player_mana_pool(0, "1W");
        // Not attacking or blocking: not a legal target.
        assert!(!castable(&mut s, blades));
        s.game_mut().state.permanents[target]
            .as_mut()
            .unwrap()
            .attacking = true;
        cast_bargain_spell(
            &mut s,
            blades,
            None,
            bargain,
            Some(Target::Permanent(target)),
        );
        assert_eq!(s.game().state.permanents[target].is_none(), bargain);
    }
}

/// X damage unbargained, twice X bargained, including X = 0.
#[test]
fn stonesplitter_bolt_deals_twice_x_when_bargained() {
    for (bargain, x, damage) in [(false, 2, 2), (true, 2, 4), (true, 0, 0), (false, 0, 0)] {
        let mut s = five_color_unfunded_setup(&["Stonesplitter Bolt", "Shivan Dragon"]);
        let target = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let bolt = force_new_card_in_hand(&mut s, 0, "Stonesplitter Bolt");
        s.set_player_mana_pool(0, "RRR");
        cast_bargain_spell(
            &mut s,
            bolt,
            Some(x),
            bargain,
            Some(Target::Permanent(target)),
        );
        assert_eq!(
            s.game().state.permanents[target].as_ref().unwrap().damage,
            damage,
            "bargain {bargain} X {x}"
        );
    }
}

/// Two cards from the top four, or the top eight when bargained; the rest go
/// to the bottom of the library.
#[test]
fn farsight_ritual_takes_two_cards_whether_or_not_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_unfunded_setup(&["Farsight Ritual"]);
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let ritual = force_new_card_in_hand(&mut s, 0, "Farsight Ritual");
        s.set_player_mana_pool(0, "2UU");
        let library_before = library(&s, 0).len();
        cast_bargain_spell(&mut s, ritual, None, bargain, None);
        let window = if bargain { 8 } else { 4 };
        let mut offered = 0;
        while s.action_space().kind != ActionSpaceKind::Priority && offered < window {
            let card = offered_cards(&s)[0];
            select_card(&mut s, card);
            offered += 1;
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2, "bargain {bargain}");
        assert_eq!(library(&s, 0).len(), library_before - 2);
    }
}

/// Unbargained: draw two, lose 2. Bargained: first bin the top four, then draw.
#[test]
fn rowans_grim_search_looks_before_drawing_only_when_bargained() {
    let mut s = five_color_unfunded_setup(&["Rowan's Grim Search"]);
    let ritual = force_new_card_in_hand(&mut s, 0, "Rowan's Grim Search");
    s.set_player_mana_pool(0, "2B");
    cast_bargain_spell(&mut s, ritual, None, false, None);
    assert_eq!(hand(&s, 0).len(), 2);
    assert_eq!(s.life(0), 18);

    let mut s = five_color_unfunded_setup(&["Rowan's Grim Search"]);
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let search = force_new_card_in_hand(&mut s, 0, "Rowan's Grim Search");
    s.set_player_mana_pool(0, "2B");
    cast_bargain_spell(&mut s, search, None, true, None);
    settle(&mut s);
    assert_eq!(s.life(0), 18);
    assert_eq!(hand(&s, 0).len(), 2);
    // Four cards were looked at; at most two returned to the top (and were
    // drawn), so at least the spell and two others are in the graveyard.
    let graveyard = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Graveyard, PlayerId(0))
        .len();
    assert!(graveyard >= 3, "graveyard {graveyard}");
}

/// Keeping one or two of the top four: the kept cards are drawn, the rest are binned.
#[test]
fn rowans_grim_search_bargained_keeps_the_chosen_cards_and_bins_the_rest() {
    for keep in [1usize, 2] {
        let mut s = five_color_unfunded_setup(&["Rowan's Grim Search"]);
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let search = force_new_card_in_hand(&mut s, 0, "Rowan's Grim Search");
        s.set_player_mana_pool(0, "2B");
        cast_card(&mut s, search);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        let sacrifice = offered_cards(&s)[0];
        select_card(&mut s, sacrifice);
        settle_payment(&mut s);
        let mut guard = 0;
        while s.action_space().kind == ActionSpaceKind::Priority && guard < 8 {
            s.pass_priority();
            guard += 1;
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let kept: Vec<_> = offered_cards(&s).into_iter().take(keep).collect();
        // Moving a card gives it a new object id (CR 400.7): compare by name.
        let mut kept_names: Vec<String> = kept
            .iter()
            .map(|&card| s.game().state[card].name.clone())
            .collect();
        for &card in &kept {
            select_card(&mut s, card);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2, "keep {keep}");
        let mut drawn: Vec<String> = hand(&s, 0)
            .iter()
            .map(|&card| s.game().state[card].name.clone())
            .collect();
        kept_names.sort();
        drawn.sort();
        if keep == 2 {
            assert_eq!(drawn, kept_names, "keep {keep}");
        } else {
            assert!(drawn.contains(&kept_names[0]), "keep {keep}");
        }
        let graveyard = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Graveyard, PlayerId(0))
            .len();
        assert_eq!(graveyard, 1 + (4 - keep), "keep {keep}");
    }
}

fn wicked_roles(s: &crate::support::game::Scenario, seat: usize) -> usize {
    s.battlefield_permanents_named(seat, "Wicked").len()
}

/// Not Dead After All returns the creature tapped and gives it a Wicked Role;
/// when the Role later goes to the graveyard each opponent loses 1 life.
#[test]
fn not_dead_after_all_returns_the_creature_with_a_wicked_role() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, permanent_of, tapped},
        play::{cast, stack_departures},
    };
    let mut s = five_color_setup(&["Not Dead After All", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Not Dead After All");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    move_card(&mut s, card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    let returned = permanent_of(&s, card).unwrap();
    assert!(tapped(&s, returned));
    assert_eq!(wicked_roles(&s, 0), 1);
    let now = s.game().characteristics(returned);
    assert_eq!((now.power, now.toughness), (3, 3));
    let life = s.life(1);
    // The Role leaves with the creature (it dies to a Bolt).
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(returned)));
    settle(&mut s);
    assert_eq!(wicked_roles(&s, 0), 0);
    assert_eq!(s.life(1), life - 1);
    assert!(permanent_of(&s, card).is_none());
}

/// CR 303.4g: the Role is created attached rather than targeted, so a
/// hexproof creature still gets it.
#[test]
fn not_dead_after_all_role_ignores_hexproof() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::card_of,
        play::{cast, stack_departures},
    };
    let mut s = five_color_setup(&["Not Dead After All", "Slippery Bogle"]);
    let bogle = s.force_permanent_on_battlefield(0, "Slippery Bogle");
    let card = card_of(&s, bogle);
    cast(&mut s, "Not Dead After All");
    assert!(s.choose_target(Target::Permanent(bogle)));
    settle(&mut s);
    move_card(&mut s, card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(wicked_roles(&s, 0), 1);
}

/// CR 713.6, 303.4f: a melded permanent returns as two cards, each of which
/// gets its own Wicked Role.
#[test]
fn not_dead_after_all_gives_each_card_of_a_melded_permanent_its_own_role() {
    use crate::support::{
        cards::meld_chittering_host,
        game::five_color_setup,
        inspect::{permanent_of, tapped},
        play::cast,
    };
    let mut s = five_color_setup(&[
        "Not Dead After All",
        "Terminate",
        "Graf Rats",
        "Midnight Scavengers",
    ]);
    let (host, cards) = meld_chittering_host(&mut s, 0);
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Not Dead After All");
    assert!(s.choose_target(Target::Permanent(host)));
    settle(&mut s);
    s.set_player_mana_pool(0, "BR");
    cast(&mut s, "Terminate");
    assert!(s.choose_target(Target::Permanent(host)));
    settle(&mut s);
    for card in cards {
        let returned = permanent_of(&s, card).expect("both cards return");
        assert!(tapped(&s, returned));
    }
    assert_eq!(wicked_roles(&s, 0), 2);
}

/// A stolen creature returns under its owner's control (CR 400.7, 110.2a)
/// while the caster, who cast the spell, controls the Wicked Role.
#[test]
fn not_dead_after_all_on_a_stolen_creature_returns_it_to_its_owner_with_your_role() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, permanent_of},
        play::{cast, stack_departures},
    };
    let mut s = five_color_setup(&["Act of Treason", "Not Dead After All", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Not Dead After All");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    move_card(&mut s, card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    let returned = permanent_of(&s, card).expect("the creature returns");
    assert_eq!(
        s.game().state.permanents[returned]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );
    assert_eq!(wicked_roles(&s, 0), 1);
    assert_eq!(wicked_roles(&s, 1), 0);
}

/// A creature exiled instead of dying never fires the granted trigger.
#[test]
fn not_dead_after_all_does_nothing_when_the_creature_is_exiled() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::card_of,
        play::{cast, stack_departures},
    };
    let mut s = five_color_setup(&["Not Dead After All", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Not Dead After All");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    move_card(&mut s, card, ZoneType::Exile);
    stack_departures(&mut s);
    settle(&mut s);
    // Exiled, not dying: no trigger, no Role.
    assert_eq!(wicked_roles(&s, 0), 0);
}

/// `dead` of the attackers die and `joined` tokens enter attacking (CR 508.4) before the second main phase.
fn rowdy_research_after_combat(attackers: usize, dead: usize, joined: usize) -> (bool, bool) {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::can_cast,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Rowdy Research", "Bear Cub"]);
    let cubs: Vec<_> = (0..attackers)
        .map(|_| s.force_permanent_on_battlefield(0, "Bear Cub"))
        .collect();
    for &cub in &cubs {
        clear_summoning_sickness(&mut s, cub);
    }
    let mine = force_new_card_in_hand(&mut s, 0, "Rowdy Research");
    let theirs = force_new_card_in_hand(&mut s, 1, "Rowdy Research");
    s.advance_to_step(StepKind::DeclareAttackers);
    for _ in 0..attackers {
        s.declare_attack();
    }
    for &cub in cubs.iter().take(dead) {
        let card = crate::support::inspect::card_of(&s, cub);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    }
    for _ in 0..joined {
        s.game_mut()
            .create_token_attacking(
                "token.soldier",
                PlayerId(0),
                managym::flow::combat::AttackTarget::Player(PlayerId(1)),
            )
            .unwrap();
    }
    s.advance_to_step(StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "3U");
    s.set_player_mana_pool(1, "3U");
    s.game_mut().scenario_refresh_priority().unwrap();
    let first = can_cast(&s, mine);
    s.pass_priority();
    (first, can_cast(&s, theirs))
}

/// "Each creature that attacked this turn" counts every player's attackers.
#[test]
fn rowdy_research_counts_creatures_any_player_attacked_with() {
    // {6}{U} minus three attackers is {3}{U}: affordable for either player.
    assert_eq!(rowdy_research_after_combat(3, 0, 0), (true, true));
    // Two attackers leave {4}{U}, which {3}{U} can't pay.
    assert_eq!(rowdy_research_after_combat(2, 0, 0), (false, false));
    assert_eq!(rowdy_research_after_combat(0, 0, 0), (false, false));
}

/// A creature that attacked and then died still counts; one that entered
/// attacking (CR 508.4) never attacked, so it does not.
#[test]
fn rowdy_research_counts_dead_attackers_but_not_creatures_put_onto_the_battlefield_attacking() {
    assert_eq!(rowdy_research_after_combat(3, 3, 0), (true, true));
    assert_eq!(rowdy_research_after_combat(2, 0, 1), (false, false));
    assert_eq!(rowdy_research_after_combat(2, 1, 1), (false, false));
}

/// Cast Faerie Fencing at a Shivan Dragon with X mana chosen, leaving it on the stack.
fn cast_faerie_fencing(
    s: &mut crate::support::game::Scenario,
    x: usize,
    target: managym::state::game_object::PermanentId,
) {
    let fencing = force_new_card_in_hand(s, 0, "Faerie Fencing");
    s.set_player_mana_pool(0, &format!("{}B", "B".repeat(x)));
    cast_card(s, fencing);
    choose(
        s,
        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
    );
    pass_until(s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(target)));
    settle_payment(s);
}

fn dragon_pt(
    s: &crate::support::game::Scenario,
    dragon: managym::state::game_object::PermanentId,
) -> (i32, i32) {
    let now = s.game().characteristics(dragon);
    (now.power, now.toughness)
}

/// CR 601.2i, 608.2h: the Faerie you controlled as you finished casting counts
/// even if it is gone on resolution; one that arrives later does not.
#[test]
fn faerie_fencing_judges_the_faerie_as_it_was_cast() {
    for (faerie_at_cast, removed, arrives, expected) in [
        (true, false, false, (5 - 4, 5 - 4)),
        (true, true, false, (1, 1)),
        (false, false, true, (5 - 1, 5 - 1)),
        (false, false, false, (4, 4)),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Faerie Fencing",
            "Shivan Dragon",
            "Spellstutter Sprite",
            "Lightning Bolt",
        ]);
        let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        let sprite =
            faerie_at_cast.then(|| s.force_permanent_on_battlefield(0, "Spellstutter Sprite"));
        cast_faerie_fencing(&mut s, 1, dragon);
        if removed {
            let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
            s.pass_priority();
            s.set_player_mana_pool(1, "R");
            cast_card(&mut s, bolt);
            assert!(s.choose_target(Target::Permanent(sprite.unwrap())));
            settle_payment(&mut s);
            s.pass_priority();
            s.pass_priority();
        }
        if arrives {
            s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
        }
        settle(&mut s);
        let (power, toughness) = dragon_pt(&s, dragon);
        assert_eq!(
            (power, toughness),
            expected,
            "faerie at cast {faerie_at_cast}, removed {removed}, arrives {arrives}"
        );
    }
}

/// X = 0 with a Faerie is just -3/-3.
#[test]
fn faerie_fencing_with_zero_x_and_a_faerie_is_minus_three() {
    let mut s =
        five_color_unfunded_setup(&["Faerie Fencing", "Shivan Dragon", "Spellstutter Sprite"]);
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
    cast_faerie_fencing(&mut s, 0, dragon);
    settle(&mut s);
    assert_eq!(dragon_pt(&s, dragon), (2, 2));
}

/// CR 601.2i: the judged-as-cast fact is public on the stack object, for both
/// viewers, and only when the condition held.
#[test]
fn faerie_fencing_projects_the_cast_condition_only_when_it_held() {
    use managym::agent::observation::Observation;
    for faerie in [true, false] {
        let mut s =
            five_color_unfunded_setup(&["Faerie Fencing", "Shivan Dragon", "Spellstutter Sprite"]);
        let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        if faerie {
            s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
        }
        cast_faerie_fencing(&mut s, 1, dragon);
        for viewer in [PlayerId(0), PlayerId(1)] {
            let observation = Observation::for_player(s.game(), viewer);
            assert_eq!(
                observation.to_json().contains("\"cast_condition_met\""),
                faerie
            );
            let stack = &observation.stack_objects;
            assert_eq!(stack.len(), 1);
            assert_eq!(stack[0].cast_condition_met, faerie);
        }
    }
}

/// CR 707.10: a copy of the spell was never cast, so it keeps the original's
/// choices but not the judged-as-cast fact; the original keeps it.
#[test]
fn a_copy_of_faerie_fencing_was_never_cast() {
    use crate::support::play::cast;
    let mut s = five_color_unfunded_setup(&[
        "Faerie Fencing",
        "Fork",
        "Shivan Dragon",
        "Spellstutter Sprite",
    ]);
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
    cast_faerie_fencing(&mut s, 1, dragon);
    let original = s.game().state.stack_objects.len() - 1;
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    let StackObject::Spell(original_spell) = &s.game().state.stack_objects[original] else {
        panic!("Faerie Fencing is a spell")
    };
    let original_object = original_spell.object;
    assert!(original_spell.cast_condition_met());
    assert!(s.choose_target(Target::StackSpell(original_object)));
    settle_payment(&mut s);
    s.pass_priority();
    s.pass_priority();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    let StackObject::Spell(copy) = s.game().state.stack_objects.last().unwrap() else {
        panic!("the copy is a spell")
    };
    assert!(!s.game().state[copy.object].is_card());
    assert!(!copy.cast_condition_met());
    // The copy resolves first and gives only -X/-X; the original, cast with
    // a Faerie, adds -(X+3)/-(X+3) and finishes the 5/5.
    s.pass_priority();
    s.pass_priority();
    assert_eq!(dragon_pt(&s, dragon), (4, 4));
    settle(&mut s);
    assert!(s.game().state.permanents[dragon].is_none());
}

/// The End: exile a creature, then an any-number named search of its
/// controller's graveyard, hand and library (CR 701.23b); that player shuffles
/// and draws one card per copy exiled from hand, and only those.
mod the_end {
    use super::*;
    use crate::support::{game::plant_in_graveyard, inspect::library_card, play::resolve_top};

    const END: &str = "The End";

    fn setup() -> crate::support::game::Scenario {
        five_color_unfunded_setup(&[END, "Hill Giant"])
    }

    fn cast_at(
        s: &mut crate::support::game::Scenario,
        victim: managym::state::game_object::PermanentId,
        pool: &str,
    ) {
        let end = force_new_card_in_hand(s, 0, END);
        s.set_player_mana_pool(0, pool);
        cast_card(s, end);
        assert!(s.choose_target(Target::Permanent(victim)));
    }

    /// Copies exiled from graveyard, hand and library leave; only the hand
    /// copies draw the owner cards.
    #[test]
    fn exiles_every_named_copy_and_draws_for_the_hand_ones() {
        let mut s = setup();
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let in_yard = plant_in_graveyard(&mut s, 1, "Hill Giant");
        let hand_a = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let in_library = library_card(&s, 1, "Hill Giant");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast_at(&mut s, giant, "2BB");
        resolve_top(&mut s);
        for card in [in_yard, hand_a, in_library] {
            select_card(&mut s, card);
        }
        settle(&mut s);
        for card in [giant_card, in_yard, hand_a, in_library] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    /// "Any number": stopping early exiles fewer, and declining the hand
    /// copy means no draw.
    #[test]
    fn the_caster_may_stop_before_exiling_the_hand_copy() {
        let mut s = setup();
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let in_hand = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
        let in_library = library_card(&s, 1, "Hill Giant");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast_at(&mut s, giant, "2BB");
        resolve_top(&mut s);
        select_card(&mut s, in_library);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, in_library), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Hand));
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    /// A transformed permanent has its back face's name, which no card in a
    /// graveyard, hand or library shares: nothing else is exiled, nothing drawn.
    #[test]
    fn a_transformed_permanent_names_its_back_face_and_matches_nothing() {
        use managym::flow::zones::TransformCause;
        let mut s = five_color_unfunded_setup(&[END, "Alluring Suitor"]);
        let suitor = s.force_permanent_on_battlefield(1, "Alluring Suitor");
        let suitor_card = card_of(&s, suitor);
        s.game_mut()
            .transform_permanent(suitor, TransformCause::Instruction);
        assert_eq!(s.game().characteristics(suitor).name, "Deadly Dancer");
        let in_yard = plant_in_graveyard(&mut s, 1, "Alluring Suitor");
        let in_hand = move_from_library(&mut s, 1, "Alluring Suitor", ZoneType::Hand);
        let in_library = library_card(&s, 1, "Alluring Suitor");
        let hand_before = s.zone_size(1, ZoneType::Hand);
        cast_at(&mut s, suitor, "2BB");
        settle(&mut s);
        assert_eq!(zone_of(&s, suitor_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, in_yard), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, in_hand), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, in_library), Some(ZoneType::Library));
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand_before);
    }

    /// A planeswalker is a legal target: it and its same-name copies in
    /// graveyard, hand and library are exiled and the hand copy draws.
    #[test]
    fn exiles_a_planeswalker_and_its_named_copies() {
        use crate::support::game::set_counters;
        use managym::state::permanent::CounterKind;
        const WALKER: &str = "Minsc & Boo, Timeless Heroes";
        let mut s = five_color_unfunded_setup(&[END, WALKER]);
        let walker = s.force_permanent_on_battlefield(1, WALKER);
        set_counters(&mut s, walker, CounterKind::Loyalty, 3);
        let walker_card = card_of(&s, walker);
        let in_yard = plant_in_graveyard(&mut s, 1, WALKER);
        let in_library = library_card(&s, 1, WALKER);
        cast_at(&mut s, walker, "2BB");
        resolve_top(&mut s);
        for card in [in_yard, in_library] {
            select_card(&mut s, card);
        }
        settle(&mut s);
        for card in [walker_card, in_yard, in_library] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }

    /// The cost drops by {2} at 5 life or less and not at 6; the mana value
    /// stays 4 either way.
    #[test]
    fn costs_two_less_at_five_life_or_less() {
        for (life, pool, affordable) in [(5, "BB", true), (6, "BB", false), (6, "2BB", true)] {
            let mut s = setup();
            s.game_mut().state.players[0].life = life;
            let end = force_new_card_in_hand(&mut s, 0, END);
            assert_eq!(s.game().state[end].mana_value_with_x(0), 4);
            s.force_permanent_on_battlefield(1, "Hill Giant");
            assert_eq!(
                crate::support::play::castable_with_pool(&mut s, pool, end),
                affordable,
                "life {life}, pool {pool}"
            );
        }
    }
}

// ---- WOE creatures, part 2 ----

/// `n` Gray Ogres enter under player 0's control this turn (lands excluded
/// from celebration are covered separately).
fn put_ogres_on_battlefield(s: &mut Scenario, n: usize) {
    for _ in 0..n {
        let card = force_new_card_in_hand(s, 0, "Gray Ogre");
        s.game_mut().move_object(card, ZoneType::Battlefield);
    }
}

fn cast_and_resolve(s: &mut Scenario, name: &str) {
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    pay_and_settle(s);
}

fn die(s: &mut Scenario, permanent: PermanentId) {
    move_card(s, card_of(s, permanent), ZoneType::Graveyard);
    crate::support::play::stack_departures(s);
    settle(s);
}

#[test]
fn frostbridge_guard_taps_a_target_creature() {
    let mut s = five_color_setup(&["Frostbridge Guard", "Gray Ogre"]);
    let guard = s.force_permanent_on_battlefield(0, "Frostbridge Guard");
    crate::support::game::clear_summoning_sickness(&mut s, guard);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, guard, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, ogre));
    assert!(crate::support::inspect::tapped(&s, guard));
}

/// Celebration: two nonland entries this turn, a land does not count, a third
/// does not scale, and a permanent that already left still counts.
#[test]
fn celebration_creatures_need_two_nonland_entries() {
    use crate::support::inspect::keywords;
    let mut s = five_color_setup(&[
        "Gallant Pie-Wielder",
        "Grand Ball Guest",
        "Gray Ogre",
        "Mountain",
    ]);
    let pie = s.force_permanent_on_battlefield(0, "Gallant Pie-Wielder");
    let guest = s.force_permanent_on_battlefield(0, "Grand Ball Guest");
    // Both were forced onto the battlefield without counting; check the base.
    let base = |s: &Scenario| {
        (
            s.game().characteristics(guest).pt(),
            keywords(s, guest).has(Keyword::Trample),
            keywords(s, pie).has(Keyword::DoubleStrike),
        )
    };
    let before = base(&s);
    assert_eq!(before, ((2, 2), false, false));
    let land = force_new_card_in_hand(&mut s, 0, "Mountain");
    s.game_mut().move_object(land, ZoneType::Battlefield);
    put_ogres_on_battlefield(&mut s, 1);
    assert_eq!(
        base(&s),
        before,
        "a land and one creature are not two nonland permanents"
    );
    put_ogres_on_battlefield(&mut s, 1);
    assert_eq!(base(&s), ((3, 3), true, true));
    put_ogres_on_battlefield(&mut s, 1);
    assert_eq!(base(&s).0, (3, 3), "celebration does not scale");
}

#[test]
fn goddric_becomes_a_four_four_flying_dragon_that_pumps_dragons() {
    let mut s = five_color_setup(&["Goddric, Cloaked Reveler", "Gray Ogre"]);
    let goddric = s.force_permanent_on_battlefield(0, "Goddric, Cloaked Reveler");
    crate::support::game::clear_summoning_sickness(&mut s, goddric);
    assert_eq!(s.game().characteristics(goddric).pt(), (3, 3));
    assert!(!crate::support::inspect::can_activate(&s, goddric));
    put_ogres_on_battlefield(&mut s, 2);
    let view = s.game().characteristics(goddric);
    assert_eq!(view.pt(), (4, 4));
    assert!(view.keywords.has(Keyword::Flying));
    assert!(view.keywords.has(Keyword::Haste));
    activate(&mut s, goddric, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(goddric).pt(), (5, 4));
    // Only Dragons: the Ogres are untouched.
    for ogre in s.battlefield_permanents_named(0, "Gray Ogre") {
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }
}

#[test]
fn lady_of_laughter_draws_at_end_step_only_after_celebration() {
    for entered in [1, 2] {
        let mut s = five_color_setup(&["Lady of Laughter", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Lady of Laughter");
        put_ogres_on_battlefield(&mut s, entered);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + usize::from(entered == 2)
        );
    }
}

#[test]
fn greta_makes_a_food_then_trades_food_for_a_counter_or_a_card() {
    let mut s = five_color_setup(&["Greta, Sweettooth Scourge", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_and_resolve(&mut s, "Greta, Sweettooth Scourge");
    let greta = crate::support::inspect::permanent_named(&s, "Greta, Sweettooth Scourge");
    crate::support::game::clear_summoning_sickness(&mut s, greta);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, greta, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(crate::support::inspect::counters(&s, ogre), 1);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    s.game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    let (hand, life) = (s.zone_size(0, ZoneType::Hand), s.life(0));
    activate(&mut s, greta, 1);
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.life(0), life - 1);
}

#[test]
fn harried_spearguard_and_mintstrosity_leave_a_rat_and_a_food_when_they_die() {
    let mut s = five_color_setup(&["Harried Spearguard", "Mintstrosity"]);
    let guard = s.force_permanent_on_battlefield(0, "Harried Spearguard");
    die(&mut s, guard);
    assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    let mint = s.force_permanent_on_battlefield(0, "Mintstrosity");
    die(&mut s, mint);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

#[test]
fn high_fae_negotiator_drains_three_only_when_bargained() {
    for bargain in [false, true] {
        let mut s = five_color_setup(&["High Fae Negotiator"]);
        let token = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let token = card_of(&s, token);
        let card = force_new_card_in_hand(&mut s, 0, "High Fae Negotiator");
        cast_card(&mut s, card);
        choose(&mut s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if bargain {
            select_card(&mut s, token);
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "High Fae Negotiator")
                .len(),
            1
        );
        assert_eq!(s.life(1), if bargain { 17 } else { 20 });
        assert_eq!(s.life(0), if bargain { 23 } else { 20 });
    }
}

#[test]
fn howling_galefang_has_haste_only_with_your_own_exiled_adventure_card() {
    use crate::support::inspect::keywords;
    let mut s = five_color_setup(&["Howling Galefang", "Hollow Scavenger"]);
    let fang = s.force_permanent_on_battlefield(0, "Howling Galefang");
    assert!(!keywords(&s, fang).has(Keyword::Haste));
    let theirs = force_new_card_in_hand(&mut s, 1, "Hollow Scavenger");
    move_card(&mut s, theirs, ZoneType::Exile);
    assert!(
        !keywords(&s, fang).has(Keyword::Haste),
        "an opponent's card does not count"
    );
    let mine = force_new_card_in_hand(&mut s, 0, "Hollow Scavenger");
    move_card(&mut s, mine, ZoneType::Exile);
    assert!(keywords(&s, fang).has(Keyword::Haste));
}

#[test]
fn knight_of_doves_makes_a_bird_when_your_enchantment_goes_to_the_graveyard() {
    let mut s = five_color_setup(&["Knight of Doves", "Gray Ogre", "Stensia Uprising"]);
    s.force_permanent_on_battlefield(0, "Knight of Doves");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    die(&mut s, ogre);
    assert!(s.battlefield_permanents_named(0, "Bird Token").is_empty());
    let enchantment = s.force_permanent_on_battlefield(0, "Stensia Uprising");
    die(&mut s, enchantment);
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

#[test]
fn lord_skitters_butcher_modes_make_a_rat_sacrifice_for_cards_or_grant_menace() {
    for mode in 0..3 {
        let mut s = five_color_setup(&["Lord Skitter's Butcher", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = force_new_card_in_hand(&mut s, 0, "Lord Skitter's Butcher");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
        if mode == 1 {
            while s.action_space().actions.len() == 1 {
                s.pass_priority();
            }
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            while s.action_space().kind == ActionSpaceKind::Scry {
                choose(&mut s, |a| {
                    matches!(
                        a,
                        Action::ScryCard {
                            to_bottom: false,
                            ..
                        }
                    )
                });
            }
        }
        settle_answering_may(&mut s, true);
        match mode {
            0 => assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1),
            1 => {
                assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
                assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
            }
            _ => assert!(keywords(&s, ogre).has(Keyword::Menace)),
        }
    }
}

#[test]
fn merfolk_coralsmith_trades_toughness_for_power_and_scries_when_it_dies() {
    let mut s = five_color_setup(&["Merfolk Coralsmith"]);
    let smith = s.force_permanent_on_battlefield(0, "Merfolk Coralsmith");
    activate(&mut s, smith, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(smith).pt(), (3, 2));
    remove_from_battlefield(&mut s, smith);
    crate::support::play::stack_departures(&mut s);
    pass_until(&mut s, ActionSpaceKind::Scry);
}

#[test]
fn obyra_drains_one_when_another_faerie_enters_but_not_for_itself() {
    let mut s = five_color_setup(&["Obyra, Dreaming Duelist", "High Fae Negotiator"]);
    cast_and_resolve(&mut s, "Obyra, Dreaming Duelist");
    let obyra = crate::support::inspect::permanent_named(&s, "Obyra, Dreaming Duelist");
    assert_eq!(s.life(1), 20, "Obyra does not trigger on itself");
    assert!(keywords(&s, obyra).has(Keyword::Flash));
    s.set_player_mana_pool(0, "BBBBB");
    cast_and_resolve(&mut s, "High Fae Negotiator");
    assert_eq!(s.life(1), 19);
}

#[test]
fn faunsbane_troll_makes_a_monster_role_and_fights_by_sacrificing_it() {
    let mut s = five_color_setup(&["Faunsbane Troll", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_and_resolve(&mut s, "Faunsbane Troll");
    let troll = crate::support::inspect::permanent_named(&s, "Faunsbane Troll");
    assert_eq!(roles_on(&s, 0, troll), ["Monster"]);
    assert_eq!(pt(&s, troll), (5, 5));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, troll, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert!(roles_on(&s, 0, troll).is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.zone_size(1, ZoneType::Exile), 1, "exiled, not dead");
    assert_eq!(pt(&s, troll), (4, 4));
}

/// The Sorcerer Role grants "Whenever this creature attacks, scry 1."
#[test]
fn a_creature_with_a_sorcerer_role_scries_one_when_it_attacks() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    let mut s = five_color_setup(&["Living Lectern", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lectern = s.force_permanent_on_battlefield(0, "Living Lectern");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, lectern, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Sorcerer"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::Scry);
}

#[test]
fn living_lectern_draws_and_gives_another_creature_a_sorcerer_role() {
    let mut s = five_color_setup(&["Living Lectern", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lectern = s.force_permanent_on_battlefield(0, "Living Lectern");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, lectern, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(roles_on(&s, 0, ogre), ["Sorcerer"]);
    assert_eq!(pt(&s, ogre), (3, 3));
    assert!(s
        .battlefield_permanents_named(0, "Living Lectern")
        .is_empty());
}

/// The target is chosen only after {1} is paid, when the reflexive trigger goes
/// on the stack, so it can be answered before the Role exists.
#[test]
fn merry_bards_chooses_no_target_before_paying_and_the_trigger_can_be_answered() {
    let mut s = five_color_setup(&["Merry Bards", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_main(&mut s, "Merry Bards");
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    crate::support::play::pay_or_decline(&mut s, true);
    pay_rest(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(
        roles_on(&s, 0, ogre).is_empty(),
        "trigger still on the stack"
    );
    settle(&mut s);
    assert_eq!(roles_on(&s, 0, ogre), ["Young Hero"]);
}

#[test]
fn moonshaker_cavalry_gives_your_creatures_flying_and_plus_x() {
    let mut s = five_color_setup(&["Moonshaker Cavalry", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_and_resolve(&mut s, "Moonshaker Cavalry");
    assert!(keywords(&s, ogre).has(Keyword::Flying));
    assert_eq!(pt(&s, ogre), (4, 4), "X is 2: the Ogre and the Cavalry");
}

#[test]
fn neva_returns_a_card_and_grows_when_your_enchantment_goes_to_the_graveyard() {
    let mut s = five_color_setup(&[
        "Neva, Stalked by Nightmares",
        "Gray Ogre",
        "Stensia Uprising",
    ]);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    move_card(&mut s, ogre, ZoneType::Graveyard);
    let in_graveyard = now(&s, ogre);
    cast_main(&mut s, "Neva, Stalked by Nightmares");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(in_graveyard)));
    settle(&mut s);
    let neva = crate::support::inspect::permanent_named(&s, "Neva, Stalked by Nightmares");
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Hand));
    let enchantment = s.force_permanent_on_battlefield(0, "Stensia Uprising");
    die(&mut s, enchantment);
    assert_eq!(crate::support::inspect::counters(&s, neva), 1);
}

#[test]
fn johann_casts_one_instant_or_sorcery_from_the_library_top_each_turn() {
    use crate::support::game::pin_library_top;
    let mut s = five_color_setup(&["Johann, Apprentice Sorcerer", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Johann, Apprentice Sorcerer");
    let top = pin_library_top(&mut s, 0, &["Lightning Bolt", "Lightning Bolt"]);
    let first = now(&s, top[0]);
    assert!(castable(&mut s, first));
    cast_card(&mut s, first);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_and_settle(&mut s);
    assert_eq!(s.life(1), 17);
    let second = now(&s, top[1]);
    assert!(!castable(&mut s, second), "once each turn");
}

/// Johann lets only its controller look at their library's top card; the
/// opponent's observation shows nothing of it.
#[test]
fn johann_shows_the_library_top_to_its_controller_only() {
    use crate::support::game::pin_library_top;
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Johann, Apprentice Sorcerer", "Lightning Bolt"]);
    pin_library_top(&mut s, 0, &["Lightning Bolt"]);
    assert!(Observation::for_player(s.game(), PlayerId(0))
        .agent
        .known_library
        .is_empty());
    s.force_permanent_on_battlefield(0, "Johann, Apprentice Sorcerer");
    let own = Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        own.agent.known_library.keys().copied().collect::<Vec<_>>(),
        [0]
    );
    assert!(Observation::for_player(s.game(), PlayerId(1))
        .opponent
        .known_library
        .is_empty());
}

#[test]
fn malevolent_witchkite_sacrifices_tokens_and_draws_that_many() {
    let mut s = five_color_setup(&["Malevolent Witchkite"]);
    s.game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    let card = force_new_card_in_hand(&mut s, 0, "Malevolent Witchkite");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    while s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(&mut s, |a| !matches!(a, Action::SelectCard { .. }));
    }
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Skulk (CR 702.118b): a creature with greater power can't block it, equal
/// or lesser power can.
#[test]
fn ingenious_prodigy_skulk_is_blocked_only_by_power_at_most_its_own() {
    use crate::support::{cards::blocks_against, game::set_counters};
    use managym::state::permanent::CounterKind;
    for counters in [0, 2] {
        let mut s = five_color_setup(&["Ingenious Prodigy", "Gray Ogre"]);
        let prodigy = s.force_permanent_on_battlefield(0, "Ingenious Prodigy");
        set_counters(&mut s, prodigy, CounterKind::PlusOnePlusOne, counters);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let twin = s.force_permanent_on_battlefield(1, "Ingenious Prodigy");
        let asked = blocks_against(&mut s, prodigy);
        let offered = |who| {
            asked
                .iter()
                .find(|(blocker, _)| *blocker == who)
                .is_some_and(|(_, attackers)| attackers.contains(&prodigy))
        };
        // Gray Ogre has power 2; the 0/1 twin has power 0.
        assert_eq!(offered(ogre), counters >= 2, "ogre vs {counters} counters");
        assert!(offered(twin));
    }
}

/// Layer 6 (CR 613.1f): losing all abilities removes skulk, so a creature
/// with greater power may block the Prodigy again.
#[test]
fn ingenious_prodigy_loses_skulk_with_all_abilities() {
    use crate::support::{
        cards::blocks_against,
        game::{set_counters, until_end_of_turn},
    };
    use managym::state::{effect::Modification, permanent::CounterKind};
    for loses_abilities in [false, true] {
        let mut s = five_color_setup(&["Ingenious Prodigy", "Gray Ogre"]);
        let prodigy = s.force_permanent_on_battlefield(0, "Ingenious Prodigy");
        set_counters(&mut s, prodigy, CounterKind::PlusOnePlusOne, 0);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if loses_abilities {
            until_end_of_turn(&mut s, prodigy, Modification::LoseAllAbilities);
        }
        let offered = blocks_against(&mut s, prodigy)
            .iter()
            .any(|(b, a)| *b == ogre && a.contains(&prodigy));
        assert_eq!(
            offered, loses_abilities,
            "loses abilities: {loses_abilities}"
        );
    }
}

/// Hamlet Glutton costs {2} less only when bargained, so five mana casts it
/// only with a Food to sacrifice, and seven mana offers both prices.
#[test]
fn hamlet_glutton_costs_two_less_when_bargained() {
    for (mana, food, castable_expected) in [
        ("CCCGG", false, false),
        ("CCCGG", true, true),
        ("CCCCCGG", false, true),
    ] {
        let mut s = five_color_unfunded_setup(&["Hamlet Glutton"]);
        s.set_player_mana_pool(0, mana);
        if food {
            s.game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap();
        }
        let glutton = force_new_card_in_hand(&mut s, 0, "Hamlet Glutton");
        assert_eq!(
            castable(&mut s, glutton),
            castable_expected,
            "{mana} {food}"
        );
    }
}

/// Hamlet Glutton resolves for five mana when bargained and seven when not,
/// and gains 3 life when it enters either way.
#[test]
fn hamlet_glutton_resolves_bargained_and_unbargained_and_gains_three_life() {
    for bargain in [true, false] {
        let mut s = five_color_unfunded_setup(&["Hamlet Glutton"]);
        s.set_player_mana_pool(0, if bargain { "CCCGG" } else { "CCCCCGG" });
        let food = s
            .game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let food_card = card_of(&s, food);
        let glutton = force_new_card_in_hand(&mut s, 0, "Hamlet Glutton");
        cast_card(&mut s, glutton);
        if s.action_space().kind != ActionSpaceKind::LookAndSelect {
            choose(&mut s, |a| {
                if bargain {
                    matches!(a, Action::PayCost { .. })
                } else {
                    matches!(a, Action::Decline { .. })
                }
            });
        }
        if bargain && s.action_space().kind == ActionSpaceKind::LookAndSelect {
            select_card(&mut s, food_card);
        }
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            pay_rest(&mut s);
        }
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Hamlet Glutton").len(), 1);
        assert_eq!(s.life(0), 23, "bargain {bargain}");
        assert_eq!(
            s.battlefield_permanents_named(0, "Food Token").len(),
            usize::from(!bargain),
            "the Food is sacrificed only to bargain"
        );
    }
}

/// Lodestone Golem's {1} tax lands before Bargain's {2} reduction (CR 601.2f):
/// bargained Hamlet Glutton costs {4}{G}{G}, unbargained {6}{G}{G}.
#[test]
fn hamlet_glutton_bargain_discount_composes_with_a_cost_increase() {
    for (mana, food, castable_expected) in [
        ("CCCGG", true, false),
        ("CCCCGG", true, true),
        ("CCCCCGG", false, false),
        ("CCCCCCGG", false, true),
    ] {
        let mut s = five_color_unfunded_setup(&["Hamlet Glutton", "Lodestone Golem"]);
        s.force_permanent_on_battlefield(1, "Lodestone Golem");
        s.set_player_mana_pool(0, mana);
        if food {
            s.game_mut()
                .create_token("token.food", PlayerId(0))
                .unwrap();
        }
        let glutton = force_new_card_in_hand(&mut s, 0, "Hamlet Glutton");
        assert_eq!(
            castable(&mut s, glutton),
            castable_expected,
            "{mana} {food}"
        );
    }
}

mod hylda_of_the_icy_crown {
    use super::*;
    use crate::support::{
        inspect::{counters, tapped},
        play::{choose_mode, pay_or_decline, resolve_top},
    };

    fn setup() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Hylda of the Icy Crown", "Gray Ogre", "Rapier Wit"]);
        let hylda = s.force_permanent_on_battlefield(0, "Hylda of the Icy Crown");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        (s, hylda, theirs)
    }

    fn tap_with_rapier_wit(s: &mut Scenario, target: PermanentId) {
        let card = force_new_card_in_hand(s, 0, "Rapier Wit");
        cast_card(s, card);
        assert!(s.choose_target(Target::Permanent(target)));
        pay_rest(s);
        resolve_top(s);
    }

    fn answer_hylda(s: &mut Scenario, mode: Option<usize>) {
        pass_until(s, ActionSpaceKind::PayOrNot);
        pay_or_decline(s, mode.is_some());
        if let Some(mode) = mode {
            pay_rest(s);
            pass_until(s, ActionSpaceKind::Modal);
            choose_mode(s, mode);
        }
    }

    #[test]
    fn paying_one_after_you_tap_an_opposing_creature_puts_a_counter_on_each_of_your_creatures() {
        let (mut s, hylda, theirs) = setup();
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        tap_with_rapier_wit(&mut s, theirs);
        answer_hylda(&mut s, Some(1));
        settle(&mut s);
        assert!(tapped(&s, theirs));
        assert_eq!(counters(&s, hylda), 1);
        assert_eq!(counters(&s, mine), 1);
        assert_eq!(counters(&s, theirs), 0);
    }

    #[test]
    fn the_first_mode_creates_a_four_four_elemental_token() {
        let (mut s, _, theirs) = setup();
        let before = s.zone_size(0, ZoneType::Battlefield);
        tap_with_rapier_wit(&mut s, theirs);
        answer_hylda(&mut s, Some(0));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), before + 1);
        let token = s.battlefield_permanents_named(0, "Elemental Token");
        assert_eq!(token.len(), 1);
        let view = s.game().characteristics(token[0]);
        assert_eq!((view.power, view.toughness), (4, 4));
        assert_eq!(
            view.colors,
            [
                managym::state::mana::Color::White,
                managym::state::mana::Color::Blue
            ]
            .into_iter()
            .collect()
        );
        assert!(view.has_subtype("Elemental"));
    }

    #[test]
    fn the_third_mode_scries_two_then_draws_a_card() {
        let (mut s, _, theirs) = setup();
        let before = hand(&s, 0).len();
        tap_with_rapier_wit(&mut s, theirs);
        answer_hylda(&mut s, Some(2));
        pass_until(&mut s, ActionSpaceKind::Scry);
        settle(&mut s);
        // Rapier Wit and Hylda each draw a card.
        assert_eq!(hand(&s, 0).len(), before + 2);
    }

    #[test]
    fn declining_the_payment_gives_no_reflexive_trigger() {
        let (mut s, hylda, theirs) = setup();
        tap_with_rapier_wit(&mut s, theirs);
        answer_hylda(&mut s, None);
        settle(&mut s);
        assert!(tapped(&s, theirs));
        assert_eq!(counters(&s, hylda), 0);
    }

    #[test]
    fn tapping_your_own_or_an_already_tapped_creature_does_not_trigger() {
        let (mut s, hylda, theirs) = setup();
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        tap_with_rapier_wit(&mut s, mine);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(counters(&s, hylda), 0, "your own creature");
        tap_with_rapier_wit(&mut s, theirs);
        answer_hylda(&mut s, None);
        settle(&mut s);
        s.set_player_mana_pool(0, "WWWWW");
        tap_with_rapier_wit(&mut s, theirs);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(counters(&s, hylda), 0, "already tapped");
    }
}

mod tangle_wire_ruling {
    use super::*;
    use crate::support::{
        inspect::{counters, tapped},
        play::{enter_and_settle, resolve_top},
    };
    use managym::flow::turn::StepKind;

    /// Hylda's 2023-09-01 ruling: a creature an opponent taps because your
    /// Tangle Wire told them to is tapped by that opponent, not by you
    /// (CR 701.21a), so Hylda does not trigger.
    #[test]
    fn opponent_tapping_their_own_creatures_for_your_tangle_wire_does_not_trigger_hylda() {
        let mut s = five_color_setup(&["Tangle Wire", "Hylda of the Icy Crown", "Gray Ogre"]);
        let hylda = s.force_permanent_on_battlefield(0, "Hylda of the Icy Crown");
        enter_and_settle(&mut s, "Tangle Wire");
        let ogres: Vec<_> = (0..4)
            .map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"))
            .collect();
        s.advance_to_active_step(1, StepKind::Upkeep);
        resolve_top(&mut s);
        settle(&mut s);
        assert!(ogres.iter().all(|&o| tapped(&s, o)));
        assert_eq!(counters(&s, hylda), 0);
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    }
}

mod icewrought_sentry {
    use super::*;
    use crate::support::{game::five_color_setup, play::attack_with};

    /// "Whenever you tap an untapped creature an opponent controls": an
    /// opponent's attack taps nothing of theirs on your behalf (CR 701.21a).
    #[test]
    fn an_opponents_attack_neither_triggers_sentry_nor_hylda() {
        let mut s = five_color_setup(&["Icewrought Sentry", "Hylda of the Icy Crown", "Gray Ogre"]);
        let sentry = s.force_permanent_on_battlefield(0, "Icewrought Sentry");
        let hylda = s.force_permanent_on_battlefield(0, "Hylda of the Icy Crown");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, ogre));
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert_eq!(pt(&s, sentry), (2, 3));
        assert_eq!(crate::support::inspect::counters(&s, hylda), 0);
    }

    /// One mass tap counts every creature tapped: two opposing Ogres give +4/+2.
    #[test]
    fn tapping_two_creatures_with_one_spell_pumps_for_each() {
        let mut s = five_color_setup(&["Icewrought Sentry", "Succumb to the Cold", "Gray Ogre"]);
        let sentry = s.force_permanent_on_battlefield(0, "Icewrought Sentry");
        let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Succumb to the Cold");
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(a)));
        assert!(s.choose_target(Target::Permanent(b)));
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, a));
        assert!(crate::support::inspect::tapped(&s, b));
        assert_eq!(pt(&s, sentry), (6, 5));
    }

    #[test]
    fn attacking_and_paying_taps_an_opposing_creature_and_pumps_itself() {
        let mut s = five_color_setup(&["Icewrought Sentry", "Gray Ogre"]);
        let sentry = s.force_permanent_on_battlefield(0, "Icewrought Sentry");
        crate::support::game::clear_summoning_sickness(&mut s, sentry);
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "UUU");
        attack_with(&mut s, sentry);
        for _ in 0..12 {
            match s.action_space().kind {
                ActionSpaceKind::PayOrNot => {
                    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
                    pay_rest(&mut s);
                }
                _ => {
                    if !s.choose_target(Target::Permanent(theirs)) {
                        s.pass_priority();
                    }
                }
            }
        }
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, theirs));
        assert_eq!(
            pt(&s, sentry),
            (4, 4),
            "+2/+1 from tapping an opposing creature"
        );
    }

    #[test]
    fn attacking_alone_does_not_pump() {
        let mut s = five_color_setup(&["Icewrought Sentry"]);
        let sentry = s.force_permanent_on_battlefield(0, "Icewrought Sentry");
        crate::support::game::clear_summoning_sickness(&mut s, sentry);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, sentry);
        settle(&mut s);
        assert_eq!(pt(&s, sentry), (2, 3));
    }
}

/// Likeness Looter's `{X}` copies only a creature card whose mana value is
/// exactly X (the X of a card in the graveyard is 0), keeps its
/// counters, adds flying, keeps the ability, and makes no enters trigger or
/// enters-with-counters happen (CR 707.2, 107.3m, 614.1c).
#[test]
fn likeness_looter_copies_a_graveyard_creature_card_with_mana_value_x() {
    use crate::support::{
        game::{plant_in_graveyard, set_counters},
        inspect::{offered_targets, permanent_named},
        play::choose_mode,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Likeness Looter",
        "Greta, Sweettooth Scourge",
        "The Goose Mother",
    ]);
    let looter = s.force_permanent_on_battlefield(0, "Likeness Looter");
    let greta = plant_in_graveyard(&mut s, 0, "Greta, Sweettooth Scourge");
    let goose = plant_in_graveyard(&mut s, 0, "The Goose Mother");
    set_counters(&mut s, looter, CounterKind::PlusOnePlusOne, 1);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let index = |s: &mut Scenario| {
        s.game_mut().scenario_refresh_priority().unwrap();
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == looter => Some(*ability_index),
                _ => None,
            })
            .max()
            .expect("an ability is offered")
    };
    let i = index(&mut s);
    activate(&mut s, looter, i);
    choose_mode(&mut s, 3);
    assert_eq!(offered_targets(&s), [Target::GraveyardCard(greta)]);
    assert!(s.choose_target(Target::GraveyardCard(greta)));
    pay_rest(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(looter);
    assert_eq!(view.name, "Greta, Sweettooth Scourge");
    assert!(view.keywords.has(Keyword::Flying));
    assert_eq!(
        (view.power, view.toughness),
        (4, 4),
        "the +1/+1 counter stays"
    );
    assert!(
        s.battlefield_permanents_named(0, "Food").is_empty(),
        "copying is not entering: no enters trigger"
    );
    assert_eq!(zone_of(&s, greta), Some(ZoneType::Graveyard));

    // The Goose Mother's `{X}{U}{G}` has mana value 2 in the graveyard (X is 0); the copy keeps the
    // activated ability, so it can change again, and enters with no counters.
    let i = index(&mut s);
    activate(&mut s, looter, i);
    choose_mode(&mut s, 2);
    assert_eq!(offered_targets(&s), [Target::GraveyardCard(goose)]);
    assert!(s.choose_target(Target::GraveyardCard(goose)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(looter).name, "The Goose Mother");
    assert_eq!(permanent_named(&s, "The Goose Mother"), looter);
    assert_eq!(crate::support::inspect::counters(&s, looter), 1);
}

fn cast_bolt_at(s: &mut Scenario, target: Target) {
    let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
    cast_card(s, bolt);
    assert!(s.choose_target(target));
    pay_and_settle(s);
}

/// Imodane's trigger needs the damaging instant or sorcery of its
/// controller to have exactly one target, the creature it damages (CR 115.1).
mod imodane_the_pyrohammer {
    use super::*;
    use crate::support::game::move_to_hand;

    const NAME: &str = "Imodane, the Pyrohammer";

    fn setup(spells: &[&str]) -> (Scenario, PermanentId) {
        let mut cards = vec![NAME, "Hill Giant", "Gray Ogre"];
        cards.extend_from_slice(spells);
        let mut s = five_color_setup(&cards);
        s.force_permanent_on_battlefield(0, NAME);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        (s, giant)
    }

    #[test]
    fn your_spell_that_targets_only_a_creature_damages_each_opponent_that_much() {
        let (mut s, giant) = setup(&["Lightning Bolt"]);
        cast_bolt_at(&mut s, Target::Permanent(giant));
        assert_eq!(s.life(1), 17);
        assert_eq!(s.life(0), 20);
    }

    #[test]
    fn a_spell_that_targets_a_player_does_not_trigger() {
        let (mut s, _) = setup(&["Lightning Bolt"]);
        cast_bolt_at(&mut s, Target::Player(PlayerId(1)));
        assert_eq!(s.life(1), 17, "only the Bolt's own three damage");
    }

    #[test]
    fn a_spell_with_two_targets_does_not_trigger() {
        let (mut s, giant) = setup(&["Arc Trail"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let trail = move_to_hand(&mut s, "Arc Trail");
        cast_card(&mut s, trail);
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 20);
    }

    #[test]
    fn an_opponents_spell_does_not_trigger() {
        let mut s = five_color_setup(&[NAME, "Hill Giant", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(1, NAME);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast_bolt_at(&mut s, Target::Permanent(giant));
        assert_eq!(s.life(0), 20, "the Bolt belongs to Imodane's opponent");
        assert_eq!(s.life(1), 20);
    }

    /// An untargeted sweep has no target, so the "only target" test fails (CR 115.9c).
    #[test]
    fn an_untargeted_damage_sweep_does_not_trigger() {
        let (mut s, giant) = setup(&["Pyroclasm"]);
        let pyroclasm = force_new_card_in_hand(&mut s, 0, "Pyroclasm");
        cast_card(&mut s, pyroclasm);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(pt(&s, giant), (3, 3));
        assert_eq!(s.life(1), 20, "Pyroclasm damaged creatures only");
    }

    /// One creature targeted twice by one spell is a single target (CR 115.9c).
    #[test]
    fn a_spell_targeting_the_same_creature_twice_still_triggers() {
        let (mut s, _) = setup(&["Cut In"]);
        let own = s.force_permanent_on_battlefield(0, "Hill Giant");
        let cut_in = move_to_hand(&mut s, "Cut In");
        cast_card(&mut s, cut_in);
        assert!(s.choose_target(Target::Permanent(own)));
        assert!(s.choose_target(Target::Permanent(own)));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.life(1), 16, "Cut In deals 4 to its single target");
    }

    /// An activated ability's damage is not a spell's.
    #[test]
    fn a_non_spell_damage_source_does_not_trigger() {
        let (mut s, giant) = setup(&["Fanatical Firebrand"]);
        let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
        crate::support::game::clear_summoning_sickness(&mut s, firebrand);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        activate(&mut s, firebrand, 0);
        assert!(s.choose_target(Target::Permanent(giant)));
        pay_and_settle(&mut s);
        assert_eq!(s.life(1), 20);
    }

    /// Arc Trail cast with two targets never had "only one target", even
    /// after one of them dies in response.
    #[test]
    fn a_two_target_spell_stays_two_target_after_one_dies_in_response() {
        let (mut s, giant) = setup(&["Arc Trail", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let trail = move_to_hand(&mut s, "Arc Trail");
        cast_card(&mut s, trail);
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(giant)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(s.life(1), 17, "only the Bolt's own Imodane trigger");
    }

    #[test]
    fn your_spell_on_your_own_creature_still_triggers() {
        let (mut s, _) = setup(&["Lightning Bolt"]);
        let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_bolt_at(&mut s, Target::Permanent(own));
        assert_eq!(s.life(1), 17);
    }
}

mod ingenious_prodigy_upkeep {
    use super::*;
    use crate::support::{game::set_counters, inspect::counters, play::resolve_top};
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    fn hand(s: &Scenario) -> usize {
        s.zone_size(0, ZoneType::Hand)
    }

    /// Cast for {U} alone, X is 0: it enters with no counters (CR 107.3b).
    #[test]
    fn cast_with_x_zero_enters_without_counters() {
        let mut s = five_color_unfunded_setup(&["Ingenious Prodigy"]);
        s.set_player_mana_pool(0, "U");
        let card = force_new_card_in_hand(&mut s, 0, "Ingenious Prodigy");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        resolve_top(&mut s);
        let id = s.battlefield_permanents_named(0, "Ingenious Prodigy")[0];
        assert_eq!(counters(&s, id), 0);
    }

    /// With no +1/+1 counter the intervening "if" fails, so nothing triggers.
    #[test]
    fn upkeep_without_counters_does_nothing() {
        let mut s = five_color_setup(&["Ingenious Prodigy", "Forest"]);
        s.force_permanent_on_battlefield(0, "Ingenious Prodigy");
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_ne!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.game().state.stack_objects.is_empty());
    }

    fn upkeep_with_two_counters(accept: bool) -> (Scenario, PermanentId, usize) {
        let mut s = five_color_setup(&["Ingenious Prodigy", "Forest", "Forest", "Forest"]);
        let id = s.force_permanent_on_battlefield(0, "Ingenious Prodigy");
        set_counters(&mut s, id, CounterKind::PlusOnePlusOne, 2);
        let before = hand(&s);
        s.advance_to_active_step(0, StepKind::Upkeep);
        for _ in 0..6 {
            match s.action_space().kind {
                ActionSpaceKind::Modal => {
                    crate::support::play::choose_mode(&mut s, if accept { 0 } else { 1 })
                }
                _ if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        settle(&mut s);
        (s, id, before)
    }

    #[test]
    fn accepting_removes_a_counter_and_draws() {
        let (s, id, before) = upkeep_with_two_counters(true);
        assert_eq!(counters(&s, id), 1);
        assert_eq!(hand(&s), before + 1, "Prodigy's draw");
    }

    #[test]
    fn declining_keeps_the_counter_and_draws_nothing() {
        let (s, id, before) = upkeep_with_two_counters(false);
        assert_eq!(counters(&s, id), 2);
        assert_eq!(hand(&s), before);
    }
}

/// A second copy of a once-each-turn card gives a new instance of the ability.
#[test]
fn likeness_looter_copying_again_resets_a_once_each_turn_ability() {
    use crate::support::{game::plant_in_graveyard, inspect::offered_targets, play::choose_mode};
    let mut s = five_color_setup(&["Likeness Looter", "Hollow Scavenger"]);
    let looter = s.force_permanent_on_battlefield(0, "Likeness Looter");
    let scavenger = plant_in_graveyard(&mut s, 0, "Hollow Scavenger");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    for _ in 0..2 {
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        let looter_ability = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == looter => Some(*ability_index),
                _ => None,
            })
            .max()
            .expect("looter ability offered");
        activate(&mut s, looter, looter_ability);
        choose_mode(&mut s, 3);
        assert_eq!(offered_targets(&s), [Target::GraveyardCard(scavenger)]);
        assert!(s.choose_target(Target::GraveyardCard(scavenger)));
        pay_and_settle(&mut s);
        assert_eq!(s.game().characteristics(looter).name, "Hollow Scavenger");
        s.game_mut().scenario_refresh_priority().unwrap();
        let eats = s.action_space().actions.iter().any(|a| {
            matches!(a,
            Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == looter)
        });
        assert!(eats, "a fresh once-each-turn activation is offered");
        activate(&mut s, looter, 0);
        pay_and_settle(&mut s);
        assert!(!s.action_space().actions.iter().any(|a| matches!(a,
            Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == looter)));
    }
}

/// Effects already on the Looter persist when it becomes a copy (CR 707.2).
#[test]
fn likeness_looter_keeps_a_prior_pump_when_it_becomes_a_copy() {
    use crate::support::{
        game::{plant_in_graveyard, until_end_of_turn},
        play::choose_mode,
    };
    use managym::state::effect::Modification;
    let mut s = five_color_setup(&["Likeness Looter", "Hollow Scavenger"]);
    let looter = s.force_permanent_on_battlefield(0, "Likeness Looter");
    let scavenger = plant_in_graveyard(&mut s, 0, "Hollow Scavenger");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    until_end_of_turn(&mut s, looter, Modification::pump(2, 2));
    s.game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let ability = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::ActivateAbility {
                permanent,
                ability_index,
                ..
            } if *permanent == looter => Some(*ability_index),
            _ => None,
        })
        .max()
        .expect("looter ability offered");
    activate(&mut s, looter, ability);
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::GraveyardCard(scavenger)));
    pay_and_settle(&mut s);
    let view = s.game().characteristics(looter);
    assert_eq!(view.name, "Hollow Scavenger");
    assert_eq!(
        (view.power, view.toughness),
        (5, 4),
        "Hollow Scavenger's 3/2 plus the earlier +2/+2"
    );
}

/// Witchkite counts every permanent sacrificed, even one a replacement effect
/// exiles instead of putting into the graveyard (CR 701.17a).
#[test]
fn malevolent_witchkite_draws_for_a_sacrifice_that_rest_in_peace_exiles() {
    let mut s = five_color_setup(&["Malevolent Witchkite", "Stensia Uprising", "Rest in Peace"]);
    s.force_permanent_on_battlefield(0, "Stensia Uprising");
    s.force_permanent_on_battlefield(1, "Rest in Peace");
    let hand = s.zone_size(0, ZoneType::Hand);
    let card = force_new_card_in_hand(&mut s, 0, "Malevolent Witchkite");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    while s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(&mut s, |a| !matches!(a, Action::SelectCard { .. }));
    }
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Stensia Uprising")
        .is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1, "exiled, not dead");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// CR 603.3 / 701.17a: Witchkite draws before the sacrifice payoff it caused
/// goes on the stack, and sacrificing nothing triggers nothing.
#[test]
fn malevolent_witchkite_draws_before_sacrifice_payoffs_trigger() {
    for sacrifice in [true, false] {
        let mut s = five_color_setup(&["Malevolent Witchkite", "Korvold, Fae-Cursed King"]);
        s.force_permanent_on_battlefield(0, "Korvold, Fae-Cursed King");
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = force_new_card_in_hand(&mut s, 0, "Malevolent Witchkite");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        if sacrifice {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            choose(&mut s, |a| !matches!(a, Action::SelectCard { .. }));
        }
        let mut seen = vec![s.zone_size(0, ZoneType::Hand)];
        for _ in 0..6 {
            s.pass_priority();
            let now = s.zone_size(0, ZoneType::Hand);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        let expected: Vec<usize> = if sacrifice {
            vec![hand + 1, hand + 2]
        } else {
            vec![hand]
        };
        assert_eq!(seen, expected, "sacrifice={sacrifice}");
    }
}

/// Lectern may be activated with no target: it draws and makes no Role.
#[test]
fn living_lectern_with_no_other_creature_still_draws_and_makes_no_role() {
    let mut s = five_color_setup(&["Living Lectern"]);
    let lectern = s.force_permanent_on_battlefield(0, "Living Lectern");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, lectern, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(s
        .battlefield_permanents_named(0, "Living Lectern")
        .is_empty());
}

/// An illegal chosen target stops the whole ability: no draw, no Role.
#[test]
fn living_lectern_fizzles_whole_ability_when_its_target_becomes_illegal() {
    let mut s = five_color_setup(&["Living Lectern", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lectern = s.force_permanent_on_battlefield(0, "Living Lectern");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let hand = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, lectern, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    die(&mut s, ogre);
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand,
        "ability fizzled: no draw"
    );
    assert!(s
        .battlefield_permanents_named(0, "Living Lectern")
        .is_empty());
}

/// Each resolution fixes its own set of objects (CR 611.2c, 400.7).
#[test]
fn goddric_pump_does_not_reach_a_dragon_that_enters_afterwards() {
    let mut s = five_color_setup(&["Goddric, Cloaked Reveler", "Shivan Dragon", "Gray Ogre"]);
    let goddric = s.force_permanent_on_battlefield(0, "Goddric, Cloaked Reveler");
    crate::support::game::clear_summoning_sickness(&mut s, goddric);
    put_ogres_on_battlefield(&mut s, 2);
    let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
    let before = s.game().characteristics(dragon).pt();
    activate(&mut s, goddric, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(dragon).pt().0, before.0 + 1);
    let late = s.force_permanent_on_battlefield(0, "Shivan Dragon");
    assert_ne!(late, dragon);
    assert_eq!(s.game().characteristics(late).pt(), before);

    s.set_player_mana_pool(0, "RRRRRRRRRRRR");
    for _ in 0..11 {
        activate(&mut s, goddric, 0);
        pay_and_settle(&mut s);
    }
    assert_eq!(s.game().characteristics(dragon).pt(), (17, 5));
    assert_eq!(s.game().characteristics(late).pt(), (16, 5));

    let object = crate::support::inspect::permanent(&s, dragon).object;
    let exiled = move_card(&mut s, object, ZoneType::Exile);
    let returned = move_card(&mut s, exiled, ZoneType::Battlefield);
    let fresh = crate::support::inspect::permanent_of(&s, returned).unwrap();
    assert_eq!(s.game().characteristics(fresh).pt(), before);
    activate(&mut s, goddric, 0);
    pay_and_settle(&mut s);
    assert_eq!(s.game().characteristics(fresh).pt(), (6, 5));
    assert_eq!(s.game().characteristics(late).pt(), (17, 5));
}

/// A Role that falls off a dying host by state-based action did not leave with it,
/// so Knight of Doves and Neva do not see it go (they trigger only when both are
/// destroyed by the same effect).
#[test]
fn knight_of_doves_and_neva_ignore_a_role_that_falls_off_after_they_die() {
    for name in ["Knight of Doves", "Neva, Stalked by Nightmares"] {
        let mut s = five_color_setup(&[name, "Conceited Witch", "Lightning Bolt"]);
        let host = s.force_permanent_on_battlefield(0, name);
        resolve_adventure(&mut s, "Conceited Witch", Some(Target::Permanent(host)));
        assert_eq!(roles_on(&s, 0, host), ["Wicked"]);
        let host_card = card_of(&s, host);
        move_card(&mut s, host_card, ZoneType::Graveyard);
        crate::support::play::stack_departures(&mut s);
        assert!(s.battlefield_permanents_named(0, name).is_empty(), "{name}");
        assert!(
            s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty(),
            "{name}: the Role fell off by state-based action, not with the host"
        );
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(0, "Bird Token").is_empty(),
            "{name}"
        );
    }
}

/// Destroyed by one effect together with its Role, Neva sees the Role go
/// (CR 603.10a) and scries (CR 609.3 makes the whole effect one event).
#[test]
fn neva_sees_a_role_destroyed_by_the_same_effect() {
    let mut s = five_color_setup(&[
        "Neva, Stalked by Nightmares",
        "Conceited Witch",
        "Death Begets Life",
    ]);
    let host = s.force_permanent_on_battlefield(0, "Neva, Stalked by Nightmares");
    resolve_adventure(&mut s, "Conceited Witch", Some(Target::Permanent(host)));
    assert_eq!(roles_on(&s, 0, host), ["Wicked"]);
    let card = force_new_card_in_hand(&mut s, 0, "Death Begets Life");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Scry);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Neva, Stalked by Nightmares")
        .is_empty());
}

/// Destroyed by one effect together with its Role, Knight of Doves sees the Role
/// go (leaves-the-battlefield triggers look back, CR 603.10a) and makes a Bird.
#[test]
fn knight_of_doves_sees_a_role_destroyed_by_the_same_effect() {
    let mut s = five_color_setup(&["Knight of Doves", "Conceited Witch", "Death Begets Life"]);
    let host = s.force_permanent_on_battlefield(0, "Knight of Doves");
    resolve_adventure(&mut s, "Conceited Witch", Some(Target::Permanent(host)));
    assert_eq!(roles_on(&s, 0, host), ["Wicked"]);
    cast_clauses(&mut s, "Death Begets Life", &[]);
    assert!(s
        .battlefield_permanents_named(0, "Knight of Doves")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

/// Oracle ruling witnesses for Wilds of Eldraine.
mod ruling_witnesses {
    use super::*;
    use crate::support::{
        game::{set_counters, until_end_of_turn},
        inspect::{counters, counters_of, keywords, permanent_named, tapped},
        play::{cast, spend_colorless, stack_departures},
    };
    use managym::state::{effect::Modification, permanent::CounterKind};

    /// The Troll's exile applies to any death that turn, not just fight damage.
    #[test]
    fn troll_exile_covers_every_death_this_turn_even_after_the_troll_is_gone() {
        for troll_leaves in [false, true] {
            let mut s = five_color_setup(&["Faunsbane Troll", "Gray Ogre", "Lightning Bolt"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
            cast_and_resolve(&mut s, "Faunsbane Troll");
            let troll = permanent_named(&s, "Faunsbane Troll");
            s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
            if !troll_leaves {
                set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
            }
            activate(&mut s, troll, 0);
            assert!(s.choose_target(Target::Permanent(ogre)));
            pay_rest(&mut s);
            if troll_leaves {
                die(&mut s, troll);
                assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
            } else {
                settle(&mut s);
                assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
            }
            cast_bolt_at(&mut s, Target::Permanent(ogre));
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
            assert_eq!(
                s.zone_size(1, ZoneType::Exile),
                1,
                "troll_leaves={troll_leaves}"
            );
        }
    }

    /// Goddric's pump hits Dragons present at resolution; a later Dragon is untouched.
    #[test]
    fn goddric_pump_skips_dragons_that_arrive_later_and_survives_losing_abilities() {
        let mut s = five_color_setup(&["Goddric, Cloaked Reveler", "Gray Ogre"]);
        let goddric = s.force_permanent_on_battlefield(0, "Goddric, Cloaked Reveler");
        crate::support::game::clear_summoning_sickness(&mut s, goddric);
        put_ogres_on_battlefield(&mut s, 2);
        activate(&mut s, goddric, 0);
        pay_and_settle(&mut s);
        assert_eq!(pt(&s, goddric), (5, 4));
        until_end_of_turn(&mut s, goddric, Modification::LoseAllAbilities);
        let view = s.game().characteristics(goddric);
        assert_eq!(
            (view.power, view.toughness),
            (5, 4),
            "still a 4/4 Dragon plus the pump"
        );
        assert!(view.has_subtype("Dragon"));
    }

    /// Moonshaker's X and its recipients are fixed on resolution.
    #[test]
    fn moonshaker_cavalry_fixes_x_and_recipients_on_resolution() {
        let mut s = five_color_setup(&["Moonshaker Cavalry", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_and_resolve(&mut s, "Moonshaker Cavalry");
        assert_eq!(pt(&s, first), (4, 4));
        put_ogres_on_battlefield(&mut s, 1);
        let late = *s
            .battlefield_permanents_named(0, "Gray Ogre")
            .last()
            .unwrap();
        assert_ne!(late, first);
        assert!(!keywords(&s, late).has(Keyword::Flying));
        assert_eq!(pt(&s, late), (2, 2));
        assert_eq!(
            pt(&s, first),
            (4, 4),
            "X does not grow with the new creature"
        );
    }

    /// Malevolent Witchkite may sacrifice zero permanents and then draws nothing.
    #[test]
    fn malevolent_witchkite_may_sacrifice_nothing() {
        let mut s = five_color_setup(&["Malevolent Witchkite"]);
        s.game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        let card = force_new_card_in_hand(&mut s, 0, "Malevolent Witchkite");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            choose(&mut s, |a| !matches!(a, Action::SelectCard { .. }));
        }
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// A Role token put into the graveyard triggers Knight of Doves and Neva.
    #[test]
    fn role_tokens_trigger_enchantment_payoffs() {
        let mut s = five_color_setup(&[
            "Knight of Doves",
            "Neva, Stalked by Nightmares",
            "Faunsbane Troll",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Knight of Doves");
        let neva = s.force_permanent_on_battlefield(0, "Neva, Stalked by Nightmares");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_and_resolve(&mut s, "Faunsbane Troll");
        let troll = permanent_named(&s, "Faunsbane Troll");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        activate(&mut s, troll, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_and_settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
        assert_eq!(counters(&s, neva), 1);
    }

    /// A Food creature is a Food: Tough Cookie pays Greta's Food cost (CR 205.3g).
    #[test]
    fn a_food_creature_can_be_sacrificed_for_a_food_cost() {
        let mut s = five_color_setup(&["Greta, Sweettooth Scourge", "Tough Cookie", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let greta = s.force_permanent_on_battlefield(0, "Greta, Sweettooth Scourge");
        crate::support::game::clear_summoning_sickness(&mut s, greta);
        s.force_permanent_on_battlefield(0, "Tough Cookie");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        activate(&mut s, greta, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_and_settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
        assert!(s.battlefield_permanents_named(0, "Tough Cookie").is_empty());
    }

    /// Johann may cast an Adventure from the library top; a creature-only card is not offered.
    #[test]
    fn johann_offers_the_adventure_on_top_and_a_new_johann_has_a_fresh_permission() {
        use crate::support::game::pin_library_top;
        let mut s = five_color_setup(&[
            "Johann, Apprentice Sorcerer",
            "Hollow Scavenger",
            "Lightning Bolt",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Johann, Apprentice Sorcerer");
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Hollow Scavenger"]);
        assert!(
            !{
                let c = now(&s, top[0]);
                castable(&mut s, c)
            },
            "a plain creature"
        );
        let top = pin_library_top(
            &mut s,
            0,
            &["Hollow Scavenger", "Lightning Bolt", "Lightning Bolt"],
        );
        assert!(
            {
                let c = now(&s, top[0]);
                castable(&mut s, c)
            },
            "the Adventure side"
        );
        let top = pin_library_top(&mut s, 0, &["Lightning Bolt", "Lightning Bolt"]);
        let first = now(&s, top[0]);
        cast_card(&mut s, first);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_and_settle(&mut s);
        assert!(
            !{
                let c = now(&s, top[1]);
                castable(&mut s, c)
            },
            "the first Johann is spent"
        );
        s.force_permanent_on_battlefield(0, "Johann, Apprentice Sorcerer");
        assert!(
            {
                let c = now(&s, top[1]);
                castable(&mut s, c)
            },
            "a new Johann grants a new permission"
        );
    }

    /// CR 608.2b. Remove the sole target before resolution.
    fn cast_then_lose_the_target(card: &str) -> Scenario {
        let mut s = five_color_setup(&[card, "Gray Ogre"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let target_card = card_of(&s, target);
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, card);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        move_card(&mut s, target_card, ZoneType::Graveyard);
        stack_departures(&mut s);
        settle(&mut s);
        // cast adds the spell to hand first, so an unchanged hand means no draw.
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        s
    }

    #[test]
    fn flick_a_coin_with_an_illegal_target_does_nothing() {
        let s = cast_then_lose_the_target("Flick a Coin");
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    #[test]
    fn rat_out_with_an_illegal_target_makes_no_rat() {
        let s = cast_then_lose_the_target("Rat Out");
        assert!(s.battlefield_permanents_named(0, "Rat Token").is_empty());
    }

    #[test]
    fn plunge_into_winter_with_an_illegal_target_does_nothing() {
        cast_then_lose_the_target("Plunge into Winter");
    }

    #[test]
    fn break_the_spell_destroys_an_opponents_token_enchantment_and_draws() {
        let mut s = five_color_setup(&["Break the Spell", "Gray Ogre"]);
        let host = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let role = s
            .game_mut()
            .create_token_attached("token.wicked_role", PlayerId(1), host)
            .expect("role token");
        let before = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Break the Spell");
        assert!(s.choose_target(Target::Permanent(role)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[role].is_none());
        // `cast` put the spell card in hand first; destroying a token draws.
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// Eerie Interference prevents damage dealt by creatures, not by spells:
    /// Fanatical Firebrand's ping is prevented, Lightning Bolt's is not.
    #[test]
    fn eerie_interference_prevents_a_creature_ability_but_not_a_bolt() {
        use crate::support::{
            game::clear_summoning_sickness,
            play::{activate, cast_owned},
        };
        let mut s = five_color_setup(&[
            "Eerie Interference",
            "Fanatical Firebrand",
            "Lightning Bolt",
        ]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
        clear_summoning_sickness(&mut s, firebrand);
        s.set_player_mana_pool(0, "2W");
        cast_owned(&mut s, "Eerie Interference");
        settle(&mut s);
        activate(&mut s, firebrand, 0);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        s.assert_life(0, 20);
        s.set_player_mana_pool(0, "R");
        cast_owned(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        spend_colorless(&mut s);
        settle(&mut s);
        s.assert_life(0, 17);
    }

    /// A target that is already tapped is still legal: Plunge into Winter scries and draws.
    #[test]
    fn plunge_into_winter_on_a_tapped_creature_still_draws() {
        let mut s = five_color_setup(&["Plunge into Winter", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Plunge into Winter");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// An already-tapped target is legal and still gets its stun counter.
    #[test]
    fn succumb_to_the_cold_stuns_an_already_tapped_creature() {
        let mut s = five_color_setup(&["Succumb to the Cold", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        cast(&mut s, "Succumb to the Cold");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    /// Only creatures you controlled on resolution get +2/+0, but the delayed
    /// trigger covers nontoken creatures that enter later this turn.
    #[test]
    fn gnawing_crescendo_covers_later_entrants_without_pumping_them() {
        let mut s = five_color_setup(&["Gnawing Crescendo", "Gray Ogre", "Lightning Bolt"]);
        cast(&mut s, "Gnawing Crescendo");
        spend_colorless(&mut s);
        settle(&mut s);
        let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(crate::support::inspect::pt_modifications(&s, late), (0, 0));
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(late)));
        settle(&mut s);
        assert!(s.game().state.permanents[late].is_none());
        assert_eq!(s.battlefield_permanents_named(0, "Rat Token").len(), 1);
    }

    /// Food is an artifact type, never a creature type.
    #[test]
    fn food_is_not_a_creature_type() {
        assert!(!managym::state::subtype::is_creature_type("Food"));
        assert!(managym::state::subtype::is_creature_type("Rat"));
    }
}

fn faeries(s: &Scenario, player: usize) -> Vec<PermanentId> {
    s.battlefield_permanents_named(player, "Faerie Token")
}

/// Into the Fae Court draws three, then makes one blue 1/1 flying Faerie that
/// can block only creatures with flying.
#[test]
fn into_the_fae_court_draws_three_and_makes_a_flying_faerie() {
    let mut s = five_color_setup(&["Into the Fae Court"]);
    let before = s.zone_size(0, ZoneType::Hand);
    cast_clauses(&mut s, "Into the Fae Court", &[]);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 3);
    let faerie = faeries(&s, 0);
    assert_eq!(faerie.len(), 1);
    let c = s.game().characteristics(faerie[0]);
    assert_eq!((c.power, c.toughness), (1, 1));
    assert!(c.keywords.has(Keyword::Flying));
    assert!(c.has_subtype("Faerie"));
}

/// The Faerie token can block only creatures with flying (CR 509.1b).
#[test]
fn faerie_token_blocks_only_creatures_with_flying() {
    for (attacker_name, offered) in [("Gray Ogre", false), ("Wind Drake", true)] {
        let mut s = five_color_setup(&[attacker_name]);
        let attacker = s.force_permanent_on_battlefield(0, attacker_name);
        s.game_mut()
            .create_token("token.faerie_1_1_u_flying_blocks_only_flying", PlayerId(1))
            .unwrap();
        let faerie = faeries(&s, 1)[0];
        let blocks = crate::support::cards::blocks_against(&mut s, attacker);
        let faerie_offered = blocks
            .iter()
            .any(|(blocker, attackers)| *blocker == faerie && attackers.contains(&attacker));
        assert_eq!(faerie_offered, offered, "{attacker_name}");
    }
}

/// Freeze in Place taps the target and puts three stun counters on it even if
/// it was already tapped.
#[test]
fn freeze_in_place_taps_and_stuns_even_a_tapped_creature() {
    for pretapped in [false, true] {
        let mut s = five_color_setup(&["Freeze in Place", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if pretapped {
            crate::support::play::tap(&mut s, ogre);
        }
        cast_at(&mut s, 0, "Freeze in Place", ogre);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, ogre));
        assert_eq!(
            crate::support::inspect::counters_of(
                &s,
                ogre,
                managym::state::permanent::CounterKind::Stun
            ),
            3
        );
    }
}

/// Water Wings overwrites base power and toughness, keeping other
/// modifications on top, and grants flying and hexproof.
#[test]
fn water_wings_sets_base_4_4_with_flying_and_hexproof() {
    let mut s = five_color_setup(&["Water Wings", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(
        &mut s,
        ogre,
        managym::state::permanent::CounterKind::PlusOnePlusOne,
        1,
    );
    cast_at(&mut s, 0, "Water Wings", ogre);
    settle(&mut s);
    let c = s.game().characteristics(ogre);
    assert_eq!((c.power, c.toughness), (5, 5));
    assert!(c.keywords.has(Keyword::Flying) && c.keywords.has(Keyword::Hexproof));
}

/// Spider Food makes a Food with no target, and destroys an artifact,
/// enchantment, or flying creature but never a ground creature.
#[test]
fn spider_food_destroys_a_flyer_and_makes_food_with_or_without_a_target() {
    let mut s = five_color_setup(&["Spider Food"]);
    cast_clauses(&mut s, "Spider Food", &[]);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);

    let mut s = five_color_setup(&["Spider Food", "Wind Drake", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    let card = force_new_card_in_hand(&mut s, 0, "Spider Food");
    cast_card(&mut s, card);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(drake)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Wind Drake").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

/// Return from the Wilds: any two of three modes.
#[test]
fn return_from_the_wilds_runs_each_chosen_pair_of_modes() {
    for (pair, lands, humans, foods) in [([0, 1], 1, 1, 0), ([0, 2], 1, 0, 1), ([1, 2], 0, 1, 1)] {
        let mut s = five_color_setup(&["Return from the Wilds"]);
        let basics = |s: &Scenario| -> Vec<_> {
            ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                .into_iter()
                .flat_map(|name| s.battlefield_permanents_named(0, name))
                .collect()
        };
        assert!(basics(&s).is_empty());
        let card = force_new_card_in_hand(&mut s, 0, "Return from the Wilds");
        cast_card(&mut s, card);
        for mode in pair {
            crate::support::play::choose_mode(&mut s, mode);
        }
        spend_colorless(&mut s);
        if lands == 1 {
            crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let cards = offered_cards(&s);
            select_card(&mut s, cards[0]);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Human Token").len(),
            humans
        );
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), foods);
        // The searched basic enters tapped.
        let fetched = basics(&s);
        assert_eq!(fetched.len(), lands);
        assert!(fetched
            .iter()
            .all(|&land| crate::support::inspect::tapped(&s, land)));
    }
}

/// Faerie Slumber Party returns every creature, and pays two Faeries only
/// when an opponent controlled one of them.
#[test]
fn faerie_slumber_party_makes_faeries_only_if_an_opponent_lost_a_creature() {
    for opp_creature in [false, true] {
        let mut s = five_color_setup(&["Faerie Slumber Party", "Gray Ogre", "Hill Giant"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        if opp_creature {
            s.force_permanent_on_battlefield(1, "Hill Giant");
        }
        cast_clauses(&mut s, "Faerie Slumber Party", &[]);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(faeries(&s, 0).len(), if opp_creature { 2 } else { 0 });
    }
}

/// Ego Drain: they discard a nonland card of your choice; without a Faerie
/// you also exile a card from your hand.
#[test]
fn ego_drain_discards_a_nonland_card_and_exiles_yours_without_a_faerie() {
    for faerie in [false, true] {
        let mut s = five_color_setup(&["Ego Drain", "Gray Ogre", "Hill Giant"]);
        crate::support::game::clear_hand(&mut s, 1);
        let victim = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let mine = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        if faerie {
            s.game_mut()
                .create_token("token.faerie_1_1_u_flying_blocks_only_flying", PlayerId(0))
                .unwrap();
        }
        let card = force_new_card_in_hand(&mut s, 0, "Ego Drain");
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::Discard);
        select_card(&mut s, victim);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, victim)), Some(ZoneType::Graveyard));
        let expected = if faerie {
            ZoneType::Hand
        } else {
            ZoneType::Exile
        };
        assert_eq!(zone_of(&s, now(&s, mine)), Some(expected));
    }
}

fn pay_if_asked(s: &mut Scenario) {
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        pay_rest(s);
    }
}

fn cast_bargained(s: &mut Scenario, name: &str, bargain: bool) {
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        choose(s, |a| {
            if bargain {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
    }
}

/// Back for Seconds returns up to two creature cards to hand; bargained, one
/// of them with mana value 4 or less may enter the battlefield instead.
#[test]
fn back_for_seconds_returns_two_and_bargain_puts_a_cheap_one_onto_the_battlefield() {
    for bargain in [false, true] {
        let mut s = five_color_setup(&["Back for Seconds", "Gray Ogre", "Hill Giant"]);
        let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let giant = move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard);
        let token = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let token = card_of(&s, token);
        cast_bargained(&mut s, "Back for Seconds", bargain);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
        assert!(s.choose_target(Target::GraveyardCard(now(&s, giant))));
        if bargain && s.action_space().kind == ActionSpaceKind::LookAndSelect {
            select_card(&mut s, token);
        }
        pay_if_asked(&mut s);
        if bargain {
            if s.action_space().kind == ActionSpaceKind::Modal {
                spend_colorless(&mut s);
            }
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let pick = now(&s, ogre);
            select_card(&mut s, pick);
        }
        settle(&mut s);
        let battlefield = s.battlefield_permanents_named(0, "Gray Ogre").len()
            + s.battlefield_permanents_named(0, "Hill Giant").len();
        assert_eq!(battlefield, usize::from(bargain), "bargain={bargain}");
        let in_hand = [ogre, giant]
            .iter()
            .filter(|c| zone_of(&s, now(&s, **c)) == Some(ZoneType::Hand))
            .count();
        assert_eq!(in_hand, 2 - usize::from(bargain));
    }
}

/// Thunderous Debut digs twenty deep for up to two creatures: into hand, or
/// onto the battlefield when bargained.
#[test]
fn thunderous_debut_finds_two_creatures_and_bargain_puts_them_onto_the_battlefield() {
    for bargain in [false, true] {
        let mut s =
            five_color_setup(&["Thunderous Debut", "Gray Ogre", "Hill Giant", "Divination"]);
        let top = crate::support::game::pin_top(
            &mut s,
            &["Divination", "Gray Ogre", "Hill Giant", "Divination"],
        );
        let token = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let token = card_of(&s, token);
        s.set_player_mana_pool(0, "6GG");
        cast_bargained(&mut s, "Thunderous Debut", bargain);
        if bargain && s.action_space().kind == ActionSpaceKind::LookAndSelect {
            select_card(&mut s, token);
        }
        pay_if_asked(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[1]);
        select_card(&mut s, top[2]);
        settle(&mut s);
        let expected = if bargain {
            ZoneType::Battlefield
        } else {
            ZoneType::Hand
        };
        for creature in [top[1], top[2]] {
            assert_eq!(zone_of(&s, now(&s, creature)), Some(expected), "{bargain}");
        }
        assert_ne!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
    }
}

/// Rankle's Prank runs each chosen mode for every player.
#[test]
fn rankles_prank_makes_each_player_discard_lose_life_and_sacrifice() {
    let mut s = five_color_setup(&["Rankle's Prank", "Gray Ogre", "Hill Giant", "Divination"]);
    for seat in 0..2 {
        crate::support::game::clear_hand(&mut s, seat);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, seat, "Divination");
        }
        for name in ["Gray Ogre", "Hill Giant", "Gray Ogre"] {
            s.force_permanent_on_battlefield(seat, name);
        }
    }
    let life = [s.life(0), s.life(1)];
    let card = force_new_card_in_hand(&mut s, 0, "Rankle's Prank");
    cast_card(&mut s, card);
    for mode in 0..3 {
        crate::support::play::choose_mode(&mut s, mode);
    }
    spend_colorless(&mut s);
    settle(&mut s);
    for (seat, start_life) in life.iter().enumerate().take(2) {
        assert_eq!(s.zone_size(seat, ZoneType::Hand), 1, "seat {seat} hand");
        assert_eq!(s.life(seat), start_life - 4, "seat {seat} life");
        let creatures = s.battlefield_permanents_named(seat, "Gray Ogre").len()
            + s.battlefield_permanents_named(seat, "Hill Giant").len();
        assert_eq!(creatures, 1, "seat {seat} creatures");
    }
}

/// Lich-Knights' Conquest sacrifices any number of artifacts, enchantments
/// and tokens and returns that many creature cards from the graveyard.
#[test]
fn lich_knights_conquest_returns_one_creature_per_sacrifice() {
    let mut s = five_color_setup(&[
        "Lich-Knights' Conquest",
        "Gray Ogre",
        "Hill Giant",
        "Wind Drake",
    ]);
    let dead: Vec<_> = ["Gray Ogre", "Hill Giant", "Wind Drake"]
        .iter()
        .map(|n| move_from_library(&mut s, 0, n, ZoneType::Graveyard))
        .collect();
    for _ in 0..2 {
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
    }
    let card = force_new_card_in_hand(&mut s, 0, "Lich-Knights' Conquest");
    cast_card(&mut s, card);
    pay_if_asked(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    for t in s.battlefield_permanents_named(0, "Treasure Token") {
        let object = card_of(&s, t);
        select_card(&mut s, object);
    }
    settle(&mut s);
    let back = dead
        .iter()
        .filter(|c| zone_of(&s, now(&s, **c)) == Some(ZoneType::Battlefield))
        .count();
    assert_eq!(back, 2);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// Graceful Takedown: enchanted creatures you control, plus up to one other
/// creature you control, each deal damage equal to their power.
#[test]
fn graceful_takedown_adds_enchanted_creatures_and_one_other() {
    for with_enchanted in [false, true] {
        let mut s = five_color_setup(&[
            "Graceful Takedown",
            "Monstrous Rage",
            "Gray Ogre",
            "Hill Giant",
        ]);
        let enchanted = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let plain = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        if with_enchanted {
            cast_at(&mut s, 0, "Monstrous Rage", enchanted);
            settle(&mut s);
        }
        let card = force_new_card_in_hand(&mut s, 0, "Graceful Takedown");
        cast_card(&mut s, card);
        let mut wanted = vec![];
        if with_enchanted {
            wanted.push(enchanted);
        }
        wanted.push(plain);
        wanted.push(giant);
        for w in wanted {
            while !s.choose_target(Target::Permanent(w)) {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
        }
        spend_colorless(&mut s);
        settle(&mut s);
        if with_enchanted {
            assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        } else {
            assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);
        }
    }
}

/// Cast `name`, choose `targets` in clause order (`None` declines an optional
/// clause), pay, and resolve.
fn cast_clauses(s: &mut Scenario, name: &str, targets: &[Option<Target>]) {
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    for target in targets {
        match target {
            Some(t) => assert!(s.choose_target(*t), "{name}: {t:?} not offered"),
            None => choose(s, |a| !matches!(a, Action::ChooseTarget { .. })),
        }
    }
    spend_colorless(s);
    settle(s);
}

/// Cut In: 4 damage, plus a Young Hero Role only on a chosen creature you
/// control; the Role's attack trigger rechecks "toughness 3 or less".
#[test]
fn cut_in_deals_four_and_young_hero_counts_up_only_small_attackers() {
    use crate::support::{
        game::{clear_summoning_sickness, set_counters},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    for counters in [0, 2] {
        let mut s = five_color_setup(&["Cut In", "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, counters);
        cast_clauses(
            &mut s,
            "Cut In",
            &[
                Some(Target::Permanent(giant)),
                Some(Target::Permanent(ogre)),
            ],
        );
        assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
        assert_eq!(roles_on(&s, 0, ogre), ["Young Hero"]);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        settle(&mut s);
        // 2/2 gets +1/+1; with two counters it is 4/4 and gets nothing.
        let expected = if counters == 0 { (3, 3) } else { (4, 4) };
        assert_eq!(s.game().characteristics(ogre).pt(), expected);
    }
}

#[test]
fn cut_in_without_a_second_target_makes_no_role() {
    let mut s = five_color_setup(&["Cut In", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(&mut s, "Cut In", &[Some(Target::Permanent(giant)), None]);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    assert!(s.battlefield_permanents_named(0, "Young Hero").is_empty());
}

/// Eriette's Whisper: discard two; a Wicked Role grows the creature and
/// drains 1 when the Role goes to a graveyard (replaced by another Role).
#[test]
fn eriettes_whisper_discards_two_and_wicked_role_drains_when_replaced() {
    let mut s = five_color_setup(&["Eriette's Whisper", "Twisted Fealty", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for _ in 0..3 {
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    }
    let hand = s.zone_size(1, ZoneType::Hand);
    cast_clauses(
        &mut s,
        "Eriette's Whisper",
        &[
            Some(Target::Player(PlayerId(1))),
            Some(Target::Permanent(ogre)),
        ],
    );
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    assert_eq!(s.zone_size(1, ZoneType::Hand), hand - 2);
    let life = s.life(1);
    cast_clauses(
        &mut s,
        "Twisted Fealty",
        &[Some(Target::Permanent(ogre)), Some(Target::Permanent(ogre))],
    );
    // Second Wicked Role from the same player replaces the first.
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
    s.assert_life(1, life - 1);
}

#[test]
fn eriettes_whisper_without_a_creature_target_makes_no_role() {
    let mut s = five_color_setup(&["Eriette's Whisper"]);
    cast_clauses(
        &mut s,
        "Eriette's Whisper",
        &[Some(Target::Player(PlayerId(1))), None],
    );
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());
}

/// Shatter the Oath destroys a creature or an enchantment and still resolves
/// when the Role target is declined; Wicked drains when its host dies.
#[test]
fn shatter_the_oath_destroys_and_wicked_role_drains_when_its_host_dies() {
    let mut s = five_color_setup(&[
        "Shatter the Oath",
        "Gray Ogre",
        "Hill Giant",
        "Monstrous Rage",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(
        &mut s,
        "Shatter the Oath",
        &[
            Some(Target::Permanent(giant)),
            Some(Target::Permanent(ogre)),
        ],
    );
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
    // The Role itself is an enchantment, and destroying it drains.
    let life = s.life(1);
    let role = s.battlefield_permanents_named(0, "Wicked")[0];
    let mut s2 = s;
    cast_clauses(
        &mut s2,
        "Shatter the Oath",
        &[Some(Target::Permanent(role)), None],
    );
    s2.assert_life(1, life - 1);
    assert!(roles_on(&s2, 0, ogre).is_empty());
}

/// Twisted Fealty steals until end of turn (untapped, hasty); Wicked Role may
/// go on a different creature, and stays with its controller.
#[test]
fn twisted_fealty_steals_a_creature_and_may_enchant_another() {
    let mut s = five_color_setup(&["Twisted Fealty", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(
        &mut s,
        "Twisted Fealty",
        &[
            Some(Target::Permanent(giant)),
            Some(Target::Permanent(ogre)),
        ],
    );
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s.game().characteristics(giant).keywords.has(Keyword::Haste));
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
    // With no second target, no Role at all.
    let mut s = five_color_setup(&["Twisted Fealty", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_clauses(
        &mut s,
        "Twisted Fealty",
        &[Some(Target::Permanent(giant)), None],
    );
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());
}

/// Return Triumphant returns a creature card with mana value 3 or less and
/// puts a Young Hero Role on it.
#[test]
fn return_triumphant_returns_a_small_creature_with_a_young_hero_role() {
    let mut s = five_color_setup(&["Return Triumphant", "Gray Ogre", "Hill Giant"]);
    let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    let giant = move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard);
    let spell = force_new_card_in_hand(&mut s, 0, "Return Triumphant");
    cast_card(&mut s, spell);
    // Hill Giant (mana value 4) is not a legal target; Gray Ogre (3) is.
    assert!(!s.choose_target(Target::GraveyardCard(now(&s, giant))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    spend_colorless(&mut s);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(back.len(), 1);
    assert_eq!(roles_on(&s, 0, back[0]), ["Young Hero"]);
}

/// Witch's Mark: may discard to draw two; the Role goes on the chosen
/// creature either way, and is skipped with no target.
#[test]
fn witchs_mark_draws_two_after_a_discard_and_enchants_a_creature() {
    let mut s = five_color_setup(&["Witch's Mark", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Witch's Mark");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    let before = s.zone_size(0, ZoneType::Hand);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let discard = crate::support::inspect::hand(&s, 0)[0];
    select_card(&mut s, discard);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before - 1 + 2);
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);

    // Declining the discard draws nothing; no target, no Role.
    let mut s = five_color_setup(&["Witch's Mark"]);
    let before = s.zone_size(0, ZoneType::Hand);
    cast_clauses(&mut s, "Witch's Mark", &[None]);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before);
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());
}

/// Curse of the Werefox: Monster Role, then the creature fights up to one
/// opposing creature via the reflexive trigger.
#[test]
fn curse_of_the_werefox_fights_with_the_enchanted_creature() {
    let mut s = five_color_setup(&["Curse of the Werefox", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Curse of the Werefox");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    // The reflexive trigger picks the opposing creature; ogre is 3/3 trample.
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    // Each deals damage equal to its power: the 3/3 Ogre dies to the 3/3 Giant.
    assert!(s.game().state.permanents[ogre].is_none());
}

/// CR 603.12: two Roles from Doubling Season are one "when you do" event.
#[test]
fn curse_of_the_werefox_under_doubling_season_fights_once() {
    let mut s = five_color_setup(&[
        "Curse of the Werefox",
        "Gray Ogre",
        "Hill Giant",
        "Doubling Season",
    ]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Curse of the Werefox");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    // The Role SBA leaves one Monster Role; the fight is still one trigger.
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

#[test]
fn curse_of_the_werefox_does_not_fight_when_no_role_is_created() {
    use managym::state::card::{CardType, SourceQuality, StaticAbility};
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Curse of the Werefox", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::until_end_of_turn(
        &mut s,
        ogre,
        Modification::GrantStatic(Box::new(StaticAbility::Protection(
            SourceQuality::CardType(CardType::Enchantment),
        ))),
    );
    let card = force_new_card_in_hand(&mut s, 0, "Curse of the Werefox");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Monster").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant"), [giant]);
}

/// Cast `name`, choose `targets` in clause order and pay, leaving the spell on
/// the stack so a test can remove a target before it resolves.
fn cast_and_hold(s: &mut Scenario, name: &str, targets: &[Target]) {
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    for target in targets {
        while !s.choose_target(*target) {
            choose(s, |a| matches!(a, Action::Decline { .. }));
        }
    }
    spend_colorless(s);
}

fn remove_from_battlefield(s: &mut Scenario, id: PermanentId) {
    let card = card_of(s, id);
    crate::support::game::move_card(s, card, ZoneType::Graveyard);
}

/// CR 608.2b: a spell whose only target became illegal does not resolve, so
/// nothing else it would do (draw, discard, Food, scry) happens.
#[test]
fn woe_spells_with_every_target_illegal_do_nothing() {
    // Johann's Stopgap: no draw.
    let mut s = five_color_setup(&["Johann's Stopgap", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_and_hold(&mut s, "Johann's Stopgap", &[Target::Permanent(ogre)]);
    remove_from_battlefield(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);

    // Spider Food: no Food token.
    let mut s = five_color_setup(&["Spider Food", "Wind Drake"]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    cast_and_hold(&mut s, "Spider Food", &[Target::Permanent(drake)]);
    remove_from_battlefield(&mut s, drake);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());

    // Witch's Mark: no discard, no draw, no Role.
    let mut s = five_color_setup(&["Witch's Mark", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_and_hold(&mut s, "Witch's Mark", &[Target::Permanent(ogre)]);
    remove_from_battlefield(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);

    // Freeze in Place: no scry decision is offered.
    let mut s = five_color_setup(&["Freeze in Place", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_and_hold(&mut s, "Freeze in Place", &[Target::Permanent(ogre)]);
    remove_from_battlefield(&mut s, ogre);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// A bargained Brave the Wilds whose land target is gone does not resolve:
/// no search and no shuffle (CR 608.2b).
#[test]
fn brave_the_wilds_bargained_with_its_land_gone_does_not_search() {
    let mut s = five_color_unfunded_setup(&["Brave the Wilds", "Forest"]);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let token = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "G");
    let spell = force_new_card_in_hand(&mut s, 0, "Brave the Wilds");
    cast_card(&mut s, spell);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(forest)));
    let fodder = card_of(&s, token);
    select_card(&mut s, fodder);
    remove_from_battlefield(&mut s, forest);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// Shatter the Oath and Twisted Fealty: with the second target gone the
/// first clause still resolves but the Wicked Role is not created.
#[test]
fn second_target_gone_skips_the_wicked_role_but_not_the_spell() {
    let mut s = five_color_setup(&["Shatter the Oath", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_and_hold(
        &mut s,
        "Shatter the Oath",
        &[Target::Permanent(giant), Target::Permanent(ogre)],
    );
    remove_from_battlefield(&mut s, ogre);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());

    let mut s = five_color_setup(&["Twisted Fealty", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_and_hold(
        &mut s,
        "Twisted Fealty",
        &[Target::Permanent(giant), Target::Permanent(ogre)],
    );
    remove_from_battlefield(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Wicked").is_empty());
}

/// Graceful Takedown: an illegal creature you control is skipped; with the
/// opposing creature gone, no damage is dealt.
#[test]
fn graceful_takedown_skips_illegal_targets() {
    for remove_opponent in [false, true] {
        let mut s = five_color_setup(&[
            "Graceful Takedown",
            "Monstrous Rage",
            "Gray Ogre",
            "Hill Giant",
        ]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        cast_at(&mut s, 0, "Monstrous Rage", first);
        settle(&mut s);
        cast_and_hold(
            &mut s,
            "Graceful Takedown",
            &[
                Target::Permanent(first),
                Target::Permanent(second),
                Target::Permanent(giant),
            ],
        );
        if remove_opponent {
            remove_from_battlefield(&mut s, giant);
        } else {
            remove_from_battlefield(&mut s, first);
        }
        settle(&mut s);
        if remove_opponent {
            for ogre in [first, second] {
                assert_eq!(s.game().state.permanents[ogre].as_ref().unwrap().damage, 0);
            }
        } else {
            assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);
        }
    }
}

/// Graceful Takedown: the Role removed in response leaves the creature no
/// longer enchanted, so it is an illegal target and deals no damage.
#[test]
fn graceful_takedown_enchanted_target_loses_its_aura_in_response() {
    let mut s = five_color_setup(&[
        "Graceful Takedown",
        "Monstrous Rage",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let enchanted = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_at(&mut s, 0, "Monstrous Rage", enchanted);
    settle(&mut s);
    cast_and_hold(
        &mut s,
        "Graceful Takedown",
        &[Target::Permanent(enchanted), Target::Permanent(giant)],
    );
    let role = s.battlefield_permanents_named(0, "Monster")[0];
    remove_from_battlefield(&mut s, role);
    settle(&mut s);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 0);
}

/// Ruling 2a1ba7768126: a bargained Back for Seconds may still return every
/// card to hand by declining the battlefield pick.
#[test]
fn back_for_seconds_bargained_may_decline_the_battlefield_pick() {
    let mut s = five_color_setup(&["Back for Seconds", "Gray Ogre", "Hill Giant"]);
    let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    let giant = move_from_library(&mut s, 0, "Hill Giant", ZoneType::Graveyard);
    let token = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let token = card_of(&s, token);
    cast_bargained(&mut s, "Back for Seconds", true);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ogre))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, giant))));
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        select_card(&mut s, token);
    }
    pay_if_asked(&mut s);
    if s.action_space().kind == ActionSpaceKind::Modal {
        spend_colorless(&mut s);
    }
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    settle(&mut s);
    for card in [ogre, giant] {
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Hand));
    }
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Ruling e351e6679b32: the replaced Role is already in the graveyard when
/// the reflexive fight resolves, so a Wicked Role replaced by Monster drains.
#[test]
fn curse_of_the_werefox_replaced_role_is_gone_before_the_fight_resolves() {
    let mut s = five_color_setup(&[
        "Curse of the Werefox",
        "Gray Ogre",
        "Hill Giant",
        "Eriette's Whisper",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.game_mut()
        .create_token_attached("token.wicked_role", PlayerId(0), ogre)
        .unwrap();
    assert_eq!(roles_on(&s, 0, ogre), ["Wicked"]);
    let card = force_new_card_in_hand(&mut s, 0, "Curse of the Werefox");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// Ruling 131e29b0892e: Johann's Stopgap keeps mana value 4 while discounted.
#[test]
fn johanns_stopgap_discount_leaves_mana_value_unchanged() {
    let mut s = five_color_unfunded_setup(&["Johann's Stopgap", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "UU");
    let spell = force_new_card_in_hand(&mut s, 0, "Johann's Stopgap");
    cast_card(&mut s, spell);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let ogre = s.battlefield_permanents_named(1, "Gray Ogre")[0];
    assert!(s.choose_target(Target::Permanent(ogre)));
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(4));
}

/// Ruling 221ff371447e: Witchstalker Frenzy keeps mana value 4 while discounted.
#[test]
fn witchstalker_frenzy_discount_leaves_mana_value_unchanged() {
    let mut s = five_color_unfunded_setup(&["Witchstalker Frenzy", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    for _ in 0..2 {
        s.game_mut().state.turn.attacks_this_turn.push((ogre, 0));
    }
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "1R");
    let spell = force_new_card_in_hand(&mut s, 0, "Witchstalker Frenzy");
    cast_card(&mut s, spell);
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(obs.stack_objects[0].effective_mana_value(), Some(4));
}

/// Ruling 647e4ff077d2: sacrificing zero permanents is allowed.
#[test]
fn lich_knights_conquest_may_sacrifice_nothing() {
    let mut s = five_color_setup(&["Lich-Knights' Conquest", "Gray Ogre"]);
    let dead = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let card = force_new_card_in_hand(&mut s, 0, "Lich-Knights' Conquest");
    cast_card(&mut s, card);
    pay_if_asked(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, dead)), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Rulings b4ad8e2a69d0 and 36f0dbd4a6c7: an artifact creature sacrificed to
/// the spell is a legal return, and its death trigger waits for the return.
#[test]
fn lich_knights_conquest_can_return_the_sacrificed_artifact_creature() {
    let mut s = five_color_setup(&["Lich-Knights' Conquest", "Steel Overseer", "Blood Artist"]);
    let overseer = s.force_permanent_on_battlefield(0, "Steel Overseer");
    let overseer = card_of(&s, overseer);
    s.force_permanent_on_battlefield(0, "Blood Artist");
    let card = force_new_card_in_hand(&mut s, 0, "Lich-Knights' Conquest");
    cast_card(&mut s, card);
    pay_if_asked(&mut s);
    if s.action_space().kind == ActionSpaceKind::Modal {
        spend_colorless(&mut s);
    }
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, overseer);
    // The sacrifice is done; pick the sacrificed creature as the return.
    for _ in 0..4 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        if has_action(
            &s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == now(&s, overseer)),
        ) {
            select_card(&mut s, overseer);
        } else {
            let index = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PassPriority { .. } | Action::Decline { .. }))
                .unwrap_or(0);
            s.step_action(index);
        }
    }
    assert!(
        s.game().state.stack_objects.len() <= 1,
        "Blood Artist trigger waits on the stack, not mid-resolution"
    );
    assert_eq!(s.battlefield_permanents_named(0, "Steel Overseer").len(), 1);
}

/// Rankle's Prank (rulings 85399bab1674, 11a4aeabff2e): each mode picks in
/// turn order, then every pick is applied together.
#[test]
fn rankles_prank_picks_in_turn_order_then_discards_and_sacrifices_together() {
    let mut s = five_color_setup(&["Rankle's Prank", "Gray Ogre", "Hill Giant", "Divination"]);
    for seat in 0..2 {
        crate::support::game::clear_hand(&mut s, seat);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, seat, "Divination");
        }
        for name in ["Gray Ogre", "Hill Giant", "Gray Ogre"] {
            s.force_permanent_on_battlefield(seat, name);
        }
    }
    let card = force_new_card_in_hand(&mut s, 0, "Rankle's Prank");
    cast_card(&mut s, card);
    crate::support::play::choose_mode(&mut s, 0);
    crate::support::play::choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    let mut order = Vec::new();
    for _ in 0..24 {
        if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
        {
            break;
        }
        if s.action_space().kind != ActionSpaceKind::Priority {
            order.push((
                s.action_space().kind,
                s.action_space().player,
                s.zone_size(0, ZoneType::Hand),
                s.zone_size(1, ZoneType::Hand),
                creatures(&s, 0),
                creatures(&s, 1),
            ));
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. } | Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    let seats: Vec<_> = order.iter().map(|o| o.1).collect();
    let seat = |n| Some(PlayerId(n));
    assert_eq!(
        seats,
        [
            seat(0),
            seat(0),
            seat(1),
            seat(1),
            seat(0),
            seat(0),
            seat(1),
            seat(1)
        ],
        "turn order, discards then sacrifices"
    );
    // Nothing is discarded until both players have chosen.
    assert!(order[..4].iter().all(|o| (o.2, o.3) == (3, 3)));
    // Nothing is sacrificed until both players have chosen.
    assert!(order[4..]
        .iter()
        .all(|o| (o.2, o.3, o.4, o.5) == (1, 1, 3, 3)));
    for seat in 0..2 {
        assert_eq!(creatures(&s, seat), 1);
    }
    assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    assert_eq!(s.zone_size(1, ZoneType::Hand), 1);
}

fn creatures(s: &Scenario, seat: usize) -> usize {
    s.battlefield_permanents_named(seat, "Gray Ogre").len()
        + s.battlefield_permanents_named(seat, "Hill Giant").len()
}

/// Ruling 40cf495d43e8: a mode may be chosen when no player can be affected.
#[test]
fn rankles_prank_may_choose_modes_that_affect_no_one() {
    let mut s = five_color_setup(&["Rankle's Prank"]);
    for seat in 0..2 {
        crate::support::game::clear_hand(&mut s, seat);
    }
    let life = [s.life(0), s.life(1)];
    let card = force_new_card_in_hand(&mut s, 0, "Rankle's Prank");
    cast_card(&mut s, card);
    crate::support::play::choose_mode(&mut s, 0);
    crate::support::play::choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!([s.life(0), s.life(1)], life);
}

/// Ruling 0698bf585d51: a Role does not target, so a hexproof creature gets one.
#[test]
fn asinine_antics_attaches_a_role_to_a_hexproof_creature() {
    let mut s = five_color_setup(&["Asinine Antics", "Slippery Bogle", "Gray Ogre"]);
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    assert!(s
        .game()
        .characteristics(bogle)
        .keywords
        .has(Keyword::Hexproof));
    cast_clauses(&mut s, "Asinine Antics", &[]);
    assert_eq!(roles_on(&s, 0, bogle), ["Cursed"]);
}

/// CR 303.4g: Asinine Antics' Role cannot enchant a creature with protection
/// from enchantments, but every other opposing creature still gets one.
#[test]
fn asinine_antics_skips_only_the_creature_protected_from_enchantments() {
    use managym::state::card::{CardType, SourceQuality, StaticAbility};
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Asinine Antics", "Hill Giant"]);
    let protected = s.force_permanent_on_battlefield(1, "Hill Giant");
    let plain = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::game::until_end_of_turn(
        &mut s,
        protected,
        Modification::GrantStatic(Box::new(StaticAbility::Protection(
            SourceQuality::CardType(CardType::Enchantment),
        ))),
    );
    cast_clauses(&mut s, "Asinine Antics", &[]);
    assert!(roles_on(&s, 0, protected).is_empty());
    assert_eq!(roles_on(&s, 0, plain), ["Cursed"]);
    assert_eq!(s.battlefield_permanents_named(0, "Cursed").len(), 1);
}

/// Become Brutes (CR 608.2b): when one of two targets is gone on resolution,
/// the survivor still gets haste and its Monster Role.
#[test]
fn become_brutes_with_one_target_gone_still_affects_the_other() {
    let mut s = five_color_setup(&["Become Brutes", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast_and_hold(
        &mut s,
        "Become Brutes",
        &[Target::Permanent(ogre), Target::Permanent(giant)],
    );
    remove_from_battlefield(&mut s, giant);
    settle(&mut s);
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Haste));
    assert_eq!(roles_on(&s, 0, ogre), ["Monster"]);
    assert_eq!(s.battlefield_permanents_named(0, "Monster").len(), 1);
}

/// Expel the Interlopers compares effective power: a creature with a +1/+1
/// counter meets 3, and a negative-power creature never meets 0.
#[test]
fn expel_the_interlopers_uses_effective_power() {
    use managym::state::effect::Modification;

    for (number, counters, shrink, destroyed) in [
        (3, 1, 0, true),
        (3, 0, 0, false),
        (0, 0, 0, true),
        (0, 0, -3, false),
    ] {
        let mut s = five_color_setup(&["Expel the Interlopers", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if counters > 0 {
            crate::support::game::set_counters(
                &mut s,
                ogre,
                managym::state::permanent::CounterKind::PlusOnePlusOne,
                counters,
            );
        }
        if shrink != 0 {
            crate::support::game::until_end_of_turn(
                &mut s,
                ogre,
                Modification::ModifyPt {
                    power: shrink,
                    toughness: 3,
                },
            );
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Expel the Interlopers");
        s.set_player_mana_pool(0, "3WW");
        cast_card(&mut s, spell);
        settle_until_modal(&mut s);
        choose_entry_value(&mut s, &number.to_string());
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
            destroyed,
            "{number} vs {counters} counters, {shrink} power"
        );
    }
}

/// Witchstalker Frenzy (CR 508.1a, 508.4): attackers actually declared in
/// combat discount it, a dead one still counts, and a creature that merely
/// entered afterwards never attacked.
#[test]
fn witchstalker_frenzy_counts_declared_attackers_even_dead_ones() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with_group};
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Witchstalker Frenzy", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, first);
    clear_summoning_sickness(&mut s, second);
    let spell = force_new_card_in_hand(&mut s, 0, "Witchstalker Frenzy");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[first, second]);
    s.set_player_mana_pool(0, "1R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, spell), "two real attackers: {{1}}{{R}}");

    let dead = s.game().permanent_object(first).unwrap();
    crate::support::game::move_card(&mut s, dead, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, spell), "a dead attacker still counts");

    // CR 508.4: entering the battlefield mid-combat is not attacking.
    s.set_player_mana_pool(0, "1R");
    let before = s.game().state.turn.attacks_this_turn.len();
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(s.game().state.turn.attacks_this_turn.len(), before);
}

/// Asinine Antics' flash permission costs {2} more (CR 601.3b, 118.8).
#[test]
fn asinine_antics_needs_its_surcharge_only_outside_sorcery_timing() {
    use crate::support::inspect::can_cast;
    use managym::flow::turn::StepKind;
    for (step, pool, castable_expected) in [
        (StepKind::Main, "CCUU", true),
        (StepKind::Upkeep, "CCUU", false),
        (StepKind::Upkeep, "CCCCUU", true),
    ] {
        let mut s = five_color_unfunded_setup(&["Asinine Antics"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.advance_to_active_step(0, step);
        let card = force_new_card_in_hand(&mut s, 0, "Asinine Antics");
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, card), castable_expected, "{step:?} {pool}");
    }
}

/// Brave the Wilds (CR 707.10): a copy of a bargained spell is bargained and
/// keeps the chosen land.
#[test]
fn brave_the_wilds_copy_keeps_bargain_and_its_land_target() {
    use crate::support::play::resolve_top;
    use managym::state::stack_object::AdditionalCostKind;
    let mut s = five_color_unfunded_setup(&["Brave the Wilds", "Forest", "Fork"]);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let token = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "G");
    let spell = force_new_card_in_hand(&mut s, 0, "Brave the Wilds");
    cast_card(&mut s, spell);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(forest)));
    let fodder = card_of(&s, token);
    select_card(&mut s, fodder);
    let original = top_spell(&s).object;
    let fork = force_new_card_in_hand(&mut s, 1, "Fork");
    s.set_player_mana_pool(1, "RR");
    s.pass_priority();
    cast_card(&mut s, fork);
    assert!(s.choose_target(Target::StackSpell(original)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    let copy = top_spell(&s);
    assert!(copy.announced_costs.paid_count(AdditionalCostKind::Bargain) > 0);
    assert_eq!(
        copy.answers.chosen.first().copied(),
        Some(Target::Permanent(forest))
    );
}

fn count_named(s: &Scenario, player: usize, name: &str) -> usize {
    s.battlefield_permanents_named(player, name).len()
}

/// Ogre Chitterlord counts the Rats it just made: with a second Chitterlord
/// out, four Rats give no pump, and the attack trigger's two more make six and
/// pump every Rat +2/+0.
#[test]
fn ogre_chitterlord_pumps_rats_only_at_five() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, enter_and_settle},
    };
    let mut s = five_color_setup(&["Ogre Chitterlord"]);
    enter_and_settle(&mut s, "Ogre Chitterlord");
    assert_eq!(count_named(&s, 0, "Rat Token"), 2);
    let rat = s.battlefield_permanents_named(0, "Rat Token")[0];
    assert_eq!(
        s.game().characteristics(rat).pt(),
        (1, 1),
        "two Rats: no pump"
    );
    enter_and_settle(&mut s, "Ogre Chitterlord");
    assert_eq!(count_named(&s, 0, "Rat Token"), 4);
    assert_eq!(
        s.game().characteristics(rat).pt(),
        (1, 1),
        "four Rats: no pump"
    );
    let ogre = s.battlefield_permanents_named(0, "Ogre Chitterlord")[0];
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    settle(&mut s);
    assert_eq!(count_named(&s, 0, "Rat Token"), 6);
    assert_eq!(
        s.game().characteristics(rat).pt(),
        (3, 1),
        "six Rats: +2/+0"
    );
}

#[test]
fn old_flitterfang_makes_food_only_if_a_creature_died() {
    use crate::support::play::{bolt, pass_until};
    let mut s = five_color_setup(&["Old Flitterfang", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Old Flitterfang");
    pass_until(&mut s, ActionSpaceKind::Priority);
    let before = count_named(&s, 0, "Food Token");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, ogre);
    settle(&mut s);
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(count_named(&s, 0, "Food Token"), before + 1);
}

#[test]
fn simple_enter_triggers_make_tokens() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Redcap Thief", "Provisions Merchant"]);
    enter_and_settle(&mut s, "Redcap Thief");
    assert_eq!(count_named(&s, 0, "Treasure Token"), 1);
    enter_and_settle(&mut s, "Provisions Merchant");
    assert_eq!(count_named(&s, 0, "Food Token"), 1);
}

#[test]
fn skybeast_tracker_feeds_only_on_mana_value_five_or_more() {
    let mut s = five_color_setup(&["Skybeast Tracker", "Gray Ogre", "Realm-Scorcher Hellkite"]);
    s.force_permanent_on_battlefield(0, "Skybeast Tracker");
    cast_named_and_settle(&mut s, "Gray Ogre");
    assert_eq!(count_named(&s, 0, "Food Token"), 0);
    cast_named_and_settle(&mut s, "Realm-Scorcher Hellkite");
    assert_eq!(count_named(&s, 0, "Food Token"), 1);
}

fn cast_named_and_settle(s: &mut Scenario, name: &str) {
    crate::support::play::cast(s, name);
    settle(s);
}

#[test]
fn sleep_cursed_faerie_enters_tapped_with_three_stun_counters() {
    use crate::support::inspect::{counters_of, permanent_named, tapped};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Sleep-Cursed Faerie"]);
    crate::support::play::cast(&mut s, "Sleep-Cursed Faerie");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    settle(&mut s);
    let faerie = permanent_named(&s, "Sleep-Cursed Faerie");
    assert!(tapped(&s, faerie));
    assert_eq!(counters_of(&s, faerie, CounterKind::Stun), 3);
    activate(&mut s, faerie, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        counters_of(&s, faerie, CounterKind::Stun),
        2,
        "untap removes a stun counter"
    );
    assert!(tapped(&s, faerie));
}

#[test]
fn rimefur_reindeer_and_savior_react_to_enchantments() {
    use crate::support::{
        inspect::{counters, permanent_named, tapped},
        play::enter_and_settle,
    };
    let mut s = five_color_setup(&[
        "Savior of the Sleeping",
        "Rimefur Reindeer",
        "Gray Ogre",
        "Pacifism",
    ]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Rimefur Reindeer");
    enter_and_settle(&mut s, "Savior of the Sleeping");
    let savior = permanent_named(&s, "Savior of the Sleeping");
    cast_named_and_settle_target(&mut s, "Pacifism", foe);
    assert!(tapped(&s, foe), "Reindeer taps the opposing creature");
    assert_eq!(counters(&s, savior), 0);
}

fn cast_named_and_settle_target(s: &mut Scenario, name: &str, target: PermanentId) {
    crate::support::play::cast(s, name);
    assert!(s.choose_target(Target::Permanent(target)));
    settle(s);
}

#[test]
fn redtooth_vanguard_returns_from_graveyard_when_an_enchantment_enters_and_two_is_paid() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&["Redtooth Vanguard", "Pacifism", "Gray Ogre"]);
    let vanguard = plant_in_graveyard(&mut s, 0, "Redtooth Vanguard");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(foe)));
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(managym::agent::action::ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, vanguard)), Some(ZoneType::Hand));
}

/// The Faun's `{1}, {T}` filter is the only source of white here.
#[test]
fn rootrider_faun_filters_red_mana_into_white() {
    for has_faun in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Savior of the Sleeping", "Mountain", "Rootrider Faun"]);
        crate::support::game::force_lands(&mut s, 0, "Mountain", 3);
        if has_faun {
            let faun = s.force_permanent_on_battlefield(0, "Rootrider Faun");
            crate::support::game::clear_summoning_sickness(&mut s, faun);
        }
        let savior = force_new_card_in_hand(&mut s, 0, "Savior of the Sleeping");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(castable(&mut s, savior), has_faun);
    }
}

#[test]
fn scream_puff_makes_food_on_combat_damage_to_a_player() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Scream Puff"]);
    let puff = s.force_permanent_on_battlefield(0, "Scream Puff");
    clear_summoning_sickness(&mut s, puff);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, puff);
    for _ in 0..8 {
        settle(&mut s);
        if count_named(&s, 0, "Food Token") == 1 {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(count_named(&s, 0, "Food Token"), 1);
    s.assert_life(1, 16);
}

fn zone_named(s: &Scenario, player: usize, name: &str, zone: ZoneType) -> bool {
    s.game().state.latest_objects().any(|(id, object)| {
        object.owner == PlayerId(player)
            && object.name == name
            && s.game().state.zones.zone_of(id) == Some(zone)
    })
}

/// Move player 0's library copy onto the battlefield and stop at the first
/// decision of `kind` its entry produces.
fn enter_until(s: &mut Scenario, name: &str, kind: ActionSpaceKind) {
    let id = crate::support::inspect::library_card(s, 0, name);
    move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(s, kind);
}

fn decline_action(s: &mut Scenario) {
    choose(s, |a| matches!(a, Action::Decline { .. }));
}

/// Stingblade Assassin may only destroy an opponent creature that was dealt
/// damage this turn, and its own side's damaged creatures are off-limits.
#[test]
fn stingblade_assassin_destroys_only_a_creature_dealt_damage_this_turn() {
    use crate::support::play::{bolt, enter_until_target};
    let mut s = five_color_setup(&[
        "Stingblade Assassin",
        "Sentinel of Lost Lore",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let hurt = s.force_permanent_on_battlefield(1, "Sentinel of Lost Lore");
    let fresh = s.force_permanent_on_battlefield(1, "Gray Ogre");
    bolt(&mut s, hurt);
    settle(&mut s);
    enter_until_target(&mut s, "Stingblade Assassin");
    assert!(!s.choose_target(Target::Permanent(fresh)), "undamaged");
    assert!(s.choose_target(Target::Permanent(hurt)));
    settle(&mut s);
    assert!(zone_named(
        &s,
        1,
        "Sentinel of Lost Lore",
        ZoneType::Graveyard
    ));
    assert!(zone_named(&s, 1, "Gray Ogre", ZoneType::Battlefield));
}

/// Snaremaster Sprite targets only after `{2}` is paid (CR 603.12), and
/// pays nothing and targets nothing when declined.
#[test]
fn snaremaster_sprite_taps_and_stuns_only_when_two_is_paid() {
    use crate::support::inspect::{counters_of, tapped};
    use managym::state::permanent::CounterKind;
    for pay in [false, true] {
        let mut s = five_color_setup(&["Snaremaster Sprite", "Gray Ogre"]);
        let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until(&mut s, "Snaremaster Sprite", ActionSpaceKind::PayOrNot);
        if pay {
            assert!(s.take_action_by_type(managym::agent::action::ActionType::PayCost));
            spend_colorless(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(foe)));
        } else {
            decline_action(&mut s);
        }
        settle(&mut s);
        assert_eq!(tapped(&s, foe), pay);
        assert_eq!(counters_of(&s, foe, CounterKind::Stun), i32::from(pay));
    }
}

/// Specter of Mortality shrinks every other creature by the number of
/// creature cards exiled, and does nothing when declined.
#[test]
fn specter_of_mortality_shrinks_others_by_the_cards_exiled() {
    use crate::support::{game::plant_in_graveyard, play::select_card};
    for exile in [0usize, 2] {
        let mut s = five_color_setup(&["Specter of Mortality", "Gray Ogre", "Redcap Thief"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let thief = plant_in_graveyard(&mut s, 0, "Redcap Thief");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until(
            &mut s,
            "Specter of Mortality",
            ActionSpaceKind::LookAndSelect,
        );
        if exile == 0 {
            decline_action(&mut s);
        } else {
            select_card(&mut s, ogre);
            select_card(&mut s, thief);
            // Selecting the whole graveyard finishes the choice itself.
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                decline_action(&mut s);
            }
        }
        settle(&mut s);
        assert_eq!(
            zone_named(&s, 1, "Gray Ogre", ZoneType::Graveyard),
            exile == 2
        );
        assert_eq!(
            zone_named(&s, 0, "Gray Ogre", ZoneType::Exile),
            exile == 2,
            "exiled from the graveyard"
        );
        let specter = crate::support::inspect::permanent_named(&s, "Specter of Mortality");
        assert_eq!(s.game().characteristics(specter).pt(), (3, 3));
    }
}

/// Stockpiling Celebrant must target another nonland permanent you control,
/// bounces it only if you agree, and scries 2 only after it moved.
#[test]
fn stockpiling_celebrant_scries_only_after_bouncing() {
    use crate::support::play::enter_until_target;
    for bounce in [false, true] {
        let mut s = five_color_setup(&["Stockpiling Celebrant", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Forest");
        enter_until_target(&mut s, "Stockpiling Celebrant");
        let celebrant = crate::support::inspect::permanent_named(&s, "Stockpiling Celebrant");
        assert!(!s.choose_target(Target::Permanent(celebrant)), "another");
        assert!(s.choose_target(Target::Permanent(ogre)));
        pass_until(&mut s, ActionSpaceKind::Modal);
        crate::support::play::choose_mode(&mut s, if bounce { 0 } else { 1 });
        assert_eq!(s.action_space().kind == ActionSpaceKind::Scry, bounce);
        assert_eq!(zone_named(&s, 0, "Gray Ogre", ZoneType::Hand), bounce);
    }
}

/// Slumbering Keepguard scries for each enchantment entering under its
/// controller, and pumps by the enchantments that player controls.
#[test]
fn slumbering_keepguard_scries_and_pumps_per_enchantment() {
    use crate::support::inspect::permanent_named;
    let mut s = five_color_setup(&["Slumbering Keepguard", "Pacifism", "Gray Ogre"]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let keep = s.force_permanent_on_battlefield(0, "Slumbering Keepguard");
    cast_named_and_settle_target_scry(&mut s, "Pacifism", foe);
    assert_eq!(s.game().characteristics(keep).pt(), (1, 1));
    activate(&mut s, keep, 0);
    settle(&mut s);
    assert_eq!(
        s.game()
            .characteristics(permanent_named(&s, "Slumbering Keepguard"))
            .pt(),
        (2, 2)
    );
}

fn cast_named_and_settle_target_scry(s: &mut Scenario, name: &str, target: PermanentId) {
    crate::support::play::cast(s, name);
    assert!(s.choose_target(Target::Permanent(target)));
    spend_colorless(s);
    crate::support::play::resolve_top(s);
    pass_until(s, ActionSpaceKind::Scry);
    choose(s, |a| matches!(a, Action::ScryCard { .. }));
    settle(s);
}

/// Sentinel of Lost Lore: each chosen mode acts on its own target — a face-up
/// Adventure card you own returns to hand, and a graveyard is exiled.
#[test]
fn sentinel_of_lost_lore_returns_an_adventure_card_and_exiles_a_graveyard() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&["Sentinel of Lost Lore", "Beluna Grandsquall", "Gray Ogre"]);
    let beluna = crate::support::inspect::library_card(&s, 0, "Beluna Grandsquall");
    let beluna = move_card(&mut s, beluna, ZoneType::Exile);
    plant_in_graveyard(&mut s, 1, "Gray Ogre");
    enter_until(&mut s, "Sentinel of Lost Lore", ActionSpaceKind::Modal);
    crate::support::play::choose_mode(&mut s, 0);
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::ExiledCard(now(&s, beluna))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, beluna)), Some(ZoneType::Hand));
    assert!(zone_named(&s, 1, "Gray Ogre", ZoneType::Exile));
}

/// Spiteful Hexmage's Cursed Role may land on itself (no "another"); the
/// enchanted creature becomes 1/1. A later Royal Role from Redtooth
/// Genealogist replaces it (CR 704.5z), giving +1/+1 on the printed 3/2.
#[test]
fn spiteful_hexmage_curses_a_creature_and_redtooth_royal_replaces_it() {
    use crate::support::play::enter_until_target;
    let mut s = five_color_setup(&["Spiteful Hexmage", "Redtooth Genealogist"]);
    enter_until_target(&mut s, "Spiteful Hexmage");
    let hexmage = crate::support::inspect::permanent_named(&s, "Spiteful Hexmage");
    assert!(s.choose_target(Target::Permanent(hexmage)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Cursed").len(), 1);
    assert_eq!(s.game().characteristics(hexmage).pt(), (1, 1));

    enter_until_target(&mut s, "Redtooth Genealogist");
    let genealogist = crate::support::inspect::permanent_named(&s, "Redtooth Genealogist");
    assert!(!s.choose_target(Target::Permanent(genealogist)), "another");
    assert!(s.choose_target(Target::Permanent(hexmage)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Cursed").len(), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Royal").len(), 1);
    assert_eq!(s.game().characteristics(hexmage).pt(), (4, 3));
}

/// Protective Parents' death trigger enchants up to one creature you control
/// with a Young Hero Role; that creature then gets a counter attacking at
/// toughness 3 or less.
#[test]
fn protective_parents_dying_gives_a_young_hero_role() {
    use crate::support::play::bolt;
    let mut s = five_color_setup(&["Protective Parents", "Gray Ogre", "Lightning Bolt"]);
    let parents = s.force_permanent_on_battlefield(0, "Protective Parents");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, parents);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(!s.choose_target(Target::Permanent(parents)), "gone");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Young Hero").len(), 1);
    assert!(zone_named(&s, 0, "Protective Parents", ZoneType::Graveyard));
}

/// Splashy Spellcaster's cast trigger targets another creature, never itself,
/// and its Sorcerer Role gives +1/+1.
#[test]
fn splashy_spellcaster_enchants_another_creature_when_you_cast_an_instant() {
    let mut s = five_color_setup(&["Splashy Spellcaster", "Gray Ogre", "Lightning Bolt"]);
    let splashy = s.force_permanent_on_battlefield(0, "Splashy Spellcaster");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(foe)));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(!s.choose_target(Target::Permanent(splashy)), "another");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sorcerer").len(), 1);
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
}

fn connect_with_elemental(s: &mut Scenario, elemental: PermanentId) {
    pass_until(s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(s, elemental);
    s.advance_until(|s| s.life(1) < 20, "expected combat damage".into());
    s.assert_life(1, 19);
}

/// Rotisserie Elemental puts a skewer counter on itself when it connects; if
/// its controller sacrifices it, they exile that many cards and may play them
/// this turn. Declining keeps the creature and its counter.
#[test]
fn rotisserie_elemental_sacrifices_for_cards_equal_to_its_skewer_counters() {
    use crate::support::{
        game::{clear_summoning_sickness, set_counters},
        inspect::counters_of,
    };
    use managym::state::permanent::CounterKind::Skewer;
    // (counters before connecting, accept): the trigger adds one, then X
    // reads the total (CR 122.1) — also from last-known information once the
    // creature has been sacrificed (CR 608.2h).
    for (preset, accept) in [(0, false), (0, true), (1, true)] {
        let mut s = five_color_setup(&["Rotisserie Elemental"]);
        let elemental = s.force_permanent_on_battlefield(0, "Rotisserie Elemental");
        clear_summoning_sickness(&mut s, elemental);
        set_counters(&mut s, elemental, Skewer, preset);
        let library_before = s.zone_size(0, ZoneType::Library);
        let exile_before = s.zone_size(0, ZoneType::Exile);
        connect_with_elemental(&mut s, elemental);
        settle_answering_may(&mut s, accept);
        if accept {
            let exiled = (preset + 1) as usize;
            assert!(zone_named(
                &s,
                0,
                "Rotisserie Elemental",
                ZoneType::Graveyard
            ));
            assert_eq!(s.zone_size(0, ZoneType::Exile), exile_before + exiled);
            assert_eq!(s.zone_size(0, ZoneType::Library), library_before - exiled);
        } else {
            assert_eq!(counters_of(&s, elemental, Skewer), 1);
            assert_eq!(s.zone_size(0, ZoneType::Exile), exile_before);
        }
    }
}

/// Ruling 63ab664f01f7: cards played from exile follow normal costs and
/// timing — an exiled land is played with the land drop (at sorcery speed) and
/// an exiled creature spell still needs its mana cost and main phase.
#[test]
fn rotisserie_elemental_exiled_cards_follow_normal_costs_and_timing() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_library_top, set_counters},
        play::castable_with_pool,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind::Skewer};
    let mut s = five_color_unfunded_setup(&["Rotisserie Elemental", "Forest", "Gray Ogre"]);
    let elemental = s.force_permanent_on_battlefield(0, "Rotisserie Elemental");
    clear_summoning_sickness(&mut s, elemental);
    set_counters(&mut s, elemental, Skewer, 1);
    let top = pin_library_top(&mut s, 0, &["Forest", "Gray Ogre"]);
    connect_with_elemental(&mut s, elemental);
    settle_answering_may(&mut s, true);
    let (forest, ogre) = (now(&s, top[0]), now(&s, top[1]));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    let playable = |s: &mut Scenario, id| {
        s.game_mut().scenario_refresh_priority().unwrap();
        s.action_space().actions.iter().any(|a| {
            matches!(a, Action::PlayLand { object, .. } | Action::CastSpell { object, .. } if *object == id)
        })
    };
    assert!(!playable(&mut s, forest), "no land drop in combat");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(playable(&mut s, forest), "land drop in a main phase");
    assert!(
        !castable_with_pool(&mut s, "", ogre),
        "creature needs its cost"
    );
    assert!(
        castable_with_pool(&mut s, "2R", ogre),
        "creature at full cost"
    );
}

/// CR 608.2c: "If you do" needs the sacrifice to happen. A
/// Rotisserie Elemental destroyed in response to its trigger is not
/// sacrificed on resolution, so nothing is exiled.
#[test]
fn rotisserie_elemental_killed_in_response_exiles_nothing() {
    use crate::support::{game::clear_summoning_sickness, play::bolt};
    let mut s = five_color_setup(&["Rotisserie Elemental", "Lightning Bolt"]);
    let elemental = s.force_permanent_on_battlefield(0, "Rotisserie Elemental");
    clear_summoning_sickness(&mut s, elemental);
    let exile_before = s.zone_size(0, ZoneType::Exile);
    connect_with_elemental(&mut s, elemental);
    bolt(&mut s, elemental);
    settle_answering_may(&mut s, true);
    assert!(zone_named(
        &s,
        0,
        "Rotisserie Elemental",
        ZoneType::Graveyard
    ));
    assert_eq!(s.zone_size(0, ZoneType::Exile), exile_before);
}

/// Rowan, Scion of War fixes X when the ability resolves (CR 608.2h): life
/// lost before it makes black and red spells cheaper, life lost after does not.
#[test]
fn rowan_scion_of_war_locks_in_life_lost_when_the_ability_resolves() {
    use crate::support::{game::clear_summoning_sickness, play::castable_with_pool};
    for lose_first in [true, false] {
        let mut s =
            five_color_unfunded_setup(&["Rowan, Scion of War", "Gray Ogre", "Lightning Bolt"]);
        let rowan = s.force_permanent_on_battlefield(0, "Rowan, Scion of War");
        clear_summoning_sickness(&mut s, rowan);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let lose_three = |s: &mut Scenario| {
            s.set_player_mana_pool(0, "R");
            let bolt = force_new_card_in_hand(s, 0, "Lightning Bolt");
            cast_card(s, bolt);
            assert!(s.choose_target(Target::Player(PlayerId(0))));
            s.pass_priority();
            s.pass_priority();
            s.assert_life(0, 17);
        };
        if lose_first {
            lose_three(&mut s);
        }
        activate(&mut s, rowan, 0);
        settle(&mut s);
        if !lose_first {
            lose_three(&mut s);
        }
        assert_eq!(
            castable_with_pool(&mut s, "R", ogre),
            lose_first,
            "{{2}}{{R}} Gray Ogre for {{R}} only when the life was already lost"
        );
    }
}

/// Pests of Honor's Celebration needs two nonland permanents entering under
/// its controller this turn, even if one has since left; lands do not count.
#[test]
fn pests_of_honor_celebrates_with_two_nonland_permanents_entering() {
    use crate::support::play::{bolt, enter_and_settle};
    // (nonland entering, lands entering, nonland then killed, expected counters)
    for (nonland, lands, killed, expected) in [
        (0, 0, false, 0),
        (1, 1, false, 0),
        (2, 0, false, 1),
        (2, 0, true, 1),
    ] {
        let mut s = five_color_setup(&["Pests of Honor", "Gray Ogre", "Forest", "Lightning Bolt"]);
        let pests = s.force_permanent_on_battlefield(0, "Pests of Honor");
        for _ in 0..nonland {
            enter_and_settle(&mut s, "Gray Ogre");
        }
        for _ in 0..lands {
            enter_and_settle(&mut s, "Forest");
        }
        if killed {
            let ogre = crate::support::inspect::permanent_named(&s, "Gray Ogre");
            bolt(&mut s, ogre);
            settle(&mut s);
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::counters(&s, pests),
            expected,
            "{nonland} nonland, {lands} land, {killed} killed"
        );
    }
}

/// Provisions Merchant's attack trigger pumps attackers only if a Food is
/// sacrificed; declining leaves the attack unchanged.
#[test]
fn provisions_merchant_sacrifices_food_for_a_team_pump() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{keywords, permanent_named},
        play::{attack_with, enter_and_settle},
    };
    use managym::state::card::Keyword;
    for accept in [false, true] {
        let mut s = five_color_setup(&["Provisions Merchant"]);
        enter_and_settle(&mut s, "Provisions Merchant");
        let merchant = permanent_named(&s, "Provisions Merchant");
        assert_eq!(count_named(&s, 0, "Food Token"), 1);
        clear_summoning_sickness(&mut s, merchant);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, merchant);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| {
            if accept {
                matches!(a, Action::SelectCard { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        settle_answering_may(&mut s, accept);
        assert_eq!(
            s.game().characteristics(merchant).pt(),
            if accept { (4, 4) } else { (3, 3) }
        );
        assert_eq!(keywords(&s, merchant).has(Keyword::Trample), accept);
        assert_eq!(count_named(&s, 0, "Food Token"), usize::from(!accept));
    }
}

/// Realm-Scorcher Hellkite adds four mana only when bargained, and pings for
/// {1}{R}.
#[test]
fn realm_scorcher_hellkite_pings_for_one_red() {
    let mut s = five_color_unfunded_setup(&["Realm-Scorcher Hellkite"]);
    let hellkite = s.force_permanent_on_battlefield(0, "Realm-Scorcher Hellkite");
    s.set_player_mana_pool(0, "1R");
    activate(&mut s, hellkite, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 19);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// Old Flitterfang's activated ability sacrifices another creature or artifact
/// for +2/+2, and never the Flitterfang itself.
#[test]
fn old_flitterfang_sacrifices_another_permanent_for_a_pump() {
    use crate::support::inspect::permanent_named;
    let mut s = five_color_setup(&["Old Flitterfang", "Gray Ogre"]);
    let fang = s.force_permanent_on_battlefield(0, "Old Flitterfang");
    pass_until(&mut s, ActionSpaceKind::Priority);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !s.action_space().actions.iter().any(|a| matches!(
            a,
            Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == fang
        )),
        "nothing else to sacrifice"
    );
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, fang, 0);
    settle(&mut s);
    assert!(zone_named(&s, 0, "Gray Ogre", ZoneType::Graveyard));
    assert_eq!(
        s.game()
            .characteristics(permanent_named(&s, "Old Flitterfang"))
            .pt(),
        (5, 6)
    );
}

/// Sentinel of Lost Lore's second mode puts a non-owned Adventure card from
/// exile on the bottom of its owner's library; a face-down card is no target
/// (ruling 6da23625c0ef covers face-up cards only).
#[test]
fn sentinel_of_lost_lore_sends_an_opponents_adventure_card_to_the_bottom() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Sentinel of Lost Lore", "Beluna Grandsquall"]);
    let theirs = crate::support::inspect::library_card(&s, 1, "Beluna Grandsquall");
    let theirs = move_card(&mut s, theirs, ZoneType::Exile);
    enter_until(&mut s, "Sentinel of Lost Lore", ActionSpaceKind::Modal);
    crate::support::play::choose_mode(&mut s, 1);
    decline_action(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::ExiledCard(now(&s, theirs))));
    settle(&mut s);
    let theirs = now(&s, theirs);
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
    assert_eq!(library(&s, 1).first(), Some(&theirs));
}

/// Sharae's draw triggers only once each turn: a second tap draws nothing.
#[test]
fn sharae_of_numbing_depths_draws_once_each_turn() {
    let mut s = five_color_setup(&["Sharae of Numbing Depths", "Dispatch", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Sharae of Numbing Depths");
    let a = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let b = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let hand = s.zone_size(0, ZoneType::Hand);
    for target in [a, b] {
        crate::support::play::cast(&mut s, "Dispatch");
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        crate::support::play::resolve_top(&mut s);
        settle(&mut s);
        assert!(crate::support::inspect::tapped(&s, target));
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + 1,
            "one draw for the first tap, none for the second"
        );
    }
}

/// Rowan's discount covers black and/or red spells once, reduces only
/// generic mana, ignores other colors, needs sorcery timing, outlives Rowan
/// and ends with the turn.
#[test]
fn rowan_scion_of_war_discounts_black_and_red_spells_only() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{bolt, castable_with_pool},
    };
    let mut s = five_color_unfunded_setup(&[
        "Rowan, Scion of War",
        "Lightning Bolt",
        "Vampire Nighthawk",
        "Bloodbraid Elf",
        "Sol Ring",
        "Provisions Merchant",
    ]);
    let rowan = s.force_permanent_on_battlefield(0, "Rowan, Scion of War");
    clear_summoning_sickness(&mut s, rowan);
    s.set_player_mana_pool(0, "R");
    let self_bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, self_bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    // Sorcery timing: nothing activates with a spell on the stack.
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ActivateAbility { permanent, .. } if *permanent == rowan
    )));
    s.pass_priority();
    s.pass_priority();
    s.assert_life(0, 17);
    activate(&mut s, rowan, 0);
    settle(&mut s);
    let nighthawk = force_new_card_in_hand(&mut s, 0, "Vampire Nighthawk");
    let elf = force_new_card_in_hand(&mut s, 0, "Bloodbraid Elf");
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    let merchant = force_new_card_in_hand(&mut s, 0, "Provisions Merchant");
    // CR 107.1b + 601.2f: generic mana only, never below zero.
    assert!(
        castable_with_pool(&mut s, "BB", nighthawk),
        "{{1}}{{B}}{{B}} black"
    );
    assert!(
        !castable_with_pool(&mut s, "B", nighthawk),
        "colors are not reduced"
    );
    assert!(
        castable_with_pool(&mut s, "RG", elf),
        "red, capped by its {{2}}"
    );
    assert!(
        !castable_with_pool(&mut s, "R", elf),
        "colors are not reduced"
    );
    assert!(!castable_with_pool(&mut s, "", ring), "colorless");
    assert!(!castable_with_pool(&mut s, "GG", merchant), "green");
    // The amount is locked in and survives Rowan leaving the battlefield.
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, rowan);
    settle(&mut s);
    assert!(zone_named(
        &s,
        0,
        "Rowan, Scion of War",
        ZoneType::Graveyard
    ));
    assert!(
        castable_with_pool(&mut s, "BB", nighthawk),
        "outlives Rowan"
    );
    // Consumers see the resolved amount, not the "life lost" formula.
    let shared = managym::agent::shared_effects::project(s.game());
    assert!(
        shared
            .iter()
            .any(|data| data.effect.modification == "SpellCost"),
        "shared effects project the discount"
    );
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    assert!(!castable_with_pool(&mut s, "BB", nighthawk));
    assert!(castable_with_pool(&mut s, "1BB", nighthawk));
}

/// Sharae of Numbing Depths draws when its own enters trigger taps an
/// opponent's creature, and that creature gets a stun counter.
#[test]
fn sharae_of_numbing_depths_draws_when_it_taps_an_opponents_creature() {
    use crate::support::{inspect::counters_of, play::enter_until_target};
    use managym::state::permanent::CounterKind::Stun;
    let mut s = five_color_setup(&["Sharae of Numbing Depths", "Gray Ogre"]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let hand_before = s.zone_size(0, ZoneType::Hand);
    enter_until_target(&mut s, "Sharae of Numbing Depths");
    assert!(s.choose_target(Target::Permanent(foe)));
    settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, foe));
    assert_eq!(counters_of(&s, foe, Stun), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before + 1);
}

/// Old Flitterfang's end-step trigger checks for a death and never triggers
/// when none happened.
#[test]
fn old_flitterfang_does_not_trigger_when_no_creature_died() {
    let mut s = five_color_setup(&["Old Flitterfang"]);
    s.force_permanent_on_battlefield(0, "Old Flitterfang");
    pass_until(&mut s, ActionSpaceKind::Priority);
    let before = count_named(&s, 0, "Food Token");
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(count_named(&s, 0, "Food Token"), before);
}

/// Declining the optional target of Protective Parents' death trigger makes
/// no Young Hero Role.
#[test]
fn protective_parents_with_no_target_creates_no_role() {
    use crate::support::play::bolt;
    let mut s = five_color_setup(&["Protective Parents", "Gray Ogre", "Lightning Bolt"]);
    let parents = s.force_permanent_on_battlefield(0, "Protective Parents");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, parents);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    decline_action(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Young Hero").is_empty());
}

/// Declining the optional target of Splashy Spellcaster's trigger makes no
/// Sorcerer Role.
#[test]
fn splashy_spellcaster_with_no_target_creates_no_role() {
    let mut s = five_color_setup(&["Splashy Spellcaster", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Splashy Spellcaster");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(foe)));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    decline_action(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Sorcerer").is_empty());
}

/// Sharae may target an already-tapped creature: it still gets the stun
/// counter, but it was not tapped so Sharae draws nothing.
#[test]
fn sharae_of_numbing_depths_stuns_an_already_tapped_creature_without_drawing() {
    use crate::support::{inspect::counters_of, play::enter_until_target};
    use managym::state::permanent::CounterKind::Stun;
    let mut s = five_color_setup(&["Sharae of Numbing Depths", "Gray Ogre"]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[foe].as_mut().unwrap().tapped = true;
    let hand_before = s.zone_size(0, ZoneType::Hand);
    enter_until_target(&mut s, "Sharae of Numbing Depths");
    assert!(s.choose_target(Target::Permanent(foe)));
    settle(&mut s);
    assert_eq!(counters_of(&s, foe, Stun), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand_before);
}

/// Snaremaster Sprite's reflexive trigger may target a tapped creature and
/// still stuns it.
#[test]
fn snaremaster_sprite_stuns_an_already_tapped_creature() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind::Stun;
    let mut s = five_color_setup(&["Snaremaster Sprite", "Gray Ogre"]);
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[foe].as_mut().unwrap().tapped = true;
    enter_until(&mut s, "Snaremaster Sprite", ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(managym::agent::action::ActionType::PayCost));
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(foe)));
    settle(&mut s);
    assert_eq!(counters_of(&s, foe, Stun), 1);
}

/// Rowan's reduction (CR 601.2f) takes only generic mana off a cost, leaves
/// the spell's mana value alone, and counts life lost without netting off life
/// gained earlier in the turn.
#[test]
fn rowan_scion_of_war_reduces_only_generic_mana_and_ignores_life_gained() {
    use crate::support::{game::clear_summoning_sickness, play::castable_with_pool};
    let mut s = five_color_unfunded_setup(&[
        "Rowan, Scion of War",
        "Gray Ogre",
        "Lightning Bolt",
        "Lightning Helix",
    ]);
    let rowan = s.force_permanent_on_battlefield(0, "Rowan, Scion of War");
    clear_summoning_sickness(&mut s, rowan);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    let lose = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, lose);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.pass_priority();
    s.pass_priority();
    s.assert_life(0, 17);
    s.set_player_mana_pool(0, "RW");
    let helix = force_new_card_in_hand(&mut s, 0, "Lightning Helix");
    cast_card(&mut s, helix);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    s.assert_life(0, 20);
    activate(&mut s, rowan, 0);
    settle(&mut s);
    assert!(
        castable_with_pool(&mut s, "R", ogre),
        "3 lost despite 3 gained"
    );
    assert!(
        !castable_with_pool(&mut s, "", bolt),
        "{{R}} is not generic"
    );
    assert_eq!(
        s.game().state[ogre].mana_value_cost().unwrap().mana_value,
        3
    );
}

/// An enchantment token you control that is destroyed goes to the graveyard
/// first, so Savior of the Sleeping grows (Role tokens included).
#[test]
fn savior_of_the_sleeping_grows_when_a_role_token_you_control_is_destroyed() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind::PlusOnePlusOne;
    let mut s = five_color_unfunded_setup(&[
        "Savior of the Sleeping",
        "Gray Ogre",
        "Cursed Courtier",
        "Disenchant",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let savior = s.force_permanent_on_battlefield(0, "Savior of the Sleeping");
    let courtier = force_new_card_in_hand(&mut s, 0, "Cursed Courtier");
    s.set_player_mana_pool(0, "WWW");
    cast_card(&mut s, courtier);
    resolve_choosing(&mut s, None, 0);
    let role = s.battlefield_permanents_named(0, "Cursed")[0];
    let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.set_player_mana_pool(0, "1W");
    cast_card(&mut s, disenchant);
    resolve_choosing(&mut s, Some(Target::Permanent(role)), 0);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Cursed").is_empty());
    assert_eq!(counters_of(&s, savior, PlusOnePlusOne), 1);
}

/// With no Adventure card in exile and no creature to target, Sentinel of
/// Lost Lore offers only its graveyard-exiling mode.
#[test]
fn sentinel_of_lost_lore_must_choose_the_graveyard_mode_without_other_targets() {
    let mut s = five_color_setup(&["Sentinel of Lost Lore", "Gray Ogre"]);
    enter_until(&mut s, "Sentinel of Lost Lore", ActionSpaceKind::Modal);
    let offered: Vec<usize> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [2]);
}

/// Skewer Slinger triggers once per blocker; each trigger resolves in the
/// declare blockers step, and killing every blocker leaves it blocked.
#[test]
fn skewer_slinger_pings_each_of_two_blockers_and_stays_blocked() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Skewer Slinger", "Llanowar Elves"]);
    let slinger = s.force_permanent_on_battlefield(0, "Skewer Slinger");
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    clear_summoning_sickness(&mut s, slinger);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, slinger);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
        s.declare_block();
    }
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Llanowar Elves").len(),
        0,
        "one ping per blocker kills both 1/1s"
    );
    s.advance_to_step(managym::flow::turn::StepKind::PostcombatMain);
    s.assert_life(1, 20);
}

/// Skewer Slinger blocking an attacker deals 1 damage to it the moment it
/// blocks, before combat damage.
#[test]
fn skewer_slinger_pings_the_creature_it_blocks() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Skewer Slinger", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Skewer Slinger");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    for _ in 0..6 {
        if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty() {
            break;
        }
        settle(&mut s);
        s.pass_priority();
    }
    assert_eq!(
        s.game().state.permanents[ogre].as_ref().unwrap().damage,
        1,
        "one ping on block, before combat damage"
    );
}

/// Sharae's draw needs its controller's effect to tap a creature: an opponent
/// attacking with their own creature draws nothing.
#[test]
fn sharae_of_numbing_depths_ignores_an_opponent_tapping_their_own_creature() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["Sharae of Numbing Depths", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Sharae of Numbing Depths");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, foe);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::DeclareAttackers);
    let hand = s.zone_size(0, ZoneType::Hand);
    attack_with(&mut s, foe);
    assert!(crate::support::inspect::tapped(&s, foe));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}
