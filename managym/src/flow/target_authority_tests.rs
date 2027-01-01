//! Exact event identities and stack targets: enumeration, acceptance and resolution.

use crate::state::ability::Modes;
use crate::state::ability::PaymentCost;
use crate::state::ability::TriggerCondition;
use crate::state::ability::TurnStep;
use crate::state::ability::{InlineTrigger, Program, TriggerCarrier};
use crate::state::stack_object::AdditionalCostKind;
use crate::state::stack_object::TargetAnswers;
use std::collections::BTreeMap;

use crate::{
    agent::{
        action::{Action, ActionSpaceKind, ActionType},
        decision_surface::{DecisionOption, DecisionVerb},
        env::{Env, GameSnapshot},
        observation::Observation,
    },
    decision::{Command, DecisionFrame},
    flow::{
        decision::Frame,
        game::Game,
        retarget::Retargeted,
        statics::Asker,
        trigger::{PendingTrigger, TriggerId},
    },
    state::{
        ability::{
            Actor, Aggregate, BoundController, Effect, EffectValue, ObjectClause, ObjectProperty,
            ObjectSelector, PlayerSelector, TargetRequirement, TargetSpec, TargetsTogether,
            TriggerSubject, Whose,
        },
        card::{CardType, Keyword, Keywords},
        effect::{EffectDuration, Modification},
        game_object::{AbilitySource, ObjectId, PermanentId, PlayerId, Target},
        player::PlayerConfig,
        predicate::CardPredicate,
        zone::{ZoneSet, ZoneType},
    },
};

/// Hexproof until end of turn, as a resolved spell would grant it.
fn grant_hexproof(game: &mut Game, id: PermanentId) {
    grant_keyword(game, id, Keyword::Hexproof);
}

fn grant_keyword(game: &mut Game, id: PermanentId, keyword: Keyword) {
    let affected = game.affected_permanent(id).unwrap();
    game.apply_continuous(
        None,
        PlayerId(0),
        [affected],
        Modification::AddKeywords(Keywords::of(&[keyword])),
        EffectDuration::EndOfTurn,
    );
}

pub(super) fn fixture() -> (Game, ObjectId, ObjectId, Target, Target) {
    let deck = BTreeMap::from([
        ("Gray Ogre".to_string(), 8),
        ("Lightning Bolt".to_string(), 8),
        ("Mountain".to_string(), 24),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("p0", deck.clone()),
            PlayerConfig::new("p1", deck),
        ],
        115_2026,
        false,
    );
    game.keep_opening_hands();
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    let land = game
        .scenario_force_battlefield(PlayerId(0), "Mountain", true)
        .unwrap();
    let card_named = |name: &str| {
        game.state
            .latest_objects()
            .find(|(_, object)| object.owner == PlayerId(1) && object.name == name)
            .unwrap()
            .0
    };
    let bolt = card_named("Lightning Bolt");
    let ogre_spell = card_named("Gray Ogre");
    let (bolt, _) = game
        .announce_spell_on_stack(PlayerId(1), bolt, Default::default())
        .unwrap();
    let (ogre_spell, _) = game
        .announce_spell_on_stack(PlayerId(1), ogre_spell, Default::default())
        .unwrap();
    (
        game,
        bolt,
        ogre_spell,
        Target::Permanent(ogre),
        Target::Permanent(land),
    )
}

fn trigger(source: ObjectId, effects: impl Into<Program>, order: u64) -> PendingTrigger {
    let mut pending = PendingTrigger::new(
        TriggerId(order),
        PlayerId(0),
        AbilitySource::new(source, None),
        0,
    );
    pending.inline = Some(std::sync::Arc::new(InlineTrigger::new(
        TriggerCarrier::Delayed,
        effects,
    )));
    pending
}

/// The snapshot's single exact identity still projects the v16 `card` slot,
/// even after the source departs and its storage slot holds another object.
#[test]
fn trigger_source_snapshot_keeps_v16_bytes_after_departure() {
    use crate::flow::triggers::TriggerSourceSnapshot;

    let (mut game, _, _, Target::Permanent(permanent), _) = fixture() else {
        unreachable!()
    };
    let object = game.state.permanents[permanent].as_ref().unwrap().object;
    let object = game.move_object(object, ZoneType::Graveyard);
    let object = game.move_object(object, ZoneType::Battlefield);
    assert!(object.generation() > 0);
    let source = TriggerSourceSnapshot::from(game.snapshot_current_permanent(object).unwrap());
    let expected = format!(
        "{{\"card\":{},\"controller\":0,\"lki\":{}}}",
        object.slot(),
        serde_json::to_string(&source.lki).unwrap()
    );
    assert_eq!(serde_json::to_string(&source).unwrap(), expected);

    game.move_object(object, ZoneType::Graveyard);
    assert!(game.state.object(source.object).is_err());
    assert_eq!(source.object, object);
    assert_eq!(serde_json::to_string(&source).unwrap(), expected);
}

#[test]
fn cr_400_zone_event_keeps_its_departure_after_a_later_death() {
    use crate::flow::event::GameEvent;

    let (mut game, _, _, Target::Permanent(first), _) = fixture() else {
        unreachable!()
    };
    let object = game.state.permanents[first].as_ref().unwrap().object;
    let original = game.state.now(object);
    let object = game.move_object(object, ZoneType::Graveyard);
    let event = game.state.events.iter().last().unwrap().clone();
    let GameEvent::CardMoved {
        object_id: became,
        departed,
        ..
    } = &event
    else {
        panic!("committed zone event")
    };
    assert_eq!(*departed, Some(original));
    assert_eq!(
        game.state.object_of(game.state.card_id(object).unwrap()),
        *became
    );
    assert_ne!(*became, original);
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        serde_json::json!({"CardMoved": {
            "card": object.slot(),
            "from": "Battlefield",
            "to": "Graveyard",
            "controller": 0
        }})
    );

    let object = game.move_object(object, ZoneType::Battlefield);
    let second = game.state.permanent_of(game.state.now(object)).unwrap();
    let object = game.move_object(object, ZoneType::Graveyard);
    assert_ne!(first, second);
    assert_eq!(
        game.object_lki(original).map(|lki| lki.permanent),
        Some(first)
    );
    let sources = game.trigger_ability_sources(&event);
    assert!(sources.iter().any(|source| source.object == original));
    assert!(!sources.iter().any(|source| source
        .lki
        .as_ref()
        .is_some_and(|lki| lki.permanent == second)));
    assert!(game.state.object(*became).is_err());
    let fork = game.clone();
    assert_eq!(
        fork.object_lki(original).map(|lki| lki.permanent),
        Some(first)
    );

    let object = game.move_object(object, ZoneType::Hand);
    let hand_event = game.state.events.iter().last().unwrap();
    assert!(!game
        .trigger_ability_sources(hand_event)
        .iter()
        .any(|source| source.object == object));
}

#[test]
fn stack_target_mana_value_boundaries_have_explicit_expected_choices() {
    let (game, bolt, ogre, permanent, land) = fixture();
    // CR 202.3: Bolt has mana value 1, Ogre 3, Mountain 0. CR 115.1 / 601.2c:
    // a restricted target must satisfy the restriction, including equality.
    // Preserve candidate order: newest spell first, then battlefield order.
    let cases = [
        (
            0,
            vec![
                Target::StackSpell(ogre),
                Target::StackSpell(bolt),
                permanent,
                land,
            ],
        ),
        (
            1,
            vec![
                Target::StackSpell(ogre),
                Target::StackSpell(bolt),
                permanent,
            ],
        ),
        (2, vec![Target::StackSpell(ogre), permanent]),
        (3, vec![Target::StackSpell(ogre), permanent]),
        (4, vec![]),
    ];
    for (minimum, expected) in cases {
        let spec = TargetSpec::spell_or_permanent(
            CardPredicate::default().with(|fields| fields.min_mana_value = Some(minimum)),
        );
        assert_eq!(game.legal_targets_for_spec(&spec, PlayerId(0)), expected);
        for target in [
            Target::StackSpell(ogre),
            Target::StackSpell(bolt),
            permanent,
            land,
        ] {
            assert_eq!(
                game.test_target_is_legal(target, &spec, PlayerId(0)),
                expected.contains(&target)
            );
        }
    }
    assert_eq!(
        game.legal_targets_for_spec(&TargetSpec::spell(), PlayerId(0)),
        vec![Target::StackSpell(ogre), Target::StackSpell(bolt)]
    );
}

#[test]
fn player_and_graveyard_targets_preserve_scope_and_order() {
    let (mut game, bolt, ogre, permanent, _) = fixture();
    // CR 115.2: player choices do not admit cards, and graveyard choices do
    // not admit battlefield objects. Mixed choices keep players first.
    for (controller, opponent) in [(PlayerId(0), PlayerId(1)), (PlayerId(1), PlayerId(0))] {
        assert_eq!(
            game.legal_targets_for_spec(&TargetSpec::player(), controller),
            vec![Target::Player(PlayerId(0)), Target::Player(PlayerId(1))]
        );
        assert_eq!(
            game.legal_targets_for_spec(&TargetSpec::opponent(), controller),
            vec![Target::Player(opponent)]
        );
        assert_eq!(
            game.legal_targets_for_spec(&TargetSpec::any_target(), controller),
            vec![
                Target::Player(PlayerId(0)),
                Target::Player(PlayerId(1)),
                permanent
            ]
        );
    }
    let bolt = game.move_object(bolt, ZoneType::Graveyard);
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    let spec = TargetSpec::graveyard_card_you_own(CardPredicate::default());
    assert!(game.legal_targets_for_spec(&spec, PlayerId(0)).is_empty());
    assert_eq!(
        game.legal_targets_for_spec(&spec, PlayerId(1)),
        vec![
            Target::GraveyardCard(game.state.now(bolt)),
            Target::GraveyardCard(game.state.now(ogre)),
        ]
    );
    assert_eq!(
        game.legal_targets_for_spec(
            &TargetSpec::graveyard_card_you_own(CardPredicate::creature()),
            PlayerId(1)
        ),
        vec![Target::GraveyardCard(game.state.now(ogre))]
    );
}

#[test]
fn alternatives_offer_each_target_once_in_domain_order() {
    let (mut game, bolt, ogre, creature, Target::Permanent(land)) = fixture() else {
        unreachable!()
    };
    let buried = game.move_object(game.permanent_object(land).unwrap(), ZoneType::Graveyard);
    // The creature matches two branches. Branch order does not order the offers.
    let spec = TargetSpec {
        players: Some(Actor::AnyPlayer),
        objects: ObjectClause::any_of(vec![
            ObjectClause::creature(),
            ObjectClause::spell_matching(CardPredicate::default()),
            ObjectClause::graveyard_card_by(Actor::AnyPlayer, CardPredicate::default()),
            TargetSpec::any_target().objects,
        ]),
        ..Default::default()
    };
    assert_eq!(
        game.legal_targets_for_spec(&spec, PlayerId(0)),
        [
            Target::Player(PlayerId(0)),
            Target::Player(PlayerId(1)),
            Target::GraveyardCard(buried),
            Target::StackSpell(ogre),
            Target::StackSpell(bolt),
            creature,
        ]
    );
}

#[test]
fn single_target_graveyard_branch_admits_nothing() {
    let (mut game, _, ogre, _, _) = fixture();
    let you = PlayerId(0);
    let target = Target::GraveyardCard(game.move_object(ogre, ZoneType::Graveyard));
    let graveyard = TargetSpec::graveyard_card(CardPredicate::creature());
    assert_eq!(game.legal_targets_for_spec(&graveyard, you), vec![target]);

    let spec = TargetSpec {
        single_target: true,
        ..graveyard
    };
    assert!(game.target_candidates(&spec, you, None).next().is_none());
    assert!(game.legal_targets_for_spec(&spec, you).is_empty());
    assert!(!game.test_target_is_legal(target, &spec, you));
}

#[test]
fn cross_zone_targets_distinguish_owner_and_controller_without_duplicate_offers() {
    let (mut game, _, buried, permanent, _) = fixture();
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let Target::Permanent(id) = permanent else {
        unreachable!()
    };
    let additional = game
        .scenario_force_battlefield(you, "Gray Ogre", true)
        .unwrap();
    let graveyard = game.move_object(
        game.permanent_object(additional).unwrap(),
        ZoneType::Graveyard,
    );
    game.move_object(buried, ZoneType::Graveyard);
    game.commit_control_change(id, opponent, None, None);

    let zones = ZoneSet::of(&[ZoneType::Battlefield, ZoneType::Graveyard]);
    let owned = ObjectClause {
        whose: Whose::owned_by(Actor::You),
        ..ObjectClause::new(zones, CardPredicate::creature())
    };
    let controlled = ObjectClause {
        whose: Whose::controlled_by(Actor::You),
        ..ObjectClause::new(zones, CardPredicate::creature())
    };
    let shared = ObjectClause::any_of(vec![owned.clone(), controlled.clone()]).into();
    let owned = owned.into();
    let controlled = controlled.into();
    assert_eq!(
        game.legal_targets_for_spec(&shared, you),
        vec![Target::GraveyardCard(graveyard), permanent]
    );
    assert!(game.test_target_is_legal(permanent, &owned, you));
    assert!(!game.test_target_is_legal(permanent, &controlled, you));
    assert_eq!(
        game.legal_targets_for_spec(&controlled, opponent),
        vec![permanent]
    );
    assert!(game
        .legal_targets_for_spec(&TargetSpec::default(), you)
        .is_empty());

    game.commit_control_change(id, you, None, None);
    assert_eq!(
        game.legal_targets_for_spec(&shared, you),
        vec![Target::GraveyardCard(graveyard), permanent]
    );
    assert!(game.test_target_is_legal(permanent, &controlled, you));
}

#[test]
fn ownership_restrictions_agree_across_targets_scopes_and_trigger_subjects() {
    let (mut game, _, _, Target::Permanent(stolen), Target::Permanent(source)) = fixture() else {
        unreachable!();
    };
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let opposing_creature = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let source = game.permanent_object(source).unwrap();
    let departed = game.permanent_object(stolen).unwrap();
    let owner = super::TriggerOwner {
        object: source,
        controller: you,
        present: true,
        set: None,
        entry_filter: Default::default(),
        remembered: &[],
    };
    let watcher = super::TriggerOwner {
        remembered: &[super::ObjectBinding {
            object: departed,
            selection: None,
            known_to: [true; 2],
        }],
        ..owner
    };
    let remembered = TriggerSubject::Remembered;
    assert!(!game.subject_matches_permanent(&remembered, owner, stolen));
    assert!(game.subject_matches_permanent(&remembered, watcher, stolen));
    assert!(!game.subject_matches_permanent(&remembered, watcher, opposing_creature));
    let whose = Whose {
        owned_by: Actor::You,
        controlled_by: Actor::Opponent,
    };
    let predicate = CardPredicate::creature();
    let target = ObjectClause {
        whose,
        ..ObjectClause::permanent(predicate.clone())
    }
    .into();
    let count = ObjectSelector::each(ObjectClause {
        whose,
        ..ObjectClause::permanent(predicate.clone())
    })
    .count();
    let subject = TriggerSubject::Matching {
        whose,
        predicate: Box::new(predicate),
        another: false,
    };

    assert!(game.legal_targets_for_spec(&target, you).is_empty());
    assert_eq!(game.controller_value(&count, you), 0);
    assert!(!game.subject_matches_permanent(&subject, owner, stolen));

    game.commit_control_change(stolen, opponent, None, None);

    assert_eq!(
        game.legal_targets_for_spec(&target, you),
        vec![Target::Permanent(stolen)]
    );
    assert_eq!(game.controller_value(&count, you), 1);
    assert!(game.subject_matches_permanent(&subject, owner, stolen));
    assert!(!game.subject_matches_permanent(&subject, owner, opposing_creature));

    game.move_object(departed, ZoneType::Graveyard);

    assert!(game.legal_targets_for_spec(&target, you).is_empty());
    assert_eq!(game.controller_value(&count, you), 0);
    assert!(game.damaged_permanent_matches(&subject, owner, stolen));
    assert!(game.damaged_permanent_matches(&remembered, watcher, stolen));
    assert!(!game.damaged_permanent_matches(&remembered, owner, stolen));
}

#[test]
fn restricted_trigger_rejects_low_value_spell_and_counters_legal_spell() {
    let (mut game, bolt, ogre, _, _) = fixture();
    game.state.pending_triggers.push(trigger(
        bolt,
        vec![Effect::Counter {
            what: ObjectSelector::target(TargetSpec::spell_or_permanent(
                CardPredicate::default().with(|fields| fields.min_mana_value = Some(2)),
            )),
            exile_if: None,
            to: None,
        }],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    assert!(game
        .trigger_target_action(PlayerId(0), Some(Target::StackSpell(bolt)))
        .is_err());
    game.trigger_target_action(PlayerId(0), Some(Target::StackSpell(ogre)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        game.state.zones.zone_of(game.state.now(ogre)),
        Some(ZoneType::Graveyard)
    );
    assert_eq!(
        game.state.zones.zone_of(game.state.now(bolt)),
        Some(ZoneType::Stack)
    );
}

#[test]
fn departed_only_target_prevents_even_untargeted_gain_life() {
    let (mut game, bolt, ogre, _, _) = fixture();
    game.state.pending_triggers.push(trigger(
        bolt,
        vec![
            Effect::Counter {
                what: ObjectSelector::target(TargetSpec::spell_or_permanent(
                    CardPredicate::default().with(|fields| fields.min_mana_value = Some(2)),
                )),
                exile_if: None,
                to: None,
            },
            Effect::gain_life(7),
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(PlayerId(0), Some(Target::StackSpell(ogre)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let ogre = game.move_object(ogre, ZoneType::Hand);
    // CR 608.2b: with every target illegal the whole ability fails to resolve,
    // including its untargeted instruction. This is more than skipping countering.
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[0].life, 20);
    assert_eq!(
        game.state.zones.zone_of(game.state.now(ogre)),
        Some(ZoneType::Hand)
    );
}

#[test]
fn recast_spell_resolves_before_the_old_targeted_ability() {
    let (mut game, source, ogre, _, _) = fixture();
    let original = game.state.now(ogre);
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            Effect::Counter {
                what: ObjectSelector::target(TargetSpec::spell_or_permanent(
                    CardPredicate::default().with(|fields| fields.min_mana_value = Some(2)),
                )),
                exile_if: None,
                to: None,
            },
            Effect::gain_life(7),
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(PlayerId(0), Some(Target::StackSpell(ogre)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let ogre = game.move_object(ogre, ZoneType::Hand);
    game.announce_spell_on_stack(PlayerId(1), ogre, Default::default())
        .unwrap();
    assert_ne!(game.state.now(ogre), original);

    // CR 405.2 / 608.2b: the recast object is above the older ability, so
    // resolves first. ObjectId-only targets remain an identity limitation;
    // this ordinary LIFO sequence does not expose a stale-target effect.
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        game.state.zones.zone_of(game.state.now(ogre)),
        Some(ZoneType::Battlefield)
    );
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        game.state.zones.zone_of(game.state.now(ogre)),
        Some(ZoneType::Battlefield)
    );
    assert_eq!(game.state.players[0].life, 20);
}

#[test]
fn trigger_target_distinctness_is_enforced_per_clause_at_submission() {
    let (mut game, source, _, first, second) = fixture();
    let spec = TargetSpec::permanent(CardPredicate::default());
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement::up_to(2, spec.clone())),
                effects: vec![],
            },
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement::one(spec)),
                effects: vec![],
            },
            Effect::gain_life(7),
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(PlayerId(0), Some(first))
        .unwrap();
    // CR 115.3: resubmitting the same target in one clause is illegal even
    // when bypassing the offered candidate list; rejection preserves progress.
    assert!(game
        .trigger_target_action(PlayerId(0), Some(first))
        .is_err());
    game.trigger_target_action(PlayerId(0), Some(second))
        .unwrap();
    // The next instance of "target" may choose the same object again.
    game.trigger_target_action(PlayerId(0), Some(first))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[0].life, 27);
}

#[test]
fn trigger_divides_each_clause_before_offering_the_next_targets() {
    use crate::{
        agent::action::{Action, ActionSpaceKind},
        state::stack_object::StackObject,
    };

    let (mut game, source, _, _, _) = fixture();
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let clause = |requirement| Effect::TargetClause {
        requirement,
        effects: vec![],
    };
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            clause(Box::new(TargetRequirement {
                min: 2,
                max: 2,
                division: Some(Box::new(EffectValue::Fixed(3))),
                ..TargetRequirement::one(TargetSpec::player())
            })),
            clause(Box::new(TargetRequirement::up_to(
                1,
                TargetSpec::permanent(CardPredicate::subtype("Dragon")),
            ))),
            clause(Box::new(TargetRequirement {
                division: Some(Box::new(EffectValue::Fixed(4))),
                ..TargetRequirement::one(TargetSpec::opponent())
            })),
        ],
        0,
    ));
    game.clear_published_decision();
    game.finish_action_step().unwrap();

    let choose = |target| Action::ChooseTarget {
        player,
        target: Target::Player(target),
    };
    assert_eq!(
        game.action_space().unwrap().actions,
        [choose(player), choose(opponent)]
    );
    step_action(&mut game, &choose(player));
    assert_eq!(game.action_space().unwrap().actions, [choose(opponent)]);
    step_action(&mut game, &choose(opponent));

    let amount = |mode| Action::ChooseMode { player, mode };
    assert_eq!(game.action_space().unwrap().kind, ActionSpaceKind::Modal);
    assert_eq!(game.action_space().unwrap().actions, [amount(1), amount(2)]);
    let pending_before = serde_json::to_string(&game.pending_choice).unwrap();
    assert_eq!(
        pending_before,
        r#"{"DivideAmount":{"player":0,"slots":[0,1],"next":0,"remaining":3,"parent":{"Trigger":{"player":0,"requirement":0,"chosen":[{"Player":0},{"Player":1}],"divisions":[0,0]}}}}"#,
    );
    assert!(game.execute_action(&choose(opponent)).is_err());
    assert!(game.execute_action(&Action::Decline { player }).is_err());
    assert_eq!(
        serde_json::to_string(&game.pending_choice).unwrap(),
        pending_before
    );
    step_action(&mut game, &amount(2));

    assert_eq!(game.action_space().unwrap().actions, [choose(opponent)]);
    step_action(&mut game, &choose(opponent));
    let Some(StackObject::TriggeredAbility(stacked)) = game.state.stack_objects.last() else {
        panic!("expected the announced trigger on the stack");
    };
    assert_eq!(
        stacked.answers.chosen,
        [
            Target::Player(player),
            Target::Player(opponent),
            Target::Player(opponent)
        ]
    );
    assert_eq!(stacked.answers.indices().as_slice(), [0, 0, 2]);
    assert_eq!(stacked.answers.divisions, [2, 1, 4]);
}

#[test]
fn repeated_trigger_modes_share_instructions_but_bind_separate_targets_across_a_fork() {
    let (mut game, source, _, _, _) = fixture();
    let player = PlayerId(0);
    let bullet = Effect::TargetClause {
        requirement: Box::new(TargetRequirement::one(TargetSpec::player())),
        effects: vec![Effect::deal_damage(1, ObjectSelector::ClauseTarget(0))],
    };
    game.state.pending_triggers.push(trigger(
        source,
        Modes {
            modes: vec![vec![bullet]],
            min: 2,
            up_to: Some(2.into()),
            allow_repeat: true,
            ..Default::default()
        },
        0,
    ));
    assert_eq!(game.flush_triggers().unwrap().kind, ActionSpaceKind::Modal);
    game.choose_trigger_mode(player, 0).unwrap();
    assert_eq!(game.flush_triggers().unwrap().kind, ActionSpaceKind::Modal);
    let mut fork = game.fork_unobserved();
    fork.choose_trigger_mode(player, 0).unwrap();
    assert_eq!(
        fork.flush_triggers().unwrap().kind,
        ActionSpaceKind::ChooseTarget
    );
    for seat in [player, PlayerId(1)] {
        fork.trigger_target_action(player, Some(Target::Player(seat)))
            .unwrap();
    }
    assert!(fork.flush_triggers().is_none());
    let pending = game.placing_trigger().unwrap();
    assert_eq!(pending.bound.chosen_modes().as_slice(), [0]);
    let stacked = fork.state.stack_objects.last().unwrap().bound();
    assert_eq!(stacked.chosen_modes().as_slice(), [0, 0]);
    for segment in stacked.segments() {
        assert!(std::ptr::eq(
            segment.effects(),
            pending.bound.segments()[0].effects()
        ));
    }
    fork.resolve_top_of_stack().unwrap();
    assert_eq!(
        (fork.state.players[0].life, fork.state.players[1].life),
        (19, 19)
    );
}

