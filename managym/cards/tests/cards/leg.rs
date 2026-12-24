//! Legends card behavior.

#[test]
fn darkness_prevents_all_combat_damage_but_no_other() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, bolt, cast, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Darkness", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, ogre);
    cast(&mut s, "Darkness");
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 20);
    bolt(&mut s, giant);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

mod sylvan_library {
    use crate::support::game::Scenario;
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::game_object::{ObjectId, PlayerId};
    use managym::state::zone::ZoneType;

    /// Seat 0 with Sylvan Library, asked at its draw step whether to draw.
    pub(super) fn sylvan(life: i32) -> Scenario {
        use crate::support::game::five_color_setup;
        use managym::flow::turn::StepKind;

        let mut s = five_color_setup(&["Sylvan Library"]);
        s.force_permanent_on_battlefield(0, "Sylvan Library");
        s.game_mut().state.players[0].life = life;
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        while s.action_space().kind == ActionSpaceKind::Priority {
            s.pass_priority();
        }
        s
    }

    pub(super) fn zone(s: &Scenario, zone: ZoneType) -> Vec<ObjectId> {
        s.game()
            .state
            .zones
            .zone_objects(zone, PlayerId(0))
            .iter()
            .copied()
            .collect()
    }

    /// Choose the first offered cards until none is asked for.
    pub(super) fn select_all(s: &mut Scenario) -> Vec<ObjectId> {
        let mut chosen = Vec::new();
        while let Some(&card) = crate::support::inspect::offered_cards(s).first() {
            chosen.push(card);
            crate::support::play::select_card(s, card);
        }
        chosen
    }

    pub(super) fn pay(s: &mut Scenario, pay: bool) {
        crate::support::play::choose(s, |action| match action {
            Action::PayCost { .. } => pay,
            Action::Decline { .. } => !pay,
            _ => false,
        });
    }
}

#[test]
fn sylvan_library_offers_only_cards_drawn_this_turn_and_takes_life_or_a_card_back() {
    use managym::{
        agent::observation::Observation,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    use sylvan_library::{pay, sylvan, zone};

    let mut s = sylvan(20);
    let before = zone(&s, ZoneType::Hand);
    let library = zone(&s, ZoneType::Library).len();
    s.step_action(0);
    // Nothing can be cast between the draws and the choice.
    assert_ne!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::Priority
    );
    let hand = zone(&s, ZoneType::Hand);
    assert_eq!(hand.len(), before.len() + 2);
    // The draw-step card and the two more, never the opening hand.
    let offered = crate::support::inspect::offered_cards(&s);
    assert!(offered.len() >= 2 && offered.iter().all(|card| hand.contains(card)));
    let turn_start = hand.len() - 3;
    let obs = Observation::for_player(s.game(), PlayerId(0));
    let drawn: Vec<_> = obs
        .agent_cards
        .iter()
        .filter(|card| card.zone == ZoneType::Hand && card.drawn_this_turn)
        .map(|card| card.id)
        .collect();
    assert_eq!(drawn.len(), 3);
    for object in &hand[turn_start..] {
        assert!(drawn.contains(&(s.game().state[*object].id.0 as i32)));
    }
    assert!(offered
        .iter()
        .all(|card| !hand[..turn_start].contains(card)));
    crate::support::play::select_card(&mut s, offered[0]);
    let next = crate::support::inspect::offered_cards(&s)[0];
    crate::support::play::select_card(&mut s, next);
    // Which of the two is decided first.
    sylvan_library::select_all(&mut s);
    pay(&mut s, true);
    pay(&mut s, false);
    assert_eq!(s.game().state.players[0].life, 16);
    assert_eq!(zone(&s, ZoneType::Hand).len(), before.len() + 1);
    assert_eq!(zone(&s, ZoneType::Library).len(), library - 1);
}

#[test]
fn sylvan_library_can_be_declined() {
    use managym::state::zone::ZoneType;
    use sylvan_library::{sylvan, zone};

    let mut s = sylvan(20);
    let before = zone(&s, ZoneType::Hand).len();
    s.step_action(1);
    assert_eq!(zone(&s, ZoneType::Hand).len(), before);
    assert_eq!(s.game().state.players[0].life, 20);
}

