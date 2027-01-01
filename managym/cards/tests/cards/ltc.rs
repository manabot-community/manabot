#[test]
fn crucible_legolas_grants_a_tap_trigger_to_the_target() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, keywords, zone_of},
        play::{attack_with, cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Legolas's Quick Reflexes",
        "Llanowar Elves",
        "Savannah Lions",
        "Gray Ogre",
    ]);
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, elf);
    let lion = s.force_permanent_on_battlefield(1, "Savannah Lions");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let lion_card = card_of(&s, lion);
    cast(&mut s, "Legolas's Quick Reflexes");
    assert!(s.choose_target(Target::Permanent(elf)));
    settle(&mut s);
    assert!(keywords(&s, elf).has(Keyword::Hexproof));
    assert!(keywords(&s, elf).has(Keyword::Reach));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, elf);
    assert!(s.choose_target(Target::Permanent(lion)));
    settle(&mut s);
    assert_eq!(zone_of(&s, lion_card), Some(ZoneType::Graveyard));
}

/// Galadriel's Dismissal: unkicked, one target creature phases out; kicked,
/// each creature the target player controls phases out instead.
#[test]
fn galadriels_dismissal_phases_out_one_creature_or_every_creature_when_kicked() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::game_object::{PlayerId, Target},
    };

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Galadriel's Dismissal", "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let lion = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Galadriel's Dismissal");
        choose(&mut s, |a| {
            if kicked {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if kicked {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        } else {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.game().is_phased_out(ogre));
        assert_eq!(s.game().is_phased_out(lion), kicked);
        assert!(!s.game().is_phased_out(mine));
    }
}

/// Galadriel's Dismissal: the phased-out creature phases back in during its
/// controller's next untap step (CR 502.1).
#[test]
fn galadriels_dismissal_creature_phases_in_at_its_controllers_untap() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, resolve_top, spend_colorless},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::game_object::Target};

    let mut s = five_color_setup(&["Galadriel's Dismissal", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Galadriel's Dismissal");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().is_phased_out(ogre));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().is_phased_out(ogre));
}

fn forth_eorlingas(x: usize) -> crate::support::game::Scenario {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, mana::Color};
    let mut s = five_color_setup(&[
        "Forth Eorlingas!",
        "Gray Ogre",
        "Giant Spider",
        "Palace Jailer",
        "Fencing Ace",
    ]);
    cast(&mut s, "Forth Eorlingas!");
    choose_mode(&mut s, x);
    spend_colorless(&mut s);
    settle(&mut s);
    crate::assert_creature_tokens(
        &s,
        "Human Knight",
        x,
        (2, 2),
        &[Color::Red],
        &[Keyword::Haste, Keyword::Trample],
    );
    assert_eq!(s.game().state.monarch, None);
    s
}

#[test]
fn forth_eorlingas_batches_knights_then_draws_and_transfers() {
    use crate::support::{
        inspect::hand,
        play::{attack_with, attack_with_group, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};
    let mut s = forth_eorlingas(2);
    let knights = s.battlefield_permanents_named(0, "Human Knight Token");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with_group(&mut s, &knights);
    s.advance_to_step(StepKind::CombatDamage);
    s.assert_life(1, 16);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(s.game().state.monarch, None);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    s.advance_to_step(StepKind::End);
    let before = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    let mut lethal = s.clone();
    lethal.game_mut().scenario_set_life(PlayerId(0), 2);
    lethal.advance_to_step(StepKind::EndOfCombat);
    lethal.assert_winner(1);
    assert_eq!(lethal.game().state.monarch, Some(PlayerId(0)));
    s.advance_to_step(StepKind::CombatDamage);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(1)));
}

#[test]
fn forth_eorlingas_zero_rewards_only_player_damage_this_turn() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};
    let mut s = forth_eorlingas(0);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let mut blocked = s.clone();
    blocked.force_permanent_on_battlefield(1, "Giant Spider");
    blocked.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut blocked, ogre);
    blocked.advance_to_step(StepKind::DeclareBlockers);
    blocked.declare_block();
    blocked.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(blocked.game().state.monarch, None);
    let mut late = s.clone();
    late.advance_to_active_step(1, StepKind::Main);
    for (line, expected) in [(&mut s, Some(PlayerId(0))), (&mut late, None)] {
        line.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(line, ogre);
        line.advance_to_step(StepKind::EndOfCombat);
        line.assert_life(1, 18);
        assert_eq!(line.game().state.monarch, expected);
    }
}

#[test]
fn forth_eorlingas_each_damage_step_triggers_even_after_the_first_crown() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};
    let mut s = forth_eorlingas(0);
    let ace = s.force_permanent_on_battlefield(0, "Fencing Ace");
    clear_summoning_sickness(&mut s, ace);
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ace);
    for life in [19, 18] {
        s.advance_until(
            |line| line.life(1) == life,
            format!("missing hit to {life}"),
        );
        assert_eq!(s.current_step(), StepKind::CombatDamage);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    }
}

#[test]
fn forth_eorlingas_draw_survives_jailer_and_exiled_knight_ceases() {
    use crate::support::{
        game::enters_battlefield_with_triggers,
        inspect::hand,
        play::{attack_with, settle, stack_departures},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};
    let mut s = forth_eorlingas(1);
    let knight = s.battlefield_permanents_named(0, "Human Knight Token")[0];
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, knight);
    s.advance_to_step(StepKind::End);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    let before = hand(&s, 0).len();
    enters_battlefield_with_triggers(&mut s, 1, "Palace Jailer");
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(1)));
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert!(s
        .battlefield_permanents_named(0, "Human Knight Token")
        .is_empty());
    enters_battlefield_with_triggers(&mut s, 0, "Palace Jailer");
    stack_departures(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    assert!(s
        .battlefield_permanents_named(0, "Human Knight Token")
        .is_empty());
}

