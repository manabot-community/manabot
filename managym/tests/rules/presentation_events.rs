use managym::flow::{
    event::{EventSubject, GameEvent},
    turn::StepKind,
};

use crate::support::game::*;

#[test]
fn combat_death_and_next_turn_are_one_ordered_committed_tape() {
    let mut scenario = Scenario::new(
        deck(&[("Forest", 24), ("Llanowar Elves", 36)]),
        deck(&[("Forest", 24), ("Llanowar Elves", 36)]),
        203,
    );
    scenario.play_land_and_cast_creature(0, "Forest", "Llanowar Elves");
    scenario.advance_to_active_step(1, StepKind::Main);
    scenario.play_land_and_cast_creature(1, "Forest", "Llanowar Elves");
    scenario.advance_to_active_step(0, StepKind::DeclareAttackers);

    let attacker = scenario.battlefield_permanents_named(0, "Llanowar Elves")[0];
    let blocker = scenario.battlefield_permanents_named(1, "Llanowar Elves")[0];
    let attacker_render_id = scenario.game().state.permanents[attacker]
        .as_ref()
        .expect("attacker")
        .id;
    let blocker_render_id = scenario.game().state.permanents[blocker]
        .as_ref()
        .expect("blocker")
        .id;

    // The tape starts at the curated combat decision, not at game setup.
    scenario.game_mut().take_observation_events();
    scenario.declare_attack();
    scenario.advance_to_active_step(0, StepKind::DeclareBlockers);
    scenario.declare_block();
    scenario.advance_to_active_step(0, StepKind::CombatDamage);
    scenario.advance_to_active_step(1, StepKind::Main);

    let events = scenario.game_mut().take_observation_events();
    let semantic = events
        .iter()
        .filter(|event| {
            matches!(
                event,
                GameEvent::CombatAttackersDeclared { .. }
                    | GameEvent::BlockersDeclared { .. }
                    | GameEvent::CombatDamageDealt { .. }
                    | GameEvent::PermanentsDied { .. }
                    | GameEvent::TurnStarted { .. }
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(semantic.len(), 6, "unexpected semantic tape: {semantic:#?}");

    assert!(matches!(
        semantic[0],
        GameEvent::CombatAttackersDeclared {
            player,
            defender,
            attackers,
            ..
        }
            if player.0 == 0
                && defender.0 == 1
                && attackers.len() == 1
                && attackers[0].entity == attacker_render_id
    ));
    assert!(matches!(
        semantic[1],
        GameEvent::BlockersDeclared { assignments }
            if assignments.len() == 1
                && assignments[0].0.entity == attacker_render_id
                && assignments[0].1.len() == 1
                && assignments[0].1[0].entity == blocker_render_id
    ));
    assert!(matches!(
        semantic[2],
        GameEvent::CombatDamageDealt {
            source,
            target: EventSubject::Object(target),
            amount: 1,
        } if source.entity == blocker_render_id && target.entity == attacker_render_id
    ));
    assert!(matches!(
        semantic[3],
        GameEvent::CombatDamageDealt {
            source,
            target: EventSubject::Object(target),
            amount: 1,
        } if source.entity == attacker_render_id && target.entity == blocker_render_id
    ));
    assert!(matches!(
        semantic[4],
        GameEvent::PermanentsDied { objects }
            if objects.len() == 2
                && objects[0].entity == attacker_render_id
                && objects[1].entity == blocker_render_id
    ));
    assert!(matches!(
        semantic[5],
        GameEvent::TurnStarted {
            player,
            turn_number: 4,
        } if player.0 == 1
    ));
}

/// Academy's presentation sink (`flow/presentation.rs`): a creature killed in
/// combat dies to lethal damage, because of the damage dealt to it, and each
/// of those lines has the board as it was just after it.
#[test]
fn a_combat_death_follows_from_the_damage_and_each_line_keeps_its_board() {
    use managym::{
        experience::{PresentationKind, PresentationRule},
        flow::presentation::PresentationFact,
        state::game_object::PlayerId,
    };

    let mut scenario = Scenario::new(
        deck(&[("Forest", 24), ("Llanowar Elves", 36)]),
        deck(&[("Forest", 24), ("Llanowar Elves", 36)]),
        203,
    );
    scenario.play_land_and_cast_creature(0, "Forest", "Llanowar Elves");
    scenario.advance_to_active_step(1, StepKind::Main);
    scenario.play_land_and_cast_creature(1, "Forest", "Llanowar Elves");
    scenario.advance_to_active_step(0, StepKind::DeclareAttackers);
    scenario.game_mut().enable_presentation();
    scenario.declare_attack();
    scenario.advance_to_active_step(0, StepKind::DeclareBlockers);
    scenario.declare_block();
    scenario.advance_to_active_step(0, StepKind::CombatDamage);
    scenario.advance_to_active_step(1, StepKind::Main);

    let facts = scenario.game().presentation_facts(PlayerId(0));
    let positions = scenario.game_mut().take_presentation_positions();
    let deaths: Vec<&PresentationFact> = facts
        .iter()
        .filter(|fact| {
            fact.lines
                .iter()
                .any(|line| matches!(line.kind, PresentationKind::Died { .. }))
        })
        .collect();
    assert!(!deaths.is_empty(), "no death told: {facts:#?}");
    assert_eq!(
        facts
            .iter()
            .flat_map(|fact| &fact.lines)
            .filter(|line| matches!(line.kind, PresentationKind::Damage { .. }))
            .count(),
        2
    );
    for death in deaths {
        assert_eq!(death.rule, Some(PresentationRule::LethalDamage));
        let cause = facts
            .iter()
            .find(|fact| Some(fact.id) == death.cause)
            .expect("the death names a told cause");
        // Combat damage is told once, as combat damage.
        assert!(
            cause.lines.iter().any(|line| line.combat),
            "cause: {cause:#?}"
        );
        // The damage is seen before the death: the creature is still there.
        let (Some(damage_board), Some(death_board)) = (cause.position, death.position) else {
            panic!("combat lines keep their boards: {cause:#?} {death:#?}");
        };
        assert!(damage_board < death_board);
        let elves = |board: u32| {
            positions[board as usize]
                .state
                .permanents
                .iter()
                .flatten()
                .count()
        };
        assert!(elves(damage_board) > elves(death_board));
        assert!(positions[death_board as usize].action_space().is_none());
        assert!(positions[death_board as usize].action_aliases().is_empty());
    }
}

/// Slice 4 remaining kinds: `sacrificed`, `searched`, `looked` (scry and
/// surveil), and `lost` (`zero_life` and `empty_library`) from real games.
#[test]
fn remaining_kinds_searched_looked_sacrificed_and_lost_from_real_games() {
    use managym::{
        agent::action::{Action, ActionType},
        experience::{LookAction, PresentationKind, PresentationRule},
        state::{game_object::PlayerId, target::Target, zone::ZoneType},
    };

    let cast_named = |scenario: &mut Scenario, name: &str| {
        let index = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::CastSpell { object, .. } if scenario.game().state[*object].name == name))
            .unwrap_or_else(|| panic!("CastSpell {name} not offered"));
        scenario.step_action(index);
    };

    // 1. Evolving Wilds -> activated, sacrificed, ability_resolved, searched.
    //    Opt -> cast, resolved, looked(scry), drew.
    //    Wary Thespian -> cast, resolved, triggered, ability_resolved, looked(surveil).
    let mut scenario = five_color_setup(&["Evolving Wilds", "Opt", "Wary Thespian"]);
    scenario.force_permanent_on_battlefield(0, "Evolving Wilds");
    scenario.force_card_in_hand(0, "Opt");
    scenario.force_card_in_hand(0, "Wary Thespian");
    scenario.game_mut().scenario_refresh_priority().unwrap();
    scenario.game_mut().enable_presentation();

    assert!(scenario.take_action_by_type(ActionType::PriorityActivateAbility));
    for _ in 0..16 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Searched { .. }))
        {
            break;
        }
        scenario.advance_default_action();
    }

    cast_named(&mut scenario, "Opt");
    for _ in 0..16 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told.iter().flat_map(|f| &f.lines).any(|l| {
            matches!(
                l.kind,
                PresentationKind::Looked {
                    action: LookAction::Scry,
                    ..
                }
            )
        }) {
            break;
        }
        scenario.advance_default_action();
    }

    cast_named(&mut scenario, "Wary Thespian");
    for _ in 0..20 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told.iter().flat_map(|f| &f.lines).any(|l| {
            matches!(
                l.kind,
                PresentationKind::Looked {
                    action: LookAction::Surveil,
                    ..
                }
            )
        }) {
            break;
        }
        scenario.advance_default_action();
    }

    let facts = scenario.game().presentation_facts(PlayerId(0));
    let opp_facts = scenario.game().presentation_facts(PlayerId(1));
    let lines: Vec<_> = facts.iter().flat_map(|f| &f.lines).collect();
    assert!(
        lines.iter().any(|l| matches!(
            &l.kind,
            PresentationKind::Sacrificed { player, objects }
                if player.0 == 0 && !objects.is_empty()
                    && l.labels.objects.values().any(|n| n == "Evolving Wilds")
        )),
        "expected sacrificed Evolving Wilds in {lines:#?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| matches!(l.kind, PresentationKind::Searched { player } if player.0 == 0)),
        "expected searched in {lines:#?}"
    );
    assert!(
        lines.iter().any(|l| matches!(
            l.kind,
            PresentationKind::Looked {
                player,
                action: LookAction::Scry
            } if player.0 == 0
        )),
        "expected scry looked in {lines:#?}"
    );
    assert!(
        lines.iter().any(|l| matches!(
            l.kind,
            PresentationKind::Looked {
                player,
                action: LookAction::Surveil
            } if player.0 == 0
        )),
        "expected surveil looked in {lines:#?}"
    );
    // Neither search nor scry/surveil leaks hidden card names to the opponent.
    for fact in &opp_facts {
        for line in &fact.lines {
            if matches!(
                line.kind,
                PresentationKind::Searched { .. } | PresentationKind::Looked { .. }
            ) {
                assert!(line.labels.objects.is_empty());
                assert!(line.labels.stacks.is_empty());
                assert!(line.labels.object_keys.is_empty());
                assert!(line.labels.stack_keys.is_empty());
            }
        }
    }

    // 2. Lethal burn -> Lost with Rule::ZeroLife caused by the spell's resolution.
    let mut burn = five_color_setup(&["Lightning Bolt"]);
    burn.force_card_in_hand(0, "Lightning Bolt");
    burn.game_mut().state.players[1].life = 3;
    burn.game_mut().scenario_refresh_priority().unwrap();
    burn.game_mut().enable_presentation();
    cast_named(&mut burn, "Lightning Bolt");
    let target_opp = burn
        .action_space()
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        })
        .expect("target player 1");
    burn.step_action(target_opp);
    for _ in 0..8 {
        if burn.game().is_game_over() {
            break;
        }
        burn.advance_default_action();
    }
    assert!(burn.game().is_game_over());
    let burn_facts = burn.game().presentation_facts(PlayerId(0));
    let lost_fact = burn_facts
        .iter()
        .find(|f| {
            f.lines
                .iter()
                .any(|l| matches!(l.kind, PresentationKind::Lost { player } if player.0 == 1))
        })
        .expect("expected lost fact");
    assert_eq!(lost_fact.rule, Some(PresentationRule::ZeroLife));
    // Damage to a player tells its own life loss, never a second line.
    assert!(!burn_facts
        .iter()
        .flat_map(|f| &f.lines)
        .any(|l| matches!(l.kind, PresentationKind::Life { .. })));
    assert!(lost_fact.cause.is_some());

    // 3. Empty library draw -> Lost with Rule::EmptyLibrary.
    let mut mill = five_color_setup(&["Opt"]);
    mill.force_card_in_hand(0, "Opt");
    let lib_cards: Vec<_> = mill
        .game()
        .state
        .latest_objects()
        .filter(|(id, obj)| {
            obj.owner == PlayerId(0)
                && mill.game().state.zones.zone_of(*id) == Some(ZoneType::Library)
        })
        .map(|(id, _)| id)
        .collect();
    for card in lib_cards {
        mill.game_mut()
            .state
            .place_object(card, PlayerId(0), ZoneType::Exile);
    }
    mill.game_mut().scenario_refresh_priority().unwrap();
    mill.game_mut().enable_presentation();
    cast_named(&mut mill, "Opt");
    for _ in 0..8 {
        if mill.game().is_game_over() {
            break;
        }
        mill.advance_default_action();
    }
    assert!(mill.game().is_game_over());
    let mill_facts = mill.game().presentation_facts(PlayerId(0));
    let empty_lost = mill_facts
        .iter()
        .find(|f| {
            f.lines
                .iter()
                .any(|l| matches!(l.kind, PresentationKind::Lost { player } if player.0 == 0))
        })
        .expect("expected empty-library lost fact");
    assert_eq!(empty_lost.rule, Some(PresentationRule::EmptyLibrary));
}

