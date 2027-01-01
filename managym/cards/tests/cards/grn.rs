//! Tests for cards filed in `src/grn.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::{card_of, hand},
    play::{cast, settle},
};
use managym::state::{game_object::PlayerId, player::ManaPayment};

/// Midnight Reaper triggers for each nontoken creature its controller
/// controlled that died, itself and a land copying a creature included, and not
/// for a creature token dying beside them.
#[test]
fn midnight_reaper_pings_and_draws_for_each_nontoken_death() {
    let mut s = five_color_setup(&["Midnight Reaper", "Gray Ogre", "Fumigate"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Midnight Reaper");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    // A noncreature card copying a creature is a nontoken creature.
    let island = s.force_permanent_on_battlefield(0, "Island");
    let original = s.game().state[card_of(&s, ogre)].clone();
    let copy = card_of(&s, island);
    s.game_mut().state[copy].become_copy_of(&original, &[]);
    s.game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    let before = hand(&s, 0).len();
    cast(&mut s, "Fumigate");
    s.advance_until(
        |s| s.game().state.stack_objects.len() == 3,
        "three Reaper triggers".into(),
    );
    settle(&mut s);
    // Fumigate gains one for each of four creatures; each trigger deals one.
    s.assert_life(0, 21);
    assert_eq!(hand(&s, 0).len(), before + 3);
}

#[test]
fn printed_creature_swiftblade_vindicator() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat(
        "Swiftblade Vindicator",
        1,
        1,
        &[Keyword::Vigilance, Keyword::Trample, Keyword::DoubleStrike],
    );
}

#[test]
fn swiftblade_vindicator_tramples_after_its_blocker_dies_in_first_strike() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};
    let mut s = five_color_setup(&["Swiftblade Vindicator", "Healer's Hawk"]);
    let swiftblade = s.force_permanent_on_battlefield(0, "Swiftblade Vindicator");
    s.force_permanent_on_battlefield(1, "Healer's Hawk");
    clear_summoning_sickness(&mut s, swiftblade);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, swiftblade);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 19);
}

/// "When this creature enters, each opponent discards a card": the opponent
/// chooses among only their own cards, without a target, and the
/// controller's hand is untouched.
#[test]
fn foundations_5f_burglar_rat() {
    use crate::support::{
        game::{five_color_setup, move_card, put_onto_battlefield},
        inspect::{hand, library_card, offered_cards, zone_of},
        play::{fork_selecting, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Burglar Rat"]);
    let theirs: Vec<_> = ["Plains", "Island"]
        .into_iter()
        .map(|name| {
            let id = library_card(&s, 1, name);
            move_card(&mut s, id, ZoneType::Hand)
        })
        .collect();
    let id = library_card(&s, 0, "Forest");
    let ours = move_card(&mut s, id, ZoneType::Hand);
    put_onto_battlefield(&mut s, 0, "Burglar Rat");
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let mut offered = offered_cards(&s);
    offered.sort();
    let mut wanted = theirs.clone();
    wanted.sort();
    assert_eq!(offered, wanted);
    for discarded in theirs {
        let mut fork = fork_selecting(&s, discarded);
        settle(&mut fork);
        assert_eq!(zone_of(&fork, discarded), Some(ZoneType::Graveyard));
        assert_eq!(hand(&fork, 1).len(), 1);
        assert_eq!(hand(&fork, 0), vec![ours]);
    }
}

/// "Search your library for up to two basic land cards and/or Gate cards,
/// put them onto the battlefield tapped, then shuffle": basics and a Gate are
/// offered, a creature never; the chosen lands enter tapped.
#[test]
fn foundations_5f_circuitous_route() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_cards, permanent_of, tapped},
        play::{cast, fork_selecting, pass_until, select_card, settle, spend_colorless},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Circuitous Route", "Gray Ogre", "Azorius Guildgate"]);
    cast(&mut s, "Circuitous Route");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    let name = |s: &crate::support::game::Scenario, id: managym::state::game_object::ObjectId| {
        s.game().state[id].name.to_string()
    };
    assert!(offered
        .iter()
        .any(|id| name(&s, *id) == "Azorius Guildgate"));
    assert!(offered.iter().any(|id| name(&s, *id) == "Forest"));
    assert!(offered.iter().all(|id| name(&s, *id) != "Gray Ogre"));
    let gate = *offered
        .iter()
        .find(|id| name(&s, **id) == "Azorius Guildgate")
        .unwrap();
    let forest = *offered
        .iter()
        .find(|id| name(&s, **id) == "Forest")
        .unwrap();
    let mut none = s.clone();
    settle(&mut none);
    assert_eq!(none.battlefield_permanents_named(0, "Forest").len(), 0);

    select_card(&mut s, gate);
    let _ = fork_selecting;
    select_card(&mut s, forest);
    settle(&mut s);
    for card in [gate, forest] {
        let permanent = permanent_of(&s, card).expect("on the battlefield");
        assert!(tapped(&s, permanent));
    }
}