#[test]
fn sylvan_library_without_four_life_puts_both_cards_back() {
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;
    use sylvan_library::{select_all, sylvan, zone};

    let mut s = sylvan(3);
    let before = zone(&s, ZoneType::Hand).len();
    s.step_action(0);
    select_all(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        sylvan_library::pay(&mut s, false);
        select_all(&mut s);
    }
    assert_eq!(s.game().state.players[0].life, 3);
    assert_eq!(zone(&s, ZoneType::Hand).len(), before);
}

#[test]
fn sylvan_library_with_one_card_drawn_asks_about_that_card_only() {
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;
    use sylvan_library::{pay, select_all, zone};

    let mut s = crate::support::game::five_color_setup(&["Sylvan Library"]);
    s.force_permanent_on_battlefield(0, "Sylvan Library");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    // Leave only the card the draw step takes.
    while zone(&s, ZoneType::Library).len() > 1 {
        let object = zone(&s, ZoneType::Library)[0];
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    }
    let last = s
        .game()
        .state
        .zones
        .top(ZoneType::Library, PlayerId(0))
        .unwrap();
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    while s.action_space().kind == ActionSpaceKind::Priority {
        s.pass_priority();
    }
    s.step_action(0);
    select_all(&mut s);
    pay(&mut s, false);
    assert_eq!(s.game().state.players[0].life, 20);
    let top = s.game().state.zones.top(ZoneType::Library, PlayerId(0));
    assert_eq!(top, Some(crate::support::inspect::now(&s, last)));
}

#[test]
fn sylvan_library_can_return_a_card_drawn_in_the_upkeep() {
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    use sylvan_library::zone;

    let mut s = crate::support::game::five_color_setup(&["Sylvan Library", "Opt"]);
    s.force_permanent_on_battlefield(0, "Sylvan Library");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.set_player_mana_pool(0, "U");
    let before = zone(&s, ZoneType::Hand);
    crate::support::play::cast(&mut s, "Opt");
    s.pass_priority();
    s.pass_priority();
    // Finish the scry, then Opt's draw.
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    let drawn: Vec<_> = zone(&s, ZoneType::Hand)
        .into_iter()
        .filter(|card| !before.contains(card))
        .collect();
    assert_eq!(drawn.len(), 1);
    while s.action_space().kind == ActionSpaceKind::Priority {
        s.pass_priority();
    }
    s.step_action(0);
    assert!(crate::support::inspect::offered_cards(&s).contains(&drawn[0]));
}

#[test]
fn two_sylvan_libraries_resolve_one_after_the_other_and_can_keep_both_cards() {
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    use sylvan_library::{pay, select_all, zone};

    let mut s = crate::support::game::five_color_setup(&["Sylvan Library"]);
    s.force_permanent_on_battlefield(0, "Sylvan Library");
    s.force_permanent_on_battlefield(0, "Sylvan Library");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    let advance = |s: &mut crate::support::game::Scenario| {
        while matches!(
            s.action_space().kind,
            ActionSpaceKind::Priority | ActionSpaceKind::OrderTriggers
        ) {
            s.step_action(s.action_space().actions.len() - 1);
        }
    };
    advance(&mut s);
    let start = zone(&s, ZoneType::Hand).len();
    s.step_action(0);
    // Only the first ability's two cards are in the hand so far.
    assert_eq!(zone(&s, ZoneType::Hand).len(), start + 2);
    select_all(&mut s);
    pay(&mut s, true);
    pay(&mut s, true);
    assert_eq!(s.game().state.players[0].life, 12);
    advance(&mut s);
    s.step_action(0);
    assert_eq!(zone(&s, ZoneType::Hand).len(), start + 4);
}