/// A drain trigger names its target and tells both life changes.
#[test]
fn a_trigger_names_its_target_and_life_changes_are_told_once() {
    use managym::{
        agent::action::Action,
        experience::{PresentationKind, SubjectRef},
        state::{game_object::PlayerId, target::Target},
    };

    let mut scenario = five_color_setup(&["Vengeful Bloodwitch", "Lightning Bolt"]);
    let witch = scenario.force_permanent_on_battlefield(0, "Vengeful Bloodwitch");
    scenario.force_card_in_hand(0, "Lightning Bolt");
    scenario.game_mut().scenario_refresh_priority().unwrap();
    scenario.game_mut().enable_presentation();

    let cast_bolt_at = |scenario: &mut Scenario, target: Target| {
        let cast = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::CastSpell { object, .. } if scenario.game().state[*object].name == "Lightning Bolt"))
            .expect("Lightning Bolt offered");
        scenario.step_action(cast);
        let choose = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::ChooseTarget { target: t, .. } if *t == target))
            .expect("target offered");
        scenario.step_action(choose);
    };
    let life_lines = |scenario: &Scenario| -> Vec<(u8, i32, i32)> {
        scenario
            .game()
            .presentation_facts(PlayerId(0))
            .iter()
            .flat_map(|fact| &fact.lines)
            .filter_map(|line| match line.kind {
                PresentationKind::Life {
                    player,
                    amount,
                    total,
                } => Some((player.0, amount, total)),
                _ => None,
            })
            .collect()
    };

    // Bolt our own Bloodwitch: it dies, its trigger targets the opponent,
    // who loses 1 while we gain 1.
    cast_bolt_at(&mut scenario, Target::Permanent(witch));
    for _ in 0..16 {
        if life_lines(&scenario).len() == 2 {
            break;
        }
        scenario.advance_default_action();
    }
    assert_eq!(life_lines(&scenario), vec![(1, -1, 19), (0, 1, 21)]);

    let lines: Vec<_> = scenario
        .game()
        .presentation_facts(PlayerId(0))
        .into_iter()
        .flat_map(|fact| fact.lines)
        .collect();
    let triggered = lines
        .iter()
        .position(|line| matches!(line.kind, PresentationKind::Triggered { .. }))
        .expect("trigger told");
    let PresentationKind::Triggered { stack, .. } = lines[triggered].kind else {
        unreachable!()
    };
    assert!(
        matches!(
            &lines[triggered + 1].kind,
            PresentationKind::Targeted {
                source: SubjectRef::Stack { id },
                target: SubjectRef::Player { id: player },
            } if *id == stack && player.0 == 1
        ),
        "the trigger's target follows it: {lines:#?}"
    );
}