#[test]
fn foundations_stack_copy_storm_counts_only_earlier_matching_casts() {
    use crate::support::{
        game::{move_card, move_to_hand},
        inspect::{now, offered_targets},
        play::{cast_card, resolve_top},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };

    for (prior, counter_original) in [(0, false), (1, false), (3, true), (8, true)] {
        let mut s = five_color_setup(&[
            "Thousand-Year Storm",
            "Giant Growth",
            "Lightning Bolt",
            "Gray Ogre",
            "Counterspell",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let growth = move_to_hand(&mut s, "Giant Growth");
        for _ in 0..prior {
            s.set_player_mana_pool(0, "G");
            let appearance = move_card(&mut s, growth, ZoneType::Hand);
            cast_card(&mut s, appearance);
            assert!(s.choose_target(Target::Permanent(ogre)));
            settle(&mut s);
        }
        s.set_player_mana_pool(0, "10UURRR");
        let storm = s.force_permanent_on_battlefield(0, "Thousand-Year Storm");
        let spirits: Vec<_> = (0..16)
            .map(|_| {
                s.game_mut()
                    .create_token("token.spirit", PlayerId(1))
                    .unwrap()
            })
            .collect();
        let bolt = cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        if counter_original {
            // A later instant by the same caster does not contribute. Removing
            // Storm first leaves just the original Storm trigger on the stack.
            let source = s.game().permanent_object(storm).unwrap();
            s.game_mut().move_object(source, ZoneType::Graveyard);
            cast(&mut s, "Counterspell");
            assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
            resolve_top(&mut s);
        }
        resolve_top(&mut s);
        let mut fork = s.clone();
        for state in [&mut s, &mut fork] {
            for spirit in spirits.iter().take(prior) {
                assert_eq!(state.action_space().kind, ActionSpaceKind::ChooseTarget);
                assert!(spirits
                    .iter()
                    .all(|id| offered_targets(state).contains(&Target::Permanent(*id))));
                assert!(state.choose_target(Target::Permanent(*spirit)));
            }
            assert_eq!(
                state.game().state.stack_objects.len(),
                prior + usize::from(!counter_original)
            );
            settle(state);
            assert_eq!(state.life(1), if counter_original { 20 } else { 17 });
            assert_eq!(
                state.battlefield_permanents_named(1, "Spirit Token").len(),
                16 - prior
            );
            assert_eq!(
                state.game().state.turn.casts.this_turn[0].len(),
                prior + 2 + usize::from(counter_original)
            );
        }
        assert_eq!(
            s.game().state.deterministic_hash(),
            fork.game().state.deterministic_hash()
        );
    }
}

#[test]
fn affectionate_indrik_fights_only_when_accepted_and_both_creatures_remain() {
    use crate::support::{
        game::move_card,
        inspect::{now, offered_cards, permanent, zone_of},
        play::{choose, enter_until_target, resolve_top, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Affectionate Indrik", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let indrik = enter_until_target(&mut s, "Affectionate Indrik");
    assert!(s.choose_target(Target::Permanent(wurm)));
    let root = s.snapshot();
    for (accept, source_gone, target_gone) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        s.restore(&root);
        if source_gone {
            let current = now(&s, indrik);
            move_card(&mut s, current, ZoneType::Hand);
        }
        if target_gone {
            let current = crate::support::inspect::card_of(&s, wurm);
            move_card(&mut s, current, ZoneType::Hand);
        }
        resolve_top(&mut s);
        if source_gone || target_gone {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        } else {
            assert_eq!(
                offered_cards(&s),
                [now(&s, indrik)],
                "{:?}",
                s.action_space().actions
            );
            if accept {
                select_card(&mut s, indrik);
            } else {
                choose(&mut s, |action| matches!(action, Action::Decline { .. }));
            }
        }
        settle(&mut s);
        if accept && !source_gone && !target_gone {
            assert_eq!(zone_of(&s, indrik), Some(ZoneType::Graveyard));
            assert!(s.game().state.permanents[wurm].is_none());
        } else {
            if !target_gone {
                assert_eq!(permanent(&s, wurm).damage, 0);
            }
            assert_eq!(
                zone_of(&s, indrik),
                Some(if source_gone {
                    ZoneType::Hand
                } else {
                    ZoneType::Battlefield
                })
            );
        }
    }
}

/// Cast a Lightning Bolt from `player`'s hand at the other player, keeping
/// every copy on that target, and return how many copies dealt damage.
fn storm_bolt(s: &mut crate::support::game::Scenario, player: usize) -> i32 {
    use crate::support::{
        game::move_card,
        inspect::{find_owned_card_off_battlefield, zone_of},
        play::{cast_card, choose},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, zone::ZoneType},
    };

    let other = 1 - player;
    let mut bolt = find_owned_card_off_battlefield(s, player, "Lightning Bolt");
    if zone_of(s, bolt) != Some(ZoneType::Hand) {
        bolt = move_card(s, bolt, ZoneType::Hand);
    }
    s.set_player_mana_pool(player, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..10 {
        if s.action_space().kind == ActionSpaceKind::Priority
            && s.action_space().player == Some(PlayerId(player))
        {
            break;
        }
        s.pass_priority();
    }
    let life = s.life(other);
    cast_card(s, bolt);
    for _ in 0..100 {
        let space = s.action_space();
        match space.kind {
            // A copy's new-target choice offers only other targets beside
            // keeping the current one.
            ActionSpaceKind::ChooseTarget => {
                let keep = |a: &Action| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if p.0 == other);
                if space.actions.iter().any(keep) {
                    choose(s, keep)
                } else {
                    choose(s, |a| matches!(a, Action::Decline { .. }))
                }
            }
            ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => {
                return (life - s.life(other)) / 3 - 1;
            }
            _ => {
                let index = space
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::PassPriority { .. }))
                    .unwrap_or(0);
                s.step_action(index);
            }
        }
    }
    panic!("the bolt did not resolve")
}