#[test]
fn modal_relations_ignore_previous_bullets_but_restrict_their_own_targets() {
    use crate::state::{ability::TargetRelation, bound_program::ClauseId};
    let (mut game, source, ..) = fixture();
    let player = PlayerId(0);
    let other = PlayerId(1);
    let distinct = Effect::TargetClause {
        requirement: Box::new(TargetRequirement {
            relation: Some(TargetRelation::DistinctFromEarlier),
            ..TargetRequirement::one(TargetSpec::player())
        }),
        effects: vec![Effect::deal_damage(3, ObjectSelector::ClauseTarget(1))],
    };
    let damage = |amount| Effect::deal_damage(amount, ObjectSelector::target(TargetSpec::player()));
    game.state.pending_triggers.push(trigger(
        source,
        Modes {
            modes: vec![
                vec![damage(1)],
                vec![damage(2)],
                vec![
                    Effect::TargetClause {
                        requirement: Box::new(TargetRequirement::one(TargetSpec::player())),
                        effects: vec![Effect::deal_damage(4, ObjectSelector::ClauseTarget(0))],
                    },
                    distinct,
                ],
            ],
            min: 3,
            up_to: Some(3.into()),
            ..Default::default()
        },
        0,
    ));
    for i in 0..3 {
        assert_eq!(game.flush_triggers().unwrap().kind, ActionSpaceKind::Modal);
        game.choose_trigger_mode(player, i).unwrap();
    }
    assert_eq!(
        game.flush_triggers().unwrap().kind,
        ActionSpaceKind::ChooseTarget
    );
    for seat in [player, other, other] {
        game.trigger_target_action(player, Some(Target::Player(seat)))
            .unwrap();
    }
    // Both players appeared in earlier bullets. Only this bullet's first
    // player is excluded from its second target.
    assert!(game
        .trigger_target_action(player, Some(Target::Player(other)))
        .is_err());
    game.trigger_target_action(player, Some(Target::Player(player)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let item = game.state.stack_objects.last().unwrap();
    assert_eq!(
        item.answers().clauses,
        [
            ClauseId::new(0, 0),
            ClauseId::new(1, 0),
            ClauseId::new(2, 0),
            ClauseId::new(2, 1)
        ]
    );
    let crate::state::stack_object::StackObject::TriggeredAbility(trigger) = item else {
        unreachable!()
    };
    assert_eq!(
        serde_json::to_value(trigger).unwrap()["target_req_indices"],
        serde_json::json!([0, 1, 2, 3])
    );
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        (game.state.players[0].life, game.state.players[1].life),
        (16, 14)
    );
}

#[test]
fn modal_trigger_excludes_impossible_mode_and_drops_impossible_announcement_in_apnap() {
    use crate::agent::action::{Action, ActionSpaceKind};

    let (mut game, source, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let active = game.active_player();
    let opponent = PlayerId(1 - active.0);
    let mut modal = trigger(
        source,
        Program::from(Modes {
            modes: vec![
                vec![Effect::destroy(ObjectSelector::target(
                    TargetSpec::permanent(CardPredicate::subtype("Dragon")),
                ))],
                vec![Effect::destroy(ObjectSelector::target(
                    TargetSpec::creature(),
                ))],
            ],
            min: 1,
            up_to: None,
            unchosen: false,
            unchosen_this_turn: false,
            allow_repeat: false,
            when_kicked: None,
            costs: Vec::new(),
            escalate: None,
            pawprint_budget: None,
            pawprints: Vec::new(),
        }),
        0,
    );
    modal.controller = active;
    let mut next = trigger(
        source,
        vec![Effect::deal_damage(
            1,
            ObjectSelector::target(TargetSpec::player()),
        )],
        1,
    );
    next.controller = opponent;
    game.state.pending_triggers = vec![next, modal];

    let modes = game.flush_triggers().unwrap();
    assert_eq!(
        modes.actions,
        [Action::ChooseMode {
            player: active,
            mode: 1
        }]
    );
    assert!(game.choose_trigger_mode(active, 0).is_err());
    game.choose_trigger_mode(active, 1).unwrap();

    // Construct the boundary after the modal choice, with its only creature gone.
    let object = game.permanent_object(ogre).unwrap();
    game.move_object(object, ZoneType::Graveyard);
    let targets = game.flush_triggers().unwrap();
    assert_eq!(targets.kind, ActionSpaceKind::ChooseTarget);
    assert_eq!(targets.player, Some(opponent));
    assert_eq!(game.placing_trigger().unwrap().id, TriggerId(1));
    assert_eq!(
        game.state.stack_objects.len(),
        2,
        "the active player's trigger was dropped"
    );
    game.trigger_target_action(opponent, Some(Target::Player(active)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    assert_eq!(
        game.state.stack_objects.last().unwrap().targets(),
        [Target::Player(active)]
    );
}

#[test]
fn audit_same_controller_triggers_require_an_order_choice() {
    let (mut game, bolt, _, _, _) = fixture();
    game.state.pending_triggers = vec![
        trigger(bolt, vec![Effect::gain_life(2)], 0),
        trigger(bolt, vec![Effect::deal_damage(2, ObjectSelector::you())], 1),
    ];
    // At 2 life, the controller may stack damage below gain (survive at 2),
    // or gain below damage (lose at 0 before gain resolves): CR 603.3b,
    // 405.2, 117.5, 704.5a. An immediate fixed ordering cannot express both.
    game.state.players[0].life = 2;
    assert!(
        game.flush_triggers().is_some(),
        "must suspend for the controller's order choice"
    );
    assert!(
        game.state.stack_objects.len() == 2,
        "neither waiting trigger should be placed before choosing order"
    );
}

#[test]
fn simultaneous_trigger_orders_have_distinct_rules_outcomes() {
    for (gain_last, expected_life, expected_alive) in [(true, 2, true), (false, 0, false)] {
        let (mut game, source, _, _, _) = fixture();
        game.state.players[0].life = 2;
        let gain = vec![Effect::gain_life(2)];
        let damage = vec![Effect::deal_damage(2, ObjectSelector::you())];
        game.state.pending_triggers = vec![trigger(source, gain, 0), trigger(source, damage, 1)];
        let choice = game.flush_triggers().unwrap();
        assert_eq!(choice.actions.len(), 2);
        game.choose_trigger(PlayerId(0), TriggerId(if gain_last { 1 } else { 0 }))
            .unwrap();
        assert!(game.flush_triggers().is_none());
        game.resolve_top_of_stack().unwrap();
        game.perform_state_based_actions().unwrap();
        if game.state.loss(0).is_none() {
            game.resolve_top_of_stack().unwrap();
            game.perform_state_based_actions().unwrap();
        }
        // CR 405.2: last placed resolves first. CR 704.5a: lose at zero
        // before the next ability resolves. Both placements must be choices.
        assert_eq!(game.state.players[0].life, expected_life);
        assert_eq!(game.state.loss(0).is_none(), expected_alive);
    }
}

#[test]
fn spell_availability_tracks_protection_and_remaining_target_domains() {
    use crate::state::ability::BoundClause;
    let mut game = main_phase_game(&[("Gray Ogre", 40)], 715);
    let player = PlayerId(1);
    let spell = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    let available = |game: &Game, spec: TargetSpec| {
        game.spell_targets_available(
            player,
            spell,
            &Default::default(),
            &[BoundClause::inferred(&spec)],
        )
    };
    assert!(available(&game, TargetSpec::creature()));
    grant_hexproof(&mut game, ogre);
    assert!(!available(&game, TargetSpec::creature()));
    assert!(available(&game, TargetSpec::any_target()));
    assert!(!available(&game, TargetSpec::spell()));
    assert!(!available(&game, TargetSpec::creature_or_spell()));
    let own = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    grant_hexproof(&mut game, own);
    assert!(available(&game, TargetSpec::creature_you_control()));
    grant_keyword(&mut game, own, Keyword::Shroud);
    assert!(!available(&game, TargetSpec::creature()));
    let other = game.state.zones.zone_objects(ZoneType::Hand, PlayerId(0))[0];
    game.announce_spell_on_stack(PlayerId(0), other, Default::default())
        .unwrap();
    assert!(available(&game, TargetSpec::creature_or_spell()));
}

#[test]
fn audit_spell_or_permanent_must_respect_opponents_hexproof() {
    let (mut game, _, _, permanent, _) = fixture();
    let Target::Permanent(id) = permanent else {
        unreachable!()
    };
    grant_hexproof(&mut game, id);
    // CR 702.11b applies regardless of the wording used to target the object.
    // A creature-only restriction and a spell-or-permanent restriction must
    // both exclude this opposing Ogre; changing spec cannot bypass hexproof.
    assert!(!game.test_target_is_legal(permanent, &TargetSpec::creature(), PlayerId(1)));
    let spec = TargetSpec::spell_or_permanent(
        CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
    );
    assert!(!game
        .legal_targets_for_spec(&spec, PlayerId(1))
        .contains(&permanent));
    assert!(!game.test_target_is_legal(permanent, &spec, PlayerId(1)));
}

#[test]
fn hexproof_target_wordings_preserve_controller_and_predicate_restrictions() {
    for owner in [PlayerId(0), PlayerId(1)] {
        let (mut game, _, _, _, _) = fixture();
        let id = game
            .scenario_force_battlefield(owner, "Gray Ogre", true)
            .unwrap();
        let target = Target::Permanent(id);
        grant_hexproof(&mut game, id);
        for controller in [PlayerId(0), PlayerId(1)] {
            let own = controller == owner;
            let cases = [
                (TargetSpec::creature(), own),
                (TargetSpec::any_target(), own),
                (TargetSpec::creature_you_control(), own),
                (TargetSpec::creature_opponent_controls(), false),
                (TargetSpec::permanent(CardPredicate::default()), own),
                (
                    TargetSpec::permanent_you_control(CardPredicate::default()),
                    own,
                ),
                (
                    TargetSpec::permanent_opponent_controls(CardPredicate::default()),
                    false,
                ),
                (
                    TargetSpec::spell_or_permanent(
                        CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
                    ),
                    own,
                ),
                (
                    TargetSpec::spell_or_permanent(
                        CardPredicate::default().with(|fields| fields.min_mana_value = Some(4)),
                    ),
                    false,
                ),
                (TargetSpec::land_you_control(), false),
                (TargetSpec::permanent(CardPredicate::subtype("Elf")), false),
            ];
            for (spec, expected) in cases {
                assert_eq!(
                    game.test_target_is_legal(target, &spec, controller),
                    expected,
                    "{owner:?} {controller:?} {spec:?}"
                );
                assert_eq!(
                    game.legal_targets_for_spec(&spec, controller)
                        .contains(&target),
                    expected
                );
            }
        }
        let land = game
            .scenario_force_battlefield(owner, "Mountain", true)
            .unwrap();
        grant_hexproof(&mut game, land);
        assert!(game.test_target_is_legal(
            Target::Permanent(land),
            &TargetSpec::land_you_control(),
            owner
        ));
        assert!(!game.test_target_is_legal(
            Target::Permanent(land),
            &TargetSpec::spell_or_permanent(
                CardPredicate::default().with(|fields| fields.min_mana_value = Some(0))
            ),
            PlayerId(1 - owner.0)
        ));
    }
}

#[test]
fn controlled_target_branches_use_layered_types_in_battlefield_order() {
    let (mut game, _, _, creature, Target::Permanent(land)) = fixture() else {
        unreachable!()
    };
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let opposing_creature = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let land_target = Target::Permanent(land);
    let opposing_target = Target::Permanent(opposing_creature);
    let spec = ObjectClause::any_of(vec![
        ObjectClause::creature_opponent_controls(),
        ObjectClause::creature_you_control(),
    ])
    .into();
    assert_eq!(
        game.legal_targets_for_spec(&spec, you),
        vec![creature, opposing_target]
    );

    game.apply_continuous(
        None,
        you,
        [game.affected_permanent(land).unwrap()],
        Modification::AddTypes(vec![CardType::Creature]),
        EffectDuration::EndOfTurn,
    );
    assert_eq!(
        game.legal_targets_for_spec(&spec, you),
        vec![creature, land_target, opposing_target]
    );
    assert_eq!(
        game.legal_targets_for_spec(&TargetSpec::any_target(), you),
        vec![
            Target::Player(you),
            Target::Player(opponent),
            creature,
            land_target,
            opposing_target
        ]
    );

    let restricted = TargetSpec::permanent_you_control(
        CardPredicate::creature().and_not(CardPredicate::card_type(CardType::Land)),
    );
    assert_eq!(
        game.legal_targets_for_spec(&restricted, you),
        vec![creature]
    );
}

#[test]
fn response_hexproof_rechecks_selected_targets_and_all_invalid_stops_ability() {
    for controller in [PlayerId(0), PlayerId(1)] {
        for mixed in [false, true] {
            let (mut game, source, _, _, _) = fixture();
            let opponent = PlayerId(1 - controller.0);
            let first = game
                .scenario_force_battlefield(opponent, "Gray Ogre", true)
                .unwrap();
            let second = game
                .scenario_force_battlefield(opponent, "Gray Ogre", true)
                .unwrap();
            let spec = TargetSpec::spell_or_permanent(
                CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
            );
            let mut pending = trigger(
                source,
                vec![
                    Effect::TargetClause {
                        requirement: Box::new(TargetRequirement::one(spec.clone())),
                        effects: vec![Effect::return_to_hand(ObjectSelector::target(spec.clone()))],
                    },
                    Effect::TargetClause {
                        requirement: Box::new(TargetRequirement::one(spec.clone())),
                        effects: vec![Effect::return_to_hand(ObjectSelector::target(spec))],
                    },
                    Effect::gain_life(7),
                ],
                0,
            );
            pending.controller = controller;
            game.state.pending_triggers.push(pending);
            assert!(game.flush_triggers().is_some());
            game.trigger_target_action(controller, Some(Target::Permanent(first)))
                .unwrap();
            game.trigger_target_action(controller, Some(Target::Permanent(second)))
                .unwrap();
            assert!(game.flush_triggers().is_none());
            let second_card = game.state.permanents[second].as_ref().unwrap().object;
            // CR 608.2b: gaining hexproof after selection invalidates an opposing
            // target; remaining legal targets and untargeted instructions survive.
            grant_hexproof(&mut game, first);
            if !mixed {
                grant_hexproof(&mut game, second);
            }
            game.resolve_top_of_stack().unwrap();
            assert!(game.state.permanents[first].is_some());
            assert_eq!(
                game.state.zones.zone_of(game.state.now(second_card)),
                Some(if mixed {
                    ZoneType::Hand
                } else {
                    ZoneType::Battlefield
                })
            );
            assert_eq!(
                game.state.players[controller.0].life,
                if mixed { 27 } else { 20 }
            );
        }
    }
}

#[test]
fn shroud_blocks_targets_for_both_players_but_not_each_or_chosen() {
    let (mut game, _, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    grant_keyword(&mut game, ogre, Keyword::Shroud);
    let object = game.permanent_object(ogre).unwrap();
    for (chooser, clause) in [
        (PlayerId(0), ObjectClause::creature_you_control()),
        (PlayerId(1), ObjectClause::creature_opponent_controls()),
    ] {
        let mut branch = game.clone();
        let spec = TargetSpec::from(clause.clone());
        assert!(branch.legal_targets_for_spec(&spec, chooser).is_empty());
        assert!(!branch.test_target_is_legal(Target::Permanent(ogre), &spec, chooser));
        let mut batch = branch.clone();
        batch
            .run_execution(Frame::new(
                chooser,
                vec![Effect::tap(ObjectSelector::each(clause.clone()))],
            ))
            .unwrap();
        assert!(is_tapped(&batch, ogre));
        branch
            .run_execution(Frame::new(
                chooser,
                vec![Effect::tap(ObjectSelector::chosen_matching(clause))],
            ))
            .unwrap();
        let choice = branch.suspended_decision_action_space().unwrap();
        let select = Action::SelectCard {
            player: chooser,
            object,
        };
        assert_eq!(choice.actions, [select.clone()]);
        branch.publish_action_space(choice);
        step_action(&mut branch, &select);
        assert!(is_tapped(&branch, ogre));
    }
}

#[test]
fn shroud_gained_after_announcement_stops_resolution_even_for_the_controller() {
    let (mut game, source, _, target @ Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let player = PlayerId(0);
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            Effect::tap(ObjectSelector::target(TargetSpec::creature())),
            Effect::gain_life(7),
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(player, Some(target)).unwrap();
    assert!(game.flush_triggers().is_none());

    grant_keyword(&mut game, ogre, Keyword::Shroud);
    game.resolve_top_of_stack().unwrap();
    assert!(!is_tapped(&game, ogre));
    assert_eq!(game.state.players[player.0].life, 20);
}

#[test]
fn noncast_aura_can_choose_and_stay_on_a_shrouded_creature() {
    use crate::flow::proposed_event::{EventBinding, ZoneEntry};

    let mut game = main_phase_game(&[("Gray Ogre", 4), ("Pacifism", 4), ("Plains", 32)], 719);
    let caster = PlayerId(0);
    let host = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    grant_keyword(&mut game, host, Keyword::Shroud);
    let aura = game
        .state
        .latest_objects()
        .find(|(_, object)| object.owner == caster && object.name == "Pacifism")
        .unwrap()
        .0;
    let mut frame = Frame::new(caster, vec![]);
    let entry = game.zone_move_proposal(aura, ZoneType::Battlefield, ZoneEntry::default());
    frame.batch = Some(game.event_batch(EventBinding::None, [entry]));
    game.run_execution(frame).unwrap();

    let choice = game.suspended_decision_action_space().unwrap();
    let select = Action::ChooseTarget {
        player: caster,
        target: Target::Permanent(host),
    };
    assert_eq!(choice.actions, [select.clone()]);
    game.publish_action_space(choice);
    step_action(&mut game, &select);
    assert!(matches!(
        game.perform_state_based_actions().unwrap(),
        crate::flow::sba::SbaProgress::Stable
    ));
    let aura = game.state.permanent_of(game.state.now(aura)).unwrap();
    assert_eq!(game.attached_permanent(aura), Some(host));
}

#[test]
fn hexproof_blocks_an_opposing_target_but_not_each_or_a_resolving_choice() {
    let (mut game, _, _, _, _) = fixture();
    let caster = PlayerId(0);
    let opponent = PlayerId(1);
    let ogre = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let object = game.permanent_object(ogre).unwrap();
    grant_hexproof(&mut game, ogre);
    assert!(game
        .legal_targets_for_spec(&TargetSpec::creature_opponent_controls(), caster)
        .is_empty());

    let mut batch = game.clone();
    batch
        .run_execution(Frame::new(
            caster,
            vec![Effect::tap(ObjectSelector::each(
                ObjectClause::creature_opponent_controls(),
            ))],
        ))
        .unwrap();
    assert!(is_tapped(&batch, ogre));

    for (chooser, effect) in [
        (
            caster,
            Effect::tap(ObjectSelector::chosen_matching(
                ObjectClause::creature_opponent_controls(),
            )),
        ),
        (
            opponent,
            Effect::ForPlayer {
                player: PlayerSelector::EachOpponent,
                effects: vec![Effect::sacrifice(CardPredicate::creature())],
            },
        ),
    ] {
        game.run_execution(Frame::new(caster, vec![effect]))
            .unwrap();
        let choice = game.suspended_decision_action_space().unwrap();
        let select = Action::SelectCard {
            player: chooser,
            object,
        };
        assert_eq!(choice.actions, [select.clone()]);
        game.publish_action_space(choice);
        step_action(&mut game, &select);
        if chooser == caster {
            assert!(is_tapped(&game, ogre));
        }
    }
    assert_eq!(
        game.state.zones.zone_of(game.state.now(object)),
        Some(ZoneType::Graveyard)
    );
}

#[test]
fn ward_triggers_on_announcement_and_retarget_only() {
    use crate::flow::event::GameEvent;

    let caster = PlayerId(0);
    let opponent = PlayerId(1);
    let mut game = main_phase_game(
        &[("Gray Ogre", 4), ("Cackling Prowler", 4), ("Forest", 32)],
        719,
    );
    let other = game
        .scenario_force_battlefield(caster, "Gray Ogre", true)
        .unwrap();
    let warded = game
        .scenario_force_battlefield(opponent, "Cackling Prowler", true)
        .unwrap();
    let source = game.permanent_object(other).unwrap();
    let warded_object = game.permanent_object(warded).unwrap();

    let clause = ObjectClause::creature_opponent_controls();
    for (effect, chooser) in [
        (Effect::tap(ObjectSelector::each(clause.clone())), None),
        (
            Effect::tap(ObjectSelector::chosen_matching(clause)),
            Some(caster),
        ),
        (
            Effect::ForPlayer {
                player: PlayerSelector::EachOpponent,
                effects: vec![Effect::sacrifice(CardPredicate::creature())],
            },
            Some(opponent),
        ),
    ] {
        let mut branch = game.clone();
        branch.drain_events();
        branch
            .run_execution(Frame::new(caster, vec![effect]))
            .unwrap();
        if let Some(player) = chooser {
            let choice = branch.suspended_decision_action_space().unwrap();
            let select = Action::SelectCard {
                player,
                object: warded_object,
            };
            assert_eq!(choice.actions, [select.clone()]);
            branch.publish_action_space(choice);
            step_action(&mut branch, &select);
        }
        branch.process_game_events();
        assert!(branch.state.pending_triggers.is_empty());
        assert!(!branch
            .drain_events()
            .iter()
            .any(|event| matches!(event, GameEvent::PermanentTargeted { .. })));
        if chooser == Some(opponent) {
            assert_eq!(
                branch.state.zones.zone_of(branch.state.now(warded_object)),
                Some(ZoneType::Graveyard)
            );
        } else {
            assert!(is_tapped(&branch, warded));
        }
    }

    for retarget in [false, true] {
        let mut branch = game.clone();
        branch.state.pending_triggers.push(trigger(
            source,
            vec![Effect::tap(ObjectSelector::target(TargetSpec::creature()))],
            0,
        ));
        assert!(branch.flush_triggers().is_some());
        let target = Target::Permanent(if retarget { other } else { warded });
        branch.trigger_target_action(caster, Some(target)).unwrap();
        assert!(branch.flush_triggers().is_none());
        if retarget {
            branch.process_game_events();
            assert!(branch.state.pending_triggers.is_empty());
            let ability = branch.state.stack_objects.last().unwrap().as_target();
            assert!(branch
                .finish_retarget(
                    caster,
                    Retargeted::Stack(ability),
                    vec![Target::Permanent(warded)],
                    true
                )
                .is_none());
        }
        branch.process_game_events();
        let [ward] = branch.state.pending_triggers.as_slice() else {
            panic!("ward should trigger once");
        };
        assert_eq!(ward.source_identity.unwrap().object(), warded_object);
    }
}

#[test]
fn target_player_binding_intersects_the_batch_clause() {
    use crate::flow::decision::ResolutionTarget;

    let (mut game, _, _, _, _) = fixture();
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let opposing_creature = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let opposing_object = game.permanent_object(opposing_creature).unwrap();
    let buried = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let buried = game.permanent_object(buried).unwrap();
    game.move_object(buried, ZoneType::Graveyard);
    let selector = ObjectSelector::Each(Box::new(crate::state::ability::EachSelector {
        controller: Some(BoundController::TargetPlayer),
        ..crate::state::ability::EachSelector::new(ObjectClause::any_of(vec![
            ObjectClause::creature_opponent_controls(),
            ObjectClause::graveyard_card_by(Actor::Opponent, CardPredicate::creature()),
        ]))
    }));
    assert_eq!(selector.declared_target(), Some(&TargetSpec::player()));
    let mut frame = Frame::new(you, vec![]);
    frame.targets.slots.push(ResolutionTarget {
        target: Target::Player(you),
        clause: managym_state::bound_program::ClauseId::new(0, 0),
        legal: true,
        division: 0,
    });
    assert!(game.select(&selector, &frame).is_empty());
    frame.targets.slots[0].target = Target::Player(opponent);
    assert_eq!(game.select(&selector, &frame), [opposing_object]);
}

#[test]
fn batch_alternatives_deduplicate_and_use_the_same_zone_admission_in_layers() {
    use crate::state::card::{StaticAbility, StaticContinuous, StaticScope};

    let (mut game, _, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let ogre_object = game.permanent_object(ogre).unwrap();
    let buried = game
        .scenario_force_battlefield(you, "Gray Ogre", true)
        .unwrap();
    let buried_object = game.permanent_object(buried).unwrap();
    let buried_object = game.move_object(buried_object, ZoneType::Graveyard);
    let exiled = game
        .scenario_force_battlefield(opponent, "Gray Ogre", true)
        .unwrap();
    let exiled = game.move_object(game.permanent_object(exiled).unwrap(), ZoneType::Exile);
    let selector = ObjectSelector::each(ObjectClause::any_of(vec![
        ObjectClause::creature_you_control(),
        ObjectClause::creature(),
        ObjectClause::graveyard_card_you_own(CardPredicate::creature()),
        ObjectClause::new(ZoneSet::single(ZoneType::Exile), CardPredicate::creature()),
    ]));
    assert_eq!(
        game.select(&selector, &Frame::new(you, vec![])),
        [ogre_object, buried_object, exiled]
    );
    game.state[ogre_object]
        .statics
        .push(StaticAbility::Continuous(StaticContinuous {
            scope: StaticScope::This,
            condition: None,
            characteristic_defining: false,
            in_zone: None,
            modifications: vec![Modification::ModifyPt {
                power: selector.count(),
                toughness: EffectValue::Fixed(0),
            }],
        }));
    assert_eq!(game.characteristics(ogre).power, 5);
}

#[test]
fn spell_or_permanent_target_does_not_follow_a_reentered_card() {
    for controller in [PlayerId(0), PlayerId(1)] {
        let (mut game, source, _, _, _) = fixture();
        let owner = PlayerId(1 - controller.0);
        let id = game
            .scenario_force_battlefield(owner, "Gray Ogre", true)
            .unwrap();
        let object = game.state.permanents[id].as_ref().unwrap().object;
        let before = game.state.now(object);
        let spec = TargetSpec::spell_or_permanent(
            CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
        );
        let mut pending = trigger(
            source,
            vec![
                Effect::return_to_hand(ObjectSelector::target(spec.clone())),
                Effect::gain_life(7),
            ],
            0,
        );
        pending.controller = controller;
        game.state.pending_triggers.push(pending);
        assert!(game.flush_triggers().is_some());
        game.trigger_target_action(controller, Some(Target::Permanent(id)))
            .unwrap();
        assert!(game.flush_triggers().is_none());
        let object = game.move_object(object, ZoneType::Hand);
        let object = game.move_object(object, ZoneType::Battlefield);
        let replacement = game.state.permanent_of(game.state.now(object)).unwrap();
        assert_ne!(game.state.now(object), before);
        assert_ne!(replacement, id);
        assert!(!game.test_target_is_legal(Target::Permanent(id), &spec, controller));
        assert!(game.test_target_is_legal(Target::Permanent(replacement), &spec, controller));
        game.resolve_top_of_stack().unwrap();
        assert_eq!(
            game.state.zones.zone_of(game.state.now(object)),
            Some(ZoneType::Battlefield)
        );
        assert_eq!(game.state.players[controller.0].life, 20);
    }
}

#[test]
fn trigger_order_all_three_occurrence_permutations_are_legal() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let (mut game, source, ..) = fixture();
        game.state.pending_triggers = (0..3)
            .map(|id| trigger(source, vec![Effect::gain_life(id as i32 + 1)], id))
            .collect();
        for (position, id) in order[..2].iter().enumerate() {
            let space = game.flush_triggers().unwrap();
            assert_eq!(
                space.kind,
                crate::agent::action::ActionSpaceKind::OrderTriggers
            );
            assert_eq!(space.actions.len(), 3 - position);
            game.choose_trigger(PlayerId(0), TriggerId(*id)).unwrap();
        }
        assert!(game.flush_triggers().is_none());
        for id in order.iter().rev() {
            let before = game.state.players[0].life;
            game.resolve_top_of_stack().unwrap();
            assert_eq!(game.state.players[0].life, before + *id as i32 + 1);
        }
    }
}

#[test]
fn trigger_order_two_passes_precede_controller_and_defer_new_arrivals() {
    use crate::flow::trigger::TriggerOrderingClass;
    for active in [PlayerId(0), PlayerId(1)] {
        let (mut game, source, ..) = fixture();
        let ordinary = trigger(source, vec![Effect::gain_life(1)], 0);
        let mut batch = Vec::new();
        for group in 0..4 {
            for id in 0..2 {
                let mut t = ordinary.clone();
                t.id = TriggerId(group * 2 + id);
                t.controller = if group % 2 == 0 {
                    active
                } else {
                    PlayerId(1 - active.0)
                };
                t.ordering_class = if group < 2 {
                    TriggerOrderingClass::Ordinary
                } else {
                    TriggerOrderingClass::AbilityTriggered
                };
                batch.push(t);
            }
        }
        game.state.trigger_placement = Some(Box::new(crate::flow::trigger::TriggerPlacement {
            remaining: batch,
            active,
            group: 0,
            placing: None,
        }));
        game.state
            .pending_triggers
            .push(trigger(source, vec![Effect::gain_life(9)], 99));
        for group in 0..4 {
            let space = game.flush_triggers().unwrap();
            let player = if group % 2 == 0 {
                active
            } else {
                PlayerId(1 - active.0)
            };
            assert_eq!(space.player, Some(player));
            assert_eq!(space.actions.len(), 2);
            let hash = game.state.deterministic_hash();
            assert!(game
                .choose_trigger(PlayerId(1 - player.0), TriggerId(group * 2))
                .is_err());
            assert!(game.choose_trigger(player, TriggerId(99)).is_err());
            assert_eq!(game.state.deterministic_hash(), hash);
            game.choose_trigger(player, TriggerId(group * 2 + 1))
                .unwrap();
        }
        assert!(game.flush_triggers().is_none());
        assert_eq!(game.state.stack_objects.len(), 10);
        assert_eq!(game.state.pending_triggers.len(), 1);
    }
}

#[test]
fn trigger_order_projection_tracks_visible_frames_across_groups() {
    use crate::{
        flow::{trigger::TriggerOrderingClass, turn::PlayerControl},
        state::ability::PlayerControlDuration,
    };

    let (mut game, bolt, ogre, ..) = fixture();
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let hidden = game.state.zones.zone_objects(ZoneType::Hand, opponent)[0];
    let waiting = |source, effects, id| {
        let mut occurrence = trigger(source, effects, id);
        occurrence.x = id as i32;
        occurrence.source_identity = Some(AbilitySource::exact(source));
        occurrence
    };
    let mut later = waiting(ogre, vec![Effect::gain_life(1)], 40);
    later.ordering_class = TriggerOrderingClass::AbilityTriggered;
    let mut opposing = waiting(bolt, vec![Effect::gain_life(2)], 41);
    opposing.controller = opponent;
    let mut first = waiting(bolt, vec![Effect::gain_life(3)], 90);
    first.context = Some(Target::StackSpell(ogre));
    game.state.pending_triggers = vec![
        opposing,
        first,
        later,
        waiting(hidden, vec![Effect::gain_life(4)], 17),
        waiting(ogre, vec![Effect::gain_life(5)], 52),
    ];
    let space = game.flush_triggers().unwrap();
    game.publish_action_space(space);

    let check = |game: &Game, viewer, expected: &[Option<usize>]| {
        let visible = game.view_for_seat(viewer);
        let obs = Observation::for_player(game, viewer);
        let options = &obs.action_space.actions;
        let actions = &game.action_space().unwrap().actions;
        assert_eq!(options.len(), expected.len());
        assert_eq!(actions.len(), expected.len());
        let offered = &obs.decision.as_ref().unwrap().1.offered_triggers;
        assert_eq!(offered.len(), actions.len());
        assert_eq!(obs.continuation, game.continuation_frames(viewer));
        for (((option, action), &frame), offer) in
            options.iter().zip(actions).zip(expected).zip(offered)
        {
            assert_eq!(
                offer.map(|t| t.x),
                frame.map(|_| game.action_trigger(action).unwrap().x)
            );
            assert_eq!(option.continuation_index, frame);
            assert_eq!(option.description, game.action_description(action));
            let focus: Vec<_> = Observation::action_focus(&visible, action)
                .into_iter()
                .map(|id| id.0 as i32)
                .collect();
            assert_eq!(option.focus, focus);
        }
        assert!(Observation::for_player(game, game.next_player(viewer))
            .action_space
            .actions
            .is_empty());
    };
    // Two spells, the placement parent, then only this viewer's waiting
    // triggers. The ability-triggered occurrence occupies frame 4 (CR 603.3b).
    check(&game, player, &[Some(3), Some(5), Some(6)]);
    let actions = Observation::for_player(&game, player).action_space.actions;
    assert_eq!(actions[0].focus, [game.state[bolt].id.0 as i32]);
    assert!(actions[1].focus.is_empty());

    let mut controlled = game.clone();
    controlled.state.turn.player_controls.push(PlayerControl {
        player,
        controller: opponent,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    let space = controlled.flush_triggers().unwrap();
    controlled.publish_action_space(space);
    check(&controlled, opponent, &[None; 3]);

    let frame = game.semantic_decision_frame().unwrap();
    let pick = offer_command(&frame, &frame.offers[1]);
    let mut replay = game.clone();
    game.step(1).unwrap();
    let (_, events) = replay.execute_semantic_command_with_events(&pick).unwrap();
    assert_eq!(game.take_observation_events(), events);
    assert_eq!(
        game.state.deterministic_hash(),
        replay.state.deterministic_hash()
    );
    check(&replay, player, &[Some(4), Some(6)]);
    assert!(replay.execute_semantic_command(&pick).is_err());
}

#[test]
fn trigger_order_large_menu_is_complete_and_empty_singleton_are_forced() {
    use crate::policy_input::{project, tests::offers};

    let (mut game, source, ..) = fixture();
    assert!(game.flush_triggers().is_none());
    game.state
        .pending_triggers
        .push(trigger(source, vec![Effect::gain_life(1)], 0));
    assert!(game.flush_triggers().is_none());
    game.state.pending_triggers = (1..66)
        .map(|id| trigger(source, vec![Effect::gain_life(1)], id))
        .collect();
    let space = game.flush_triggers().unwrap();
    assert_eq!(space.actions.len(), 65);
    game.set_unfolded_action_space(Some(space));
    let observation = crate::agent::observation::Observation::new(&game, std::iter::empty());
    assert_eq!(observation.action_space.actions.len(), 65);
    let input = project(&game).unwrap().admit().unwrap();
    let targets = offers(&input)
        .map(|edge| edge.target)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(targets.len(), 65, "each trigger has its own occurrence");
    assert!(
        crate::agent::observation::Observation::for_player(&game, PlayerId(1))
            .action_space
            .actions
            .is_empty()
    );
}

#[test]
fn trigger_order_same_source_joins_preserve_ability_and_causal_context() {
    use crate::agent::observation::Observation;
    use crate::policy_input::{project, tests::check_trigger_causes};
    let (mut game, source, other, ..) = fixture();
    let mut first = trigger(source, vec![Effect::gain_life(1)], 900);
    first.source_identity = Some(AbilitySource::new(
        first.source_object().unwrap(),
        game.state.live(game.state.now(source)),
    ));
    first.context = Some(Target::StackSpell(source));
    let mut second = first.clone();
    second.id = TriggerId(901);
    second.ability_index = 1;
    let mut third = first.clone();
    third.id = TriggerId(902);
    third.context = Some(Target::StackSpell(other));
    game.state.pending_triggers = vec![first, second, third];
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let observation = Observation::for_player(&game, PlayerId(0));
    let frames: Vec<_> = observation
        .action_space
        .actions
        .iter()
        .map(|action| &observation.continuation[action.continuation_index.unwrap()])
        .collect();
    assert_eq!(frames[0].source, frames[1].source);
    assert_eq!(frames[0].source, frames[2].source);
    assert_ne!(frames[0].ability, frames[1].ability);
    assert_eq!(frames[0].ability, frames[2].ability);
    assert_ne!(frames[0].context, frames[2].context);
    let input = project(&game).unwrap();
    check_trigger_causes(&input, &[2, 2, 1]);
    // Occurrence counters bind Commands but are not policy features.
    for trigger in &mut game.state.trigger_placement.as_mut().unwrap().remaining {
        trigger.id.0 += 10_000;
    }
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    assert_eq!(input, project(&game).unwrap());
    let other_view = Observation::for_player(&game, PlayerId(1));
    assert!(other_view.continuation.iter().all(|frame| frame.kind <= 3));

    // Place the third offer first so the two event subjects appear at different
    // depths on the stack than they did during ordering.
    game.step(2).unwrap();
    game.step(0).unwrap();
    check_trigger_causes(&project(&game).unwrap(), &[5, 5, 4]);
}

#[test]
fn trigger_event_labels_follow_the_chooser_inspecting_face_down_exile() {
    use crate::flow::{cast_permission::FaceDownViewer, scenario::exile_card, turn::PlayerControl};
    use crate::state::ability::PlayerControlDuration;

    let (mut game, source, ..) = fixture();
    let (owner, chooser) = (PlayerId(0), PlayerId(1));
    let top = game.library_from_top(owner).next().unwrap();
    let exiled = exile_card(&mut game, top, true);
    game.let_look_at_face_down(
        exiled,
        FaceDownViewer::Player(chooser),
        None,
        Default::default(),
    );
    let mut first = trigger(source, vec![Effect::gain_life(1)], 900);
    first.context = Some(Target::ExiledCard(exiled));
    game.state.pending_triggers = vec![first, trigger(source, vec![Effect::gain_life(2)], 901)];
    let space = game.flush_triggers().unwrap();
    game.publish_action_space(space.clone());
    let hidden = game.semantic_decision_frame().unwrap();
    assert!(!hidden.offers[0].label.contains(" — event:"));

    game.state.turn.player_controls.push(PlayerControl {
        player: owner,
        controller: chooser,
        duration: PlayerControlDuration::NextTurn,
        active: true,
        extra_turn_after: false,
    });
    game.publish_action_space(space);
    let frame = game.semantic_decision_frame().unwrap();
    assert_eq!(frame.actor as usize, chooser.0);
    assert_eq!(game.action_space().unwrap().actions[0].player(), owner);
    let label = &frame.offers[0].label;
    assert!(label.contains(" — event:"));
    let obs = Observation::for_player(&game, chooser);
    assert_eq!(
        obs.action_space.actions[0].description.as_ref(),
        Some(label)
    );
    assert_eq!(
        &game.decision(Some(chooser)).unwrap().offers[0].label,
        label
    );
    assert!(Observation::for_player(&game, owner)
        .action_space
        .actions
        .is_empty());
}

#[test]
fn trigger_order_input_keeps_public_departures_and_omits_unavailable_context() {
    use crate::cards::content_pack::default_content_pack;
    use crate::policy_input::{project, tests::check_trigger_reference};

    let (mut game, source, other, ..) = fixture();
    let departure = trigger(source, vec![Effect::gain_life(1)], 900);
    let hidden = trigger(source, vec![Effect::gain_life(2)], 901);
    game.move_object(other, ZoneType::Graveyard);
    let hidden_card = game
        .state
        .zones
        .top(ZoneType::Library, PlayerId(1))
        .unwrap();
    game.state.pending_triggers = vec![departure, hidden];
    game.state.pending_triggers[0].context = Some(Target::StackSpell(other));
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let input = project(&game).unwrap();
    let ogre = default_content_pack().definition_id("Gray Ogre").unwrap();
    check_trigger_reference(&input, ogre);

    // Deliberately supply an unavailable event operand. Its private identity
    // must not add a row or give the viewer an otherwise absent edge.
    game.state.trigger_placement.as_mut().unwrap().remaining[1].context =
        Some(Target::GraveyardCard(hidden_card));
    assert_eq!(input, project(&game).unwrap());
}

#[test]
fn trigger_order_target_resume_and_nested_fork_preserve_round() {
    use crate::agent::action::{Action, ActionSpaceKind};
    use crate::search_state::witness;
    let (mut game, source, ..) = fixture();
    game.state.pending_triggers = vec![
        trigger(
            source,
            vec![Effect::TargetClause {
                requirement: Box::new(TargetRequirement::one(TargetSpec::player())),
                effects: vec![Effect::gain_life(1)],
            }],
            0,
        ),
        trigger(source, vec![Effect::gain_life(2)], 1),
        trigger(source, vec![Effect::gain_life(3)], 2),
    ];
    game.state.pending_triggers[0].source_identity = Some(AbilitySource::new(
        source,
        game.state.live(game.state.now(source)),
    ));
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let root = witness(&game);
    let mut branch = game.clone();
    let outer = branch.clone();
    branch.step(0).unwrap();
    assert_eq!(
        branch.action_space().unwrap().kind,
        ActionSpaceKind::ChooseTarget
    );
    assert_eq!(branch.state.stack_objects.len(), 2);
    let context = branch.decision_context(PlayerId(0)).unwrap();
    assert_eq!(context.stage, "trigger_targets");
    assert_eq!(context.source.0.unwrap().label, "Lightning Bolt");
    assert!(context
        .instruction
        .contains("Lightning Bolt — delayed ability:"));
    assert!(context.instruction.contains("You gain 1 life"));
    assert!(!branch
        .decision_context(PlayerId(1))
        .unwrap()
        .instruction
        .contains("Lightning Bolt"));
    let targeting = witness(&branch);
    let inner = branch.clone();
    branch.step(0).unwrap();
    assert_eq!(
        branch.action_space().unwrap().kind,
        ActionSpaceKind::OrderTriggers
    );
    assert_eq!(branch.state.stack_objects.len(), 3);
    assert!(branch
        .action_space()
        .unwrap()
        .actions
        .iter()
        .all(|a| matches!(a, Action::ChooseTrigger { .. })));
    branch = inner;
    assert_eq!(witness(&branch), targeting);
    branch = outer;
    assert_eq!(witness(&branch), root);
    assert_eq!(witness(&game), root);
}

#[test]
fn trigger_order_descriptions_keep_occurrence_values_and_faces() {
    use crate::state::ability::{Per, TriggeredAbility};
    let (mut game, bolt, ogre, ..) = fixture();
    for source in [bolt, ogre] {
        game.state[source].abilities = vec![TriggeredAbility {
            intervening_if: None,
            condition: TriggerCondition::EntersTheBattlefield {
                subject: TriggerSubject::This,
                per: Per::Object,
            },
            program: vec![
                Effect::gain_life(EffectValue::X),
                Effect::gain_life(EffectValue::TriggeringAmount),
            ]
            .into(),
        }];
    }
    let cases = [
        (bolt, 1, 2),
        (bolt, 1, 2),
        (bolt, 3, 2),
        (bolt, 3, 4),
        (ogre, 3, 4),
    ];
    game.state.pending_triggers = cases
        .iter()
        .enumerate()
        .map(|(id, &(source, x, amount))| {
            let mut waiting = trigger(source, vec![], id as u64);
            waiting.inline = None;
            waiting.x = x;
            waiting.triggering_amount = amount;
            waiting
        })
        .collect();
    let space = game.flush_triggers().unwrap();
    game.publish_action_space(space);
    let obs = Observation::for_player(&game, PlayerId(0));
    assert_eq!(obs.action_space.actions.len(), cases.len());
    for ((option, action), (source, x, amount)) in obs
        .action_space
        .actions
        .iter()
        .zip(&game.action_space().unwrap().actions)
        .zip(cases)
    {
        assert_eq!(option.description, game.action_description(action));
        let text = option.description.as_deref().unwrap();
        assert!(text.contains(game.state[source].name.as_str()), "{text}");
        assert!(text.contains(&format!("X ({x})")), "{text}");
        assert!(text.contains(&format!("that many ({amount})")), "{text}");
    }
}

#[test]
fn catalog_trigger_join_requires_the_same_event_and_a_recoverable_mode() {
    use crate::{cards::content_pack::default_content_pack, flow::resolution::catalog_join_misses};
    let pack = default_content_pack();
    let id = pack.definition_id("Commander Raffi Musiker").unwrap();
    let rule = pack.definition(id).unwrap().abilities[0].trigger_rule();
    assert!(!catalog_join_misses(rule, Some(id), 0, Some(1)));
    assert!(catalog_join_misses(rule, Some(id), 0, Some(0)));
    assert!(catalog_join_misses(rule, Some(id), 0, Some(2)));
    let mut changed = rule;
    changed.event = TriggerCarrier::Delayed;
    assert!(catalog_join_misses(changed, Some(id), 0, None));
    let copy = rule.program.clone();
    changed = rule;
    changed.program = &copy;
    assert!(!catalog_join_misses(changed, Some(id), 0, None));
}

#[test]
fn trigger_order_descriptions_use_exact_ability_and_delayed_payload() {
    use crate::agent::observation::Observation;
    use crate::state::ability::{TriggerCondition, TriggerSubject, TriggeredAbility};
    let (mut game, source, ..) = fixture();
    game.state[source].abilities = vec![
        TriggeredAbility {
            intervening_if: None,
            condition: TriggerCondition::dies(TriggerSubject::This),
            program: vec![Effect::draw_cards(EffectValue::Fixed(2))].into(),
        },
        TriggeredAbility {
            intervening_if: None,
            condition: TriggerCondition::EntersTheBattlefield {
                subject: TriggerSubject::This,
                per: managym_state::ability::Per::Object,
            },
            program: vec![Effect::gain_life(3)].into(),
        },
    ];
    let mut dies = trigger(source, vec![], 0);
    dies.inline = None;
    let mut enters = dies.clone();
    enters.id = TriggerId(2);
    enters.ability_index = 1;
    let mut delayed = trigger(
        source,
        vec![Effect::put_onto_battlefield(ObjectSelector::This, true)],
        3,
    );
    delayed.ability_index = usize::MAX; // Inline effects do not reference a card slot.
    let same_slot = trigger(source, vec![Effect::gain_life(1)], 1);
    game.state.pending_triggers = vec![dies, same_slot, enters, delayed];
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let observation = Observation::for_player(&game, PlayerId(0));
    let labels: Vec<_> = observation
        .action_space
        .actions
        .iter()
        .map(|a| a.description.as_deref().unwrap())
        .collect();
    assert_eq!(labels, vec![
        "Put on stack next — Lightning Bolt — When this dies: Draw 2 cards",
        "Put on stack next — Lightning Bolt — delayed ability: You gain 1 life",
        "Put on stack next — Lightning Bolt — When this enters the battlefield: You gain 3 life",
        "Put on stack next — Lightning Bolt — delayed ability: Return this card to the battlefield tapped",
    ]);
    assert!(labels
        .iter()
        .all(|label| !label.contains(game.state[source].text_box.as_ref())));
    for id in 0..3 {
        game.choose_trigger(PlayerId(0), TriggerId(id)).unwrap();
        let space = game.flush_triggers();
        game.set_unfolded_action_space(space);
    }
    let stack = Observation::for_player(&game, PlayerId(1));
    let descriptions: Vec<_> = stack
        .stack_objects
        .iter()
        .filter_map(|s| s.description.as_deref())
        .collect();
    assert_eq!(
        descriptions,
        labels
            .iter()
            .rev()
            .map(|l| l.strip_prefix("Put on stack next — ").unwrap())
            .collect::<Vec<_>>()
    );
}

#[test]
fn trigger_descriptions_distinguish_pending_modes_from_choosing_none() {
    use crate::agent::ability_description::TriggerDescriptions;

    let (game, source, ..) = fixture();
    let visible = game.view_for_seat(PlayerId(0));
    let pending = trigger(
        source,
        Program::from(Modes {
            up_to: Some(EffectValue::Fixed(1)),
            modes: vec![vec![Effect::gain_life(5)], vec![Effect::gain_life(6)]],
            ..Default::default()
        }),
        0,
    );
    let mut declined = pending.clone();
    declined.id = TriggerId(1);
    declined.modes_chosen = true;

    let mut descriptions = TriggerDescriptions::default();
    assert!(descriptions
        .pending(&visible, &pending)
        .unwrap()
        .contains("gain 5 life"));
    assert!(descriptions
        .pending(&visible, &declined)
        .unwrap()
        .ends_with("no modes chosen"));
}

#[test]
fn trigger_descriptions_keep_delayed_events_bindings_and_chosen_modes() {
    let (mut game, source, ..) = fixture();
    let player = PlayerId(0);
    let bound = |id, x, amount, seat| {
        let mut pending = trigger(
            source,
            vec![
                Effect::gain_life(EffectValue::X),
                Effect::gain_life(EffectValue::TriggeringAmount),
            ],
            id,
        );
        pending.x = x;
        pending.triggering_amount = amount;
        pending.context = Some(Target::Player(PlayerId(seat)));
        pending
    };
    let modal = |id| {
        trigger(
            source,
            Program::from(Modes {
                min: 1,
                modes: vec![vec![Effect::gain_life(5)], vec![Effect::gain_life(6)]],
                ..Default::default()
            }),
            id,
        )
    };
    game.state.pending_triggers = vec![
        bound(0, 1, 2, 0),
        bound(1, 1, 2, 1),
        bound(2, 3, 2, 1),
        bound(3, 3, 4, 1),
        trigger(source, vec![Effect::gain_life(7)], 4),
        trigger(source, vec![Effect::gain_life(8)], 5),
        modal(6),
        modal(7),
    ];
    let space = game.flush_triggers().unwrap();
    game.publish_action_space(space);
    let menu = Observation::for_player(&game, player);
    let mut labels = Vec::new();
    for (option, action) in menu
        .action_space
        .actions
        .iter()
        .zip(&game.action_space().unwrap().actions)
    {
        // A single-action description renders independently of its neighbors.
        assert_eq!(option.description, game.action_description(action));
        labels.push(
            option
                .description
                .as_deref()
                .unwrap()
                .strip_prefix("Put on stack next — ")
                .unwrap(),
        );
    }
    assert_eq!(labels.len(), 8);
    assert!(labels[0].ends_with(" — event: Seat 1"));
    assert!(labels[1].ends_with(" — event: Seat 2"));
    assert!(labels[6].contains("Choose one"));
    for id in 0..7 {
        game.choose_trigger(player, TriggerId(id)).unwrap();
        let space = game.flush_triggers();
        game.set_unfolded_action_space(space);
    }
    for mode in [0, 1] {
        game.choose_trigger_mode(player, mode).unwrap();
        let space = game.flush_triggers();
        game.set_unfolded_action_space(space);
    }
    labels[6] = "Lightning Bolt — delayed ability: chosen mode 1: You gain 5 life";
    labels[7] = "Lightning Bolt — delayed ability: chosen mode 2: You gain 6 life";
    labels.reverse();
    for viewer in [player, PlayerId(1)] {
        let view = Observation::for_player(&game, viewer);
        let stacked: Vec<_> = view
            .stack_objects
            .iter()
            .filter_map(|s| s.description.as_deref())
            .collect();
        assert_eq!(stacked, labels);
    }
}

/// A departure trigger keeps the extra occurrences counted on the face the
/// source had when it left play, through its re-entry as another object.
#[test]
fn retained_departure_predicate_uses_departing_copy_after_reentry() {
    use crate::flow::triggers::TriggerSourceSnapshot;
    use crate::state::ability::{TriggerCondition, TriggerSubject, TriggeredAbility};
    use crate::state::card::{CardType, StaticAbility};
    let (mut game, bolt, _, Target::Permanent(ogre), Target::Permanent(land)) = fixture() else {
        unreachable!()
    };
    let object = game.state.permanents[ogre].as_ref().unwrap().object;
    let grantor = game.state.permanents[land].as_ref().unwrap().object;
    game.state[grantor]
        .statics
        .push(StaticAbility::TriggersAdditionalTime(
            crate::state::card::AdditionalTriggers::of(
                crate::state::card::StaticScope::you_control(CardPredicate::card_type(
                    CardType::Land,
                )),
            ),
        ));
    let printed = TriggerSourceSnapshot::from(game.snapshot_current_permanent(object).unwrap());
    assert_eq!(
        game.additional_trigger_counts(&printed)
            .for_event(false, false, false),
        0
    );

    let template = game.state[grantor].clone();
    game.state[object].become_copy_of(&template, &[]);
    game.state[object].abilities.push(TriggeredAbility {
        intervening_if: None,
        condition: TriggerCondition::dies(TriggerSubject::This),
        program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
    });
    let source = game
        .snapshot_trigger_sources(|_| true)
        .into_iter()
        .find(|source| source.object == object)
        .unwrap();
    // The land doubles it, and so does the departing copy itself (CR 603.10a).
    assert_eq!(
        game.additional_trigger_counts(&source)
            .for_event(false, false, false),
        2
    );
    let graveyard = game.move_object(object, ZoneType::Graveyard);
    assert_eq!(
        game.additional_trigger_counts(&source)
            .for_event(false, false, false),
        2
    );
    let reentered = game.move_object(graveyard, ZoneType::Battlefield);
    let template = game.state[bolt].clone();
    game.state[reentered].become_copy_of(&template, &[]);
    assert_eq!(
        game.additional_trigger_counts(&source)
            .for_event(false, false, false),
        2
    );
    assert_eq!(game.state.source_base(object).1.name, "Gray Ogre");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| &game.state[object])).is_err()
    );
}

/// "Other permanents you control" doubles another permanent's triggers and
/// not the grantor's own, through the shared static scope matcher.
#[test]
fn other_you_control_doubles_another_permanents_trigger_not_its_own() {
    use crate::flow::triggers::TriggerSourceSnapshot;
    use crate::state::card::{StaticAbility, StaticScope};
    let (mut game, _, _, Target::Permanent(ogre), Target::Permanent(land)) = fixture() else {
        unreachable!()
    };
    let grantor = game.state.permanents[ogre].as_ref().unwrap().object;
    let other = game.state.permanents[land].as_ref().unwrap().object;
    game.state[grantor]
        .statics
        .push(StaticAbility::TriggersAdditionalTime(
            crate::state::card::AdditionalTriggers::of(StaticScope::other_you_control(
                CardPredicate::default(),
            )),
        ));
    let snapshot = |game: &Game, object| {
        TriggerSourceSnapshot::from(game.snapshot_current_permanent(object).unwrap())
    };
    assert_eq!(
        game.additional_trigger_counts(&snapshot(&game, other))
            .for_event(false, false, false),
        1
    );
    assert_eq!(
        game.additional_trigger_counts(&snapshot(&game, grantor))
            .for_event(false, false, false),
        0
    );
    let opponents = game
        .scenario_force_battlefield(PlayerId(1), "Mountain", true)
        .unwrap();
    let opponents = game.state.permanents[opponents].as_ref().unwrap().object;
    assert_eq!(
        game.additional_trigger_counts(&snapshot(&game, opponents))
            .for_event(false, false, false),
        0
    );
}

#[test]
fn retained_departure_modes_targets_and_description_use_source_face() {
    use std::sync::Arc;

    use crate::agent::observation::Observation;
    use crate::state::ability::{Actor, TriggerCondition, TriggeredAbility};
    use crate::state::stack_object::StackObject;
    let (mut game, bolt, ogre_spell, Target::Permanent(ogre), land) = fixture() else {
        unreachable!()
    };
    let object = game.state.permanents[ogre].as_ref().unwrap().object;
    let program = Program::from(Modes {
        modes: vec![vec![Effect::deal_damage(
            2,
            ObjectSelector::target(TargetSpec::spell_or_permanent(
                CardPredicate::default().with(|fields| fields.min_mana_value = Some(0)),
            )),
        )]],
        min: 0,
        up_to: None,
        unchosen: false,
        unchosen_this_turn: false,
        allow_repeat: false,
        when_kicked: None,
        costs: Vec::new(),
        escalate: None,
        pawprint_budget: None,
        pawprints: Vec::new(),
    });
    game.state[object].abilities = vec![TriggeredAbility {
        condition: TriggerCondition::casts(Actor::You, CardPredicate::default()),
        intervening_if: None,
        program,
    }];
    let mut pending = trigger(object, vec![], 200);
    pending.inline = None;
    pending.source_identity = Some(AbilitySource::new(object, Some(object)));
    pending.source_lki = game.snapshot_current_permanent(object).map(Arc::new);
    let graveyard = game.move_object(object, ZoneType::Graveyard);
    let current = game.move_object(graveyard, ZoneType::Battlefield);
    let template = game.state[bolt].clone();
    game.state[current].become_copy_of(&template, &[]);

    let trigger_id = pending.id;
    game.state.trigger_placement = Some(Box::new(crate::flow::trigger::TriggerPlacement {
        remaining: vec![pending],
        active: PlayerId(0),
        group: 0,
        placing: None,
    }));
    let label = game
        .action_description(&crate::agent::action::Action::ChooseTrigger {
            player: PlayerId(0),
            trigger_id,
        })
        .unwrap();
    assert!(label.contains("Gray Ogre"));
    // Order and target the trigger on a fork after its source has reentered.
    let root = game;
    let mut game = root.clone();
    game.choose_trigger(PlayerId(0), trigger_id).unwrap();
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let context = game.decision_context(PlayerId(0)).unwrap();
    assert_eq!(context.stage, "trigger_mode");
    assert!(context.instruction.contains("Gray Ogre"));
    assert_eq!(game.action_space().unwrap().actions.len(), 1);
    game.choose_trigger_mode(PlayerId(0), 0).unwrap();
    let space = game.flush_triggers();
    game.set_unfolded_action_space(space);
    let context = game.decision_context(PlayerId(0)).unwrap();
    assert_eq!(context.stage, "trigger_targets");
    assert!(context.instruction.contains("Gray Ogre"));
    game.trigger_target_action(PlayerId(0), Some(Target::StackSpell(bolt)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let stacked = game.state.stack_objects.last().unwrap();
    assert_eq!(
        game.retarget_offer(&Retargeted::Stack(stacked.as_target()), &[], true)
            .0,
        [
            Target::StackSpell(ogre_spell),
            land,
            Target::Permanent(game.state.permanent_of(current).unwrap())
        ],
    );
    let StackObject::TriggeredAbility(stacked) = stacked else {
        unreachable!()
    };
    let waiting = &root.state.trigger_placement.as_ref().unwrap().remaining[0];
    assert!(waiting.targets.answers.chosen.is_empty() && waiting.bound.mode_count() == 0);
    assert!(Arc::ptr_eq(
        waiting.source_lki.as_ref().unwrap(),
        stacked.source_lki.as_ref().unwrap(),
    ));
    assert_eq!(stacked.source_object(), Some(object));
    assert_eq!(stacked.source_ref(), Some(object));
    let id = stacked.id.0 as i32;
    let description = Observation::for_player(&game, PlayerId(0))
        .stack_objects
        .iter()
        .find(|row| row.stack_object_id == id)
        .unwrap()
        .description
        .clone()
        .unwrap();
    assert!(description.contains("Gray Ogre"));
}

#[test]
fn retained_departure_spell_delayed_and_child_reflexive_keep_one_source() {
    use crate::flow::{
        decision::Frame,
        trigger::{DelayedTrigger, DelayedTriggerEvent},
    };
    use crate::state::ability::{DelayedExpiry, DelayedFrequency};
    use crate::state::stack_object::StackObject;
    let (mut game, bolt, _, _, _) = fixture();
    let source = AbilitySource::new(bolt, Some(bolt));
    let delayed = DelayedTrigger {
        departed: None,
        remembered: vec![],
        event: DelayedTriggerEvent::Whenever(Box::new(TriggerCondition::beginning_of(
            TurnStep::Upkeep,
            Actor::AnyPlayer,
        ))),
        controller: PlayerId(1),
        source_identity: source,
        effects: crate::flow::trigger::DelayedEffects::new(vec![Effect::gain_life(
            EffectValue::Fixed(3),
        )]),
        frequency: DelayedFrequency::Once,
        expiry: DelayedExpiry::Never,
        x: 0,
        source_transforms: None,
    };
    game.move_object(bolt, ZoneType::Graveyard);
    game.fire_delayed_trigger(&delayed, None, None);
    let pending = game.state.pending_triggers.last().unwrap();
    assert_eq!(pending.source_identity, Some(source));
    assert!(game.flush_triggers().is_none());
    let Some(StackObject::TriggeredAbility(stacked)) = game.state.stack_objects.last() else {
        panic!("expected the delayed trigger on the stack");
    };
    assert_eq!(stacked.occurrence.source_identity, Some(source));
    let life = game.state.players[1].life;
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[1].life, life + 3);
    let mut frame = Frame::new(
        PlayerId(1),
        vec![Effect::WhenYouDo {
            per_created_token: None,
            intervening_if: None,
            x: None,
            program: vec![Effect::gain_life(EffectValue::Fixed(1))].into(),
        }],
    );
    frame.env_mut().source_identity = Some(source);
    game.run_execution(frame).unwrap();
    assert_eq!(
        game.state.pending_triggers.last().unwrap().source_identity,
        Some(source)
    );
}

#[test]
fn pending_source_keeps_v16_field_order_and_nullable_reference() {
    let (mut game, source, _, _, _) = fixture();
    let mut pending = trigger(source, vec![], 42);
    for captured in [false, true] {
        pending.source_identity = Some(AbilitySource::new(source, captured.then_some(source)));
        let reference = if captured {
            format!(
                "{{\"entity\":{},\"incarnation\":{}}}",
                source.slot(),
                source.generation()
            )
        } else {
            "null".into()
        };
        let expected = format!("{{\"source_card\":{},\"targets\":[],\"target_req_indices\":[],\"requirement_index\":0,\"source_ref\":{},\"source_lki\":null,\"ability_index\":0,\"controller\":0,\"id\":42,\"ordering_class\":\"Ordinary\",\"context\":null,\"inline_effects\":{{\"event\":\"Delayed\",\"body\":[]}}}}", source.slot(), reference);
        assert_eq!(serde_json::to_string(&pending).unwrap(), expected);
    }
    pending.source_identity = Some(AbilitySource::new(source, None));
    pending.targets = crate::flow::targeting::TargetAnnouncement {
        cursor: 2,
        answers: TargetAnswers {
            chosen: vec![Target::Player(PlayerId(1)), Target::Player(PlayerId(0))],
            clauses: vec![
                managym_state::bound_program::ClauseId::new(0, 0),
                managym_state::bound_program::ClauseId::new(0, 2),
            ],
            layout: Default::default(),
            divisions: vec![3, 1],
        },
    };
    assert_eq!(
        serde_json::to_string(&pending).unwrap(),
        format!(
            r#"{{"source_card":{},"targets":[{{"Player":1}},{{"Player":0}}],"target_req_indices":[0,2],"target_divisions":[3,1],"requirement_index":2,"source_ref":null,"source_lki":null,"ability_index":0,"controller":0,"id":42,"ordering_class":"Ordinary","context":null,"inline_effects":{{"event":"Delayed","body":[]}}}}"#,
            source.slot()
        ),
    );
    let successor = game.move_object(source, ZoneType::Graveyard);
    let identity = AbilitySource::new(successor, Some(source));
    assert_eq!(identity.object(), source);
    let other = game
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))[0];
    assert!(std::panic::catch_unwind(|| AbilitySource::new(other, Some(source))).is_err());
}

#[test]
fn retained_departure_recorded_card_and_spell_predicates_ignore_later_copy() {
    use crate::flow::decision::Frame;
    use crate::state::{ability::Condition, card::CardType};
    let (mut game, bolt, ogre, _, _) = fixture();
    let later = game.move_object(bolt, ZoneType::Graveyard);
    let template = game.state[ogre].clone();
    game.state[later].become_copy_of(&template, &[]);
    let predicate = CardPredicate::card_type(CardType::Instant);
    let mut frame = Frame::new(PlayerId(1), vec![]);
    frame.results_mut().this_way = vec![bolt];
    frame.env_mut().context = Some(Target::StackSpell(bolt));
    assert!(game.check_condition(
        &Condition::CardsThisWayMatch(predicate.clone()),
        PlayerId(1),
        Some(&frame)
    ));
    assert!(game.check_condition(
        &Condition::TriggeringSpellMatches(predicate.clone()),
        PlayerId(1),
        Some(&frame)
    ));
    assert!(game.recorded_object_matches_predicate(bolt, &predicate, Asker::Source(bolt)));
    assert!(!game.object_matches_predicate(later, &predicate, Asker::Rules));
}

/// "That share a creature type" holds for every clause target: a trigger
/// placement rejects a non-sharing second target, and retargeting offers
/// only replacements sharing a type with the clause's other targets.
#[test]
fn shared_creature_type_clause_binds_trigger_targets_and_retargeting() {
    let (mut game, source, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let force_ogre = |game: &mut Game| {
        game.scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap()
    };
    let second = force_ogre(&mut game);
    let third = force_ogre(&mut game);
    let giant = force_ogre(&mut game);
    let giant_object = game.state.permanents[giant].as_ref().unwrap().object;
    game.state[giant_object].subtypes = vec!["Giant".into()];
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement {
                    together: Some(TargetsTogether::ShareCreatureType),
                    min: 2,
                    max: 2,
                    ..TargetRequirement::one(TargetSpec::creature())
                }),
                effects: vec![],
            },
            Effect::gain_life(1),
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(PlayerId(0), Some(Target::Permanent(ogre)))
        .unwrap();
    assert!(game
        .trigger_target_action(PlayerId(0), Some(Target::Permanent(giant)))
        .is_err());
    game.trigger_target_action(PlayerId(0), Some(Target::Permanent(second)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let stacked = game.state.stack_objects.last().unwrap().as_target();
    assert_eq!(
        game.retarget_offer(
            &Retargeted::Stack(stacked),
            &[Target::Permanent(ogre)],
            true
        )
        .0,
        [Target::Permanent(third)]
    );
}

/// New targets are judged as one assignment (CR 115.7e). A copy of
/// "4 damage to any target and 3 to another target" may swap its two
/// targets, which a check of each slot against the others' old targets
/// would reject; once the first slot takes the second's object, the second
/// must change. "Change the target" keeps the other slots, so it never
/// offers an object another slot holds.
#[test]
fn copy_targets_change_as_one_assignment() {
    use crate::state::ability::TargetRelation;
    let (mut game, source, _, Target::Permanent(a), _) = fixture() else {
        unreachable!()
    };
    let b = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let (a, b) = (Target::Permanent(a), Target::Permanent(b));
    game.state.pending_triggers.push(trigger(
        source,
        vec![
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement::one(TargetSpec::creature())),
                effects: vec![],
            },
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement {
                    relation: Some(TargetRelation::DistinctFromEarlier),
                    ..TargetRequirement::up_to(1, TargetSpec::creature())
                }),
                effects: vec![],
            },
        ],
        0,
    ));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(PlayerId(0), Some(a)).unwrap();
    // The second clause no longer offers the first clause's target.
    assert_eq!(
        game.flush_triggers().unwrap().actions,
        [
            crate::agent::action::Action::ChooseTarget {
                player: PlayerId(0),
                target: b,
            },
            crate::agent::action::Action::Decline {
                player: PlayerId(0)
            },
        ]
    );
    assert!(game.trigger_target_action(PlayerId(0), Some(a)).is_err());
    game.trigger_target_action(PlayerId(0), Some(b)).unwrap();
    assert!(game.flush_triggers().is_none());
    let before_copy = game.state.stack_objects.clone();
    let original = before_copy.last().unwrap().as_target();

    use crate::flow::decision::Decision;

    // "Change the target" of one slot: the other slot's object is taken.
    assert_eq!(
        game.retarget_offer(&Retargeted::Stack(original), &[], false),
        (vec![], false)
    );

    let Some(Decision::Retarget { object, .. }) =
        game.choose_copy_targets(original, PlayerId(0), &[], None)
    else {
        panic!("expected pending copy");
    };
    assert_eq!(game.state.stack_objects, before_copy);
    assert_eq!(game.retarget_offer(&object, &[], true), (vec![b], true));
    assert_eq!(game.retarget_offer(&object, &[b], true), (vec![a], false));
    assert_eq!(game.retarget_offer(&object, &[a], true), (vec![], true));
    let chosen = game.advance_retarget(&object, &[], Some(b), true).unwrap();
    let Some(Decision::Retarget { object, chosen, .. }) =
        game.finish_retarget(PlayerId(0), object, chosen, true)
    else {
        panic!("expected second target");
    };
    assert_eq!(game.state.stack_objects, before_copy);
    let swapped = game
        .advance_retarget(&object, &chosen, Some(a), true)
        .unwrap();
    assert!(game
        .finish_retarget(PlayerId(0), object, swapped, true)
        .is_none());
    let (copy, previous) = game.state.stack_objects.split_last().unwrap();
    assert_eq!(previous, before_copy);
    assert_eq!(copy.targets(), [b, a]);
}