/// Slice 7: exile, destroy, token creation, P/T pump, control change + cleanup
/// return, and token death labels from real games.
#[test]
fn spell_and_ability_results_exile_destroy_tokens_pump_and_control_change() {
    use managym::{
        agent::action::Action,
        experience::{PresentationKind, PresentationRule},
        state::{game_object::PlayerId, target::Target},
    };

    let cast_named = |scenario: &mut Scenario, name: &str| {
        let index = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::CastSpell { object, .. } if scenario.game().state[*object].name == name)
            })
            .unwrap_or_else(|| panic!("CastSpell {name} not offered"));
        scenario.step_action(index);
    };

    // 1. Airbending Lesson exiles Gray Ogre (and draws); Treetop Freedom Fighters
    //    creates an Ally token; Wandering Musicians pumps creatures on attack;
    //    Lightning Bolt kills the Ally token with its label intact.
    let mut scenario = five_color_setup(&[
        "Airbending Lesson",
        "Treetop Freedom Fighters",
        "Wandering Musicians",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let ogre = scenario.force_permanent_on_battlefield(1, "Gray Ogre");
    let musicians = scenario.force_permanent_on_battlefield(0, "Wandering Musicians");
    scenario.game_mut().state.permanents[musicians]
        .as_mut()
        .unwrap()
        .without_continuous_control = false;
    scenario.force_card_in_hand(0, "Airbending Lesson");
    scenario.force_card_in_hand(0, "Treetop Freedom Fighters");
    scenario.force_card_in_hand(0, "Lightning Bolt");
    scenario.game_mut().scenario_refresh_priority().unwrap();
    scenario.game_mut().enable_presentation();

    cast_named(&mut scenario, "Airbending Lesson");
    let target_ogre = scenario
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ogre))
        .expect("target Gray Ogre");
    scenario.step_action(target_ogre);
    for _ in 0..16 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Exiled { .. }))
        {
            break;
        }
        scenario.advance_default_action();
    }

    cast_named(&mut scenario, "Treetop Freedom Fighters");
    for _ in 0..20 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::TokenCreated { .. }))
        {
            break;
        }
        scenario.advance_default_action();
    }

    // Bolt the Ally token so we verify token death carries its label.
    let ally = scenario.battlefield_permanents_named(0, "Ally Token")[0];
    cast_named(&mut scenario, "Lightning Bolt");
    let target_ally = scenario
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ally))
        .expect("target Ally");
    scenario.step_action(target_ally);
    for _ in 0..16 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Died { .. }))
        {
            break;
        }
        scenario.advance_default_action();
    }

    // Attack with Wandering Musicians -> trigger pumps controlled creatures +1/+0.
    scenario.advance_to_active_step(0, StepKind::DeclareAttackers);
    for _ in 0..4 {
        let actions = scenario.action_space().actions.clone();
        if let Some(attack_musicians) = actions
            .iter()
            .position(|a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == musicians))
        {
            scenario.step_action(attack_musicians);
            break;
        }
        if let Some(decline) = actions
            .iter()
            .position(|a| matches!(a, Action::DeclareAttacker { attack: None, .. }))
        {
            scenario.step_action(decline);
        } else {
            break;
        }
    }
    for _ in 0..24 {
        let told = scenario.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::PtChanged { .. }))
        {
            break;
        }
        scenario.advance_default_action();
    }

    let facts = scenario.game().presentation_facts(PlayerId(0));
    let lines: Vec<_> = facts.iter().flat_map(|f| &f.lines).collect();
    assert!(
        lines.iter().any(|l| matches!(
            &l.kind,
            PresentationKind::Exiled { objects }
                if objects.len() == 1 && l.labels.objects.values().any(|n| n == "Gray Ogre")
        )),
        "expected exiled Gray Ogre in {lines:#?}"
    );
    assert!(
        lines.iter().any(|l| matches!(
            &l.kind,
            PresentationKind::TokenCreated { player, objects }
                if player.0 == 0 && objects.len() == 1 && l.labels.objects.values().any(|n| n == "Ally Token")
        )),
        "expected Ally token_created in {lines:#?}"
    );
    let ally_key = |kind: fn(&PresentationKind) -> bool| {
        let line = lines
            .iter()
            .find(|line| {
                kind(&line.kind)
                    && line
                        .labels
                        .objects
                        .values()
                        .any(|name| name == "Ally Token")
            })
            .expect("Ally token event");
        let (id, _) = line
            .labels
            .objects
            .iter()
            .find(|(_, name)| *name == "Ally Token")
            .unwrap();
        &line.labels.object_keys[id]
    };
    let created_key = ally_key(|kind| matches!(kind, PresentationKind::TokenCreated { .. }));
    assert!(created_key.starts_with("token."));
    assert_eq!(
        created_key,
        ally_key(|kind| matches!(kind, PresentationKind::Died { .. }))
    );
    for line in &lines {
        assert!(line
            .labels
            .object_keys
            .keys()
            .all(|id| line.labels.objects.contains_key(id)));
        assert!(line
            .labels
            .stack_keys
            .keys()
            .all(|id| line.labels.stacks.contains_key(id)));
    }
    assert!(
        lines.iter().any(|l| matches!(
            &l.kind,
            PresentationKind::PtChanged {
                objects,
                power: 1,
                toughness: 0,
            } if !objects.is_empty() && l.labels.objects.values().any(|n| n == "Wandering Musicians")
        )),
        "expected +1/+0 pt_changed on Wandering Musicians in {lines:#?}"
    );

    // 2. Airbender's Reversal mode 0 destroys an attacking creature (`Destroyed`).
    let mut destroy_s = five_color_setup(&["Airbender's Reversal", "Gray Ogre"]);
    let attacker = destroy_s.force_permanent_on_battlefield(0, "Gray Ogre");
    destroy_s.game_mut().state.permanents[attacker]
        .as_mut()
        .unwrap()
        .without_continuous_control = false;
    destroy_s.advance_to_active_step(0, StepKind::DeclareAttackers);
    destroy_s.force_card_in_hand(0, "Airbender's Reversal");
    destroy_s.game_mut().enable_presentation();
    let attack_ogre = destroy_s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker))
        .expect("attack with Gray Ogre");
    destroy_s.step_action(attack_ogre);
    destroy_s.set_player_mana_pool(0, "20WWWW");
    destroy_s.game_mut().scenario_refresh_priority().unwrap();
    cast_named(&mut destroy_s, "Airbender's Reversal");
    // Choose mode 0 (Destroy target attacking creature), then target Gray Ogre if prompted.
    let mode0 = destroy_s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseMode { mode: 0, .. }))
        .expect("mode 0");
    destroy_s.step_action(mode0);
    if let Some(target_atk) = destroy_s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == attacker))
    {
        destroy_s.step_action(target_atk);
    }
    for _ in 0..16 {
        let told = destroy_s.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Destroyed { .. }))
        {
            break;
        }
        destroy_s.advance_default_action();
    }
    let destroy_facts = destroy_s.game().presentation_facts(PlayerId(0));
    let destroyed_fact = destroy_facts
        .iter()
        .find(|f| {
            f.lines
                .iter()
                .any(|l| matches!(l.kind, PresentationKind::Destroyed { .. }))
        })
        .expect("expected destroyed fact");
    assert!(destroyed_fact.cause.is_some());
    assert!(destroyed_fact.lines.iter().any(|l| l
        .labels
        .objects
        .values()
        .any(|n| n == "Gray Ogre")));

    // 3. Jet's Brainwashing (kicked) steals opponent's creature, creates a Clue,
    //    and returns control at cleanup with Rule::Cleanup.
    let mut control_s = five_color_setup(&["Jet's Brainwashing", "Gray Ogre"]);
    let stolen = control_s.force_permanent_on_battlefield(1, "Gray Ogre");
    control_s.force_card_in_hand(0, "Jet's Brainwashing");
    control_s.game_mut().scenario_refresh_priority().unwrap();
    control_s.game_mut().enable_presentation();

    cast_named(&mut control_s, "Jet's Brainwashing");
    // Choose kicker (Yes), then target opponent's Gray Ogre.
    for _ in 0..24 {
        let actions = control_s.action_space().actions.clone();
        if let Some(kick) = actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. }))
        {
            control_s.step_action(kick);
            continue;
        }
        if let Some(target) = actions
            .iter()
            .position(|a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == stolen))
        {
            control_s.step_action(target);
            continue;
        }
        let told = control_s.game().presentation_facts(PlayerId(0));
        if told.iter().flat_map(|f| &f.lines).any(|l| {
            matches!(
                l.kind,
                PresentationKind::ControlChanged {
                    returned: false,
                    ..
                }
            )
        }) && told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::TokenCreated { .. }))
        {
            break;
        }
        control_s.advance_default_action();
    }

    // Advance into opponent's turn so cleanup returns control of Gray Ogre.
    control_s.advance_to_active_step(1, StepKind::Main);
    let control_facts = control_s.game().presentation_facts(PlayerId(0));
    let gain = control_facts
        .iter()
        .find(|f| {
            f.lines.iter().any(|l| {
                matches!(
                    l.kind,
                    PresentationKind::ControlChanged {
                        controller,
                        returned: false,
                        ..
                    } if controller.0 == 0
                )
            })
        })
        .expect("expected control gain fact");
    assert!(gain.cause.is_some());
    assert!(gain.rule.is_none());
    assert!(gain
        .lines
        .iter()
        .any(|l| l.labels.objects.values().any(|n| n == "Gray Ogre")));

    let returned = control_facts
        .iter()
        .find(|f| {
            f.lines.iter().any(|l| {
                matches!(
                    l.kind,
                    PresentationKind::ControlChanged {
                        controller,
                        returned: true,
                        ..
                    } if controller.0 == 1
                )
            })
        })
        .expect("expected control return fact");
    assert_eq!(returned.rule, Some(PresentationRule::Cleanup));
    assert!(returned.position.is_some());
    assert!(returned
        .lines
        .iter()
        .any(|l| l.labels.objects.values().any(|n| n == "Gray Ogre")));
    assert!(
        control_facts
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(&l.kind, PresentationKind::TokenCreated { player, .. } if player.0 == 0 && l.labels.objects.values().any(|n| n == "Clue Token"))),
        "expected Clue token_created in {control_facts:#?}"
    );
}