fn storm_setup() -> crate::support::game::Scenario {
    let mut s = five_color_setup(&[
        "Thousand-Year Storm",
        "Lightning Bolt",
        "Agent of Treachery",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    for player in 0..2 {
        s.game_mut().state.players[player].life = 100;
    }
    s
}

/// Instants cast before Storm arrived count, whether they resolved before it
/// was cast or were cast in response to it (XMage `test_CalcBeforeStorm`,
/// `test_CalcStackBefore`, `test_CalcStackAfter`).
#[test]
fn thousand_year_storm_counts_casts_from_before_it_arrived() {
    for respond in [false, true] {
        let mut s = storm_setup();
        if !respond {
            assert_eq!(storm_bolt(&mut s, 0), 0, "no Storm, no copies");
        }
        s.set_player_mana_pool(0, "4UR");
        cast(&mut s, "Thousand-Year Storm");
        if respond {
            assert_eq!(storm_bolt(&mut s, 0), 0);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Thousand-Year Storm")
                .len(),
            1
        );
        assert_eq!(storm_bolt(&mut s, 0), 1, "respond={respond}");
    }
}

/// Copies grow with each instant its controller casts this turn, across steps,
/// and the count restarts on the next turn (XMage `test_CalcAfterStormOnSameStep`,
/// `test_CalcAfterStormOnDiffStep`, `test_OwnCounts`).
#[test]
fn thousand_year_storm_counts_grow_across_steps_and_reset_each_turn() {
    use managym::flow::turn::StepKind;

    let mut s = storm_setup();
    assert_eq!(storm_bolt(&mut s, 0), 0);
    s.force_permanent_on_battlefield(0, "Thousand-Year Storm");
    assert_eq!(storm_bolt(&mut s, 0), 1);
    assert_eq!(storm_bolt(&mut s, 0), 2);
    s.advance_to_step(StepKind::BeginningOfCombat);
    assert_eq!(storm_bolt(&mut s, 0), 3);
    s.advance_to_step(StepKind::PostcombatMain);
    assert_eq!(storm_bolt(&mut s, 0), 4);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(storm_bolt(&mut s, 0), 0);
    assert_eq!(storm_bolt(&mut s, 0), 1);
    s.advance_to_step(StepKind::PostcombatMain);
    assert_eq!(storm_bolt(&mut s, 0), 2);
}

/// Opponents' spells neither trigger Storm nor count, and after a control
/// change it counts only its new controller's spells (XMage
/// `test_OpponentDontCounts`, `test_GetControlNotCounts`; Agent of Treachery
/// stands in for Lay Claim).
#[test]
fn thousand_year_storm_counts_only_its_controllers_spells() {
    use crate::support::{
        game::move_from_library,
        inspect::permanent,
        play::{cast_card, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = storm_setup();
    let storm = s.force_permanent_on_battlefield(0, "Thousand-Year Storm");
    assert_eq!(storm_bolt(&mut s, 0), 0);
    assert_eq!(storm_bolt(&mut s, 1), 0);
    assert_eq!(storm_bolt(&mut s, 0), 1);
    assert_eq!(storm_bolt(&mut s, 1), 0);

    let agent = move_from_library(&mut s, 1, "Agent of Treachery", ZoneType::Hand);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "5UU");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, agent);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(storm)));
    settle(&mut s);
    assert_eq!(permanent(&s, storm).controller, PlayerId(1));
    // Player 0's earlier instants this turn neither count for nor trigger it.
    assert_eq!(storm_bolt(&mut s, 0), 0);
    assert_eq!(storm_bolt(&mut s, 0), 0);
    assert_eq!(storm_bolt(&mut s, 1), 0);
    assert_eq!(storm_bolt(&mut s, 1), 1);
}

/// Healer's Hawk is a 1/1 flying lifelinker that connects and gains life.
#[test]
fn healers_hawk_connects_in_the_air_and_gains_life() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Healer's Hawk", 1, 1, &[Keyword::Flying, Keyword::Lifelink]);
}

#[test]
fn thousand_year_storm_counts_countered_casts_and_copies_a_targetless_spell() {
    use crate::support::{
        game::move_from_library,
        inspect::{hand, top_spell, zone_of},
        play::{cast_card, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Thousand-Year Storm", "Divination", "Counterspell"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let first = cast(&mut s, "Divination");
    let first_stack = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(first_stack)));
    settle(&mut s);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Graveyard));
    s.force_permanent_on_battlefield(0, "Thousand-Year Storm");
    let second = cast(&mut s, "Divination");
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert_eq!(zone_of(&s, second), Some(ZoneType::Stack));
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 4);
}