#[test]
fn graveyard_target_rechecks_live_source_power_for_retarget_and_resolution() {
    use crate::state::{game_object::AbilitySource, permanent::CounterKind};
    let (mut game, _, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let player = PlayerId(0);
    let source = game.permanent_object(ogre).unwrap();
    let mut bury_ogre = || {
        let id = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        game.move_object(game.permanent_object(id).unwrap(), ZoneType::Graveyard)
    };
    let first = bury_ogre();
    let second = bury_ogre();
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, 1);
    let spec = TargetSpec::graveyard_card_you_own(CardPredicate::creature());
    let mut pending = trigger(
        source,
        vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                max_mana_value: Some(Box::new(
                    ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum),
                )),
                ..TargetRequirement::one(spec.clone())
            }),
            effects: vec![Effect::put_onto_battlefield(
                ObjectSelector::target(spec),
                false,
            )],
        }],
        0,
    );
    pending.source_identity = Some(AbilitySource::new(source, Some(source)));
    game.state.pending_triggers.push(pending);
    assert_eq!(game.flush_triggers().unwrap().actions.len(), 2);
    game.trigger_target_action(player, Some(Target::GraveyardCard(first)))
        .unwrap();
    assert!(game.flush_triggers().is_none());
    let stack = game.state.stack_objects.last().unwrap().as_target();
    assert!(game
        .start_retarget(player, Retargeted::Stack(stack), true)
        .is_some());
    assert_eq!(
        game.retarget_offer(&Retargeted::Stack(stack), &[], true).0,
        vec![Target::GraveyardCard(second)]
    );
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, -1);
    assert!(game
        .retarget_offer(&Retargeted::Stack(stack), &[], true)
        .0
        .is_empty());
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.zones.zone_of(first), Some(ZoneType::Graveyard));
}