/// Slice 8: CR 608.2b illegal-target fizzles (for both spells and targeted
/// abilities) carry `rule: Some(IllegalTargets)` and `cause: None`, while real
/// counterspells carry `rule: None` and `cause: Some(counterspell_resolution)`.
#[test]
fn illegal_target_fizzles_for_spells_and_abilities_are_separate_from_counterspells() {
    use managym::{
        agent::action::Action,
        experience::{PresentationKind, PresentationRule},
        state::{game_object::PlayerId, target::Target},
    };

    let cast_named = |scenario: &mut Scenario, name: &str| {
        let index = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| {
                matches!(a, Action::CastSpell { object, .. } if scenario.game().state[*object].name == name)
            })
            .unwrap_or_else(|| panic!("CastSpell {name} not offered"));
        scenario.step_action(index);
    };
    let choose_target = |scenario: &mut Scenario, target: Target| {
        let index = scenario
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::ChooseTarget { target: t, .. } if *t == target))
            .unwrap_or_else(|| panic!("ChooseTarget {target:?} not offered"));
        scenario.step_action(index);
    };
    let pay_if_prompted = |scenario: &mut Scenario| {
        for _ in 0..4 {
            if let Some(pay) = scenario
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. }))
            {
                scenario.step_action(pay);
            } else {
                break;
            }
        }
    };

    // 1. Double-Bolt on the same Gray Ogre: top Bolt kills it, bottom Bolt fizzles.
    let mut fizzle_s = five_color_setup(&["Lightning Bolt", "Gray Ogre"]);
    let ogre = fizzle_s.force_permanent_on_battlefield(1, "Gray Ogre");
    force_new_card_in_hand(&mut fizzle_s, 0, "Lightning Bolt");
    force_new_card_in_hand(&mut fizzle_s, 0, "Lightning Bolt");
    fizzle_s.game_mut().scenario_refresh_priority().unwrap();
    fizzle_s.game_mut().enable_presentation();

    cast_named(&mut fizzle_s, "Lightning Bolt");
    choose_target(&mut fizzle_s, Target::Permanent(ogre));
    pay_if_prompted(&mut fizzle_s);
    cast_named(&mut fizzle_s, "Lightning Bolt");
    choose_target(&mut fizzle_s, Target::Permanent(ogre));
    pay_if_prompted(&mut fizzle_s);
    for _ in 0..16 {
        let told = fizzle_s.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Countered { .. }))
        {
            break;
        }
        fizzle_s.advance_default_action();
    }
    let fizzle_facts = fizzle_s.game().presentation_facts(PlayerId(0));
    let spell_fizzle = fizzle_facts
        .iter()
        .find(|f| {
            f.lines
                .iter()
                .any(|l| matches!(l.kind, PresentationKind::Countered { .. }))
        })
        .expect("expected spell fizzle fact");
    assert_eq!(spell_fizzle.rule, Some(PresentationRule::IllegalTargets));
    assert_eq!(spell_fizzle.cause, None);
    assert!(spell_fizzle.position.is_some());
    assert!(spell_fizzle.lines.iter().any(|l| l
        .labels
        .stacks
        .values()
        .any(|n| n == "Lightning Bolt")));

    // 2. Real Counterspell counters Lightning Bolt with `rule: None` and `cause: Some(resolved)`.
    let mut counter_s = five_color_setup(&["Lightning Bolt", "Counterspell", "Gray Ogre"]);
    let ogre2 = counter_s.force_permanent_on_battlefield(1, "Gray Ogre");
    counter_s.force_card_in_hand(0, "Lightning Bolt");
    counter_s.force_card_in_hand(1, "Counterspell");
    counter_s.set_player_mana_pool(1, "10UU");
    counter_s.game_mut().scenario_refresh_priority().unwrap();
    counter_s.game_mut().enable_presentation();

    cast_named(&mut counter_s, "Lightning Bolt");
    choose_target(&mut counter_s, Target::Permanent(ogre2));
    pay_if_prompted(&mut counter_s);
    // Player 0 passes priority so Player 1 can cast Counterspell.
    assert!(counter_s.take_action_by_type(managym::agent::action::ActionType::PriorityPassPriority));
    cast_named(&mut counter_s, "Counterspell");
    pay_if_prompted(&mut counter_s);
    for _ in 0..16 {
        let told = counter_s.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Countered { .. }))
        {
            break;
        }
        counter_s.advance_default_action();
    }
    let counter_facts = counter_s.game().presentation_facts(PlayerId(0));
    let counter_resolved = counter_facts
        .iter()
        .find(|f| {
            f.lines.iter().any(|l| {
                matches!(l.kind, PresentationKind::Resolved { .. })
                    && l.labels.stacks.values().any(|n| n == "Counterspell")
            })
        })
        .expect("expected Counterspell resolved fact");
    let countered = counter_facts
        .iter()
        .find(|f| {
            f.lines
                .iter()
                .any(|l| matches!(l.kind, PresentationKind::Countered { .. }))
        })
        .expect("expected countered spell fact");
    assert_eq!(countered.rule, None);
    assert_eq!(countered.cause, Some(counter_resolved.id));
    assert!(countered
        .lines
        .iter()
        .any(|line| line.labels.stacks.iter().any(|(id, name)| {
            name == "Lightning Bolt" && line.labels.stack_keys.contains_key(id)
        })));

    // 3. Targeted triggered ability fizzles when its target leaves before resolution.
    let mut ability_s = five_color_setup(&["Earth Kingdom Jailer", "Lightning Bolt", "Gray Ogre"]);
    let ogre3 = ability_s.force_permanent_on_battlefield(1, "Gray Ogre");
    ability_s.force_card_in_hand(0, "Earth Kingdom Jailer");
    ability_s.force_card_in_hand(0, "Lightning Bolt");
    ability_s.game_mut().scenario_refresh_priority().unwrap();
    ability_s.game_mut().enable_presentation();

    cast_named(&mut ability_s, "Earth Kingdom Jailer");
    // Resolve Earth Kingdom Jailer and target Gray Ogre with its ETB trigger.
    for _ in 0..16 {
        let actions = ability_s.action_space().actions.clone();
        if let Some(target) = actions
            .iter()
            .position(|a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ogre3))
        {
            ability_s.step_action(target);
            break;
        }
        ability_s.advance_default_action();
    }
    // In response to the Jailer's ETB trigger, Bolt Gray Ogre so the trigger fizzles.
    cast_named(&mut ability_s, "Lightning Bolt");
    choose_target(&mut ability_s, Target::Permanent(ogre3));
    pay_if_prompted(&mut ability_s);
    for _ in 0..16 {
        let told = ability_s.game().presentation_facts(PlayerId(0));
        if told
            .iter()
            .flat_map(|f| &f.lines)
            .any(|l| matches!(l.kind, PresentationKind::Countered { .. }))
        {
            break;
        }
        ability_s.advance_default_action();
    }
    let ability_facts = ability_s.game().presentation_facts(PlayerId(0));
    let trigger_stack = ability_facts
        .iter()
        .flat_map(|f| &f.lines)
        .find_map(|l| match l.kind {
            PresentationKind::Triggered { stack, .. } => Some(stack),
            _ => None,
        })
        .expect("expected Earth Kingdom Jailer trigger");
    let ability_fizzle = ability_facts
        .iter()
        .find(|f| {
            f.lines.iter().any(|l| {
                matches!(l.kind, PresentationKind::Countered { stack } if stack == trigger_stack)
            })
        })
        .expect("expected fizzled ability fact");
    assert_eq!(ability_fizzle.rule, Some(PresentationRule::IllegalTargets));
    assert_eq!(ability_fizzle.cause, None);
    assert!(ability_fizzle.position.is_some());
    assert_eq!(
        ability_fizzle.lines[0]
            .labels
            .stacks
            .get(&trigger_stack.0.to_string())
            .map(String::as_str),
        Some("Earth Kingdom Jailer")
    );
}