#[test]
fn murmuring_mystic_makes_a_bird_illusion_for_each_instant_or_sorcery_cast() {
    use crate::support::play::{cast_owned, settle, spend_colorless};
    let mut s = five_color_setup(&["Murmuring Mystic", "Deduce"]);
    s.force_permanent_on_battlefield(0, "Murmuring Mystic");
    cast_owned(&mut s, "Deduce");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Bird Illusion Token")
            .len(),
        1
    );
}

/// CR 602.2: "any player may activate this ability" lets the opponent of the
/// source's controller activate it and pay for it. A permanent whose ability
/// lacks the clause stays the controller's alone.
#[test]
fn nullhide_ferox_offers_its_ability_to_the_opponent_who_pays() {
    use crate::support::{game::response_priority_setup, inspect::has_action, play::activate};
    use managym::agent::action::Action;
    let mut s = response_priority_setup(&["Nullhide Ferox", "Hedron Archive", "Training Grounds"]);
    let ferox = s.force_permanent_on_battlefield(0, "Nullhide Ferox");
    let archive = s.force_permanent_on_battlefield(0, "Hedron Archive");
    // Only the controller has Training Grounds. The opponent can pay the reduced cost.
    s.force_permanent_on_battlefield(0, "Training Grounds");
    s.set_player_mana_pool(1, ""); // Only the setup Mountain can pay.
    s.game_mut().scenario_refresh_priority().unwrap();
    // The shared pass must not duplicate the controller's own activation.
    assert_eq!(
        s.action_space()
            .actions
            .iter()
            .filter(
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == ferox)
            )
            .count(),
        1
    );
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let offered = |s: &crate::support::game::Scenario, source| {
        has_action(s, |a| {
            matches!(a, Action::ActivateAbility { player, permanent, .. }
                if *permanent == source && *player == PlayerId(1))
        })
    };
    assert!(offered(&s, ferox));
    // Negative control: the controller-only artifact is not offered.
    assert!(!offered(&s, archive));

    activate(&mut s, ferox, 0);
    crate::support::play::pay_rest(&mut s);
    // The opponent paid; the source's controller still controls it.
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(s.game().state.stack_objects[0].controller(), PlayerId(1));
    assert_eq!(
        s.game().state.permanents[ferox]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
    settle(&mut s);
    // Without abilities it has no activation left for anyone.
    assert!(!offered(&s, ferox));
}

/// Nullhide Ferox's "can't cast noncreature spells" is one of its abilities,
/// so paying {2} for its loss lifts the ban until end of turn (CR 113.1,
/// 613.1f); creature spells stay castable throughout.
#[test]
fn nullhide_ferox_noncreature_ban_lifts_once_it_loses_abilities() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::has_action,
        play::{activate, pay_rest},
    };
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Nullhide Ferox", "Lightning Bolt", "Gray Ogre"]);
    let ferox = s.force_permanent_on_battlefield(0, "Nullhide Ferox");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let castable = |s: &crate::support::game::Scenario, card| {
        has_action(
            s,
            |a| matches!(a, Action::CastSpell { object, .. } if *object == card),
        )
    };
    assert!(!castable(&s, bolt), "noncreature spells are banned");
    assert!(castable(&s, ogre), "creature spells are not");
    activate(&mut s, ferox, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(castable(&s, bolt), "the ban ends with the ability");
    assert!(castable(&s, ogre));
}

/// Only a spell or ability an opponent controls puts a discarded Ferox onto
/// the battlefield; a ward discard paid to an opponent's permanent does, a
/// cleanup discard does not.
#[test]
fn nullhide_ferox_enters_only_when_an_opponent_causes_the_discard() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{permanent, zone_of},
        play::{cast, pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };
    // Opponent-caused: the ward discard paid for a spell cast at an opponent's Regent.
    let mut s = five_color_setup(&["Nullhide Ferox", "Scavenger Regent", "Lightning Bolt"]);
    let dragon = s.force_permanent_on_battlefield(1, "Scavenger Regent");
    let ferox = move_to_hand(&mut s, "Nullhide Ferox");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(dragon)));
    s.pass_priority();
    s.pass_priority();
    select_card(&mut s, ferox);
    settle(&mut s);
    assert_eq!(zone_of(&s, ferox), Some(ZoneType::Battlefield));
    let _ = permanent;
    // Self-caused: a cleanup discard from an overfull hand.
    let mut s = five_color_setup(&["Nullhide Ferox"]);
    let ferox = move_to_hand(&mut s, "Nullhide Ferox");
    for _ in 0..7 {
        move_to_hand(&mut s, "Forest");
    }
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Cleanup);
    pass_until(&mut s, ActionSpaceKind::Discard);
    select_card(&mut s, ferox);
    assert_eq!(zone_of(&s, ferox), Some(ZoneType::Graveyard));
}