#[test]
fn another_graveyard_target_excludes_the_arrival_only_when_the_trigger_follows_departure() {
    use crate::flow::{event::GameEvent, turn::StepKind};
    use crate::state::ability::{TriggerCondition, TriggeredAbility, TurnStep};

    for follows_departure in [false, true] {
        let (mut game, _, other_spell, Target::Permanent(source), _) = fixture() else {
            unreachable!()
        };
        let source = game.permanent_object(source).unwrap();
        let other = game.move_object(other_spell, ZoneType::Graveyard);
        let spec = TargetSpec::graveyard_card(CardPredicate::creature());
        game.state[source].abilities = vec![TriggeredAbility {
            condition: if follows_departure {
                TriggerCondition::dies(TriggerSubject::This)
            } else {
                TriggerCondition::beginning_of(TurnStep::End, Actor::AnyPlayer)
            },
            intervening_if: None,
            program: vec![Effect::TargetClause {
                requirement: Box::new(TargetRequirement::another(spec.clone())),
                effects: vec![Effect::exile(ObjectSelector::target(spec))],
            }]
            .into(),
        }];
        if !follows_departure {
            game.emit(GameEvent::StepStarted {
                step: StepKind::End,
            });
            game.process_game_events();
        }
        let graveyard = game.move_object(source, ZoneType::Graveyard);
        let choices = game.flush_triggers().unwrap();
        assert_eq!(choices.actions.len(), if follows_departure { 1 } else { 2 });
        let target = if follows_departure { other } else { graveyard };
        game.trigger_target_action(PlayerId(0), Some(Target::GraveyardCard(target)))
            .unwrap();
        assert!(game.flush_triggers().is_none());
        game.resolve_top_of_stack().unwrap();
        assert_eq!(
            game.state.zones.zone_of(game.state.now(target)),
            Some(ZoneType::Exile)
        );
    }
}