#[test]
fn sylvan_library_may_be_ordered_with_another_draw_step_trigger() {
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;

    let mut s = crate::support::game::five_color_setup(&["Sylvan Library", "Howling Mine"]);
    s.force_permanent_on_battlefield(0, "Sylvan Library");
    s.force_permanent_on_battlefield(0, "Howling Mine");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    while s.action_space().kind == ActionSpaceKind::Priority {
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
}

/// Winds of Change moves every hand into its owner's library as one batch
/// (nothing reaches a graveyard), then each player draws as many cards as
/// they shuffled in, including a player who shuffled none.
#[test]
fn winds_of_change_redraws_each_players_own_hand_size() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::hand,
        play::{cast, settle},
    };
    use managym::{flow::event::GameEvent, state::zone::ZoneType};

    for (spare, emptied) in [(3, false), (0, true)] {
        let mut s = five_color_setup(&["Winds of Change", "Gray Ogre"]);
        for _ in 0..2 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        for _ in 0..spare {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        if emptied {
            for card in hand(&s, 1) {
                s.game_mut().move_object(card, ZoneType::Graveyard);
            }
        }
        cast(&mut s, "Winds of Change");
        let sizes = |s: &crate::support::game::Scenario| {
            [0, 1].map(|p| {
                [ZoneType::Hand, ZoneType::Library, ZoneType::Graveyard].map(|z| s.zone_size(p, z))
            })
        };
        let before = sizes(&s);
        s.drain_events();
        settle(&mut s);
        let after = sizes(&s);
        let events = s.drain_events();
        let before_draw = events
            .iter()
            .take_while(|event| !matches!(event, GameEvent::CardDrawn { .. }))
            .filter(|event| {
                matches!(
                    event,
                    GameEvent::CardMoved {
                        from: Some(ZoneType::Hand),
                        to: ZoneType::Library,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(before_draw, before[0][0] + before[1][0]);
        // Hands and libraries are unchanged in size; only Winds itself reached a graveyard.
        assert_eq!(after[0][0], before[0][0]);
        assert_eq!(after[0][1], before[0][1]);
        assert_eq!(after[0][2], before[0][2] + 1);
        assert_eq!(after[1], before[1]);
        assert_eq!(emptied, after[1][0] == 0);
    }
}

/// Karakas bounces a legendary creature only, and itself taps to do so.
#[test]
fn karakas_returns_only_a_legendary_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, tapped, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Karakas", "Alesha, Who Laughs at Fate", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(0, "Karakas");
    let alesha = s.force_permanent_on_battlefield(1, "Alesha, Who Laughs at Fate");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let alesha_card = card_of(&s, alesha);
    activate(&mut s, land, 0);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(alesha)));
    settle(&mut s);
    assert_eq!(zone_of(&s, alesha_card), Some(ZoneType::Hand));
    assert!(tapped(&s, land));
}

/// Karakas taps for {W} only: it pays a white spell and not a black one.
#[test]
fn karakas_taps_for_white_mana() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::castable,
    };
    for (spell, expect) in [("Healer's Hawk", true), ("Typhoid Rats", false)] {
        let mut s = five_color_setup(&["Karakas", spell]);
        s.force_permanent_on_battlefield(0, "Karakas");
        s.set_player_mana_pool(0, "0");
        let id = move_to_hand(&mut s, spell);
        assert_eq!(castable(&mut s, id), expect, "{spell}");
    }
}

mod chain_lightning {
    use crate::support::{
        game::{five_color_setup, move_to_hand, Scenario},
        play::{cast_card, choose, pay_rest},
    };
    use managym::agent::action::Action;
    use managym::state::game_object::{PlayerId, Target};

    /// Cast Chain Lightning at `target` and let it resolve to the payment.
    fn resolve_at(s: &mut Scenario, target: Target) {
        let card = move_to_hand(s, "Chain Lightning");
        cast_card(s, card);
        assert!(s.choose_target(target));
        pay_rest(s);
        s.pass_priority();
        s.pass_priority();
    }

    fn pay(s: &mut Scenario) {
        choose(s, |a| matches!(a, Action::PayCost { .. }));
    }

    fn decline(s: &mut Scenario) {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }

    /// "They may copy this spell": mode 0 copies, mode 1 does not.
    fn copy(s: &mut Scenario, yes: bool) {
        let mode = if yes { 0 } else { 1 };
        choose(
            s,
            move |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
    }

    /// CR 707.10: the copy is created on the stack under the payer's control,
    /// is not cast, and may chain back to the first player.
    #[test]
    fn the_damaged_player_may_pay_to_copy_and_the_copy_chains_back() {
        let mut s = five_color_setup(&["Chain Lightning"]);
        resolve_at(&mut s, Target::Player(PlayerId(1)));
        s.assert_life(1, 17);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        pay(&mut s);
        copy(&mut s, true);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(
            s.game().state.stack_objects[0].controller(),
            PlayerId(1),
            "the payer controls the copy"
        );
        s.pass_priority();
        s.pass_priority();
        s.assert_life(0, 17);
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(0)),
            "the chain flips"
        );
        decline(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
    }