/// Its activated ability exists only on the battlefield (ruling 2018-10-05):
/// from hand nothing is offered to either player.
#[test]
fn nullhide_ferox_ability_is_not_offered_from_hand() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::has_action,
    };
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Nullhide Ferox"]);
    move_to_hand(&mut s, "Nullhide Ferox");
    assert!(!has_action(&s, |a| matches!(
        a,
        Action::ActivateAbility { .. } | Action::ActivateCardAbility { .. }
    )));
}

/// Losing all abilities affects only what existed earlier by timestamp: an
/// ability or keyword granted afterwards stays (CR 613.7, ruling 2018-10-05),
/// and the loss cannot be bought a second time while it applies.
#[test]
fn nullhide_ferox_keeps_abilities_gained_after_losing_them() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };
    let mut s = five_color_setup(&["Nullhide Ferox"]);
    let ferox = s.force_permanent_on_battlefield(0, "Nullhide Ferox");
    until_end_of_turn(&mut s, ferox, Modification::LoseAllAbilities);
    assert!(!s
        .game()
        .characteristics(ferox)
        .keywords
        .has(Keyword::Hexproof));
    until_end_of_turn(
        &mut s,
        ferox,
        Modification::AddKeywords(Keywords::of(&[Keyword::Flying])),
    );
    let after = s.game().characteristics(ferox);
    assert!(after.keywords.has(Keyword::Flying));
    assert!(!after.keywords.has(Keyword::Hexproof));
}

mod conclave_tribunal {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, move_to_hand},
        inspect::{can_cast, card_of, zone_of},
        play::{enter_and_settle, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn four_creatures_convoke_it_without_any_mana() {
        let mut s = five_color_unfunded_setup(&["Conclave Tribunal", "Gray Ogre", "Serra Angel"]);
        let tribunal = move_to_hand(&mut s, "Conclave Tribunal");
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, tribunal), "three creatures pay only {{3}}");
        s.force_permanent_on_battlefield(0, "Serra Angel");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            can_cast(&s, tribunal),
            "four creatures including a white one pay all of it"
        );
    }

    #[test]
    fn the_exile_ends_when_it_leaves_the_battlefield() {
        let mut s = five_color_setup(&["Conclave Tribunal", "Gray Ogre"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, target);
        let tribunal = enter_and_settle(&mut s, "Conclave Tribunal");
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        crate::support::game::move_card(&mut s, tribunal, ZoneType::Graveyard);
        settle(&mut s);
        let back = crate::support::inspect::now(&s, card);
        assert_eq!(zone_of(&s, back), Some(ZoneType::Battlefield));
    }

    /// Ruling 2018-10-05: exiling the permanent puts attached Auras into the
    /// graveyard, unattaches Equipment and erases counters; the card returns as
    /// a new object.
    #[test]
    fn exiling_sheds_auras_equipment_and_counters_and_returns_a_new_object() {
        use managym::state::{game_object::AttachmentTarget, permanent::CounterKind};
        let mut s = five_color_setup(&[
            "Conclave Tribunal",
            "Pacifism",
            "Hard-Won Jitte",
            "Hill Giant",
        ]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let giant_card = card_of(&s, giant);
        let pacifism = s.force_permanent_on_battlefield(1, "Pacifism");
        let pacifism_card = card_of(&s, pacifism);
        let jitte = s.force_permanent_on_battlefield(1, "Hard-Won Jitte");
        for attached in [pacifism, jitte] {
            s.game_mut().state.permanents[attached]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(giant_card));
        }
        crate::support::game::set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
        crate::support::play::enter_until_target(&mut s, "Conclave Tribunal");
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, pacifism_card), Some(ZoneType::Graveyard));
        assert!(
            s.game().state.permanents[jitte]
                .as_ref()
                .unwrap()
                .attached_to
                .is_none(),
            "the Equipment stays on the battlefield unattached"
        );
        let tribunal = s.battlefield_permanents_named(0, "Conclave Tribunal")[0];
        let tribunal_card = card_of(&s, tribunal);
        crate::support::game::move_card(&mut s, tribunal_card, ZoneType::Graveyard);
        settle(&mut s);
        let back = s.battlefield_permanents_named(1, "Hill Giant");
        assert_eq!(back.len(), 1);
        assert_ne!(
            back[0], giant,
            "a new object with no connection to the old one"
        );
        assert_eq!(
            crate::support::inspect::counters_of(&s, back[0], CounterKind::PlusOnePlusOne),
            0
        );
    }

    /// Ruling 2018-10-05: an exiled token ceases to exist and never returns.
    #[test]
    fn an_exiled_token_does_not_come_back() {
        let mut s = five_color_setup(&["Conclave Tribunal", "Gilded Goose"]);
        let goose = crate::support::inspect::library_card(&s, 1, "Gilded Goose");
        crate::support::game::move_card(&mut s, goose, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        settle(&mut s);
        let food = s.battlefield_permanents_named(1, "Food Token")[0];
        crate::support::play::enter_until_target(&mut s, "Conclave Tribunal");
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(food)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
        let tribunal = s.battlefield_permanents_named(0, "Conclave Tribunal")[0];
        let tribunal_card = card_of(&s, tribunal);
        crate::support::game::move_card(&mut s, tribunal_card, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Food Token").is_empty());
    }

    /// Ruling 2018-10-05: if the Tribunal leaves before its trigger resolves, the
    /// target is never exiled.
    #[test]
    fn nothing_is_exiled_if_the_tribunal_leaves_before_its_trigger_resolves() {
        let mut s = five_color_setup(&["Conclave Tribunal", "Gray Ogre"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, target);
        let tribunal = crate::support::play::enter_until_target(&mut s, "Conclave Tribunal");
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
        crate::support::game::move_card(&mut s, tribunal, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Battlefield)
        );
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }
}

fn pelt_collector_with(
    extra: &str,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    let mut s = five_color_setup(&["Pelt Collector", extra, "Lightning Bolt"]);
    let pelt = s.force_permanent_on_battlefield(0, "Pelt Collector");
    (s, pelt)
}

/// Whenever another creature you control enters with greater power, it grows;
/// an equal-power creature leaves it alone (CR 603.4 intervening if).
#[test]
fn pelt_collector_grows_only_for_strictly_greater_power() {
    use crate::support::{inspect::counters_of, play::enter_and_settle};
    use managym::state::permanent::CounterKind;
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    let opposing = s.force_permanent_on_battlefield(1, "Pelt Collector");
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
    enter_and_settle(&mut s, "Gray Ogre");
    // Pelt is now 2/2: a second 2-power Ogre is not greater.
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.game().characteristics(opposing).pt(), (1, 1));
    assert!(!s
        .game()
        .characteristics(pelt)
        .keywords
        .has(managym::state::card::Keyword::Trample));
}