#[test]
fn graveyard_target_power_uses_departed_and_pending_sources() {
    use crate::state::{card::PrintedCharacteristics, permanent::CounterKind};

    let (mut game, _, ogre_spell, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let you = PlayerId(0);
    let opponent = PlayerId(1);
    let target = Target::GraveyardCard(game.move_object(ogre_spell, ZoneType::Graveyard));
    let power = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
    let requirement = TargetRequirement {
        max_mana_value: Some(Box::new(power.clone())),
        ..TargetRequirement::one(TargetSpec::graveyard_card(CardPredicate::creature()))
    };
    let source = game.permanent_object(ogre).unwrap();
    let source = AbilitySource::new(source, Some(source));
    let targeting = game.targeting_source(you, source.object());
    assert!(!game.target_fits_clause(
        target,
        &requirement,
        &targeting,
        Some(source),
        None,
        0,
        crate::state::payment::PaymentReceipt::none(),
        false,
        None,
        None,
        &[],
    ));
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, 1);
    game.move_object(source.object(), ZoneType::Graveyard);
    assert!(game.target_fits_clause(
        target,
        &requirement,
        &targeting,
        Some(source),
        None,
        0,
        crate::state::payment::PaymentReceipt::none(),
        false,
        None,
        None,
        &[],
    ));

    let mut face = PrintedCharacteristics {
        power: Some(2),
        ..Default::default()
    };
    let pending = game.spell_targeting_source(opponent, &face);
    assert!(!game.target_fits_pending_spell_clause(
        target,
        &requirement,
        &pending,
        &face,
        opponent,
        0
    ));
    let bumped = TargetRequirement {
        max_mana_value: Some(Box::new(power.plus(1))),
        ..requirement.clone()
    };
    assert!(game.target_fits_pending_spell_clause(target, &bumped, &pending, &face, opponent, 0));
    face.power = Some(3);
    assert!(game.target_fits_pending_spell_clause(
        target,
        &requirement,
        &pending,
        &face,
        opponent,
        0
    ));
}

#[test]
fn announced_x_bounds_target_offers_copies_retargeting_and_resolution() {
    let (mut game, bolt, ogre, _, Target::Permanent(source)) = fixture() else {
        unreachable!()
    };
    let player = PlayerId(0);
    let source = game.permanent_object(source).unwrap();
    let bolt = game.move_object(bolt, ZoneType::Graveyard);
    let ogre = game.move_object(ogre, ZoneType::Graveyard);
    let spec = TargetSpec::graveyard_card(CardPredicate::default());
    let mut pending = trigger(
        source,
        vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                max_mana_value: Some(Box::new(EffectValue::X)),
                ..TargetRequirement::one(spec.clone())
            }),
            effects: vec![Effect::return_to_hand(ObjectSelector::target(spec))],
        }],
        0,
    );
    pending.x = 3;
    game.state.pending_triggers.push(pending);
    let offered = game.flush_triggers().unwrap();
    for object in [bolt, ogre] {
        assert!(offered.actions.contains(&Action::ChooseTarget {
            player,
            target: Target::GraveyardCard(object),
        }));
    }
    game.trigger_target_action(player, Some(Target::GraveyardCard(ogre)))
        .unwrap();
    assert!(game.flush_triggers().is_none());

    let ability = game.state.stack_objects.last().unwrap().as_target();
    let other = Target::GraveyardCard(bolt);
    assert_eq!(
        game.retarget_offer(&Retargeted::Stack(ability), &[], true),
        (vec![other], true)
    );
    let Some(crate::flow::decision::Decision::Retarget { object, .. }) =
        game.choose_copy_targets(ability, player, &[], None)
    else {
        panic!("the copy can change its target");
    };
    assert_eq!(game.retarget_offer(&object, &[], true), (vec![other], true));
    assert!(game
        .finish_retarget(player, object, vec![other], true)
        .is_none());
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        game.state.zones.zone_of(game.state.now(bolt)),
        Some(ZoneType::Hand)
    );
    game.resolve_top_of_stack().unwrap();
    assert_eq!(
        game.state.zones.zone_of(game.state.now(ogre)),
        Some(ZoneType::Hand)
    );
}

#[test]
fn retargeting_notifies_only_permanents_new_to_the_full_assignment() {
    use crate::flow::event::GameEvent;

    let (mut game, source, _, first, second) = fixture();
    let player = PlayerId(0);
    let third = game
        .scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
        .unwrap();
    let clause = Effect::TargetClause {
        requirement: Box::new(TargetRequirement::one(TargetSpec::permanent(
            CardPredicate::default(),
        ))),
        effects: vec![],
    };
    game.state
        .pending_triggers
        .push(trigger(source, vec![clause.clone(), clause], 0));
    assert!(game.flush_triggers().is_some());
    game.trigger_target_action(player, Some(first)).unwrap();
    game.trigger_target_action(player, Some(second)).unwrap();
    assert!(game.flush_triggers().is_none());
    let ability = game.state.stack_objects.last().unwrap().as_target();
    game.drain_events();

    assert!(game
        .finish_retarget(player, Retargeted::Stack(ability), vec![first, first], true)
        .is_none());
    assert_eq!(
        game.state.stack_objects.last().unwrap().targets(),
        [first, first]
    );
    assert!(!game
        .drain_events()
        .iter()
        .any(|event| matches!(event, GameEvent::PermanentTargeted { .. })));

    let new = Target::Permanent(third);
    assert!(game
        .finish_retarget(player, Retargeted::Stack(ability), vec![new, new], true)
        .is_none());
    assert_eq!(
        game.state.stack_objects.last().unwrap().targets(),
        [new, new]
    );
    let notified: Vec<_> = game
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            GameEvent::PermanentTargeted { permanent, by, .. } => Some((permanent, by)),
            _ => None,
        })
        .collect();
    assert_eq!(notified, [(third, ability)]);
}

#[test]
fn exude_toxin_target_threshold_uses_the_announced_x() {
    use crate::{flow::game::CastChoices, state::card::SpellProfile};
    let deck = BTreeMap::from([("Scavenger Regent".to_string(), 20)]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("a", deck.clone()),
            PlayerConfig::new("b", deck),
        ],
        42,
        false,
    );
    for x in [0, 1] {
        let card = game
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))[0];
        let (spell, _) = game
            .announce_spell_on_stack(
                PlayerId(0),
                card,
                CastChoices {
                    profile: SpellProfile::Omen,
                    x,
                    ..Default::default()
                },
            )
            .unwrap();
        let spec = TargetSpec::spell_or_permanent(
            CardPredicate::default().with(|fields| fields.min_mana_value = Some(3)),
        );
        let target = Target::StackSpell(spell);
        assert_eq!(
            game.legal_targets_for_spec(&spec, PlayerId(1))
                .contains(&target),
            x == 1
        );
        assert_eq!(
            game.test_target_is_legal(target, &spec, PlayerId(1)),
            x == 1
        );
    }
}

fn step_action(game: &mut Game, target: &crate::agent::action::Action) {
    let index = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|a| a == target)
        .unwrap_or_else(|| panic!("action {target:?} not offered"));
    game.step(index).unwrap();
}

fn offer_command(frame: &DecisionFrame, offer: &DecisionOption) -> Command {
    assert_eq!(offer.actor, frame.actor);
    Command {
        command_id: format!("target-test-{}", frame.revision),
        expected_revision: frame.revision,
        offer_id: offer.id.0,
        object_preconditions: Vec::new(),
    }
}

#[test]
fn divided_spell_finishes_shares_then_skips_an_empty_optional_clause() {
    use crate::{flow::game::PendingChoice, state::player::ManaPayment};

    let name = "Fiery Annihilation";
    let deck = BTreeMap::from([
        (name.into(), 8),
        ("Gray Ogre".into(), 8),
        ("Hill Giant".into(), 8),
        ("Mountain".into(), 16),
    ]);
    let mut game = Game::new(
        ["a", "b"]
            .map(|seat| PlayerConfig::new(seat, deck.clone()))
            .to_vec(),
        42,
        false,
    );
    game.keep_opening_hands();
    let player = game.active_player();
    let first = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let second = game
        .scenario_force_battlefield(player, "Hill Giant", true)
        .unwrap();
    for _ in 0..3 {
        game.scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
    }
    game.scenario_force_card_in_hand(player, name).unwrap();
    let spell = game
        .state
        .zones
        .zone_objects(ZoneType::Hand, player)
        .iter()
        .copied()
        .find(|&object| game.state[object].name == name)
        .unwrap();
    // Retain the printed Equipment clause and give the creature clause a division budget.
    let Effect::TargetClause { requirement, .. } =
        &mut game.state[spell].spell_effects.effects_mut().unwrap()[0]
    else {
        panic!("the printed program opens with its target clauses");
    };
    requirement.max = 3;
    requirement.division = Some(Box::new(EffectValue::Fixed(3)));
    game.mana_payment = [ManaPayment::Auto; 2];
    game.scenario_refresh_priority().unwrap();
    step_action(
        &mut game,
        &Action::CastSpell {
            player,
            object: spell,
            route: None,
            flash_cleanup_sacrifice: false,
            profile: Default::default(),
        },
    );

    let choose = |target| Action::ChooseTarget {
        player,
        target: Target::Permanent(target),
    };
    let decline = Action::Decline { player };
    assert_eq!(
        game.action_space().unwrap().actions,
        [choose(first), choose(second)]
    );
    let frame = game.semantic_decision_frame().unwrap();
    let command = offer_command(&frame, &frame.offers[0]);
    assert_eq!(frame.offers[0].verb, DecisionVerb::ChooseTarget);
    game.execute_semantic_command(&command).unwrap();
    assert_eq!(
        game.action_space().unwrap().actions,
        [choose(second), decline.clone()]
    );
    let mut single = game.clone();
    step_action(&mut single, &decline);
    assert_eq!(
        single
            .state
            .stack_objects
            .last()
            .unwrap()
            .target_divisions(),
        [3]
    );

    step_action(&mut game, &choose(second));
    assert!(matches!(
        game.pending_choice,
        Some(PendingChoice::DivideAmount { .. })
    ));
    assert_eq!(
        serde_json::to_string(&game.pending_choice).unwrap(),
        format!(
            r#"{{"DivideAmount":{{"player":{},"slots":[0,1],"next":0,"remaining":3,"parent":{{"Spell":{{"player":{},"card":{},"kicked":false,"mode":null,"requirement_index":0,"chosen":[{{"Permanent":{}}},{{"Permanent":{}}}],"chosen_req_indices":[0,0],"target_divisions":[0,0]}}}}}}}}"#,
            player.0,
            player.0,
            spell.slot(),
            first.0,
            second.0
        ),
    );
    let obs = Observation::for_player(&game, player);
    let announcement = obs
        .continuation
        .iter()
        .find(|frame| frame.kind == 4)
        .unwrap();
    assert_eq!(announcement.active_clause, Some(0));
    assert_eq!(announcement.division_remaining, 3);
    assert_eq!(
        crate::policy_input::project(&game)
            .unwrap()
            .admit()
            .unwrap()
            .ask
            .remaining,
        Some(3)
    );
    assert_eq!(
        game.action_space().unwrap().actions,
        [
            Action::ChooseMode { player, mode: 1 },
            Action::ChooseMode { player, mode: 2 }
        ]
    );
    step_action(&mut game, &Action::ChooseMode { player, mode: 2 });
    let stacked = game.state.stack_objects.last().unwrap();
    assert_eq!(
        stacked.targets(),
        [Target::Permanent(first), Target::Permanent(second)]
    );
    assert_eq!(stacked.target_divisions(), [2, 1]);

    // CR 115.7e, 707.10: the copy can swap recipients without moving shares.
    use crate::flow::{decision::Decision, event::GameEvent};
    let original = stacked.as_target();
    let third = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let [a, b, c] = [first, second, third].map(Target::Permanent);
    game.drain_events();
    let Some(Decision::Retarget { object, .. }) =
        game.choose_copy_targets(original, player, &[], None)
    else {
        panic!("expected pending copy");
    };
    assert_eq!(game.retarget_offer(&object, &[], true), (vec![b, c], true));
    assert_eq!(
        game.retarget_offer(&object, &[b], true),
        (vec![a, c], false)
    );
    assert_eq!(game.retarget_offer(&object, &[a], true), (vec![c], true));
    assert_eq!(game.advance_retarget(&object, &[], Some(a), true), None);
    assert_eq!(game.advance_retarget(&object, &[a], Some(a), true), None);
    assert_eq!(game.advance_retarget(&object, &[], None, false), None);
    assert_eq!(game.advance_retarget(&object, &[], Some(b), false), None);
    assert_eq!(
        game.advance_retarget(&object, &[], Some(c), false),
        Some(vec![c, b])
    );
    let chosen = game.advance_retarget(&object, &[], Some(b), true).unwrap();
    assert_eq!(chosen, [b]);
    assert_eq!(game.advance_retarget(&object, &chosen, None, true), None);
    let swapped = game
        .advance_retarget(&object, &chosen, Some(a), true)
        .unwrap();
    assert!(game
        .finish_retarget(player, object, swapped, true)
        .is_none());
    let copy = game.state.stack_objects.last().unwrap();
    assert_eq!(copy.targets(), [b, a]);
    assert_eq!(copy.target_divisions(), [2, 1]);
    let copied = copy.as_target();
    assert_ne!(copied, original);
    let notified: Vec<_> = game
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            GameEvent::PermanentTargeted { permanent, by, .. } => Some((permanent, by)),
            _ => None,
        })
        .collect();
    assert_eq!(notified, [(second, copied), (first, copied)]);

    grant_keyword(&mut game, first, Keyword::Shroud);
    let live = Retargeted::Stack(original);
    assert_eq!(game.advance_retarget(&live, &[], None, true), Some(vec![a]));
    assert_eq!(game.advance_retarget(&live, &[b], Some(a), true), None);
    assert_eq!(game.retarget_offer(&live, &[b], true), (vec![c], false));
}

#[test]
fn activation_targeting_keeps_v16_compact_and_explicit_clause_fields() {
    use crate::flow::{
        game::{ActivatedTargeting, ActivationSource, DivisionParent},
        targeting::TargetAnnouncement,
    };
    use crate::state::{
        ability::{AbilitySet, GrantKey},
        card::AbilityGrant,
        game_object::Timestamp,
    };

    let (_, _, _, Target::Permanent(source), _) = fixture() else {
        unreachable!()
    };
    let mut activation = ActivatedTargeting {
        bound: Default::default(),
        player: PlayerId(0),
        source: ActivationSource::Permanent(source),
        ability_index: 0,
        ability: Box::default(),
        copiable_ability: None,
        targets: TargetAnnouncement {
            answers: TargetAnswers {
                chosen: vec![Target::Player(PlayerId(0))],
                clauses: vec![managym_state::bound_program::ClauseId::new(0, 0)],
                layout: Default::default(),
                divisions: Vec::new(),
            },
            ..Default::default()
        },
        x: 3,
        spent: Default::default(),
    };
    let definition = serde_json::to_string(&activation.ability.ability).unwrap();
    let header = format!(
        r#"{{"player":0,"source":{{"Permanent":{}}},"ability_index":0,"ability":{{"definition":{definition}}}"#,
        source.0
    );
    assert_eq!(
        serde_json::to_string(&activation).unwrap(),
        format!(r#"{header},"chosen":[{{"Player":0}}],"x":3}}"#),
    );
    // A live announcement is the one place runtime identity is written.
    let key = GrantKey::new(None, Timestamp(9), Some(1));
    let mut granted = activation.clone();
    granted.ability.acquired = Some(AbilityGrant {
        key,
        attachment: None,
    });
    granted.ability.linked_set = Some(AbilitySet::Acquired(key));
    let announced: serde_json::Value = serde_json::to_value(&granted).unwrap();
    assert_eq!(
        announced["ability"]["acquired"],
        serde_json::json!({ "key": key })
    );
    assert_eq!(
        announced["ability"]["linked_set"],
        serde_json::to_value(AbilitySet::Acquired(key)).unwrap()
    );
    activation.targets = TargetAnnouncement {
        cursor: 1,
        answers: TargetAnswers {
            chosen: vec![Target::Player(PlayerId(0)), Target::Player(PlayerId(1))],
            clauses: vec![
                managym_state::bound_program::ClauseId::new(0, 0),
                managym_state::bound_program::ClauseId::new(0, 1),
            ],
            layout: Default::default(),
            divisions: vec![0, 2],
        },
    };
    assert_eq!(
        serde_json::to_string(&DivisionParent::Activation(activation)).unwrap(),
        format!(
            r#"{{"Activation":{header},"chosen":[{{"Player":0}},{{"Player":1}}],"target_req_indices":[0,1],"target_divisions":[0,2],"requirement":1,"x":3}}}}"#
        ),
    );
}

fn replayable_announcement(cards: &[(&str, usize)]) -> (Env, usize) {
    use crate::{
        flow::turn::StepKind,
        state::player::{GameSetup, ManaPayment},
    };

    let deck: BTreeMap<_, _> = cards
        .iter()
        .map(|&(name, count)| (name.into(), count))
        .collect();
    let mut env = Env::new(42, false, false);
    env.reset(GameSetup {
        mana_payment: [ManaPayment::Auto; 2],
        ..["a", "b"]
            .map(|name| PlayerConfig::new(name, deck.clone()))
            .to_vec()
            .into()
    })
    .unwrap();
    for _ in 0..12 {
        let obs = env.decision_observation().unwrap();
        if obs.turn.step == StepKind::Main
            && obs.action_space.action_space_type == ActionSpaceKind::Priority
        {
            return (env, obs.agent.player_index as usize);
        }
        let index = obs
            .action_space
            .actions
            .iter()
            .position(|offer| match offer.action_type {
                ActionType::ChooseMode => offer.mode_index == Some(0),
                ActionType::DeclineChoice | ActionType::PriorityPassPriority => true,
                _ => false,
            })
            .unwrap();
        env.step(index as i64).unwrap();
    }
    panic!("fixture did not reach its first main phase");
}

fn ready_permanent(player: usize, name: &str) -> crate::flow::state_edit::GameStateEdit {
    crate::flow::state_edit::GameStateEdit::MoveToBattlefield {
        player,
        name: name.into(),
        zone: None,
        controller: None,
        ready: true,
        tapped: false,
        attached_to: None,
    }
}

fn execute_offer(env: &mut Env, choose: impl Fn(&DecisionOption) -> bool) {
    let frame = env.semantic_decision_frame().unwrap();
    let offer = frame
        .offers
        .iter()
        .find(|offer| choose(offer))
        .unwrap_or_else(|| panic!("expected offer in {:?}", frame.offers));
    env.execute_semantic_command(&offer_command(&frame, offer))
        .unwrap();
}

fn cold_restore(env: &Env) -> Env {
    let frame = env.semantic_decision_frame().unwrap();
    let snapshot = env.snapshot().unwrap();
    let raw = snapshot.to_replay_json().unwrap();
    let restored = GameSnapshot::from_replay_json(&raw)
        .unwrap()
        .restore(Default::default())
        .unwrap();
    assert_eq!(restored.state_digest().unwrap(), snapshot.state_digest());
    assert_eq!(
        restored.semantic_decision_frame().unwrap().fingerprint,
        frame.fingerprint
    );
    restored
}

fn observed_target_command(env: &Env, id: i32) -> Command {
    let obs = env.decision_observation().unwrap();
    let index = obs
        .action_space
        .actions
        .iter()
        .position(|offer| offer.action_type == ActionType::ChooseTarget && offer.focus == [id])
        .unwrap();
    let frame = env.semantic_decision_frame().unwrap();
    assert_eq!(frame.offers[index].verb, DecisionVerb::ChooseTarget);
    offer_command(&frame, &frame.offers[index])
}

fn choose_observed_target(env: &mut Env, id: i32) {
    env.execute_semantic_command(&observed_target_command(env, id))
        .unwrap();
}

#[test]
fn fastbond_replays_the_second_land_command_and_pending_damage() {
    let (mut env, player) = replayable_announcement(&[("Forest", 39), ("Fastbond", 1)]);
    env.edit_game_state([ready_permanent(player, "Fastbond")])
        .unwrap();
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PlayLand);
    let mut restored = cold_restore(&env);
    let frame = env.semantic_decision_frame().unwrap();
    let land = frame
        .offers
        .iter()
        .find(|offer| offer.verb == DecisionVerb::PlayLand)
        .unwrap();
    let command = offer_command(&frame, land);
    env.execute_semantic_command(&command).unwrap();
    restored.execute_semantic_command(&command).unwrap();
    assert_eq!(
        env.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
    let mut pending = cold_restore(&restored);
    for game in [&mut env, &mut pending] {
        for _ in 0..2 {
            execute_offer(game, |offer| offer.verb == DecisionVerb::PassPriority);
        }
        assert_eq!(game.decision_observation().unwrap().agent.life, 19);
    }
    assert_eq!(env.state_digest().unwrap(), pending.state_digest().unwrap());
}

#[test]
fn diaochan_replays_object_bound_commands_across_the_chooser_switch() {
    use crate::{
        cards::{content_pack::default_content_pack, tokens::definition_tokens},
        flow::{game::PendingChoice, state_edit::GameStateEdit},
    };

    // Pin the e71079d18 definition, learning program and both target decisions.
    fn digest(value: impl serde::Serialize) -> String {
        blake3::hash(&serde_json::to_vec(&value).unwrap())
            .to_hex()
            .to_string()
    }

    fn decision_digest(env: &Env, command: &Command) -> String {
        let frame = env.semantic_decision_frame().unwrap();
        assert_eq!(env.current_agent_index(), Some(frame.actor as usize));
        digest((
            frame.actor,
            frame.offers,
            command,
            env.state_digest().unwrap(),
        ))
    }

    let name = "Diaochan, Artful Beauty";
    let pack = default_content_pack();
    let id = pack.definition_id(name).unwrap();
    let definition = pack.definition(id).unwrap();
    let tokens: Vec<_> = definition_tokens(definition, pack)
        .unwrap()
        .into_iter()
        .map(|(kind, value)| (kind as u16, value))
        .collect();
    assert_eq!(
        digest(definition),
        "79d1d94d74f39b8615eb904fce8f1c14125cb24accd0ad7d91b84b4357ee533e"
    );
    assert_eq!(
        digest(tokens),
        "0e496be52862dc12cd2794cadf369efef169ec97b8d1d650b694004cfa47a09f"
    );

    let (mut env, controller) =
        replayable_announcement(&[(name, 8), ("Lightning Bolt", 16), ("Mountain", 16)]);
    let opponent = 1 - controller;
    let obs = env
        .edit_game_state([
            ready_permanent(controller, name),
            ready_permanent(controller, "Mountain"),
            GameStateEdit::CreateToken {
                key: "token.beast_4_4_g_trample".into(),
                controller: opponent,
                ready: true,
                tapped: false,
            },
        ])
        .unwrap();
    let source = obs.agent_permanents[0].id;
    let beast = obs.opponent_permanents[0].id;
    // Lightning Bolt's priority offer issues the object addresses. The target
    // decision reuses those addresses as preconditions on its Command.
    let bindings = env.semantic_decision_frame().unwrap().object_candidates;
    assert_eq!(bindings.len(), 2);
    execute_offer(&mut env, |offer| {
        offer.verb == DecisionVerb::ActivateAbility
    });

    let frame = env.semantic_decision_frame().unwrap();
    assert_eq!(frame.actor as usize, controller);
    let mut first = observed_target_command(&env, beast);
    first.object_preconditions.clone_from(&bindings);
    assert_eq!(
        decision_digest(&env, &first),
        "99ccf08572314e0178bab287dfce044b8549ddae9c1f8d1cf6682a8bb15b82d8"
    );
    env.execute_semantic_command(&first).unwrap();
    let frame = env.semantic_decision_frame().unwrap();
    assert_eq!(frame.actor as usize, opponent);
    let obs = env.decision_observation().unwrap();
    assert_eq!(obs.agent.player_index as usize, opponent);
    let announcement = obs
        .continuation
        .iter()
        .find(|frame| frame.kind == 4)
        .unwrap();
    assert_eq!(announcement.source.object, Some(source));
    assert_eq!(announcement.active_clause, Some(1));
    assert!(env
        .observation_for_player(controller)
        .unwrap()
        .action_space
        .actions
        .is_empty());

    let mut replayed = cold_restore(&env);
    let mut inspection = env.fork().unwrap();
    let Some(PendingChoice::ActivatedTarget(activation)) =
        &inspection.fixture_game_mut().pending_choice
    else {
        panic!("expected Diaochan's second target clause")
    };
    let pending = serde_json::to_value(activation).unwrap();
    assert_eq!(pending["requirement"], 1);
    assert!(pending.get("target_req_indices").is_none());
    let mut second = observed_target_command(&env, source);
    second.object_preconditions = bindings;
    for branch in [&mut env, &mut replayed] {
        assert_eq!(
            decision_digest(branch, &second),
            "994fac0a7d940b4a8e59bdd82168ac111d186a4dd177edfc7eeed448250043f1"
        );
        branch.execute_semantic_command(&second).unwrap();
        let obs = branch.decision_observation().unwrap();
        let activation = obs
            .continuation
            .iter()
            .find(|frame| frame.kind == 2)
            .unwrap();
        assert_eq!(activation.controller, controller);
        assert_eq!(
            activation
                .targets
                .iter()
                .map(|target| (target.clause, target.reference.object))
                .collect::<Vec<_>>(),
            [(0, Some(beast)), (1, Some(source))]
        );
    }
    assert_eq!(
        replayed.state_digest().unwrap(),
        env.state_digest().unwrap()
    );
    assert_eq!(
        env.state_digest().unwrap(),
        "37fdbcd33bd36770ddea199dc08723390fe102f33be6300144d075a4d4d0f307"
    );
    cold_restore(&env);
}

#[test]
fn crashing_wave_replays_pending_counters_in_input_context_and_heuristic() {
    use crate::{agent::heuristic::Heuristic, flow::state_edit::GameStateEdit};

    let (mut env, caster) = replayable_announcement(&[("Crashing Wave", 20), ("Island", 20)]);
    let mut board = vec![ready_permanent(caster, "Island"); 2];
    for key in ["token.beast_4_4_g", "token.beast_4_4_g_trample"] {
        board.push(GameStateEdit::CreateToken {
            key: key.into(),
            controller: 1 - caster,
            ready: true,
            tapped: true,
        });
    }
    env.edit_game_state(board).unwrap();
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Cast);
    // Only X = 0 is affordable. Both creatures are already tapped.
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::ChooseMode);
    for _ in 0..2 {
        execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PassPriority);
    }

    let pick = |env: &Env| {
        let view = env.decision_view(caster).unwrap();
        assert_eq!(view.offers.len(), 2);
        Heuristic::default().select_action(&view, None).unwrap() as i64
    };
    let first = pick(&env);
    env.step(first).unwrap();
    let other = pick(&env);
    assert_ne!(first, other);
    for (slot, same) in [(first, true), (other, false)] {
        let mut branch = env.fork().unwrap();
        branch.step(slot).unwrap();
        let mut restored = cold_restore(&branch);
        crate::policy_input::tests::check_pending_stun_counters(
            restored.fork().unwrap().fixture_game_mut(),
            PlayerId(caster),
            same,
        );
        branch.step(first).unwrap();
        restored.step(first).unwrap();
        assert_eq!(
            branch.state_digest().unwrap(),
            restored.state_digest().unwrap()
        );
    }
}