    /// CR 707.10c: the copy is not cast, so the copier's own cast trigger
    /// does not fire for it: only the original Chain Lightning cast pings.
    #[test]
    fn the_copy_is_not_cast() {
        let mut s = five_color_setup(&["Chain Lightning", "Guttersnipe"]);
        s.force_permanent_on_battlefield(1, "Guttersnipe");
        resolve_at(&mut s, Target::Player(PlayerId(1)));
        s.assert_life(1, 17);
        pay(&mut s);
        copy(&mut s, true);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.pass_priority();
        s.pass_priority();
        s.assert_life(0, 17);
    }

    /// The payer may pay {R}{R} and still decline the copy: the mana is
    /// spent, no copy is made.
    #[test]
    fn paying_and_declining_the_copy_ends_the_chain_with_the_mana_spent() {
        let mut s = five_color_setup(&["Chain Lightning"]);
        resolve_at(&mut s, Target::Player(PlayerId(1)));
        let pool = s.game().state.players[1].mana_pool.clone();
        pay(&mut s);
        assert_ne!(
            pool,
            s.game().state.players[1].mana_pool,
            "{{R}}{{R}} was paid"
        );
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        copy(&mut s, false);
        assert!(s.game().state.stack_objects.is_empty());
        s.assert_life(0, 20);
    }

    #[test]
    fn declining_to_pay_ends_the_chain() {
        let mut s = five_color_setup(&["Chain Lightning"]);
        resolve_at(&mut s, Target::Player(PlayerId(1)));
        decline(&mut s);
        assert!(s.game().state.stack_objects.is_empty());
        s.assert_life(1, 17);
    }

    /// A damaged permanent's controller is the one who may pay (the creature
    /// dies only when state-based actions next run).
    #[test]
    fn a_damaged_creatures_controller_chooses_whether_to_copy() {
        let mut s = five_color_setup(&["Chain Lightning", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        resolve_at(&mut s, Target::Permanent(ogre));
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        pay(&mut s);
        copy(&mut s, true);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
    }

    /// An illegal target on resolution means the spell does not resolve, so
    /// no copy is offered.
    #[test]
    fn an_illegal_target_gets_no_copy_offer() {
        let mut s = five_color_setup(&["Chain Lightning", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "RR");
        let chain = move_to_hand(&mut s, "Chain Lightning");
        cast_card(&mut s, chain);
        assert!(s.choose_target(Target::Permanent(ogre)));
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(ogre)));
        s.pass_priority();
        s.pass_priority();
        s.pass_priority();
        s.pass_priority();
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. })));
        assert!(s.game().state.stack_objects.is_empty());
    }
}