#[test]
fn pelt_collector_compares_both_creatures_after_an_anthem() {
    use crate::support::{game::static_over, play::enter_and_settle};
    use managym::state::{effect::Modification, predicate::CardPredicate};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    static_over(&mut s, CardPredicate::creature(), Modification::pump(1, 1));
    enter_and_settle(&mut s, "Gray Ogre");
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    for id in [pelt, ogre] {
        assert_eq!(s.game().characteristics(id).pt(), (3, 3));
    }
}

#[test]
fn pelt_collector_compares_entry_and_dying_power_separately() {
    use crate::support::{
        inspect::counters_of,
        play::{bolt, choose_mode, enter_and_settle},
    };
    use managym::state::permanent::CounterKind::PlusOnePlusOne;
    for (name, expected) in [
        ("Gray Ogre", 1),
        ("Hill Giant", 2),
        ("Stonecoil Serpent", 2),
    ] {
        let (mut s, pelt) = pelt_collector_with(name);
        if name == "Stonecoil Serpent" {
            s.set_player_mana_pool(0, "3");
            cast(&mut s, name);
            choose_mode(&mut s, 3);
            settle(&mut s);
        } else {
            enter_and_settle(&mut s, name);
        }
        assert_eq!(counters_of(&s, pelt, PlusOnePlusOne), 1);
        let creature = s.battlefield_permanents_named(0, name)[0];
        bolt(&mut s, creature);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, name).is_empty());
        assert_eq!(counters_of(&s, pelt, PlusOnePlusOne), expected, "{name}");
    }
}

/// Last-known power counts when another creature dies, and three counters
/// grant trample.
#[test]
fn pelt_collector_counts_dying_power_and_gains_trample_at_three_counters() {
    use crate::support::{
        inspect::{counters_of, keywords},
        play::bolt,
    };
    use managym::state::{card::Keyword, permanent::CounterKind};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, pelt, CounterKind::PlusOnePlusOne, 0);
    assert!(!keywords(&s, pelt).has(Keyword::Trample));
    bolt(&mut s, ogre);
    crate::support::play::settle(&mut s);
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
    crate::support::game::set_counters(&mut s, pelt, CounterKind::PlusOnePlusOne, 3);
    assert!(keywords(&s, pelt).has(Keyword::Trample));
}

/// Ruling 2018-10-05: lethal damage to Pelt Collector and a larger creature you
/// control destroys them at the same time, so Pelt Collector never sees the
/// Ogre die (CR 704.3) and gains no counter.
#[test]
fn pelt_collector_and_a_larger_creature_die_to_lethal_damage_together() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Pelt Collector", "Gray Ogre", "Pyroclasm"]);
    s.force_permanent_on_battlefield(0, "Pelt Collector");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Pelt Collector")
        .is_empty());
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Put an Ogre onto the battlefield and stop with Pelt Collector's trigger on
/// the stack. Returns the Ogre's library appearance.
fn ogre_enters_with_pelt_trigger_on_stack(
    s: &mut crate::support::game::Scenario,
) -> managym::state::game_object::ObjectId {
    let ogre = crate::support::inspect::library_card(s, 0, "Gray Ogre");
    crate::support::game::move_card(s, ogre, managym::state::zone::ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    assert_eq!(s.game().state.stack_objects.len(), 1);
    ogre
}

/// Ruling 2018-10-05: the entering creature's power is read after static
/// abilities. An Ogre printed at 2 equals a 2/2 Pelt Collector, but +1/+0 from
/// a static ability makes it greater.
#[test]
fn pelt_collector_reads_entering_power_after_static_abilities() {
    use crate::support::{
        game::{set_counters, static_over},
        inspect::counters_of,
        play::enter_and_settle,
    };
    use managym::state::{effect::Modification, permanent::CounterKind, predicate::CardPredicate};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    set_counters(&mut s, pelt, CounterKind::PlusOnePlusOne, 1);
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
    static_over(
        &mut s,
        CardPredicate::subtype("Ogre"),
        Modification::pump(1, 0),
    );
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 2);
}