#[test]
fn rolling_thunder_replays_target_commands_and_pending_spell_division() {
    use crate::{agent::decision_surface::PublicCommitment, flow::state_edit::GameStateEdit};

    let name = "Rolling Thunder";
    let (mut env, controller) = replayable_announcement(&[(name, 20), ("Mountain", 20)]);
    let mut board = vec![ready_permanent(controller, "Mountain"); 5];
    board.push(GameStateEdit::CreateToken {
        key: "token.beast_4_4_g_trample".into(),
        controller,
        ready: true,
        tapped: false,
    });
    env.edit_game_state(board).unwrap();
    execute_offer(&mut env, |offer| {
        offer.public_commitment == Some(PublicCommitment::Cast { card: name.into() })
    });
    let obs = env.decision_observation().unwrap();
    let x = obs
        .action_space
        .actions
        .iter()
        .position(|offer| offer.announces_x && offer.mode_index == Some(3))
        .unwrap();
    env.step(x as i64).unwrap();
    choose_observed_target(&mut env, obs.agent.id);
    choose_observed_target(&mut env, obs.opponent.id);
    let obs = env.decision_observation().unwrap();
    assert_eq!(
        obs.action_space
            .actions
            .iter()
            .map(|offer| offer.action_type)
            .collect::<Vec<_>>(),
        [ActionType::ChooseTarget, ActionType::DeclineChoice]
    );
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Decline);
    let mut replayed = cold_restore(&env);
    for branch in [&mut env, &mut replayed] {
        let obs = branch.decision_observation().unwrap();
        assert_eq!(
            obs.action_space
                .actions
                .iter()
                .map(|offer| offer.division_amount)
                .collect::<Vec<_>>(),
            [Some(1), Some(2)]
        );
        branch.step(1).unwrap();
        let obs = branch.decision_observation().unwrap();
        let spell = obs
            .continuation
            .iter()
            .find(|frame| frame.kind == 1)
            .unwrap();
        assert_eq!(
            spell
                .targets
                .iter()
                .map(|target| target.division)
                .collect::<Vec<_>>(),
            [2, 1]
        );
    }
    assert_eq!(
        replayed.state_digest().unwrap(),
        env.state_digest().unwrap()
    );
}

#[test]
fn gandalf_division_replays_with_the_v16_cursor_on_the_divided_clause() {
    use crate::agent::decision_surface::PublicCommitment;

    let name = "Gandalf, Spark Starter";
    let (mut env, controller) = replayable_announcement(&[(name, 20), ("Mountain", 20)]);
    env.edit_game_state(vec![ready_permanent(controller, "Mountain"); 6])
        .unwrap();
    execute_offer(&mut env, |offer| {
        offer.public_commitment == Some(PublicCommitment::Cast { card: name.into() })
    });
    for _ in 0..2 {
        execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PassPriority);
    }
    let obs = env.decision_observation().unwrap();
    choose_observed_target(&mut env, obs.agent.id);
    choose_observed_target(&mut env, obs.opponent.id);
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Decline);

    let mut inspection = env.fork().unwrap();
    let game = inspection.fixture_game_mut();
    let placing = serde_json::to_value(game.placing_trigger().unwrap()).unwrap();
    // v16 previously serialized the end of the target clauses here (1).
    assert_eq!(placing["requirement_index"], 0);
    assert_eq!(placing["target_req_indices"], serde_json::json!([0, 0]));
    assert_eq!(
        crate::policy_input::project(game)
            .unwrap()
            .admit()
            .unwrap()
            .ask
            .remaining,
        Some(3)
    );

    let mut replayed = cold_restore(&env);
    for branch in [&mut env, &mut replayed] {
        let obs = branch.decision_observation().unwrap();
        let announcement = obs
            .continuation
            .iter()
            .find(|frame| frame.kind == 4)
            .unwrap();
        let placement = obs
            .continuation
            .iter()
            .find(|frame| frame.kind == 8)
            .unwrap();
        assert_eq!(announcement.active_clause, None);
        assert_eq!(
            announcement
                .targets
                .iter()
                .map(|target| target.clause)
                .collect::<Vec<_>>(),
            [0, 0]
        );
        assert_eq!(announcement.division_remaining, 3);
        assert_eq!(placement.active_clause, Some(1));
        branch.step(1).unwrap();
        let obs = branch.decision_observation().unwrap();
        let trigger = obs
            .continuation
            .iter()
            .find(|frame| frame.kind == 3)
            .unwrap();
        assert_eq!(
            trigger
                .targets
                .iter()
                .map(|target| target.division)
                .collect::<Vec<_>>(),
            [2, 1]
        );
    }
    assert_eq!(
        replayed.state_digest().unwrap(),
        env.state_digest().unwrap()
    );
}

fn resolve_stack(game: &mut Game) {
    while !game.state.stack_objects.is_empty() {
        let player = game.state.priority.holder;
        step_action(game, &crate::agent::action::Action::PassPriority { player });
    }
}

/// A game in player 0's first main phase, both players on `deck`.
fn main_phase_game(deck: &[(&str, usize)], seed: u64) -> Game {
    use crate::{agent::action::Action, flow::turn::StepKind};

    let deck: BTreeMap<String, usize> = deck
        .iter()
        .map(|&(name, count)| (name.to_string(), count))
        .collect();
    let mut game = Game::new(
        vec![
            PlayerConfig::new("p0", deck.clone()),
            PlayerConfig::new("p1", deck),
        ],
        seed,
        false,
    );
    game.keep_opening_hands();
    while !(game.active_player() == PlayerId(0)
        && game.state.turn.current_step_kind() == StepKind::Main)
    {
        let pass_index = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap_or(0);
        game.step(pass_index).unwrap();
    }
    game
}

#[test]
fn tier_announcement_rejects_invalid_choices_and_keeps_the_payable_tier() {
    let mut game = main_phase_game(&[("Mountain", 12), ("Fire Magic", 28)], 715);
    let player = PlayerId(0);
    game.scenario_force_battlefield(player, "Mountain", true)
        .unwrap();
    game.scenario_force_card_in_hand(player, "Fire Magic")
        .unwrap();
    game.scenario_refresh_priority().unwrap();
    let cast = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .find(|action| matches!(action, Action::CastSpell { .. }))
        .unwrap()
        .clone();
    step_action(&mut game, &cast);

    let choose = |player, mode| Action::ChooseMode { player, mode };
    let first = choose(player, 0);
    assert_eq!(game.action_space().unwrap().actions, [first.clone()]);
    for invalid in [
        choose(PlayerId(1), 0),
        choose(player, 1),
        choose(player, usize::MAX),
        Action::Decline { player },
    ] {
        assert!(game.execute_action(&invalid).is_err(), "{invalid:?}");
    }
    step_action(&mut game, &first);
}

fn grant_activated(
    game: &mut Game,
    id: PermanentId,
    ability: crate::state::card::ActivatedAbilityDefinition,
) {
    let affected = game.affected_permanent(id).unwrap();
    game.apply_continuous(
        None,
        PlayerId(0),
        [affected],
        Modification::GrantActivated(Box::new(ability)),
        EffectDuration::Indefinite,
    );
}

fn chandra_with_granted_ability(
    seed: u64,
    loyalty: i32,
    ability: crate::state::card::ActivatedAbilityDefinition,
) -> (Game, PermanentId) {
    use crate::state::permanent::CounterKind;

    let mut game = main_phase_game(&[("Chandra, Flameshaper", 4), ("Mountain", 36)], seed);
    let chandra = game
        .scenario_force_battlefield(PlayerId(0), "Chandra, Flameshaper", false)
        .unwrap();
    // `scenario_force_battlefield` bypasses ETB replacement, so seed loyalty directly.
    game.state.permanents[chandra]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::Loyalty, loyalty);
    grant_activated(&mut game, chandra, ability);
    (game, chandra)
}

#[test]
fn activation_requires_two_creatures_and_offers_every_legal_first_target() {
    use crate::{agent::action::Action, state::card::ActivatedAbilityDefinition};

    let ability = ActivatedAbilityDefinition {
        effects: vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                min: 2,
                max: 2,
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::tap(ObjectSelector::Targets)],
        }]
        .into(),
        ..Default::default()
    };
    let (mut game, chandra) = chandra_with_granted_ability(430_003, 5, ability);
    let player = PlayerId(0);
    let activate = Action::ActivateAbility {
        player,
        permanent: chandra,
        ability_index: 3,
    };
    let mut targets = Vec::new();
    for (token, available) in [
        ("token.beast_4_4_g_trample", false),
        ("token.goblin_1_1_r", true),
        ("token.dwarf_2_2_r", true),
    ] {
        let creature = game.create_token(token, player).unwrap();
        targets.push(Action::ChooseTarget {
            player,
            target: Target::Permanent(creature),
        });
        game.clear_published_decision();
        game.finish_action_step().unwrap();
        assert_eq!(
            game.action_space().unwrap().actions.contains(&activate),
            available
        );
    }

    step_action(&mut game, &activate);
    assert_eq!(game.action_space().unwrap().actions, targets);
    step_action(&mut game, &targets[2]);
    assert_eq!(game.action_space().unwrap().actions, targets[..2]);
}

#[test]
fn variable_counter_cost_reserves_and_pays_fixed_counters() {
    use crate::{
        agent::action::Action,
        state::{card::ActivatedAbilityDefinition, permanent::CounterKind},
    };
    let player = PlayerId(0);
    for (from, kind) in [
        (ObjectSelector::This, CounterKind::Loyalty),
        (ObjectSelector::you(), CounterKind::Energy),
    ] {
        use crate::state::player::ManaPayment;
        for (x, mode) in [
            (0, ManaPayment::Manual),
            (2, ManaPayment::Manual),
            (2, ManaPayment::Auto),
        ] {
            let ability = ActivatedAbilityDefinition {
                costs: vec![
                    PaymentCost::RemoveCounters {
                        from: from.clone(),
                        kind: Some(kind),
                        count: 1,
                    },
                    PaymentCost::RemoveCountersX {
                        from: from.clone(),
                        kind,
                    },
                ],
                ..Default::default()
            };
            let (mut game, permanent) = chandra_with_granted_ability(430_001, 4, ability);
            game.mana_payment[0] = mode;
            game.state.players[0]
                .counters
                .change(CounterKind::Energy, 4);
            game.clear_published_decision();
            game.finish_action_step().unwrap();
            step_action(
                &mut game,
                &Action::ActivateAbility {
                    player,
                    permanent,
                    ability_index: 3,
                },
            );
            let choose = |mode| Action::ChooseMode { player, mode };
            assert_eq!(
                game.action_space().unwrap().actions,
                (0..=3).map(choose).collect::<Vec<_>>()
            );
            step_action(&mut game, &choose(x));
            let remaining = 3 - x as i32;
            assert_eq!(
                game.live_permanent(permanent)
                    .counter_count(CounterKind::Loyalty),
                if from.is_you() { 4 } else { remaining }
            );
            assert_eq!(
                game.state.players[0].counters.get(CounterKind::Energy),
                if from.is_you() { remaining } else { 4 }
            );
        }
    }
}

#[test]
fn activation_x_offer_requires_enough_removable_counters() {
    use crate::{
        agent::action::Action,
        state::{card::ActivatedAbilityDefinition, permanent::CounterKind},
    };

    let ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::RemoveCountersX {
            from: ObjectSelector::This,
            kind: CounterKind::Loyalty,
        }],
        x_min: 2,
        ..Default::default()
    };
    for (loyalty, offered) in [(1, false), (2, true)] {
        let (mut game, chandra) = chandra_with_granted_ability(430_001, loyalty, ability.clone());
        game.clear_published_decision();
        game.finish_action_step().unwrap();

        let activate = Action::ActivateAbility {
            player: PlayerId(0),
            permanent: chandra,
            ability_index: 3,
        };
        assert_eq!(
            game.action_space().unwrap().actions.contains(&activate),
            offered,
            "activation offer with {loyalty} loyalty"
        );
    }
}

#[test]
fn minus_x_divided_ability_filters_uncompletable_x_and_separates_division_from_x() {
    use crate::{
        agent::{
            action::{policy_action_count, ActionOverflow, PolicyReadError},
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        state::card::{ActivatedAbilityDefinition, LoyaltyCost},
    };

    // Grant −X: deal X damage divided among at least 1 target creature.
    let ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::Loyalty(LoyaltyCost::MinusX)],
        effects: vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                min: 1,
                max: TargetRequirement::ANY_NUMBER,
                division: Some(Box::new(EffectValue::X)),
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::deal_damage(
                EffectValue::TargetDivision,
                ObjectSelector::Targets,
            )],
        }]
        .into(),
        ..Default::default()
    };
    let (mut game, chandra) = chandra_with_granted_ability(430_001, 5, ability);
    let b1 = game
        .create_token("token.beast_4_4_g_trample", PlayerId(1))
        .unwrap();
    let b2 = game
        .create_token("token.beast_4_4_g_trample", PlayerId(1))
        .unwrap();
    let b3 = game
        .create_token("token.beast_4_4_g_trample", PlayerId(1))
        .unwrap();
    game.clear_published_decision();
    game.finish_action_step().unwrap();

    // Priority must offer ability 3 even though x_min = 0 has no legal target budget.
    let activate = Action::ActivateAbility {
        player: PlayerId(0),
        permanent: chandra,
        ability_index: 3,
    };
    assert!(
        game.action_space().unwrap().actions.contains(&activate),
        "−X ability with min=1 and division=X must be offered at priority"
    );

    // Activate: X = 0 must be omitted; only 1..=5 are offered.
    step_action(&mut game, &activate);
    let x_obs = Observation::for_player(&game, PlayerId(0));
    let x_modes: Vec<usize> = x_obs
        .action_space
        .actions
        .iter()
        .map(|a| a.mode_index.unwrap())
        .collect();
    assert_eq!(x_modes, vec![1, 2, 3, 4, 5], "X = 0 must be filtered out");
    assert!(x_obs
        .action_space
        .actions
        .iter()
        .all(|a| a.announces_x && a.division_amount.is_none()));
    assert!(game
        .execute_action(&Action::ChooseMode {
            player: PlayerId(0),
            mode: 0,
        })
        .is_err());

    assert!(matches!(
        policy_action_count(x_modes.len(), 4, ActionOverflow::Error),
        Err(PolicyReadError::Capacity {
            count: 5,
            capacity: 4
        })
    ));

    // Announce X = 5 and target all three Beasts -> enters DivideAmount (remaining = 5).
    step_action(
        &mut game,
        &Action::ChooseMode {
            player: PlayerId(0),
            mode: 5,
        },
    );
    for target in [b1, b2, b3] {
        step_action(
            &mut game,
            &Action::ChooseTarget {
                player: PlayerId(0),
                target: Target::Permanent(target),
            },
        );
    }

    // First division decision: remaining = 5 across 3 targets -> offers 1..=3.
    let div1 = Observation::for_player(&game, PlayerId(0));
    assert_eq!(div1.action_space.action_space_type, ActionSpaceKind::Modal);
    let ann1 = div1.continuation.iter().find(|f| f.kind == 4).unwrap();
    assert_eq!(ann1.x, 5, "DivideAmount preserves real announced X");
    assert_eq!(ann1.division_remaining, 5);
    assert_eq!(div1.action_space.actions.len(), 3);
    let recipient = crate::policy_input::tests::check_division(&game, 5, 5);
    for (idx, offer) in div1.action_space.actions.iter().enumerate() {
        let amt = (idx + 1) as i32;
        assert!(
            !offer.announces_x,
            "division action must not alias announces_x"
        );
        assert_eq!(offer.division_amount, Some(amt));
    }

    // Assign 2 to b1 -> second division decision has remaining = 3 while frame.x stays 5!
    step_action(
        &mut game,
        &Action::ChooseMode {
            player: PlayerId(0),
            mode: 2,
        },
    );
    let div2 = Observation::for_player(&game, PlayerId(0));
    let ann2 = div2.continuation.iter().find(|f| f.kind == 4).unwrap();
    assert_eq!(ann2.x, 5, "frame.x stays 5 after remaining drops to 3");
    assert_eq!(ann2.division_remaining, 3);
    assert_eq!(ann2.targets[0].division, 2);
    assert_ne!(
        recipient,
        crate::policy_input::tests::check_division(&game, 5, 3)
    );

    // Assign 1 to b2 -> b3 automatically receives 2; resolve stack.
    step_action(
        &mut game,
        &Action::ChooseMode {
            player: PlayerId(0),
            mode: 1,
        },
    );
    resolve_stack(&mut game);
    assert_eq!(game.state.permanents[b1].as_ref().unwrap().damage, 2);
    assert_eq!(game.state.permanents[b2].as_ref().unwrap().damage, 1);
    assert_eq!(game.state.permanents[b3].as_ref().unwrap().damage, 2);
}

#[test]
fn fixed_deal_damage_in_divided_clause_does_not_redeal_divided_shares() {
    use crate::{
        agent::action::Action,
        state::card::{ActivatedAbilityDefinition, LoyaltyCost},
    };

    // Clause divides 4 among up to 2 targets, then ALSO deals 1 fixed damage to those targets.
    let ability = ActivatedAbilityDefinition {
        costs: vec![PaymentCost::Loyalty(LoyaltyCost::Fixed(-2))],
        effects: vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                division: Some(Box::new(EffectValue::Fixed(4))),
                ..TargetRequirement::up_to(2, TargetSpec::creature())
            }),
            effects: vec![
                Effect::deal_damage(EffectValue::TargetDivision, ObjectSelector::Targets),
                Effect::deal_damage(1, ObjectSelector::Targets),
            ],
        }]
        .into(),
        ..Default::default()
    };
    let (mut game, chandra) = chandra_with_granted_ability(430_002, 6, ability);
    let b1 = game
        .create_token("token.beast_4_4_g_trample", PlayerId(1))
        .unwrap();
    let b2 = game
        .create_token("token.beast_4_4_g_trample", PlayerId(1))
        .unwrap();
    // Give both Beasts +0/+3 so they survive 4+ damage and exact damage can be asserted.
    for id in [b1, b2] {
        let affected = game.affected_permanent(id).unwrap();
        game.apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::pump(0, 3),
            EffectDuration::EndOfTurn,
        );
    }
    game.clear_published_decision();
    game.finish_action_step().unwrap();

    step_action(
        &mut game,
        &Action::ActivateAbility {
            player: PlayerId(0),
            permanent: chandra,
            ability_index: 3,
        },
    );
    for target in [b1, b2] {
        step_action(
            &mut game,
            &Action::ChooseTarget {
                player: PlayerId(0),
                target: Target::Permanent(target),
            },
        );
    }
    // Assign 3 to b1 (auto-assigns 1 to b2).
    step_action(
        &mut game,
        &Action::ChooseMode {
            player: PlayerId(0),
            mode: 3,
        },
    );
    resolve_stack(&mut game);
    assert_eq!(
        game.state.permanents[b1].as_ref().unwrap().damage,
        4,
        "b1 takes divided 3 + fixed 1 = 4, not 3 + 3"
    );
    assert_eq!(
        game.state.permanents[b2].as_ref().unwrap().damage,
        2,
        "b2 takes divided 1 + fixed 1 = 2"
    );
}