#[test]
fn relic_of_sauron_adds_two_mixed_mana_and_loots() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::hand,
        play::{activate, choose_mode, settle},
    };

    let mut mixes = Vec::new();
    for mode in 0..6 {
        let mut s = five_color_unfunded_setup(&["Relic of Sauron"]);
        let relic = s.force_permanent_on_battlefield(0, "Relic of Sauron");
        s.allow_priority_floats();
        activate(&mut s, relic, 0);
        assert_eq!(s.action_space().actions.len(), 6);
        choose_mode(&mut s, mode);
        let pool = &s.game().state.players[0].mana_pool.mana;
        assert_eq!(pool[1] + pool[2] + pool[3], 2);
        mixes.push((pool[1], pool[2], pool[3]));
    }
    mixes.sort();
    assert_eq!(
        mixes,
        [
            (0, 0, 2),
            (0, 1, 1),
            (0, 2, 0),
            (1, 0, 1),
            (1, 1, 0),
            (2, 0, 0)
        ]
    );

    let mut s = five_color_unfunded_setup(&["Relic of Sauron", "Plains", "Plains", "Plains"]);
    let relic = s.force_permanent_on_battlefield(0, "Relic of Sauron");
    s.set_player_mana_pool(0, "3");
    s.game_mut().scenario_refresh_priority().unwrap();
    let before = hand(&s, 0).len();
    activate(&mut s, relic, 1);
    assert_eq!(s.game().state.stack_objects.len(), 1, "uses the stack");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

mod aragorn {
    use crate::support::{
        cards::walk_block_declaration,
        game::{clear_summoning_sickness, five_color_setup, Scenario},
        play::{attack_with, enter_and_settle, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;

    /// Attack with two defenders on the other side; return how many creatures
    /// the defender is still asked to block with.
    fn blockers_asked(monarch: bool, target: bool) -> usize {
        let mut s: Scenario = five_color_setup(&["Aragorn, King of Gondor", "Gray Ogre"]);
        let aragorn = s.force_permanent_on_battlefield(0, "Aragorn, King of Gondor");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, aragorn);
        s.game_mut().state.monarch = monarch.then_some(PlayerId(0));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, aragorn);
        if target {
            s.choose_target_named("Gray Ogre");
        }
        settle(&mut s);
        walk_block_declaration(&mut s).len()
    }

    /// Entering makes its controller the monarch (CR 726.1).
    #[test]
    fn entering_makes_you_the_monarch() {
        let mut s = five_color_setup(&["Aragorn, King of Gondor"]);
        enter_and_settle(&mut s, "Aragorn, King of Gondor");
        assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    }

    #[test]
    fn without_the_monarchy_only_the_target_is_stopped() {
        assert_eq!(blockers_asked(false, true), 1);
    }

    #[test]
    fn the_monarch_stops_every_creature_from_blocking() {
        assert_eq!(blockers_asked(true, true), 0);
        assert_eq!(blockers_asked(true, false), 0);
    }
}

/// An illegal target stops Aragorn's whole attack ability, even for the monarch: creatures
/// may still block.
#[test]
fn aragorn_king_of_gondor_with_a_vanished_target_leaves_blocking_open() {
    use crate::support::{
        cards::walk_block_declaration,
        game::{clear_summoning_sickness, five_color_setup, move_card},
        inspect::card_of,
        play::{attack_with, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Aragorn, King of Gondor", "Gray Ogre"]);
    let aragorn = s.force_permanent_on_battlefield(0, "Aragorn, King of Gondor");
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, aragorn);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, aragorn);
    assert!(s.choose_target(Target::Permanent(target)));
    let card = card_of(&s, target);
    move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(walk_block_declaration(&mut s).len(), 1);
}

mod eomer_king_of_rohan {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, now, permanent_of},
        play::{choose, enter_until_target, settle, target_opponent},
    };
    use managym::{
        agent::action::Action,
        state::game_object::{PlayerId, Target},
    };

    #[test]
    fn enters_with_a_counter_per_other_human_makes_a_monarch_and_hits_for_its_power() {
        let mut s = five_color_setup(&["Éomer, King of Rohan", "Renegade Rallier", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Renegade Rallier");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let eomer = enter_until_target(&mut s, "Éomer, King of Rohan");
        choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(0)),
                    ..
                }
            )
        });
        target_opponent(&mut s);
        settle(&mut s);
        let eomer = permanent_of(&s, now(&s, eomer)).expect("Éomer on the battlefield");
        assert_eq!(counters(&s, eomer), 1);
        assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
        assert_eq!(s.life(1), 17);
    }

    #[test]
    fn alone_it_enters_without_counters() {
        let mut s = five_color_setup(&["Éomer, King of Rohan"]);
        let eomer = enter_until_target(&mut s, "Éomer, King of Rohan");
        target_opponent(&mut s);
        target_opponent(&mut s);
        settle(&mut s);
        let eomer = permanent_of(&s, now(&s, eomer)).expect("Éomer on the battlefield");
        assert_eq!(counters(&s, eomer), 0);
        assert_eq!(s.game().state.monarch, Some(PlayerId(1)));
        assert_eq!(s.life(1), 18);
    }
}