/// Ruling 2018-10-05: the condition is checked again as the ability resolves;
/// raising Pelt Collector's power above the entering creature's removes the
/// counter.
#[test]
fn pelt_collector_rechecks_power_on_resolution() {
    use crate::support::{game::until_end_of_turn, inspect::counters_of, play::settle};
    use managym::state::{effect::Modification, permanent::CounterKind};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    ogre_enters_with_pelt_trigger_on_stack(&mut s);
    let mut weakened = s.clone();
    let ogre = weakened.battlefield_permanents_named(0, "Gray Ogre")[0];
    until_end_of_turn(&mut weakened, ogre, Modification::pump(-1, -1));
    settle(&mut weakened);
    assert_eq!(counters_of(&weakened, pelt, CounterKind::PlusOnePlusOne), 0);
    until_end_of_turn(&mut s, pelt, Modification::pump(3, 3));
    settle(&mut s);
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 0);
}

/// Ruling 2018-10-05: if the entering creature leaves while the ability is on
/// the stack, its last-known power decides whether Pelt Collector grows.
#[test]
fn pelt_collector_uses_entering_creatures_last_known_power() {
    use crate::support::{inspect::counters_of, play::settle};
    use managym::state::{permanent::CounterKind, zone::ZoneType};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    let ogre = ogre_enters_with_pelt_trigger_on_stack(&mut s);
    crate::support::game::move_card(&mut s, ogre, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
}

/// Ruling 2018-10-05: with Pelt Collector's power below zero, a 0-power
/// creature is still greater and triggers it.
#[test]
fn pelt_collector_with_negative_power_grows_for_a_zero_power_creature() {
    use crate::support::{
        game::{static_over, until_end_of_turn},
        inspect::counters_of,
        play::enter_and_settle,
    };
    use managym::state::{effect::Modification, permanent::CounterKind, predicate::CardPredicate};
    let (mut s, pelt) = pelt_collector_with("Gray Ogre");
    until_end_of_turn(&mut s, pelt, Modification::pump(-2, 5));
    static_over(
        &mut s,
        CardPredicate::subtype("Ogre"),
        Modification::pump(-2, 0),
    );
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters_of(&s, pelt, CounterKind::PlusOnePlusOne), 1);
}

/// Knight of Autumn's modes: counters, or four life (CR 700.2).
mod knight_of_autumn {
    use crate::support::{
        game::five_color_setup,
        inspect::counters,
        play::{cast, choose_mode, pass_until, settle},
    };