#[test]
fn nth_cast_predicate_with_source_counts_departed_casts() {
    use crate::{
        flow::{event::GameEvent, turn::RecordedCast},
        state::{
            ability::{AbilitySet, Actor, SpellTargetFilter, TriggerCondition},
            card::SpellProfile,
        },
    };

    let (mut game, bolt, first, Target::Permanent(source), _) = fixture() else {
        unreachable!("fixture supplies a creature");
    };
    let caster = PlayerId(1);
    let source = game.permanent_object(source).unwrap();
    let second = game
        .state
        .latest_objects()
        .find(|(id, object)| *id != first && object.owner == caster && object.name == "Gray Ogre")
        .unwrap()
        .0;
    game.move_object(first, ZoneType::Graveyard);
    let (second, _) = game
        .announce_spell_on_stack(caster, second, Default::default())
        .unwrap();
    game.state.turn.casts_mut().this_turn[caster.0] = [first, bolt, second]
        .into_iter()
        .zip(0..)
        .map(|(object, ordinal)| RecordedCast {
            object,
            profile: SpellProfile::Front,
            outside_hand: false,
            ordinal,
        })
        .collect();
    let condition = TriggerCondition::Casts {
        owner: Default::default(),
        who: Actor::AnyPlayer,
        predicate: CardPredicate::namesake(),
        nth: Some(2),
        min_nth: None,
        targets: SpellTargetFilter::Any,
        cast_from: None,
        cast_outside_hand: false,
        card_only: false,
        not_owned_by_caster: false,
        modal: false,
    };
    let event = GameEvent::SpellCast {
        object_id: second,
        targets: vec![],
        caster,
        spend_before: 0,
        spend_after: 0,
    };
    let owner = super::TriggerOwner {
        object: source,
        controller: PlayerId(0),
        present: true,
        set: Some(AbilitySet::Printed(game.state[source].definition_id)),
        entry_filter: Default::default(),
        remembered: &[],
    };
    assert!(game.trigger_condition_fires(&condition, owner, &event));
}

/// A ready Gray Ogre for player 0 in their main phase, with `ability`
/// granted to it as its only activated ability.
fn ogre_with_granted_ability(
    ability: crate::state::card::ActivatedAbilityDefinition,
) -> (Game, PermanentId) {
    let mut game = main_phase_game(
        &[("Gray Ogre", 8), ("Hill Giant", 4), ("Mountain", 28)],
        296_2026,
    );
    let ogre = game
        .scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
        .unwrap();
    grant_activated(&mut game, ogre, ability);
    game.scenario_refresh_priority().unwrap();
    (game, ogre)
}

/// "Tap target creature", or "tap another target creature" when `another`.
fn tap_target_creature(another: bool) -> crate::state::card::ActivatedAbilityDefinition {
    crate::state::card::ActivatedAbilityDefinition {
        effects: vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                another,
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::tap(ObjectSelector::Targets)],
        }]
        .into(),
        ..Default::default()
    }
}

fn is_tapped(game: &Game, id: PermanentId) -> bool {
    game.state.permanents[id].as_ref().unwrap().tapped
}

/// CR 115 / 602.2b / 608.2b: an activated ability may target its own source
/// unless its clause says "another"; then the source is never a candidate.
#[test]
fn activated_ability_source_targeting_honors_another_flag_for_availability_offers_and_resolution() {
    use crate::agent::action::Action;

    let player = PlayerId(0);
    let choose = |target: PermanentId| Action::ChooseTarget {
        player,
        target: Target::Permanent(target),
    };

    let (mut game, ogre) = ogre_with_granted_ability(tap_target_creature(false));
    let activate = Action::ActivateAbility {
        player,
        permanent: ogre,
        ability_index: 0,
    };
    step_action(&mut game, &activate);
    assert_eq!(game.action_space().unwrap().actions, [choose(ogre)]);
    step_action(&mut game, &choose(ogre));
    resolve_stack(&mut game);
    assert!(is_tapped(&game, ogre), "the ability tapped its own source");

    let (mut game, ogre) = ogre_with_granted_ability(tap_target_creature(true));
    let activate = Action::ActivateAbility {
        player,
        permanent: ogre,
        ability_index: 0,
    };
    assert!(
        !game.action_space().unwrap().actions.contains(&activate),
        "with only its source to target, an \"another target\" ability is not offered"
    );
    let goblin = game.create_token("token.goblin_1_1_r", player).unwrap();
    game.scenario_refresh_priority().unwrap();
    step_action(&mut game, &activate);
    assert_eq!(game.action_space().unwrap().actions, [choose(goblin)]);
    let mut rejected = game.clone();
    assert!(rejected.execute_action(&choose(ogre)).is_err());
    step_action(&mut game, &choose(goblin));
    resolve_stack(&mut game);
    assert!(is_tapped(&game, goblin));
    assert!(!is_tapped(&game, ogre));
}

/// CR 115.7: changing an activated ability's target admits its source only
/// when the clause does not say "another".
#[test]
fn activated_ability_source_targeting_honors_another_flag_on_retarget() {
    use crate::agent::action::Action;

    let player = PlayerId(0);
    for another in [false, true] {
        let (mut game, ogre) = ogre_with_granted_ability(tap_target_creature(another));
        let goblin = game.create_token("token.goblin_1_1_r", player).unwrap();
        let dwarf = game.create_token("token.dwarf_2_2_r", player).unwrap();
        game.scenario_refresh_priority().unwrap();
        step_action(
            &mut game,
            &Action::ActivateAbility {
                player,
                permanent: ogre,
                ability_index: 0,
            },
        );
        step_action(
            &mut game,
            &Action::ChooseTarget {
                player,
                target: Target::Permanent(goblin),
            },
        );
        let stack = game.state.stack_objects.last().unwrap().as_target();
        let (offered, _) = game.retarget_offer(&Retargeted::Stack(stack), &[], true);
        let expected = if another {
            vec![Target::Permanent(dwarf)]
        } else {
            vec![Target::Permanent(ogre), Target::Permanent(dwarf)]
        };
        assert_eq!(offered, expected, "another: {another}");
    }
}

/// An ability that functions from the graveyard may target its own card
/// there unless the clause says "another".
#[test]
fn activated_ability_source_targeting_honors_another_flag_in_graveyard() {
    use crate::{
        agent::action::Action,
        state::card::{ActivatedAbilityDefinition, ActivationZone},
    };

    let player = PlayerId(0);
    let spec = TargetSpec::graveyard_card_you_own(CardPredicate::creature());
    let ability = |another: bool| ActivatedAbilityDefinition {
        zone: ActivationZone::Graveyard,
        effects: vec![Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                another,
                ..TargetRequirement::one(spec.clone())
            }),
            effects: vec![Effect::put_onto_battlefield(
                ObjectSelector::target(spec.clone()),
                false,
            )],
        }]
        .into(),
        ..Default::default()
    };
    let bury = |game: &mut Game, name: &str| {
        let id = game.scenario_force_battlefield(player, name, true).unwrap();
        game.move_object(game.permanent_object(id).unwrap(), ZoneType::Graveyard)
    };
    for another in [false, true] {
        let (mut game, _) = ogre_with_granted_ability(tap_target_creature(false));
        let source = bury(&mut game, "Gray Ogre");
        game.state[source].activated_abilities = vec![ability(another)];
        game.scenario_refresh_priority().unwrap();
        let activate = Action::ActivateCardAbility {
            player,
            object: source,
            ability_index: 0,
        };
        let choose = |object: ObjectId| Action::ChooseTarget {
            player,
            target: Target::GraveyardCard(object),
        };
        assert_eq!(
            game.action_space().unwrap().actions.contains(&activate),
            !another,
            "alone in the graveyard, another: {another}"
        );
        let giant = bury(&mut game, "Hill Giant");
        game.scenario_refresh_priority().unwrap();
        step_action(&mut game, &activate);
        let expected = if another {
            vec![choose(giant)]
        } else {
            vec![choose(source), choose(giant)]
        };
        assert_eq!(
            game.action_space().unwrap().actions,
            expected,
            "another: {another}"
        );
        if !another {
            step_action(&mut game, &choose(source));
            resolve_stack(&mut game);
            assert_eq!(game.state.zones.zone_of(source), None);
            assert_eq!(game.state.zones.zone_of(giant), Some(ZoneType::Graveyard));
        }
    }
}

#[test]
fn conspire_replays_ninth_grant_during_bargain() {
    use crate::agent::decision_surface::PublicCommitment;

    let (mut env, caster) = replayable_announcement(&[
        ("Archon's Glory", 26),
        ("Raiding Schemes", 9),
        ("Savannah Lions", 2),
        ("Plains", 3),
    ]);
    let mut board = vec![ready_permanent(caster, "Raiding Schemes"); 9];
    board.extend(vec![ready_permanent(caster, "Savannah Lions"); 2]);
    board.push(ready_permanent(caster, "Plains"));
    env.edit_game_state(board).unwrap();
    execute_offer(&mut env, |offer| {
        offer.public_commitment
            == Some(PublicCommitment::Cast {
                card: "Archon's Glory".into(),
            })
    });
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PayCost);
    for _ in 0..8 {
        execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Decline);
    }
    let mut prompt = env.fork().unwrap();
    let game = prompt.fixture_game_mut();
    crate::policy_input::tests::check_grant_source(game, "Raiding Schemes");
    let instruction = game.decision_context(PlayerId(caster)).unwrap().instruction;
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PayCost);
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::ChooseTarget);
    let mut restored = cold_restore(&env);
    let mut branch = restored.fork().unwrap();
    let game = branch.fixture_game_mut();
    crate::policy_input::tests::check_grant_source(game, "Raiding Schemes");
    let (object, _) = game.pending_spell_cast().unwrap();
    let spell = game.spell_on_stack(object).unwrap();
    assert!(
        spell
            .announced_costs
            .paid_count(AdditionalCostKind::Bargain)
            > 0
    );
    assert!(!spell.announced_costs.was_kicked());
    assert_eq!(spell.announced_costs.conspire_grants().count(), 1);
    let lki = game.snapshot_spell_lki(spell);
    assert!(lki.announced_costs.paid_count(AdditionalCostKind::Bargain) > 0);
    assert!(lki.announced_costs.grants().next().is_none());
    let pending = game.decision_context(PlayerId(caster)).unwrap().pending;
    let frame = env.semantic_decision_frame().unwrap();
    let paid: Vec<_> = frame
        .offers
        .iter()
        .filter(|offer| offer.label.contains("loses paid conspire"))
        .collect();
    assert_eq!(paid.len(), 1);
    let source = paid[0]
        .label
        .strip_prefix("Sacrifice ")
        .unwrap()
        .split(" (")
        .next()
        .unwrap();
    assert!(source.starts_with("Raiding Schemes #"));
    assert!(instruction.contains(source));
    assert!(
        pending.iter().any(|line| line.contains(source)),
        "{pending:?}"
    );
    for line in [&mut env, &mut restored] {
        execute_offer(line, |offer| offer.label == paid[0].label);
    }
    assert_eq!(
        env.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
}

#[test]
fn casualty_replays_ninth_grant_and_requires_the_announced_static() {
    use crate::agent::decision_surface::PublicCommitment;
    use crate::state::stack_object::{AnnouncedCost, StackObject};

    const SOURCE: &str = "Silverquill, the Disputant";
    const SAKASHIMA: &str = "Sakashima of a Thousand Faces";
    let (mut env, caster) = replayable_announcement(&[
        ("Lightning Bolt", 25),
        (SAKASHIMA, 1),
        (SOURCE, 9),
        ("Gray Ogre", 2),
        ("Mountain", 3),
    ]);
    // Sakashima keeps all nine legendary grantors on the battlefield.
    let mut board = vec![ready_permanent(caster, SAKASHIMA)];
    board.extend(vec![ready_permanent(caster, SOURCE); 9]);
    board.push(ready_permanent(caster, "Gray Ogre"));
    board.push(ready_permanent(caster, "Mountain"));
    env.edit_game_state(board).unwrap();
    execute_offer(&mut env, |offer| {
        offer.public_commitment
            == Some(PublicCommitment::Cast {
                card: "Lightning Bolt".into(),
            })
    });
    for _ in 0..8 {
        execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Decline);
    }
    let mut prompt = env.fork().unwrap();
    let game = prompt.fixture_game_mut();
    crate::policy_input::tests::check_grant_source(game, SOURCE);
    let instruction = game.decision_context(PlayerId(caster)).unwrap().instruction;
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PayCost);
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::ChooseTarget);
    let frame = env.semantic_decision_frame().unwrap();
    let warning = frame
        .offers
        .iter()
        .find(|offer| offer.label.contains("loses paid casualty"))
        .unwrap();
    let source = warning
        .label
        .strip_prefix("Sacrifice ")
        .unwrap()
        .split(" (")
        .next()
        .unwrap();
    assert!(source.starts_with(&format!("{SOURCE} #")));
    assert!(instruction.contains(source));

    let mut restored = cold_restore(&env);
    let game = restored.fixture_game_mut();
    crate::policy_input::tests::check_grant_source(game, SOURCE);
    let (object, _) = game.pending_spell_cast().unwrap();
    let mut grant = game
        .spell_on_stack(object)
        .unwrap()
        .announced_costs
        .casualty_grants()
        .next()
        .unwrap();
    assert_eq!(
        game.paid_casualty_grants(object, PlayerId(caster)),
        [grant.key]
    );

    execute_offer(&mut env, |offer| offer.label == warning.label);
    let paid = env.fixture_game_mut();
    assert!(matches!(
        paid.state.stack_objects.as_slice(),
        [StackObject::Spell(_)]
    ));
    assert!(paid
        .paid_casualty_grants(object, PlayerId(caster))
        .is_empty());

    // Both costs can name the same source. The payment warns about both losses.
    game.announced_spell_mut(object)
        .unwrap()
        .announced_costs
        .record(AnnouncedCost::Conspire(grant));
    assert!(game.action_space().unwrap().actions.iter().any(|action| {
        game.action_description(action)
            .is_some_and(|text| text.contains("loses paid casualty and conspire"))
    }));

    // The same object can have another static at a different slot.
    grant.key =
        crate::state::ability::GrantKey::new(grant.key.grantor(), grant.key.timestamp, Some(1));
    let spell = game.announced_spell_mut(object).unwrap();
    spell.announced_costs = Default::default();
    spell.announced_costs.record(AnnouncedCost::Casualty(grant));
    assert!(game
        .paid_casualty_grants(object, PlayerId(caster))
        .is_empty());
}

#[test]
fn scoped_mode_history_follows_the_grant_and_slot_until_its_expiry() {
    use crate::state::{
        ability::{AbilitySet, AbilitySlot, GrantKey},
        game_object::Timestamp,
    };

    let (mut game, _, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let source = game.permanent_object(ogre).unwrap();
    let player = PlayerId(0);
    let first = GrantKey::new(None, Timestamp(9), Some(0));
    let second = GrantKey::new(None, Timestamp(9), Some(1));
    let reacquired = GrantKey::new(None, Timestamp(10), Some(0));
    let choose = |game: &mut Game, grant, slot, this_turn: bool, excluded: &[usize], mode| {
        let mut pending =
            PendingTrigger::new(TriggerId(1), player, AbilitySource::exact(source), slot);
        pending.acquired = Some(grant);
        pending.inline = Some(std::sync::Arc::new(InlineTrigger::new(
            TriggerCarrier::Condition(TriggerCondition::YouCastThis),
            Program::from(Modes {
                modes: vec![vec![Effect::scry(1)]; 10],
                min: 1,
                up_to: None,
                unchosen: !this_turn,
                unchosen_this_turn: this_turn,
                allow_repeat: false,
                when_kicked: None,
                costs: Vec::new(),
                escalate: None,
                pawprint_budget: None,
                pawprints: Vec::new(),
            }),
        )));
        game.state.pending_triggers.push(pending);
        let offered = game.flush_triggers().unwrap();
        for index in 0..10 {
            assert_eq!(
                offered.actions.contains(&Action::ChooseMode {
                    player,
                    mode: index
                }),
                !excluded.contains(&index)
            );
        }
        game.choose_trigger_mode(player, mode).unwrap();
        assert!(game.flush_triggers().is_none());
    };
    let fresh = game.state.permanents[ogre].clone();
    choose(&mut game, second, 0, true, &[], 9);
    game.state.clear_permanent_turn_history(ogre);
    assert_eq!(game.state.permanents[ogre], fresh);

    choose(&mut game, first, 0, false, &[], 9);
    choose(&mut game, second, 0, true, &[], 9);
    choose(&mut game, first, 1, false, &[], 9);
    choose(&mut game, first, 0, false, &[9], 0);
    choose(&mut game, reacquired, 0, false, &[], 0);

    let permanent = game.state.permanents[ogre].as_ref().unwrap();
    assert_eq!(permanent.chosen_mode_indices().collect::<Vec<_>>(), [0, 9]);
    let json = serde_json::to_value(permanent).unwrap();
    assert_eq!(
        json["chosen_modes_this_turn"],
        serde_json::json!([[AbilitySet::Acquired(second), AbilitySlot::Triggered(0), 9]])
    );
    game.state.clear_permanent_turn_history(ogre);
    choose(&mut game, second, 0, true, &[], 0);
    choose(&mut game, first, 0, false, &[0, 9], 1);
}

#[test]
fn triggering_player_chooses_and_binds_counts_through_retarget_and_resolution() {
    use crate::state::ability::{CompareOp, Condition, TargetChooser};
    let controller = PlayerId(0);
    let chooser = PlayerId(1);
    let creatures =
        |who| Box::new(ObjectSelector::each_controlled_by(who, CardPredicate::creature()).count());
    // Ge admits both seats so the controller can actually change the target.
    for op in [CompareOp::Gt, CompareOp::Ge] {
        let (mut game, source, _, _, _) = fixture();
        let mut pending = trigger(
            source,
            vec![Effect::TargetClause {
                requirement: Box::new(TargetRequirement {
                    chooser: TargetChooser::TriggeringPlayer,
                    condition: Some(Box::new(Condition::Compare {
                        left: creatures(BoundController::TargetPlayer),
                        op,
                        right: creatures(BoundController::TriggeringPlayer),
                    })),
                    ..TargetRequirement::one(TargetSpec::player())
                }),
                effects: vec![Effect::gain_life(7)],
            }],
            0,
        );
        pending.player = Some(chooser);
        game.state.pending_triggers.push(pending);
        let space = game.flush_triggers().unwrap();
        assert_eq!(space.player, Some(chooser));
        assert_eq!(space.actions.len(), if op == CompareOp::Gt { 1 } else { 2 });
        let original = Target::Player(controller);
        assert!(game
            .trigger_target_action(controller, Some(original))
            .is_err());
        game.trigger_target_action(chooser, Some(original)).unwrap();
        assert!(game.flush_triggers().is_none());
        let object = Retargeted::Stack(game.state.stack_objects.last().unwrap().as_target());
        if op == CompareOp::Ge {
            let changed = Target::Player(chooser);
            assert_eq!(game.retarget_offer(&object, &[], true).0, [changed]);
            let answers = game
                .advance_retarget(&object, &[], Some(changed), true)
                .unwrap();
            assert!(game
                .finish_retarget(controller, object, answers, true)
                .is_none());
            assert_eq!(
                game.state.stack_objects.last().unwrap().targets(),
                [changed]
            );
        } else {
            assert!(game.retarget_offer(&object, &[], true).0.is_empty());
            game.scenario_force_battlefield(chooser, "Gray Ogre", true)
                .unwrap();
        }
        game.resolve_top_of_stack().unwrap();
        assert_eq!(
            game.state.players[0].life,
            if op == CompareOp::Gt { 20 } else { 27 }
        );
    }
}

#[test]
fn oath_of_druids_replays_upkeep_players_target_and_reveal() {
    use crate::agent::continuation::kind;
    let oath = "Oath of Druids";
    let (mut env, controller) =
        replayable_announcement(&[(oath, 8), ("Crystal Barricade", 16), ("Forest", 16)]);
    let active = 1 - controller;
    env.edit_game_state([
        ready_permanent(controller, oath),
        ready_permanent(controller, "Crystal Barricade"),
    ])
    .unwrap();
    for _ in 0..32 {
        if env
            .decision_observation()
            .unwrap()
            .action_space
            .action_space_type
            == ActionSpaceKind::ChooseTarget
        {
            break;
        }
        execute_offer(&mut env, |offer| {
            matches!(
                offer.verb,
                DecisionVerb::PassPriority | DecisionVerb::Decline
            )
        });
    }
    for (verb, choices) in [
        (DecisionVerb::ChooseTarget, 1),
        (DecisionVerb::ChooseMode, 2),
    ] {
        let frame = env.semantic_decision_frame().unwrap();
        assert_eq!(frame.actor as usize, active);
        assert_eq!(frame.offers.len(), choices);
        assert!(frame.offers.iter().all(|offer| offer.verb == verb));
        let obs = env.decision_observation().unwrap();
        if verb == DecisionVerb::ChooseTarget {
            let placing = obs
                .continuation
                .iter()
                .find(|f| f.kind == kind::PLACING_TRIGGER)
                .unwrap();
            assert_eq!(placing.controller, controller);
        } else {
            assert_eq!(obs.action_space.actions[0].mode_index, Some(0));
        }
        let waiting = env.observation_for_player(controller).unwrap();
        assert!(waiting.action_space.actions.is_empty());
        assert!(waiting
            .continuation
            .iter()
            .all(|frame| matches!(frame.kind, kind::TRIGGERED_ABILITY | kind::OPENING)));
        let mut restored = cold_restore(&env);
        let mut fork = env.fork().unwrap();
        crate::policy_input::tests::check_oath_decision(
            env.game.as_ref().unwrap(),
            PlayerId(active),
            choices,
        );
        let command = offer_command(&frame, &frame.offers[0]);
        for branch in [&mut env, &mut restored, &mut fork] {
            branch.execute_semantic_command(&command).unwrap();
        }
        assert_eq!(
            env.state_digest().unwrap(),
            restored.state_digest().unwrap()
        );
        assert_eq!(env.state_digest().unwrap(), fork.state_digest().unwrap());
        if verb == DecisionVerb::ChooseTarget {
            for _ in 0..2 {
                execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PassPriority);
            }
        }
    }
}

fn splice_hand(game: &mut Game) -> [ObjectId; 2] {
    let player = PlayerId(1);
    game.scenario_clear_hand(player);
    for _ in 0..2 {
        game.scenario_force_card_in_hand(player, "Lightning Bolt")
            .unwrap();
    }
    game.state
        .zones
        .zone_objects(ZoneType::Hand, player)
        .to_vec()
        .try_into()
        .unwrap()
}

