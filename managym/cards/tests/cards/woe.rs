//! Wilds of Eldraine card tests.
use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand, move_from_library},
    inspect::{card_of, has_action, now, offered_cards, top_spell},
    play::{
        activate, cast_card, castable, choose, command, fork_selecting, pass_until, pay_rest,
        select_card, settle,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        card::Keyword,
        game_object::{PlayerId, Target},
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

fn roles_on(
    s: &crate::support::game::Scenario,
    seat: usize,
    host: managym::state::game_object::PermanentId,
) -> Vec<String> {
    let mut names: Vec<_> = ["Monster", "Royal"]
        .into_iter()
        .flat_map(|name| {
            s.battlefield_permanents_named(seat, name)
                .into_iter()
                .filter(|&role| {
                    s.game().state.permanents[role]
                        .as_ref()
                        .and_then(|p| p.attached_to)
                        == s.game()
                            .permanent_object(host)
                            .map(managym::state::game_object::AttachmentTarget::Permanent)
                })
                .map(move |_| name.to_string())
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
    assert!(s.game().characteristics(food).has_subtype("Food"), "keeps Food");
}

#[test]
fn sheltered_by_ghosts_exiles_until_it_leaves_and_grants_pump_lifelink_ward() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named, zone_of},
        play::{bolt, cast, spend_colorless},
    };
    let mut s = five_color_setup(&["Sheltered by Ghosts", "Gray Ogre", "Savannah Lions", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    let lions_card = card_of(&s, lions);
    cast(&mut s, "Sheltered by Ghosts");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Exile));
    let c = s.game().characteristics(ogre);
    assert_eq!(c.pt(), (3, 2));
    assert!(c.keywords.has(Keyword::Lifelink));
    assert!(c.static_abilities.iter().any(|a| matches!(a, managym::state::card::StaticAbility::Ward(_))), "ward {{2}} granted");
    let aura = permanent_named(&s, "Sheltered by Ghosts");
    let aura_card = card_of(&s, aura);
    bolt(&mut s, ogre);
    settle(&mut s);
    assert_ne!(zone_of(&s, aura_card), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, lions_card), Some(ZoneType::Battlefield), "returns");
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
        assert_eq!(crate::support::inspect::zone_of(&s, now(&s, duelist)), Some(ZoneType::Exile));
    }
}