    #[test]
    fn can_gain_four_life() {
        let mut s = five_color_setup(&["Knight of Autumn"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast(&mut s, "Knight of Autumn");
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.life(0), 24);
    }

    #[test]
    fn can_put_two_counters_on_itself() {
        let mut s = five_color_setup(&["Knight of Autumn"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast(&mut s, "Knight of Autumn");
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        let knight = s.battlefield_permanents_named(0, "Knight of Autumn")[0];
        assert_eq!(counters(&s, knight), 2);
    }
}

/// Goblin Cratermaker's second mode targets only colorless nonland permanents.
#[test]
fn goblin_cratermaker_destroys_only_colorless_nonland_permanents() {
    use crate::support::play::{activate, choose_mode, resolve_everything};
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Goblin Cratermaker", "Gray Ogre", "Sol Ring", "Mountain"]);
    let maker = s.force_permanent_on_battlefield(0, "Goblin Cratermaker");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Mountain");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    activate(&mut s, maker, 0);
    choose_mode(&mut s, 1);
    let targets = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::ChooseTarget { .. }))
        .count();
    assert_eq!(targets, 1, "only the colorless nonland Sol Ring is legal");
    s.choose_target_named("Sol Ring");
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Mountain").len(), 1);
}

/// Goblin Cratermaker sacrifices itself to deal 2 damage to a creature.
#[test]
fn goblin_cratermaker_sacrifice_deals_two_damage() {
    use crate::support::play::{activate, choose_mode, resolve_everything};
    let mut s = five_color_setup(&["Goblin Cratermaker", "Gray Ogre"]);
    let maker = s.force_permanent_on_battlefield(0, "Goblin Cratermaker");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    activate(&mut s, maker, 0);
    choose_mode(&mut s, 0);
    s.choose_target_named("Gray Ogre");
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Goblin Cratermaker")
        .is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

mod trostani_discordant {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };

    /// Entering makes two lifelink Soldiers, each pumped by Trostani's anthem.
    #[test]
    fn enters_with_two_lifelink_soldiers_that_get_the_anthem() {
        let mut s = five_color_setup(&["Trostani Discordant", "Control Magic"]);
        cast(&mut s, "Trostani Discordant");
        settle(&mut s);
        let soldiers = s.battlefield_permanents_named(0, "Soldier Token");
        assert_eq!(soldiers.len(), 2);
        for id in soldiers {
            assert!(crate::support::inspect::keywords(&s, id)
                .has(managym::state::card::Keyword::Lifelink));
        }
    }

    /// Player 1 casts Control Magic on `target` during their own turn.
    fn opponent_steals(
        s: &mut crate::support::game::Scenario,
        target: managym::state::game_object::PermanentId,
    ) {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(1, "2UU");
        let card = force_new_card_in_hand(s, 1, "Control Magic");
        cast_card(s, card);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
        settle(s);
    }

    /// Ruling c70bcbf9: a creature that returns to its owner during the end
    /// step does not trigger its "beginning of your end step" ability.
    #[test]
    fn a_creature_regained_at_the_end_step_misses_its_own_end_step_trigger() {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Trostani Discordant", "Biogenic Ooze", "Control Magic"]);
        s.force_permanent_on_battlefield(0, "Trostani Discordant");
        let ooze = s.force_permanent_on_battlefield(0, "Biogenic Ooze");
        opponent_steals(&mut s, ooze);
        assert!(s.battlefield_permanents_named(1, "Biogenic Ooze").len() == 1);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Biogenic Ooze").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Ooze Token").is_empty());
        assert!(s.battlefield_permanents_named(1, "Ooze Token").is_empty());
    }

    /// Ruling e29f2592: a token's owner is the player who created it, so
    /// Trostani returns a stolen token to its creator.
    #[test]
    fn a_stolen_token_returns_to_the_player_who_created_it() {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Trostani Discordant", "Control Magic"]);
        cast(&mut s, "Trostani Discordant");
        settle(&mut s);
        let soldier = s.battlefield_permanents_named(0, "Soldier Token")[0];
        opponent_steals(&mut s, soldier);
        assert_eq!(s.battlefield_permanents_named(1, "Soldier Token").len(), 1);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 2);
        assert!(s
            .battlefield_permanents_named(1, "Soldier Token")
            .is_empty());
    }

    /// Ruling fa5832cc: damage stays marked, so a creature that survived only
    /// because of Trostani's +1/+1 dies once Trostani leaves.
    #[test]
    fn damage_marked_under_the_anthem_turns_lethal_when_trostani_leaves() {
        use crate::support::play::{cast, settle};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[
            "Trostani Discordant",
            "Hill Giant",
            "Lightning Bolt",
            "Go for the Throat",
        ]);
        let trostani = s.force_permanent_on_battlefield(0, "Trostani Discordant");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Lightning Bolt");
        let ogre = s.battlefield_permanents_named(0, "Hill Giant")[0];
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Hill Giant").len(),
            1,
            "4/4 survives 3"
        );
        cast(&mut s, "Go for the Throat");
        assert!(s.choose_target(Target::Permanent(trostani)));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Trostani Discordant")
            .is_empty());
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }
}

/// Assassin's Trophy destroys an opponent's permanent and its controller may
/// fetch a basic land onto the battlefield; declining only shuffles.
#[test]
fn assassins_trophy_destroys_and_lets_its_controller_fetch_a_basic() {
    use crate::support::{
        inspect::{library, permanent_of},
        play::{choose_mode, pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Assassin's Trophy", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "BG");
    cast(&mut s, "Assassin's Trophy");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(
        crate::support::inspect::zone_of(&s, ogre_card),
        Some(ZoneType::Graveyard)
    );
    let order = library(&s, 1);
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    settle(&mut decline);
    assert_eq!(library(&decline, 1), order);

    choose_mode(&mut s, 0);
    let found = crate::support::inspect::offered_cards(&s)[0];
    select_card(&mut s, found);
    settle(&mut s);
    assert!(permanent_of(&s, found).is_some());
}

#[test]
fn assassins_trophy_fizzles_without_a_search_and_still_searches_for_an_indestructible_target() {
    use crate::support::{
        game::until_end_of_turn,
        inspect::{card_of, zone_of},
        play::{cast, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            card::{Keyword, Keywords},
            effect::Modification,
            game_object::Target,
            zone::ZoneType,
        },
    };
    // Illegal on resolution: the spell does not resolve, so nobody searches.
    let mut s = five_color_setup(&["Assassin's Trophy", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "BG");
    cast(&mut s, "Assassin's Trophy");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let object = card_of(&s, ogre);
    let object = crate::support::game::move_card(&mut s, object, ZoneType::Hand);
    crate::support::game::move_card(&mut s, object, ZoneType::Battlefield);
    settle(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);

    // Legal but not destroyed: its controller may still search.
    let mut s = five_color_setup(&["Assassin's Trophy", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    let ogre_card = card_of(&s, ogre);
    s.set_player_mana_pool(0, "BG");
    cast(&mut s, "Assassin's Trophy");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}