#[test]
fn splice_copy_keeps_each_clause_and_retargets_without_revealing_again() {
    use crate::flow::decision::Decision;
    use crate::state::{
        ability::GrantKey,
        game_object::Timestamp,
        stack_object::{AnnouncedCost, CostGrant, StackObject},
    };

    // Inject the announcement independently of splice eligibility. Bolt's
    // inferred target must be independent for every appended text.
    let (mut game, bolt, ogre, creature, _) = fixture();
    let card = game.state[bolt].definition_id;
    let revealed = splice_hand(&mut game);
    let source = game.announced_spell_mut(ogre).unwrap();
    source
        .announced_costs
        .record(AnnouncedCost::Conspire(CostGrant {
            source: ogre,
            key: GrantKey::new(None, Timestamp(1), Some(0)),
        }));
    let bolt = &crate::cards::content_pack::default_content_pack()
        .definition(card)
        .unwrap()
        .printed;
    for object in revealed {
        source.bound.splice(card, bolt, None).unwrap();
        source.announced_costs.record(AnnouncedCost::Splice {
            card,
            revealed: Some(object),
        });
    }
    let a = Target::Player(PlayerId(0));
    let b = Target::Player(PlayerId(1));
    source.answers = TargetAnswers {
        chosen: vec![a, a],
        clauses: (0..2).map(|i| source.bound.clause_id(i).unwrap()).collect(),
        layout: managym_state::bound_program::ClauseLayout::new(source.bound.segments()),
        divisions: vec![],
    };
    let Some(Decision::Retarget { object, .. }) =
        game.choose_copy_targets(Target::StackSpell(ogre), PlayerId(0), &[], None)
    else {
        panic!("copy needs its first target")
    };
    let chosen = game.advance_retarget(&object, &[], Some(b), true).unwrap();
    let Some(Decision::Retarget { object, chosen, .. }) =
        game.finish_retarget(PlayerId(0), object, chosen, true)
    else {
        panic!("copy needs its second target")
    };
    let chosen = game
        .advance_retarget(&object, &chosen, Some(creature), true)
        .unwrap();
    assert!(game
        .finish_retarget(PlayerId(0), object, chosen, true)
        .is_none());
    let StackObject::Spell(copy) = game.state.stack_objects.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(
        copy.announced_costs.spliced().collect::<Vec<_>>(),
        [(card, None), (card, None)]
    );
    assert_eq!(copy.announced_costs.grants().count(), 0);
    assert_eq!(copy.answers.chosen, [b, creature]);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(&game, viewer);
        let spells: Vec<_> = view
            .stack_objects
            .iter()
            .filter(|s| !s.spliced_cards.is_empty())
            .collect();
        assert_eq!(spells.len(), 2);
        for spell in spells {
            assert_eq!(spell.spliced_cards, ["Lightning Bolt"; 2]);
            assert!(spell.description.is_none());
        }
    }
    assert_eq!(
        game.announced_spell(ogre)
            .unwrap()
            .announced_costs
            .grants()
            .count(),
        1
    );

    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[1].life, 17);
    assert_eq!(game.state.players[0].life, 20);
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[0].life, 14);
}

#[test]
fn splice_copy_resolves_legal_main_clause_after_appended_target_gains_hexproof() {
    use crate::state::stack_object::AnnouncedCost;
    let (mut game, bolt, _, Target::Permanent(creature), _) = fixture() else {
        unreachable!()
    };
    game.resolve_top_of_stack().unwrap(); // Leave Lightning Bolt on top.
    let card = game.state[bolt].definition_id;
    let [revealed, _] = splice_hand(&mut game);
    let spell = game.announced_spell_mut(bolt).unwrap();
    spell.announced_costs.record(AnnouncedCost::Splice {
        card,
        revealed: Some(revealed),
    });
    spell
        .bound
        .splice(
            card,
            &crate::cards::content_pack::default_content_pack()
                .definition(card)
                .unwrap()
                .printed,
            None,
        )
        .unwrap();
    spell.answers = TargetAnswers {
        chosen: vec![Target::Player(PlayerId(0)), Target::Permanent(creature)],
        clauses: (0..2).map(|i| spell.bound.clause_id(i).unwrap()).collect(),
        layout: managym_state::bound_program::ClauseLayout::new(spell.bound.segments()),
        divisions: vec![],
    };
    grant_hexproof(&mut game, creature);
    game.resolve_top_of_stack().unwrap();
    assert_eq!(game.state.players[0].life, 17);
    assert_eq!(game.state.permanents[creature].as_ref().unwrap().damage, 0);
}

#[test]
fn splice_picks_stay_private_until_finish_and_charge_each_physical_card() {
    use crate::state::{
        card::StaticAbility,
        mana::{Mana, ManaCost},
    };

    let (mut game, _, _, target, _) = fixture();
    let player = PlayerId(1);
    let [first, second] = splice_hand(&mut game);
    for card in [first, second] {
        game.state[card].statics.push(StaticAbility::Splice {
            onto: Box::default(),
            cost: Box::new(PaymentCost::Mana(ManaCost::parse("R"))),
        });
    }
    game.scenario_force_card_in_hand(player, "Lightning Bolt")
        .unwrap();
    let main = game
        .state
        .zones
        .zone_objects(ZoneType::Hand, player)
        .iter()
        .copied()
        .find(|id| ![first, second].contains(id))
        .unwrap();

    let mut limited = game.clone();
    limited
        .state
        .mana_pool_mut(player)
        .add(&Mana::parse("RR"), None);
    limited
        .begin_cast(player, main, Default::default())
        .unwrap();
    limited
        .execute_action(&Action::SelectCard {
            player,
            object: first,
        })
        .unwrap();
    assert!(limited.pending_public_objects().contains(&first));
    assert!(!limited.pending_public_objects().contains(&second));

    game.state
        .mana_pool_mut(player)
        .add(&Mana::parse("RRR"), None);
    game.begin_cast(player, main, Default::default()).unwrap();
    let pick = |object| Action::SelectCard { player, object };
    game.execute_action(&pick(second)).unwrap();
    assert!(!game.pending_public_objects().contains(&second));
    let offers = game.pending_choice_action_space().unwrap();
    assert_eq!(
        offers.actions,
        vec![pick(first), Action::Decline { player }]
    );
    let mut stopped = game.clone();
    stopped.execute_action(&Action::Decline { player }).unwrap();
    assert!(stopped.pending_public_objects().contains(&second));
    assert!(!stopped.pending_public_objects().contains(&first));

    game.execute_action(&pick(first)).unwrap();
    let (spell, cast) = game.pending_spell_cast().unwrap();
    assert_eq!(
        game.unpriced_spell_cost(player, spell, cast).unwrap().cost,
        ManaCost::parse("RRR").cost
    );
    let announced = &game.spell_on_stack(spell).unwrap().announced_costs;
    assert_eq!(
        announced
            .spliced()
            .filter_map(|(_, id)| id)
            .collect::<Vec<_>>(),
        [second, first]
    );
    assert_eq!(
        game.state.knowledge.known_hand[player.0][&game.state[first].definition_id],
        2
    );
    for card in [first, second] {
        assert!(game.pending_public_objects().contains(&card));
        assert_eq!(game.state.zones.zone_of(card), Some(ZoneType::Hand));
    }
    for _ in 0..3 {
        game.announcement_target_action(player, Some(target))
            .unwrap();
    }
    assert_eq!(game.state.players[player.0].mana_pool, Mana::default());
}

#[test]
fn graveyard_arrival_matches_only_the_exact_source() {
    use crate::state::predicate::SourceRelation;
    let (mut game, _, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let library = game
        .state
        .latest_objects()
        .find(|(id, o)| {
            o.name == "Gray Ogre" && game.state.zones.zone_of(*id) == Some(ZoneType::Library)
        })
        .unwrap()
        .0;
    let owner = game.state[library].owner;
    let milled = game.move_object(library, ZoneType::Graveyard);
    let dead = game.move_object(game.permanent_object(ogre).unwrap(), ZoneType::Graveyard);
    for (relation, expected) in [
        (SourceRelation::This, [true, true, false]),
        (SourceRelation::Other, [false, false, true]),
    ] {
        let predicate = CardPredicate::default().with_source(relation);
        let matches = |source, candidate| {
            game.object_matches_predicate(candidate, &predicate, Asker::Source(source))
        };
        assert_eq!(
            [
                matches(milled, milled),
                matches(dead, dead),
                matches(milled, dead)
            ],
            expected
        );
    }
    game.move_object(milled, ZoneType::Exile);
    assert_eq!(game.object_owner(milled), Some(owner));
}

#[test]
fn colored_spells_distinguishes_cast_triggers_from_permanent_abilities() {
    use crate::state::card::SourceQuality;
    let (mut game, bolt, _, Target::Permanent(ogre), _) = fixture() else {
        unreachable!()
    };
    let quality = SourceQuality::ColoredSpells;
    assert_eq!(
        SourceQuality::from_wire_name("colored spells"),
        Some(quality)
    );
    let controller = PlayerId(1);
    let cast_trigger = game.targeting_source(controller, bolt);
    assert!(cast_trigger.from_ability && cast_trigger.matches(quality));
    assert!(game
        .spell_targeting_source(controller, &game.state[bolt])
        .matches(quality));
    assert!(!game
        .face_targeting_source(controller, &game.state[bolt])
        .matches(quality));
    let permanent = game.permanent_object(ogre).unwrap();
    assert!(!game
        .targeting_source(PlayerId(0), permanent)
        .matches(quality));
    game.move_object(permanent, ZoneType::Graveyard);
    assert!(!game
        .targeting_source(PlayerId(0), permanent)
        .matches(quality));
    let graveyard = game.move_object(bolt, ZoneType::Graveyard);
    assert!(game.targeting_source(controller, bolt).matches(quality));
    assert!(!game
        .targeting_source(controller, graveyard)
        .matches(quality));
}

#[test]
fn additional_count_can_sacrifice_lands_after_tapping_them_for_mana() {
    use crate::state::card::{AdditionalCost, SacrificeCost};

    let (mut game, bolt, ..) = fixture();
    let spell = game.move_object(bolt, ZoneType::Hand);
    let player = game.state[spell].owner;
    game.state[spell].additional_costs = vec![AdditionalCost::AnyNumber(PaymentCost::Sacrifice(
        SacrificeCost {
            count: 1,
            predicate: CardPredicate::land(),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        },
    ))];
    for _ in 0..2 {
        game.scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
    }
    game.begin_cast(player, spell, Default::default()).unwrap();
    assert_eq!(
        game.pending_choice_action_space().unwrap().actions,
        [0, 1, 2].map(|mode| Action::ChooseMode { player, mode })
    );
    assert!(game.announce_additional_count_action(player, 3).is_err());
    game.announce_additional_count_action(player, 2).unwrap();
}

#[test]
fn additional_count_squad_folds_zero_and_rejects_invalid_answers() {
    use crate::state::{card::AdditionalCost, mana::ManaCost};
    for lands in [1, 5] {
        let (mut game, bolt, ..) = fixture();
        let spell = game.move_object(bolt, ZoneType::Hand);
        let player = game.state[spell].owner;
        game.state[spell].additional_costs = vec![AdditionalCost::Squad(PaymentCost::Mana(
            ManaCost::parse("{2}"),
        ))];
        for _ in 0..lands {
            game.scenario_force_battlefield(player, "Mountain", true)
                .unwrap();
        }
        game.begin_cast(player, spell, Default::default()).unwrap();
        let count = if lands == 1 { 0 } else { 2 };
        if count > 0 {
            assert!(game
                .announce_additional_count_action(game.next_player(player), 1)
                .is_err());
            assert!(game.announce_additional_count_action(player, 3).is_err());
            game.announce_additional_count_action(player, count)
                .unwrap();
        }
        let (_, cast) = game.pending_spell_cast().unwrap();
        assert!(cast.count_announced);
        assert_eq!(
            usize::from(cast.announced_costs.paid_count(AdditionalCostKind::Squad)),
            count
        );
        assert_eq!(cast.announced_costs.is_empty(), count == 0);
        assert!(!cast.announced_costs.was_kicked());
    }
}

#[test]
fn spell_x_menu_skips_unreachable_targets_without_stopping_at_zero() {
    use crate::state::mana::ManaCost;
    for exact in [false, true] {
        let (mut game, bolt, ..) = fixture();
        let spell = game.move_object(bolt, ZoneType::Hand);
        let player = game.state[spell].owner;
        game.state[spell].mana_cost = Some(ManaCost::parse("{X}{R}"));
        let mut requirement = TargetRequirement::one(TargetSpec::creature());
        if exact {
            requirement.exact_mana_value = Some(Box::new(EffectValue::X));
        } else {
            requirement.max_mana_value = Some(Box::new(EffectValue::X));
        }
        game.state[spell].spell_effects = vec![Effect::TargetClause {
            requirement: Box::new(requirement),
            effects: vec![Effect::tap(ObjectSelector::target(TargetSpec::creature()))],
        }]
        .into();
        let cast = Default::default();
        for _ in 0..3 {
            game.scenario_force_battlefield(player, "Mountain", true)
                .unwrap();
        }
        assert!(game
            .castable_mana_value(player, spell, &cast, &[])
            .is_none());
        for _ in 0..2 {
            game.scenario_force_battlefield(player, "Mountain", true)
                .unwrap();
        }
        assert!(game
            .castable_mana_value(player, spell, &cast, &[])
            .is_some());
        game.begin_cast(player, spell, cast).unwrap();
        let mut expected = vec![Action::ChooseMode { player, mode: 3 }];
        if !exact {
            expected.push(Action::ChooseMode { player, mode: 4 });
        }
        assert_eq!(
            game.pending_choice_action_space().unwrap().actions,
            expected
        );
        assert!(game.announce_x_action(player, 2).is_err());
        game.announce_x_action(player, 3).unwrap();
    }
}

#[test]
fn additional_count_reduces_price_independently_of_x() {
    use crate::state::{
        card::{AdditionalCost, StaticAbility},
        cost_modification::{CostModification, CostSubject},
        mana::ManaCost,
    };
    for (x, counts) in [(0, vec![0, 1, 2]), (2, vec![1, 2]), (4, vec![2])] {
        let (mut game, bolt, ..) = fixture();
        let player = game.state[bolt].owner;
        game.scenario_clear_hand(player);
        for _ in 0..2 {
            game.scenario_force_card_in_hand(player, "Gray Ogre")
                .unwrap();
        }
        let spell = game.move_object(bolt, ZoneType::Hand);
        game.state[spell].mana_cost = Some(ManaCost::parse("{X}{R}"));
        game.state[spell].additional_costs = vec![AdditionalCost::AnyNumber(
            PaymentCost::ExileFromHand(Default::default()),
        )];
        game.state[spell].statics = vec![StaticAbility::CostModification(
            CostModification::reduce(
                CostSubject::This,
                EffectValue::Fixed(2).times(EffectValue::TimesAdditionalCostPaid(
                    AdditionalCostKind::AnyNumber,
                )),
            )
            .into(),
        )];
        assert!(game
            .castable_mana_value(player, spell, &Default::default(), &[])
            .is_none());
        game.scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
        game.begin_cast(player, spell, Default::default()).unwrap();
        let modes = |ns: Vec<usize>| {
            ns.into_iter()
                .map(|mode| Action::ChooseMode { player, mode })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            game.pending_choice_action_space().unwrap().actions,
            modes((0..=4).collect())
        );
        game.announce_x_action(player, x).unwrap();
        if counts.len() > 1 {
            assert!(!game.announces_x());
            assert_eq!(
                game.pending_choice_action_space().unwrap().actions,
                modes(counts)
            );
            assert!(game.announce_additional_count_action(player, 3).is_err());
            game.announce_additional_count_action(player, x).unwrap();
        }
        let (object, cast) = game.pending_spell_cast().unwrap();
        assert_eq!(usize::from(cast.x), x);
        assert!(cast.count_announced);
        assert_eq!(
            usize::from(
                cast.announced_costs
                    .paid_count(AdditionalCostKind::AnyNumber)
            ),
            x.min(2)
        );
        assert_eq!(
            game.effective_spell_cost(player, object, cast, None)
                .unwrap()
                .mana_value,
            1
        );
    }
}

#[test]
fn ring_bearer_follows_the_exact_appearance_until_control_changes() {
    use crate::state::permanent::Designation::{RingBearer, Suspected};
    let (mut game, _, _, Target::Permanent(id), _) = fixture() else {
        unreachable!()
    };
    let object = game.permanent_object(id).unwrap();
    let predicate: CardPredicate =
        serde_json::from_str(r#"{"designation":"ring_bearer"}"#).unwrap();
    let matches = |game: &Game, object| {
        game.recorded_object_matches_predicate(object, &predicate, Asker::Rules)
    };
    assert!(!matches(&game, object));
    game.state.edit_permanent(id, |p| {
        p.set_designation(Suspected, true);
        p.set_designation(RingBearer, true);
    });
    assert!(matches(&game, object));
    game.commit_control_change(id, PlayerId(1), None, None);
    assert!(!matches(&game, object));
    game.commit_control_change(id, PlayerId(0), None, None);
    assert!(!matches(&game, object));
    assert!(game.state.permanents[id]
        .as_ref()
        .unwrap()
        .has_designation(Suspected));
    game.state
        .edit_permanent(id, |p| p.set_designation(RingBearer, true));
    let buried = game.move_object(object, ZoneType::Graveyard);
    assert!(matches(&game, object));
    assert!(!matches(&game, buried));
}

/// CR 608.2b rechecks "power less than or equal to this creature's power" at
/// resolution against live power, and CR 608.2h reads the source's last known
/// power once it has left the battlefield.
#[test]
fn power_at_most_source_tracks_live_candidate_power_and_source_lki() {
    use crate::state::predicate::SourceRelation;
    let (mut game, _, _, Target::Permanent(source), _) = fixture() else {
        unreachable!()
    };
    let mut ogre = || {
        game.scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap()
    };
    let (small, big) = (ogre(), ogre());
    for (id, power) in [(small, -1), (big, 1)] {
        let affected = game.affected_permanent(id).unwrap();
        game.apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::ModifyPt {
                power,
                toughness: 0,
            },
            EffectDuration::EndOfTurn,
        );
    }
    let predicate = |relation| CardPredicate::default().with_source(relation);
    let source_object = game.permanent_object(source).unwrap();
    let matches = |game: &Game, relation, id| {
        let candidate = game.permanent_object(id).unwrap();
        game.object_matches_predicate(
            candidate,
            &predicate(relation),
            Asker::Source(source_object),
        )
    };
    // Source power 2: 1 and 2 qualify for at-most; only 1 for less-than.
    for (relation, expected) in [
        (SourceRelation::PowerAtMostSource, [true, true, false]),
        (SourceRelation::PowerLessThanSource, [true, false, false]),
    ] {
        assert_eq!(
            [small, source, big].map(|id| matches(&game, relation, id)),
            expected
        );
    }
    // The source leaves; its last known power 2 still bounds the candidates.
    game.move_object(source_object, ZoneType::Graveyard);
    let relation = SourceRelation::PowerAtMostSource;
    assert_eq!(
        [small, big].map(|id| matches(&game, relation, id)),
        [true, false]
    );
}

#[test]
fn casualty_x_menu_matches_scan_at_power_and_announcement_limits() {
    use crate::flow::{game::CastChoices, play::XAnnouncements};
    use crate::state::{
        card::{AdditionalCost, SacrificeCost},
        permanent::CounterKind,
    };

    let (mut game, bolt, ..) = fixture();
    let spell = game.move_object(bolt, ZoneType::Hand);
    let player = game.state[spell].owner;
    game.scenario_force_battlefield(player, "Mountain", true)
        .unwrap();
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let sacrifice = SacrificeCost {
        count: 1,
        predicate: CardPredicate::creature(),
        another: false,
        attached_to_source: false,
        distinct_names: false,
    };
    let casualty = AdditionalCost::Casualty {
        cost: PaymentCost::SacrificePowerX(sacrifice.clone()),
        exceptions: vec![],
    };
    let mut cast = CastChoices::default();
    cast.announced_costs.record_additional(0, &casualty, 1);
    game.state[spell].additional_costs = vec![casualty];
    let check = |game: &Game, expected: Vec<u8>| {
        let values = |request| {
            game.legal_x_values(player, spell, &cast, request)
                .collect::<Vec<_>>()
        };
        let menu = values(XAnnouncements::Menu);
        assert_eq!(menu, values(XAnnouncements::Scan(0..=u8::MAX)));
        assert_eq!(menu, expected);
    };
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::MinusOneMinusOne, 3);
    check(&game, vec![]);
    game.state.permanents[ogre]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::MinusOneMinusOne, -3);
    let mut power = 2;
    for (min, next) in [(3, 2), (0, 2), (0, 4), (1, 24), (0, 255)] {
        game.state[spell].x_min = min;
        game.state.permanents[ogre]
            .as_mut()
            .unwrap()
            .change_counters(CounterKind::PlusOnePlusOne, next - power);
        power = next;
        check(&game, (min..=power as u8).collect());
    }

    // The only creature big enough for high X must pay the other sacrifice.
    game.scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let mut large = sacrifice;
    large.predicate.update(|w| w.min_power = Some(5));
    game.state[spell]
        .additional_costs
        .push(AdditionalCost::Pay(PaymentCost::Sacrifice(large)));
    check(&game, vec![0, 1, 2]);
}

#[test]
fn ghired_rechecks_protection_for_each_source_and_finds_later_tokens() {
    use crate::state::card::{SourceQuality, StaticAbility};
    let name = "Ghired, Mirror of the Wilds";
    let mut game = main_phase_game(&[(name, 4), ("Gray Ogre", 36)], 715);
    let player = PlayerId(0);
    let ghired = game.scenario_force_battlefield(player, name, true).unwrap();
    let ogre = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let sources = |game: &Game| {
        game.priority_actions(player, false)
            .into_iter()
            .filter_map(|a| match a {
                Action::ActivateAbility { permanent, .. } => Some(permanent),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(sources(&game).is_empty());
    let first = game.create_token("token.goblin_1_1_r", player).unwrap();
    game.apply_continuous(
        None,
        player,
        [game.affected_permanent(first).unwrap()],
        Modification::GrantStatic(Box::new(StaticAbility::Protection(SourceQuality::Subtype(
            "Ogre",
        )))),
        EffectDuration::EndOfTurn,
    );
    assert_eq!(sources(&game), [ghired]);
    game.create_token("token.dwarf_2_2_r", player).unwrap();
    assert_eq!(sources(&game), [ghired, ogre]);
}

#[test]
fn ghired_replays_ordered_source_and_target_commands() {
    let name = "Ghired, Mirror of the Wilds";
    let (mut env, player) = replayable_announcement(&[
        (name, 2),
        ("Gray Ogre", 2),
        ("Mountain", 2),
        ("Dragon Fodder", 34),
    ]);
    env.edit_game_state([
        ready_permanent(player, name),
        ready_permanent(player, "Gray Ogre"),
        ready_permanent(player, "Mountain"),
        ready_permanent(player, "Mountain"),
    ])
    .unwrap();
    // Quiet edits don't record entries this turn. Resolve Dragon Fodder.
    execute_offer(&mut env, |offer| offer.verb == DecisionVerb::Cast);
    for _ in 0..2 {
        execute_offer(&mut env, |offer| offer.verb == DecisionVerb::PassPriority);
    }
    let obs = env.decision_observation().unwrap();
    let ids: Vec<_> = obs.agent_permanents.iter().map(|p| p.id).collect();
    // Give the two Goblins distinct public states so both choices survive.
    let obs = env
        .edit_game_state([crate::flow::state_edit::GameStateEdit::SetTapped {
            permanent: ids[4],
            tapped: true,
        }])
        .unwrap();
    let frame = env.semantic_decision_frame().unwrap();
    let indices: Vec<_> = obs
        .action_space
        .actions
        .iter()
        .enumerate()
        .filter_map(|(i, a)| (a.action_type == ActionType::PriorityActivateAbility).then_some(i))
        .collect();
    assert_eq!(
        indices
            .iter()
            .map(|&i| obs.action_space.actions[i].focus[0])
            .collect::<Vec<_>>(),
        ids[..2]
    );
    let cmd = offer_command(&frame, &frame.offers[indices[1]]);
    let mut restored = cold_restore(&env);
    for e in [&mut env, &mut restored] {
        e.execute_semantic_command(&cmd).unwrap();
        let obs = e.decision_observation().unwrap();
        assert_eq!(
            obs.action_space
                .actions
                .iter()
                .map(|a| a.focus[0])
                .collect::<Vec<_>>(),
            ids[4..]
        );
    }
    let cmd = observed_target_command(&env, ids[5]);
    let mut restored = cold_restore(&restored);
    env.execute_semantic_command(&cmd).unwrap();
    restored.execute_semantic_command(&cmd).unwrap();
    assert_eq!(
        env.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
}