#[test]
fn mana_drain_counters_a_spell_and_adds_its_mana_value_in_colorless_next_main_phase() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{now, stack_spell_card, zone_of},
        play::{cast, cast_card, next_precombat_main_of, settle},
    };
    use managym::flow::turn::PhaseKind;
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Mana Drain", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, ogre);
    let ogre = stack_spell_card(&s, "Gray Ogre");
    s.set_player_mana_pool(0, "UU");
    cast(&mut s, "Mana Drain");
    assert!(s.choose_target(Target::StackSpell(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    // Cast in the first main phase: the mana arrives in the second main phase.
    s.advance_to_phase(PhaseKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 3);
    next_precombat_main_of(&mut s, 0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0, "one-shot");
}

/// CR 608.2b: if its only target is illegal on resolution, Mana Drain does not
/// resolve, so it makes no delayed mana (769f8f4c0131).
#[test]
fn mana_drain_with_an_illegal_target_fizzles_and_adds_no_mana_later() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{now, stack_spell_card},
        play::{cast, choose, settle},
    };
    use managym::agent::action::Action;
    use managym::flow::turn::PhaseKind;
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_unfunded_setup(&["Mana Drain", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Gray Ogre");
    let ogre = stack_spell_card(&s, "Gray Ogre");
    s.set_player_mana_pool(0, "UU");
    cast(&mut s, "Mana Drain");
    assert!(s.choose_target(Target::StackSpell(ogre)));
    force_new_card_in_hand(&mut s, 1, "Mana Drain");
    s.set_player_mana_pool(1, "UU");
    s.pass_priority();
    choose(&mut s, |a| {
        matches!(
            a,
            Action::CastSpell {
                player: PlayerId(1),
                ..
            }
        )
    });
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    settle(&mut s);
    s.advance_to_phase(PhaseKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// A spell that can't be countered stays on the stack, but Mana Drain still
/// resolves and adds its mana value later (CR 608.2b only fizzles on illegal
/// targets).
#[test]
fn mana_drain_targeting_an_uncounterable_spell_still_adds_mana_later() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::stack_spell_card,
        play::{cast, settle},
    };
    use managym::flow::turn::PhaseKind;
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Mana Drain", "Rending Volley", "Agent of Treachery"]);
    let blue = s.force_permanent_on_battlefield(1, "Agent of Treachery");
    s.set_player_mana_pool(0, "RW");
    cast(&mut s, "Rending Volley");
    assert!(s.choose_target(Target::Permanent(blue)));
    let volley = stack_spell_card(&s, "Rending Volley");
    let mana_value = s.game().state[volley].mana_value_with_x(0);
    s.set_player_mana_pool(0, "UU");
    cast(&mut s, "Mana Drain");
    assert!(s.choose_target(Target::StackSpell(volley)));
    settle(&mut s);
    assert!(s.game().state.permanents[blue].is_none(), "Volley resolved");
    s.advance_to_phase(PhaseKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        mana_value as u16
    );
}

#[allow(unused_imports)]
mod force_spike_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    use crate::support::{
        game::move_to_hand,
        inspect::top_spell,
        play::{pay_rest, settle, spend_colorless},
    };
    use managym::agent::action::{ActionSpaceKind, ActionType};

    fn spike(spare: &str) -> crate::support::game::Scenario {
        let mut s = five_color_unfunded_setup(&["Gray Ogre", "Force Spike"]);
        s.set_player_mana_pool(0, &format!("2R{spare}"));
        s.set_player_mana_pool(1, "U");
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        let answer = force_new_card_in_hand(&mut s, 1, "Force Spike");
        cast_card(&mut s, ogre);
        pay_rest(&mut s);
        let target = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, answer);
        assert!(s.choose_target(Target::StackSpell(target)));
        pay_rest(&mut s);
        s.set_player_mana_pool(0, spare);
        s.pass_priority();
        s.pass_priority();
        s
    }

    #[test]
    fn paying_one_lets_the_spell_resolve() {
        let mut s = spike("1");
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert!(s.take_action_by_type(ActionType::PayCost));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn declining_counters_the_spell() {
        let mut s = spike("1");
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }
}

mod eureka {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{hand, offered_cards, stack_text, zone_of},
        play::{
            cast_card, choose, play_land, resolve_everything, resolve_top, select_card, settle,
        },
    };
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;

    fn cast_eureka(s: &mut Scenario) {
        let eureka = force_new_card_in_hand(s, 0, "Eureka");
        s.set_player_mana_pool(0, "2GG");
        cast_card(s, eureka);
        resolve_top(s);
    }

    fn decline(s: &mut Scenario) {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }

    /// Starting with the caster, each player may put a permanent card onto
    /// the battlefield; rounds repeat until a whole round puts none (ruling
    /// 2004-10-04). A put by the caster alone keeps the loop going, so the
    /// opponent still gets a round after declining the first one, and an
    /// instant is never offered (ruling 2007-09-16).
    #[test]
    fn eureka_runs_full_rounds_starting_with_the_caster() {
        let mut s = five_color_setup(&["Eureka", "Gray Ogre", "Hill Giant", "Lightning Bolt"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        select_card(&mut s, ogre);
        // The opponent declines; the caster's put keeps the loop going.
        decline(&mut s);
        // Round two: the caster has no permanent card left, so only the
        // opponent is asked, and now puts a card.
        select_card(&mut s, giant);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    }

    /// Only the opponent's put (the second selection of a pass) also keeps
    /// the loop going: both players' moves count toward the pass.
    #[test]
    fn eureka_continues_when_only_the_opponent_puts_a_card() {
        let mut s = five_color_setup(&["Eureka", "Gray Ogre", "Hill Giant"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        let second = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        decline(&mut s);
        select_card(&mut s, giant);
        // Round two: the caster is asked again because the opponent put one.
        select_card(&mut s, ogre);
        select_card(&mut s, second);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 2);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Ruling 2004-10-04: a creature with X in its mana cost enters with X
    /// as 0, so Walking Ballista has no counters and dies as a state-based
    /// action once Eureka finishes resolving.
    #[test]
    fn eureka_puts_an_x_creature_onto_the_battlefield_with_x_zero() {
        let mut s = five_color_setup(&["Eureka", "Walking Ballista"]);
        let ballista = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
        cast_eureka(&mut s);
        select_card(&mut s, ballista);
        settle(&mut s);
        assert_eq!(zone_of(&s, ballista), Some(ZoneType::Graveyard));
    }

    /// Ruling 2004-10-04: putting a land onto the battlefield with Eureka is
    /// not playing it, so the caster's land drop is still available.
    #[test]
    fn eureka_does_not_use_the_land_drop() {
        let mut s = five_color_setup(&["Eureka", "Forest"]);
        let put = force_new_card_in_hand(&mut s, 0, "Forest");
        let drop = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_eureka(&mut s);
        select_card(&mut s, put);
        decline(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, drop), Some(ZoneType::Hand));
        play_land(&mut s, "Forest");
        assert_eq!(zone_of(&s, drop), Some(ZoneType::Battlefield));
    }

    /// Ruling 2006-10-15: enters-the-battlefield triggers of permanents put
    /// onto the battlefield wait until Eureka finishes resolving.
    #[test]
    fn eureka_waits_to_put_enter_triggers_on_the_stack_until_it_resolves() {
        let mut s = five_color_setup(&["Eureka", "Wall of Omens"]);
        let mine = force_new_card_in_hand(&mut s, 0, "Wall of Omens");
        let theirs = force_new_card_in_hand(&mut s, 1, "Wall of Omens");
        cast_eureka(&mut s);
        select_card(&mut s, mine);
        let before = (hand(&s, 0).len(), hand(&s, 1).len());
        select_card(&mut s, theirs);
        assert_eq!(
            (hand(&s, 0).len(), hand(&s, 1).len()),
            (before.0, before.1 - 1)
        );
        assert!(stack_text(&s).contains("Wall of Omens"));
        resolve_everything(&mut s);
        assert_eq!(
            (hand(&s, 0).len(), hand(&s, 1).len()),
            (before.0 + 1, before.1)
        );
    }

    /// Ruling 2007-09-16: only permanent cards can be chosen.
    #[test]
    fn eureka_offers_only_permanent_cards() {
        let mut s = five_color_setup(&["Eureka", "Lightning Bolt", "Divination"]);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        let divination = force_new_card_in_hand(&mut s, 0, "Divination");
        cast_eureka(&mut s);
        let offered = offered_cards(&s);
        assert!(!offered.contains(&bolt) && !offered.contains(&divination));
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    }

    /// Ruling 2004-10-04: permanents put onto the battlefield are not cast, so
    /// "whenever you cast" triggers see only Eureka itself.
    #[test]
    fn eureka_puts_cards_onto_the_battlefield_without_casting_them() {
        let mut s = five_color_setup(&["Eureka", "Firespitter Whelp", "Forest"]);
        s.force_permanent_on_battlefield(0, "Firespitter Whelp");
        let forest = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_eureka(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, forest);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
        s.assert_life(1, 19);
    }

    /// A round where everyone declines ends the spell.
    #[test]
    fn eureka_ends_when_everyone_declines() {
        let mut s = five_color_setup(&["Eureka", "Gray Ogre", "Hill Giant"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        decline(&mut s);
        decline(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
    }

    /// CR 614.6: when the caster puts a Forest onto the battlefield and
    /// Containment Priest exiles the opponent's creature mid-pass, the Forest
    /// put still keeps the loop going (the exiled creature does not).
    #[test]
    fn eureka_continues_when_a_land_and_an_exiled_creature_are_put_in_one_pass() {
        let mut s = five_color_setup(&["Eureka", "Forest", "Hill Giant", "Containment Priest"]);
        s.force_permanent_on_battlefield(0, "Containment Priest");
        let forest = force_new_card_in_hand(&mut s, 0, "Forest");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        let second = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        select_card(&mut s, forest);
        select_card(&mut s, giant);
        // Round two happens: the opponent still holds a card and is asked.
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
        assert!(offered_cards(&s).contains(&second));
        decline(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, second), Some(ZoneType::Hand));
    }

    /// CR 614.6: when the only "put" is replaced by Containment Priest, no
    /// permanent entered, so the pass counts as empty and the loop stops.
    #[test]
    fn eureka_stops_when_the_only_put_is_exiled_by_a_replacement() {
        let mut s = five_color_setup(&["Eureka", "Gray Ogre", "Hill Giant", "Containment Priest"]);
        s.force_permanent_on_battlefield(0, "Containment Priest");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        decline(&mut s);
        select_card(&mut s, giant);
        settle(&mut s);
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    }

    /// Ruling 2004-10-04: a player who declines in one round is still asked in
    /// the next round when anyone put a card in the previous one.
    #[test]
    fn eureka_asks_a_player_again_after_they_decline_a_round() {
        let mut s = five_color_setup(&["Eureka", "Gray Ogre", "Hill Giant"]);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let ogre2 = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        let giant2 = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        select_card(&mut s, ogre);
        decline(&mut s);
        // Round two: caster declines, opponent puts.
        decline(&mut s);
        select_card(&mut s, giant);
        // Round three: both are asked again.
        select_card(&mut s, ogre2);
        decline(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre2), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, giant2), Some(ZoneType::Hand));
    }

    /// Eureka read "starting with you": cast on the opponent's turn (Leyline
    /// of Anticipation), the caster is asked first, not the active player.
    #[test]
    fn eureka_cast_on_the_opponents_turn_asks_the_caster_first() {
        use managym::{flow::turn::StepKind, state::game_object::PlayerId};

        let mut s = five_color_setup(&["Eureka", "Leyline of Anticipation", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.advance_to_active_step(1, StepKind::Main);
        let eureka = force_new_card_in_hand(&mut s, 0, "Eureka");
        s.set_player_mana_pool(0, "2GG");
        s.pass_priority();
        cast_card(&mut s, eureka);
        resolve_top(&mut s);
        assert_eq!(s.game().state.turn.active_player, PlayerId(1));
        assert_eq!(s.action_space().actions[0].player(), PlayerId(0));
        assert!(offered_cards(&s).contains(&ogre));
        select_card(&mut s, ogre);
        assert_eq!(s.action_space().actions[0].player(), PlayerId(1));
        assert!(offered_cards(&s).contains(&giant));
    }

    /// Ruling 2006-10-15: triggers from permanents put onto the battlefield
    /// go on the stack in APNAP order, so the non-active player's resolves
    /// first; cards a player did not put stay hidden from the other viewer.
    #[test]
    fn eureka_triggers_use_apnap_order_and_keep_unchosen_cards_hidden() {
        use managym::{agent::observation::Observation, state::game_object::PlayerId};

        let mut s = five_color_setup(&["Eureka", "Wall of Omens", "Hill Giant"]);
        let mine = force_new_card_in_hand(&mut s, 0, "Wall of Omens");
        let theirs = force_new_card_in_hand(&mut s, 1, "Wall of Omens");
        force_new_card_in_hand(&mut s, 1, "Hill Giant");
        cast_eureka(&mut s);
        select_card(&mut s, mine);
        select_card(&mut s, theirs);
        let hidden = |s: &Scenario| {
            Observation::for_player(s.game(), PlayerId(0))
                .opponent_cards
                .iter()
                .filter(|card| card.zone == ZoneType::Hand)
                .count()
        };
        assert_eq!(hidden(&s), 0, "opponent's hand stays hidden mid-Eureka");
        // Round two: only the opponent still holds a card, and declines.
        decline(&mut s);
        let controllers: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .map(|object| object.controller())
            .collect();
        // Bottom to top: the active player's trigger went on first.
        assert_eq!(controllers, [PlayerId(0), PlayerId(1)]);
        resolve_everything(&mut s);
        assert_eq!(hidden(&s), 0, "opponent's hand stays hidden afterwards");
    }
}