#[test]
fn face_down_spell_presentation_uses_the_stack_alias() {
    use crate::support::{
        inspect::{top_spell, zone_of},
        play::{cast_card, cast_profile, resolve_top, settle, spend_colorless},
    };
    use managym::{
        experience::{PresentationKind as Kind, StackRenderId, SubjectRef},
        state::{
            card::SpellProfile,
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    for countered in [false, true] {
        let mut scenario = five_color_setup(&["Grim Haruspex", "Counterspell"]);
        let card = force_new_card_in_hand(&mut scenario, 0, "Grim Haruspex");
        let physical_id = scenario.game().state[card].id.0.to_string();
        scenario.set_player_mana_pool(0, "3");
        scenario.set_player_mana_pool(1, "UU");
        scenario.game_mut().enable_presentation();

        cast_profile(&mut scenario, card, SpellProfile::FaceDown);
        spend_colorless(&mut scenario);
        let spell = top_spell(&scenario);
        let stack = StackRenderId(spell.id.0.into());
        let stack_key = stack.0.to_string();
        assert_ne!(stack_key, physical_id);
        if countered {
            let spell = spell.object;
            let counter = force_new_card_in_hand(&mut scenario, 1, "Counterspell");
            scenario.pass_priority();
            cast_card(&mut scenario, counter);
            if scenario.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget
            {
                assert!(scenario.choose_target(Target::StackSpell(spell)));
            }
            assert_eq!(
                top_spell(&scenario).answers.chosen,
                [Target::StackSpell(spell)]
            );
            resolve_top(&mut scenario);
            assert_eq!(zone_of(&scenario, spell), Some(ZoneType::Graveyard));
        } else {
            settle(&mut scenario);
        }

        for viewer in [PlayerId(0), PlayerId(1)] {
            let facts = scenario.game().presentation_facts(viewer);
            let lines: Vec<_> = facts.iter().flat_map(|fact| &fact.lines).collect();
            let cast = lines
                .iter()
                .find(|line| matches!(line.kind, Kind::Cast { stack: id, .. } if id == stack))
                .expect("face-down cast");
            assert_eq!(cast.labels.stacks[&stack_key], "a face-down permanent");
            assert_eq!(
                cast.labels.objects[&format!("{stack_key}:0")],
                "a face-down permanent"
            );
            assert!(cast.labels.stack_keys.is_empty());
            assert!(cast.labels.object_keys.is_empty());

            for line in &lines {
                assert!(!line.labels.stacks.contains_key(&physical_id));
                assert!(line
                    .labels
                    .objects
                    .keys()
                    .all(|id| { id.split_once(':').unwrap().0 != physical_id }));
                assert!(!line.labels.stack_keys.contains_key(&stack_key));
            }
            if countered {
                let targeted = lines.iter().find(|line| {
                    matches!(line.kind, Kind::Targeted { target: SubjectRef::Stack { id }, .. } if id == stack)
                }).expect("Counterspell targeting the face-down spell");
                assert_eq!(targeted.labels.stacks[&stack_key], "a face-down permanent");
                assert!(targeted.labels.stacks.iter().any(|(id, name)| {
                    name == "Counterspell" && targeted.labels.stack_keys.contains_key(id)
                }));
                assert!(!lines
                    .iter()
                    .any(|line| matches!(line.kind, Kind::Countered { .. })));
            } else {
                let resolved = lines
                    .iter()
                    .find(|line| matches!(line.kind, Kind::Resolved { stack: id } if id == stack))
                    .expect("resolution uses the cast alias");
                assert_eq!(resolved.labels.stacks[&stack_key], "a face-down permanent");
                assert!(resolved.labels.object_keys.is_empty());
            }
        }
    }
}

#[test]
fn permanent_presentation_keys_follow_the_shown_face_through_death() {
    use crate::support::play::{cast, resolve_top, settle, spend_colorless};
    use managym::{
        experience::PresentationKind as Kind,
        state::game_object::{PlayerId, Target},
    };

    let chameleon = "Chameleon, Master of Disguise";
    for (setup_spell, shown_name) in [
        ("Manifest Dread", "a face-down permanent"),
        (chameleon, chameleon),
        ("Clone", "Gray Ogre"),
    ] {
        let mut scenario = five_color_setup(&[setup_spell, "Gray Ogre", "Lightning Bolt"]);
        let original = if setup_spell == "Manifest Dread" {
            pin_library_top(&mut scenario, 0, &["Gray Ogre", "Forest"]);
            None
        } else {
            Some(scenario.force_permanent_on_battlefield(0, "Gray Ogre"))
        };
        cast(&mut scenario, setup_spell);
        spend_colorless(&mut scenario);
        resolve_top(&mut scenario);
        if let Some(original) = original {
            assert!(scenario.choose_target(Target::Permanent(original)));
        }
        settle(&mut scenario);
        let permanent = scenario
            .game()
            .state
            .permanents
            .iter()
            .flatten()
            .find(|p| {
                p.controller == PlayerId(0)
                    && Some(p.object)
                        != original.and_then(|id| scenario.game().permanent_object(id))
            })
            .expect("new permanent");
        let victim = scenario
            .game()
            .state
            .permanent_of(permanent.object)
            .unwrap();
        let id = permanent.id.0.to_string();
        scenario.game_mut().enable_presentation();
        cast(&mut scenario, "Lightning Bolt");
        assert!(scenario.choose_target(Target::Permanent(victim)));
        settle(&mut scenario);

        for viewer in [PlayerId(0), PlayerId(1)] {
            let facts = scenario.game().presentation_facts(viewer);
            let mut seen = [false; 3];
            for line in facts.iter().flat_map(|fact| &fact.lines) {
                let Some((label_id, name)) = line
                    .labels
                    .objects
                    .iter()
                    .find(|(key, _)| key.split_once(':').unwrap().0 == id)
                else {
                    continue;
                };
                assert_eq!(name, shown_name);
                assert_eq!(
                    line.labels
                        .object_face_keys
                        .get(label_id)
                        .map(String::as_str),
                    (setup_spell == chameleon).then_some("lea.gray_ogre"),
                );
                assert_eq!(
                    line.labels.object_keys.get(label_id).map(String::as_str),
                    (setup_spell == "Clone").then_some("lea.gray_ogre"),
                    "{setup_spell} for {viewer:?}: {line:?}"
                );
                match line.kind {
                    Kind::Targeted { .. } => {
                        seen[0] = true;
                        assert!(line.labels.stacks.iter().any(|(id, name)| {
                            name == "Lightning Bolt" && line.labels.stack_keys.contains_key(id)
                        }));
                    }
                    Kind::Damage { .. } => seen[1] = true,
                    Kind::Died { .. } => seen[2] = true,
                    _ => {}
                }
            }
            assert_eq!(seen, [true; 3], "{setup_spell} for {viewer:?}");
        }
    }
}

#[test]
fn simultaneous_mill_attributes_each_trigger_to_its_own_seat() {
    use crate::support::play::{activate_named, settle};
    use managym::{
        experience::{PlayerId as Seat, PresentationKind},
        state::{
            ability::{Ability, Actor, Effect, Per, TriggerCondition},
            game_object::PlayerId,
            predicate::CardPredicate,
        },
    };

    let mut scenario = five_color_setup(&["Syr Konrad, the Grim", "Robot Domination", "Gray Ogre"]);
    scenario.force_permanent_on_battlefield(0, "Syr Konrad, the Grim");
    let listeners = [
        scenario.force_permanent_on_battlefield(0, "Forest"),
        scenario.force_permanent_on_battlefield(1, "Robot Domination"),
    ];
    let watcher = scenario.game().permanent_object(listeners[0]).unwrap();
    inject_ability(
        &mut scenario,
        watcher,
        Ability::Triggered {
            condition: TriggerCondition::OnceEachTurn {
                condition: Box::new(TriggerCondition::PutIntoGraveyard {
                    whose: Actor::You,
                    predicate: CardPredicate::creature(),
                    except_from: None,
                    per: Per::Batch,
                }),
            },
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        },
    );
    for player in 0..2 {
        pin_library_top(&mut scenario, player, &["Gray Ogre"]);
    }
    scenario.game_mut().enable_presentation();
    activate_named(&mut scenario, "Syr Konrad, the Grim", 0);
    settle(&mut scenario);

    let facts = scenario.game().presentation_facts(PlayerId(0));
    let lines: Vec<_> = facts
        .iter()
        .flat_map(|fact| fact.lines.iter().map(move |line| (fact, &line.kind)))
        .collect();
    for (seat, listener) in listeners.into_iter().enumerate() {
        let entity = scenario.game().state.permanents[listener]
            .as_ref()
            .unwrap()
            .id
            .0;
        let mill = lines
            .iter()
            .find(|(_, kind)| matches!(kind, PresentationKind::Milled { player, .. } if *player == Seat(seat as u8)))
            .expect("each seat milled")
            .0;
        let causes: Vec<_> = lines
            .iter()
            .filter(|(_, kind)| matches!(kind, PresentationKind::Triggered { source, .. } if source.entity == entity))
            .map(|(fact, _)| fact.cause)
            .collect();
        assert_eq!(causes, [Some(mill.id)], "seat {seat}");
    }
}

#[test]
fn simultaneous_mill_ignores_a_card_redirected_to_exile() {
    use crate::support::play::{cast_card, settle};
    use managym::{experience::PresentationKind, state::game_object::PlayerId};

    let mut scenario = five_color_setup(&[
        "Undead Butler",
        "Dryad Militant",
        "Robot Domination",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    scenario.force_permanent_on_battlefield(0, "Dryad Militant");
    let domination = scenario.force_permanent_on_battlefield(0, "Robot Domination");
    let source_id = scenario.game().state.permanents[domination]
        .as_ref()
        .unwrap()
        .id;
    let butler = force_new_card_in_hand(&mut scenario, 0, "Undead Butler");
    pin_top(&mut scenario, &["Lightning Bolt", "Gray Ogre", "Island"]);
    scenario.game_mut().enable_presentation();
    cast_card(&mut scenario, butler);
    settle(&mut scenario);

    let facts = scenario.game().presentation_facts(PlayerId(0));
    let trigger = facts
        .iter()
        .find(|fact| {
            fact.lines.iter().any(|line| match line.kind {
                PresentationKind::Triggered { source, .. } => source.entity == source_id.0,
                _ => false,
            })
        })
        .expect("Domination triggered");
    let cause = facts
        .iter()
        .find(|fact| Some(fact.id) == trigger.cause)
        .expect("trigger cause");
    assert!(cause.lines.iter().any(|line| {
        matches!(line.kind, PresentationKind::Milled { .. })
            && line.labels.objects.values().any(|name| name == "Gray Ogre")
    }));
    assert!(facts
        .iter()
        .flat_map(|fact| &fact.lines)
        .any(|line| matches!(line.kind, PresentationKind::Exiled { .. })));
}

mod batch_moves {
    use super::*;
    use crate::support::play::{attack_with, cast, settle};
    use managym::{
        experience::{PlayerId as Seat, PresentationKind as Kind},
        flow::presentation::PresentationFact,
        state::{
            game_object::{PlayerId, PublicId},
            permanent::CounterKind,
            target::Target,
        },
    };

    fn listener(s: &mut Scenario, seat: usize, name: &str) -> PublicId {
        let permanent = s.force_permanent_on_battlefield(seat, name);
        s.game().state.permanents[permanent].as_ref().unwrap().id
    }

    fn cause(facts: &[PresentationFact], id: PublicId) -> &PresentationFact {
        let mut triggers = facts.iter().filter(|fact| {
            fact.lines.iter().any(
                |line| matches!(line.kind, Kind::Triggered { source, .. } if source.entity == id.0),
            )
        });
        let trigger = triggers.next().expect("listener triggered");
        assert!(triggers.next().is_none(), "one occurrence");
        facts
            .iter()
            .find(|fact| Some(fact.id) == trigger.cause)
            .expect("trigger cause")
    }

    #[test]
    fn death_batch_follows_the_other_creature_even_when_the_listener_dies() {
        for watcher in ["Great Fierce Bee", "Kraven the Hunter"] {
            for spell in ["Day of Judgment", "Pyroclasm", "Blasphemous Edict"] {
                let mut s = five_color_setup(&[watcher, "Raging Goblin", spell]);
                let id = listener(&mut s, 0, watcher);
                s.force_permanent_on_battlefield(1, "Raging Goblin");
                s.game_mut().enable_presentation();
                cast(&mut s, spell);
                settle(&mut s);
                let facts = s.game().presentation_facts(PlayerId(0));
                let death = cause(&facts, id);
                assert!(
                    death.lines.iter().any(|line| matches!(
                        (spell, &line.kind),
                        ("Day of Judgment", Kind::Destroyed { .. })
                            | ("Pyroclasm", Kind::Died { .. })
                            | (
                                "Blasphemous Edict",
                                Kind::Sacrificed {
                                    player: Seat(1),
                                    ..
                                }
                            )
                    )),
                    "{watcher} after {spell}: {death:?}"
                );
            }
        }
    }

    #[test]
    fn token_deaths_still_have_an_arrival_after_the_tokens_cease() {
        let mut s = five_color_setup(&["Great Fierce Bee", "Dragon Fodder", "Day of Judgment"]);
        let id = listener(&mut s, 0, "Great Fierce Bee");
        cast(&mut s, "Dragon Fodder");
        settle(&mut s);
        s.game_mut().enable_presentation();
        cast(&mut s, "Day of Judgment");
        settle(&mut s);
        let facts = s.game().presentation_facts(PlayerId(0));
        assert!(cause(&facts, id)
            .lines
            .iter()
            .any(|line| matches!(line.kind, Kind::Destroyed { .. })));
    }

    #[test]
    fn finished_saga_follows_the_sacrifice_even_when_listed_as_dead() {
        let mut s = five_color_setup(&["Great Fierce Bee", "Summon: Choco/Mog"]);
        let id = listener(&mut s, 0, "Great Fierce Bee");
        let saga = s.force_permanent_on_battlefield(0, "Summon: Choco/Mog");
        s.game_mut().enable_presentation();
        set_counters(&mut s, saga, CounterKind::Lore, 3);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        let facts = s.game().presentation_facts(PlayerId(0));
        assert!(cause(&facts, id)
            .lines
            .iter()
            .any(|line| matches!(line.kind, Kind::Sacrificed { .. })));
    }

    #[test]
    fn each_mako_follows_its_own_discard_including_a_redirect_to_exile() {
        let mut s = five_color_setup(&[
            "Dragon Mage",
            "Marauding Mako",
            "Dryad Militant",
            "Lightning Bolt",
            "Gray Ogre",
        ]);
        let dragon = s.force_permanent_on_battlefield(0, "Dragon Mage");
        clear_summoning_sickness(&mut s, dragon);
        s.force_permanent_on_battlefield(0, "Dryad Militant");
        let makos = [0, 1].map(|seat| listener(&mut s, seat, "Marauding Mako"));
        // The creature-only listener must skip the first card of seat one's discard.
        use managym::state::{
            ability::{Ability, Actor, Effect, Per, TriggerCondition, TriggerSubject},
            predicate::CardPredicate,
        };
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let filtered = s.game().state.permanents[forest].as_ref().unwrap().id;
        let object = s.game().permanent_object(forest).unwrap();
        inject_ability(
            &mut s,
            object,
            Ability::Triggered {
                condition: TriggerCondition::Discards {
                    who: Actor::You,
                    card: TriggerSubject::any(CardPredicate::creature()),
                    per: Per::Batch,
                },
                intervening_if: None,
                program: vec![Effect::gain_life(1)].into(),
            },
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        for (seat, name) in ["Gray Ogre", "Lightning Bolt"].into_iter().enumerate() {
            clear_hand(&mut s, seat);
            force_new_card_in_hand(&mut s, seat, name);
        }
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.game_mut().enable_presentation();
        attack_with(&mut s, dragon);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        let facts = s.game().presentation_facts(PlayerId(0));
        assert!(cause(&facts, filtered).lines.iter().any(|line| matches!(
            line.kind,
            Kind::Discarded {
                player: Seat(1),
                ..
            }
        )));
        assert!(cause(&facts, makos[0]).lines.iter().any(|line| matches!(
            line.kind,
            Kind::Discarded {
                player: Seat(0),
                ..
            }
        )));
        assert!(cause(&facts, makos[1])
            .lines
            .iter()
            .any(|line| matches!(line.kind, Kind::Exiled { .. })));
    }

    #[test]
    fn ketramose_ignores_library_exile_and_follows_the_battlefield_exile() {
        let god = "Ketramose, the New Dawn";
        let mut s =
            five_color_setup(&[god, "Reckless Impulse", "Swords to Plowshares", "Gray Ogre"]);
        let id = listener(&mut s, 0, god);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().enable_presentation();
        cast(&mut s, "Reckless Impulse");
        settle(&mut s);
        cast(&mut s, "Swords to Plowshares");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let facts = s.game().presentation_facts(PlayerId(0));
        assert!(cause(&facts, id).lines.iter().any(|line| matches!(
            line.kind,
            Kind::Exiled { .. }
        ) && line
            .labels
            .objects
            .values()
            .any(|name| name == "Gray Ogre")));
    }

    #[test]
    fn exile_and_graveyard_triggers_follow_the_same_lantern_move() {
        for watcher in [
            "Ketramose, the New Dawn",
            "Fang, Fearless l'Cie",
            "Syr Konrad, the Grim",
        ] {
            let mut s = five_color_setup(&[watcher, "Soul-Guide Lantern", "Gray Ogre"]);
            let id = listener(&mut s, 0, watcher);
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
            s.game_mut().enable_presentation();
            cast(&mut s, "Soul-Guide Lantern");
            settle(&mut s);
            let facts = s.game().presentation_facts(PlayerId(0));
            assert!(cause(&facts, id)
                .lines
                .iter()
                .any(|line| matches!(line.kind, Kind::Exiled { .. })));
        }
    }

    #[test]
    fn untold_graveyard_departures_keep_the_resolving_spell_as_parent() {
        for watcher in ["Fang, Fearless l'Cie", "Syr Konrad, the Grim"] {
            let mut s = five_color_setup(&[watcher, "Zombify", "Gray Ogre"]);
            let id = listener(&mut s, 0, watcher);
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            s.game_mut().enable_presentation();
            cast(&mut s, "Zombify");
            assert!(s.choose_target(Target::GraveyardCard(ogre)));
            settle(&mut s);
            let facts = s.game().presentation_facts(PlayerId(0));
            let moved = cause(&facts, id);
            assert!(moved.lines.is_empty());
            assert!(facts.iter().any(|fact| Some(fact.id) == moved.cause
                && fact
                    .lines
                    .iter()
                    .any(|line| matches!(line.kind, Kind::Resolved { .. }))));
        }
    }
}

mod resolution_history {
    use super::*;
    use crate::support::play::{
        activate, choose_entry_value, play_land, resolve_top, settle, spend_colorless,
    };
    use managym::{
        experience::{PlayerId as Seat, PresentationKind as Kind},
        state::{game_object::PlayerId, permanent::CounterKind, target::Target},
    };

    fn history(s: &Scenario) -> Vec<Kind> {
        s.game()
            .presentation_facts(PlayerId(0))
            .into_iter()
            .flat_map(|fact| fact.lines)
            .map(|line| line.kind)
            .collect()
    }

    fn stacked_miracle() -> Scenario {
        use crate::support::play::cast;
        use managym::agent::action::ActionType;

        let mut s = five_color_setup(&[
            "Lorehold, the Historian",
            "Divination",
            "Lightning Bolt",
            "Stifle",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Lorehold, the Historian");
        pin_top(&mut s, &["Lightning Bolt", "Gray Ogre"]);
        s.game_mut().enable_presentation();
        cast(&mut s, "Divination");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.take_action_by_type(ActionType::PayCost));
        s
    }

    #[test]
    fn targeting_a_miracle_names_the_revealed_card_for_the_opponent() {
        let mut s = stacked_miracle();
        let trigger = s.game().state.stack_objects.last().unwrap().id();
        crate::support::play::cast(&mut s, "Stifle");
        assert!(s.choose_target(Target::StackAbility(trigger)));
        assert!(s
            .game()
            .presentation_facts(PlayerId(1))
            .iter()
            .flat_map(|fact| &fact.lines)
            .any(|line| {
                matches!(line.kind, Kind::Targeted { .. })
                    && line
                        .labels
                        .stack_keys
                        .get(&trigger.0.to_string())
                        .is_some_and(|key| key == "lea.lightning_bolt")
            }));
    }

    #[test]
    fn miracle_keeps_the_revealed_face_across_the_cast_choice() {
        use managym::agent::action::ActionType;
        let mut s = stacked_miracle();
        resolve_top(&mut s);
        assert!(!history(&s)
            .iter()
            .any(|kind| matches!(kind, Kind::AbilityResolved { .. })));
        s.game_mut().take_presentation_positions();
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        for seat in [PlayerId(0), PlayerId(1)] {
            let facts = s.game().presentation_facts(seat);
            let line = facts
                .iter()
                .flat_map(|fact| &fact.lines)
                .find(|line| matches!(line.kind, Kind::AbilityResolved { .. }))
                .unwrap();
            let Kind::AbilityResolved { source, stack } = line.kind else {
                unreachable!()
            };
            let key = format!("{}:{}", source.entity, source.incarnation);
            assert_eq!(line.labels.objects[&key], "Lightning Bolt");
            assert_eq!(
                line.labels.stack_keys[&stack.0.to_string()],
                "lea.lightning_bolt"
            );
        }
    }

    #[test]
    fn hamlet_waits_for_the_land_name_across_revisions() {
        let mut s = five_color_setup(&["Petrified Hamlet", "Evolving Wilds"]);
        s.game_mut().enable_presentation();
        play_land(&mut s, "Petrified Hamlet");
        resolve_top(&mut s);
        let resolutions = |s: &Scenario| {
            history(s)
                .iter()
                .filter(|kind| matches!(kind, Kind::AbilityResolved { .. }))
                .count()
        };
        assert_eq!(resolutions(&s), 0);
        s.game_mut().take_presentation_positions();
        choose_entry_value(&mut s, "Evolving Wilds");
        assert_eq!(resolutions(&s), 1);
    }

    #[test]
    fn ral_reports_each_flip_and_distinguishes_scheduling_from_skipping() {
        let mut s = five_color_setup(&["Ral Zarek, Guest Lecturer", "Edgar, King of Figaro"]);
        s.force_permanent_on_battlefield(0, "Edgar, King of Figaro");
        let ral = enter_battlefield(&mut s, "Ral Zarek, Guest Lecturer");
        set_counters(&mut s, ral, CounterKind::Loyalty, 7);
        s.game_mut().enable_presentation();
        activate(&mut s, ral, 3);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        let kinds = history(&s);
        assert_eq!(kinds.iter().filter(|k| matches!(k, Kind::CoinFlipped { player: Seat(0), results } if results == &[true])).count(), 5);
        assert_eq!(
            kinds
                .iter()
                .filter(|k| matches!(
                    k,
                    Kind::TurnsSkipped {
                        player: Seat(1),
                        scheduled: true,
                        count: 1
                    }
                ))
                .count(),
            5
        );
        s.game_mut().take_presentation_positions();
        s.advance_to_active_step(0, StepKind::Upkeep);
        let kinds = history(&s);
        let skip = kinds
            .iter()
            .position(|k| {
                matches!(
                    k,
                    Kind::TurnsSkipped {
                        player: Seat(1),
                        scheduled: false,
                        count: 1
                    }
                )
            })
            .unwrap();
        assert!(matches!(
            kinds[skip + 1],
            Kind::TurnStarted {
                player: Seat(0),
                ..
            }
        ));
    }

    #[test]
    fn gold_saucer_reports_a_single_flip() {
        let mut s = five_color_setup(&["The Gold Saucer"]);
        let saucer = s.force_permanent_on_battlefield(0, "The Gold Saucer");
        s.set_player_mana_pool(0, "2");
        s.game_mut().enable_presentation();
        activate(&mut s, saucer, 0);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            history(&s)
                .iter()
                .filter(|k| matches!(k, Kind::CoinFlipped { results, .. } if results.len() == 1))
                .count(),
            1
        );
    }
}
