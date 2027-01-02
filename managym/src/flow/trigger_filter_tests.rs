//! Positive events are supplied independently of the event masks. Install one
//! listener at a time so another ability cannot hide a missing index bit.
use super::*;
use crate::{
    flow::{
        event::{BlockAssignment, Death},
        trigger::DelayedEffects,
    },
    state::{
        ability::{
            Condition, DamageKind, DelayedExpiry, TriggerCondition as C, TriggerSubject::This,
        },
        game_object::PublicId,
        payment::Toward,
        permanent::SpellEntry,
        predicate::CardPredicate,
        zone::ZoneSet,
    },
};
use GameEvent as E;

fn trigger(condition: C) -> TriggeredAbility {
    TriggeredAbility {
        condition,
        intervening_if: None,
        program: vec![].into(),
    }
}

#[test]
fn recipient_damage_keeps_first_matches_in_damage_then_ability_order() {
    use crate::state::{ability::ObjectSelector, effect::Modification};

    let (mut game, _, _, Target::Permanent(mine), _) = target_authority_tests::fixture() else {
        unreachable!()
    };
    let [theirs, last] = std::array::from_fn(|_| {
        game.scenario_force_battlefield(PlayerId(1), "Gray Ogre", true)
            .unwrap()
    });
    let [a, b] = [mine, theirs].map(|id| game.permanent_object(id).unwrap());
    let damage = |per, min_amount| C::IsDealtDamage {
        subject: TriggerSubject::matching(Actor::Opponent, CardPredicate::default(), false),
        kind: DamageKind::Noncombat,
        min_amount,
        excess_only: true,
        per,
    };
    let trigger = |condition| TriggeredAbility {
        condition,
        intervening_if: None,
        program: vec![Effect::tap(ObjectSelector::Triggering)].into(),
    };
    let batch = damage(Per::Batch, None);
    game.state[b].abilities = vec![trigger(batch.clone())];
    game.state[a].abilities = vec![
        trigger(batch.clone()),
        trigger(damage(Per::Object, None)),
        trigger(damage(Per::Batch, Some(6))),
        trigger(C::AnyOf(vec![damage(Per::Batch, Some(4)), batch.clone()])),
    ];
    game.state[a].statics = vec![StaticAbility::continuous(
        StaticScope::This,
        None,
        vec![Modification::GrantTriggered(Box::new(trigger(batch)))],
    )];
    let hit = |target, amount, combat| E::DamageDealt {
        source: None,
        target: DamageTarget::Permanent(target),
        amount,
        combat,
        only_target: false,
        excess: 1,
        recipient_toughness: None,
    };
    let events = [
        hit(mine, 3, false),
        hit(theirs, 2, true),
        hit(last, 6, false),
        hit(theirs, 2, false),
    ];
    for _ in 0..2 {
        let start = game.state.pending_triggers.len();
        game.check_recipient_damage_triggers(&events);
        let fired = &game.state.pending_triggers[start..];
        assert_eq!(
            fired
                .iter()
                .map(|t| (
                    t.source_object(),
                    t.inline.is_none().then_some(t.ability_index),
                    t.context,
                    t.triggering_amount,
                ))
                .collect::<Vec<_>>(),
            [
                (Some(b), Some(0), Some(Target::Permanent(mine)), 3),
                (Some(a), Some(0), Some(Target::Permanent(theirs)), 4),
                (Some(a), Some(1), Some(Target::Permanent(theirs)), 4),
                (Some(a), Some(3), Some(Target::Permanent(theirs)), 4),
                (Some(a), None, Some(Target::Permanent(theirs)), 4),
                (Some(a), Some(1), Some(Target::Permanent(last)), 6),
                (Some(a), Some(2), Some(Target::Permanent(last)), 6),
            ]
        );
    }
}

#[test]
fn door_unlocks_keep_granted_triggers_local_and_observers_in_order() {
    use crate::state::{effect::Modification, permanent::RoomDoor};

    let (mut game, ..) = target_authority_tests::fixture();
    let [first, observer, last] = std::array::from_fn(|_| {
        game.scenario_force_battlefield(PlayerId(0), "Gray Ogre", true)
            .unwrap()
    });
    let [printed, watcher, granted] =
        [first, observer, last].map(|id| game.permanent_object(id).unwrap());
    let door = RoomDoor::Left;
    let own = trigger(C::UnlocksDoor { door });
    game.state[printed].abilities = vec![own.clone()];
    game.state[watcher].abilities = vec![
        trigger(C::FullyUnlocksRoom { who: Actor::You }),
        own.clone(),
    ];
    game.state[granted].statics = vec![StaticAbility::continuous(
        StaticScope::This,
        None,
        vec![Modification::GrantTriggered(Box::new(own))],
    )];

    for (permanent, mut expected) in [(first, [printed, watcher]), (last, [watcher, granted])] {
        expected.sort();
        for fully_unlocked in [false, true] {
            let event = E::DoorUnlocked {
                permanent,
                door,
                fully_unlocked,
            };
            let sources = game.trigger_ability_sources(&event);
            assert_eq!(
                sources.iter().map(|s| s.object).collect::<Vec<_>>(),
                expected
            );
            let fired =
                game.firing_triggers(&event, &sources, |_| true, &mut TriggerMatches::default());
            assert!(fired.iter().map(|t| t.source.object).eq(expected
                .into_iter()
                .filter(|&id| fully_unlocked || id != watcher)));
        }
    }
}

#[test]
fn trigger_placement_keeps_pending_crime_until_dispatch() {
    let (mut game, source, ..) = target_authority_tests::fixture();
    let mut trigger =
        PendingTrigger::new(TriggerId(1), PlayerId(0), AbilitySource::exact(source), 0);
    trigger
        .targets
        .answers
        .chosen
        .push(Target::Player(PlayerId(1)));
    game.place_triggered_ability_on_stack(trigger);
    assert!(game.state.pending_events.iter().any(|event| matches!(
        event,
        E::CrimeCommitted {
            player: PlayerId(0)
        }
    )));
}

#[test]
fn ordinary_casts_check_for_crime_listeners_including_delayed_triggers() {
    let (mut game, source, ..) = target_authority_tests::fixture();
    let player = PlayerId(0);
    let targets = [Target::Player(PlayerId(1)); 2];
    let before = game.state.pending_events.len();
    game.emit_announcement_targets(&targets, Target::StackSpell(source), player);
    assert!(matches!(
        &game.state.pending_events[before..],
        [E::PlayerTargeted { .. }]
    ));
    let before = game.state.pending_events.len();

    game.add_delayed_trigger(DelayedTrigger {
        event: DelayedTriggerEvent::Whenever(Box::new(C::CommitsCrime { who: Actor::You })),
        controller: player,
        source_identity: AbilitySource::exact(source),
        effects: DelayedEffects::new(vec![]),
        frequency: DelayedFrequency::Once,
        expiry: DelayedExpiry::Never,
        remembered: vec![],
        departed: None,
        x: 0,
        source_transforms: None,
    });
    game.emit_announcement_targets(&targets, Target::StackSpell(source), player);
    assert!(matches!(
        &game.state.pending_events[before..],
        [
            E::PlayerTargeted { .. },
            E::CrimeCommitted {
                player: PlayerId(0)
            }
        ]
    ));
    game.process_game_events();
    assert!(game.state.delayed_triggers.is_empty());
}

/// CR 701.26a: "whenever you tap ..." reads who performed the tap; a
/// regeneration tap (CR 701.19a) has no performer.
#[test]
fn becomes_tapped_reads_the_player_who_tapped() {
    use crate::state::ability::Actor;

    let (game, _, _, Target::Permanent(permanent), _) = target_authority_tests::fixture() else {
        unreachable!()
    };
    let object = game.permanent_object(permanent).unwrap();
    let fires = |wanted: Actor, by: Option<PlayerId>| {
        let mut game = game.fork_unobserved();
        game.state[object].abilities = vec![trigger(C::BecomesTapped {
            subject: This,
            toward: None,
            per: Per::Object,
            first_this_turn: false,
            by: wanted,
        })];
        let event = E::PermanentTapped {
            permanent,
            for_mana: false,
            toward: None,
            first_this_turn: true,
            by,
        };
        let sources = game.trigger_ability_sources(&event);
        !game
            .firing_triggers(&event, &sources, |_| true, &mut TriggerMatches::default())
            .is_empty()
    };
    let (you, them) = (PlayerId(0), PlayerId(1));
    assert!(fires(Actor::You, Some(you)));
    assert!(!fires(Actor::You, Some(them)));
    assert!(!fires(Actor::You, None));
    assert!(fires(Actor::Opponent, Some(them)));
    assert!(!fires(Actor::Opponent, Some(you)));
    assert!(fires(Actor::AnyPlayer, None));
}

#[test]
fn coarse_filter_admits_trigger_occurrences() {
    let (mut game, bolt, spell, Target::Permanent(permanent), Target::Permanent(land)) =
        target_authority_tests::fixture()
    else {
        unreachable!()
    };
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let object = game.permanent_object(permanent).unwrap();
    let mountain = game.permanent_object(land).unwrap();
    let victim = game
        .scenario_force_battlefield(player, "Gray Ogre", true)
        .unwrap();
    let departed = game.permanent_object(victim).unwrap();
    let arrival = game.move_object(departed, ZoneType::Graveyard);
    let token = game.create_token("token.soldier", player).unwrap();
    let soldier = game.permanent_object(token).unwrap();
    game.state.permanents[permanent]
        .as_mut()
        .unwrap()
        .spell_entry = Some(Arc::new(SpellEntry {
        announced_costs: Default::default(),
        x: 0,
        payment: Some(Default::default()),
        cast_from: Some(ZoneType::Hand),
        cast_keyword: None,
        gift_recipient: None,
        cast_spell: None,
    }));
    for item in game.state.stack_objects_mut() {
        if let StackObject::Spell(s) = item {
            s.from_prepared = true;
        }
    }
    let set = AbilitySet::Printed(game.state[object].definition_id);
    game.state
        .link_exile(object, set, bolt, crate::flow::trigger::ExileReturn::Never);

    let check = |condition: C, event: E| {
        let mut game = game.fork_unobserved();
        game.state[object].abilities = vec![trigger(condition.clone())];
        assert!(
            condition_event_kinds(&condition).contains(event.kind()),
            "{condition:?} missed {event:?}"
        );
        assert!(
            game.possible_trigger_kinds()
                .intersects(indexed_condition_kinds(&condition)),
            "{condition:?}"
        );
        let sources = game.trigger_ability_sources(&event);
        assert!(
            sources.iter().any(|source| source.object == object),
            "missing source for {condition:?}"
        );
        assert_eq!(
            game.firing_triggers(&event, &sources, |_| true, &mut TriggerMatches::default())
                .len(),
            1,
            "{condition:?} on {event:?}"
        );

        // A delayed trigger has no linked ability set (CR 607).
        if matches!(condition, C::PlaysExiledWithThis { .. }) {
            return;
        }
        let turn = game.state.turn.own_turn_round(player.0);
        for event in [
            DelayedTriggerEvent::Whenever(Box::new(condition.clone())),
            DelayedTriggerEvent::OnTurn {
                turn,
                any_player: false,
                condition: Box::new(condition.clone()),
            },
        ] {
            game.add_delayed_trigger(DelayedTrigger {
                event,
                controller: player,
                source_identity: AbilitySource::exact(object),
                effects: DelayedEffects::new(vec![]),
                frequency: DelayedFrequency::Once,
                expiry: DelayedExpiry::Never,
                remembered: vec![],
                departed: None,
                x: 0,
                source_transforms: None,
            });
        }
        let waiting = game.state.pending_triggers.len();
        game.delayed_triggers_for_event(&event, &mut TriggerMatches::default());
        assert_eq!(
            game.state.pending_triggers.len(),
            waiting + 2,
            "{condition:?} on {event:?}"
        );
        assert!(game.state.delayed_triggers.is_empty());
    };

    let who = Actor::You;
    let any = Actor::AnyPlayer;
    let predicate = CardPredicate::default;
    let matching = || TriggerSubject::matching(any, predicate(), false);
    let moved = |object_id, from, to, departed, discarded| E::CardMoved {
        object_id,
        from,
        to,
        departed,
        discarded,
        madness_fallback: false,
        craft_material: false,
        controller: player,
        face_down: false,
        public_source: true,
        visible: true,
    };

    let entry = moved(
        object,
        Some(ZoneType::Stack),
        ZoneType::Battlefield,
        None,
        false,
    );
    let enters = |subject| C::EntersTheBattlefield {
        subject,
        per: Per::Object,
    };
    let dies = C::Dies {
        subject: This,
        per: Per::Object,
    };
    let mut death_only = game.fork_unobserved();
    death_only.state[object].abilities = vec![trigger(dies.clone())];
    assert!(death_only
        .trigger_ability_sources(&entry)
        .iter()
        .all(|source| source.object != object));
    check(
        C::WasCreated {
            condition: Box::new(C::AnyOf(vec![dies, enters(matching())])),
        },
        moved(soldier, None, ZoneType::Battlefield, None, false),
    );
    check(
        C::Discards {
            who,
            per: Per::Object,
            card: matching(),
        },
        moved(
            mountain,
            Some(ZoneType::Hand),
            ZoneType::Battlefield,
            None,
            true,
        ),
    );
    check(enters(This), entry.clone());
    check(enters(matching()), entry.clone());
    check(
        enters(TriggerSubject::you_control(CardPredicate::land())),
        moved(
            mountain,
            Some(ZoneType::Hand),
            ZoneType::Battlefield,
            None,
            false,
        ),
    );
    check(
        C::WasCreated {
            condition: Box::new(enters(matching())),
        },
        moved(soldier, None, ZoneType::Battlefield, None, false),
    );
    check(
        C::WasCast {
            condition: Box::new(C::EnteredOrCastFrom {
                zone: ZoneType::Hand,
                condition: Box::new(C::FromZone {
                    zone: ZoneType::Stack,
                    owner: Actor::AnyPlayer,
                    condition: Box::new(enters(This)),
                }),
            }),
        },
        entry.clone(),
    );
    let transforms = C::Transforms {
        subject: This,
        into: None,
        or_enters: true,
    };
    check(transforms.clone(), entry.clone());
    check(transforms, E::PermanentTransformed { permanent });
    check(
        C::TurnedFaceUp {
            subject: This,
            by: Actor::AnyPlayer,
        },
        E::PermanentTurnedFaceUp {
            permanent,
            by: PlayerId(0),
            x: 0,
        },
    );

    let death = moved(
        arrival,
        Some(ZoneType::Battlefield),
        ZoneType::Graveyard,
        Some(departed),
        false,
    );
    check(
        C::Dies {
            subject: matching(),
            per: Per::Object,
        },
        death.clone(),
    );
    check(
        C::LeavesTheBattlefield {
            subject: matching(),
            to: None,
            except_to: None,
            per: managym_state::ability::Per::Object,
            while_activating_craft: false,
        },
        death.clone(),
    );
    for (subject, per) in [
        (matching(), Per::Batch),
        (
            TriggerSubject::GreatestPower(Box::new(matching())),
            Per::Object,
        ),
    ] {
        check(
            C::Dies { subject, per },
            E::DeathBatch {
                deaths: vec![Death {
                    arrival,
                    departed,
                    controller: player,
                }],
            },
        );
    }
    let sacrifice = E::PermanentSacrificed {
        object_id: object,
        controller: player,
        exploiter: Some(object),
    };
    check(
        C::Sacrificed {
            subject: This,
            per: Per::Object,
        },
        sacrifice.clone(),
    );
    check(
        C::Exploits {
            subject: This,
            sacrificed: predicate(),
        },
        sacrifice,
    );
    check(
        C::Championed {
            subject: This,
            exiled: predicate(),
        },
        E::PermanentChampioned {
            champion: object,
            championed: soldier,
            controller: player,
        },
    );
    check(
        C::ControlChanged {
            subject: This,
            from: any,
            to: any,
        },
        E::ControlChanged {
            object,
            permanent,
            from: opponent,
            to: player,
        },
    );

    let discard = moved(bolt, Some(ZoneType::Hand), ZoneType::Graveyard, None, true);
    check(
        C::Discards {
            who,
            per: Per::Object,
            card: matching(),
        },
        discard.clone(),
    );
    check(
        C::Discards {
            who,
            per: Per::Batch,
            card: matching(),
        },
        E::CardsDiscarded {
            player,
            cards: vec![bolt],
        },
    );
    check(
        C::LeavesGraveyard {
            whose: any,
            predicate: predicate(),
            per: Per::Object,
        },
        E::CardsLeftGraveyard {
            owner: opponent,
            cards: vec![bolt],
        },
    );
    check(
        C::PutIntoExile {
            from: ZoneSet::single(ZoneType::Hand),
            whose: Actor::AnyPlayer,
            predicate: Default::default(),
            include_tokens: false,
            controlled_on_battlefield: false,
        },
        E::CardsExiled {
            cards: vec![ExiledMove {
                arrived: bolt,
                departed: bolt,
                from: ZoneType::Hand,
                controller: player,
                is_card: true,
            }],
        },
    );
    check(
        C::PutIntoLibrary,
        E::CardsPutIntoLibrary {
            cards: vec![(bolt, ZoneType::Graveyard)],
        },
    );
    check(
        C::PlaysExiledWithThis { who },
        E::ExiledCardPlayed {
            player,
            exiled: bolt,
        },
    );
    check(
        C::plays_land(who, predicate()),
        E::LandPlayed {
            nth_this_turn: 1,
            player,
            land: mountain,
            from: Some(ZoneType::Hand),
        },
    );

    let cast = E::SpellCast {
        caster: player,
        object_id: bolt,
        targets: vec![Target::Permanent(permanent)],
        spend_before: 0,
        spend_after: 2,
    };
    check(
        C::Prepared {
            condition: Box::new(C::casts(who, predicate())),
        },
        cast.clone(),
    );
    check(C::Expend(2), cast.clone());
    check(
        C::SpellTargetsOnlyThis {
            predicate: predicate(),
        },
        cast,
    );
    check(
        C::CopiesSpell {
            who,
            predicate: predicate(),
        },
        E::SpellCopied {
            controller: player,
            object_id: bolt,
        },
    );

    let by = Target::StackSpell(bolt);
    let targeted = |subject| C::BecomesTargeted {
        subject,
        by: any,
        spell: None,
        players: Some(Actor::AnyPlayer),
        abilities_only: false,
        spells: true,
        first_this_turn: false,
    };
    check(
        targeted(This),
        E::PermanentTargeted {
            permanent,
            by,
            by_controller: opponent,
            prior_targeters: 0,
        },
    );
    check(
        targeted(This),
        E::PlayerTargeted {
            player,
            by,
            by_controller: opponent,
        },
    );
    check(
        targeted(matching()),
        E::SpellTargeted {
            spell,
            by,
            by_controller: opponent,
        },
    );
    check(
        C::ActivatesAbility {
            who,
            source: predicate(),
            exhaust_only: false,
            nonmana_only: false,
            targets: SpellTargetFilter::Any,
            any_zone: false,
        },
        E::AbilityActivated {
            player,
            source_object: object,
            exhaust: false,
            stack_ability: None,
        },
    );
    check(
        C::ActivatesLoyaltyAbility {
            who,
            min_counters_removed: 0,
        },
        E::LoyaltyAbilityActivated {
            player,
            source_object: object,
            counters_removed: 1,
        },
    );
    check(C::CommitsCrime { who }, E::CrimeCommitted { player });
    check(
        C::YourAttackingCreatureTriggers,
        E::AbilityTriggered {
            controller: player,
            source_object: Some(object),
            ability: PublicId(1),
            attacker: Some(permanent),
        },
    );

    check(
        C::attacks(This, Per::Object),
        E::AttackersDeclared {
            player,
            attackers: vec![permanent],
            permanent_defenders: None,
            total_power: 2,
            earlier_max_power: 0,
        },
    );
    check(
        C::AttacksUnblocked {
            subject: This,
            per: Per::Object,
            attacked: any,
            attacked_kind: Default::default(),
        },
        E::AttackersUnblocked {
            player,
            attackers: vec![(permanent, None)],
        },
    );
    let block = |attacker, blocker| {
        E::BlocksAssigned(vec![BlockAssignment {
            attacker,
            blocker: Some((blocker, BlockerStatus::NewlyBlocking)),
            became_blocked: true,
        }])
    };
    check(
        C::Blocks {
            subject: This,
            attacker: None,
        },
        block(token, permanent),
    );
    check(
        C::BecomesBlocked {
            subject: This,
            by: None,
        },
        block(permanent, token),
    );
    check(
        C::CrewsOrSaddles {
            subject: This,
            crew: true,
            saddle: false,
        },
        E::CrewsOrSaddles {
            creature: permanent,
            target: land,
            toward: Toward::Crew,
        },
    );
    check(
        C::DealsCombatDamage {
            subject: This,
            to: Some(any),
            per: Per::Object,
        },
        E::CombatDamageToPlayers {
            hits: vec![CombatPlayerHit {
                source: object,
                recipient: opponent,
                amount: 2,
            }],
        },
    );
    check(
        C::DealsCombatDamage {
            subject: This,
            to: None,
            per: Per::Object,
        },
        E::CombatDamageTotals {
            dealt: vec![(object, 2)],
        },
    );
    check(
        C::IsDealtDamage {
            subject: This,
            kind: DamageKind::Any,
            min_amount: None,
            excess_only: false,
            per: Per::Object,
        },
        E::PermanentDealtDamage {
            object,
            amount: 1,
            batch: Arc::from([DamagedPermanent {
                object,
                amount: 1,
                combat: false,
                excess: 0,
            }]),
            index: 0,
        },
    );

    let tap = E::PermanentTapped {
        permanent,
        for_mana: true,
        toward: None,
        first_this_turn: true,
        by: Some(player),
    };
    check(C::TappedForMana { subject: This }, tap.clone());
    check(
        C::BecomesUntapped {
            subject: This,
            per: Per::Object,
        },
        E::PermanentUntapped { permanent },
    );

    let kind = CounterKind::Lore;
    let counters = E::CountersPut {
        permanent,
        kind,
        count: 1,
        total: 1,
        by: player,
        trained: true,
        first_this_turn: true,
    };
    check(C::NthCounter { kind, nth: 1 }, counters.clone());
    check(C::Chapter { chapter: 1 }, counters.clone());
    check(C::Trains { subject: This }, counters.clone());
    check(
        C::LastCounterRemoved {
            subject: This,
            kind,
        },
        E::LastCounterRemoved { permanent, kind },
    );
    check(
        C::BecomesClassLevel(2),
        E::ClassLevelGained {
            permanent,
            level: 2,
        },
    );
    let puts = |per| C::PutsCountersOn {
        who,
        kind: None,
        subject: This,
        per,
        players: true,
        first_this_turn: false,
    };
    check(
        puts(Per::Object),
        E::PlayerCountersPut {
            player,
            by: player,
            kind,
            count: 1,
        },
    );

    for per in [Per::Object, Per::Batch] {
        let event = |e| {
            if per == Per::Batch {
                E::Simultaneous { events: vec![e] }
            } else {
                e
            }
        };
        check(puts(per), event(counters.clone()));
        check(
            C::BecomesTapped {
                subject: This,
                per,
                toward: None,
                first_this_turn: false,
                by: Actor::AnyPlayer,
            },
            event(tap.clone()),
        );
        check(
            C::EntersTheBattlefield { subject: This, per },
            event(entry.clone()),
        );
        check(
            C::PutIntoGraveyard {
                whose: any,
                predicate: predicate(),
                except_from: None,
                per,
            },
            event(death.clone()),
        );
        check(
            C::DealsDamage {
                kind: DamageKind::Any,
                source: This,
                to: DamageRecipientFilter::Any,
                per,
                min_amount: None,
                max_amount: None,
                equal_to_recipient_toughness: false,
            },
            event(E::DamageDealt {
                source: Some(object),
                target: DamageTarget::Player(opponent),
                amount: 2,
                combat: false,
                only_target: false,
                excess: 0,
                recipient_toughness: None,
            }),
        );
    }
    check(
        C::GainsLife {
            who,
            nth: None,
            player_condition: None,
        },
        E::LifeChanged {
            player,
            old: 20,
            new: 21,
            gain_ordinal: 1,
        },
    );
    check(
        C::LosesLife { who },
        E::LifeChanged {
            player,
            old: 20,
            new: 19,
            gain_ordinal: 0,
        },
    );

    let beginning = C::beginning_of(TurnStep::Upkeep, any);
    let draws = C::Draws {
        except_first_in_draw_step: false,
        who,
        nth: None,
        player_condition: None,
    };
    let either = C::OnceEachTurn {
        max: 1,
        condition: Box::new(C::While {
            holds: Condition::YourTurn,
            condition: Box::new(C::AnyOf(vec![beginning, draws])),
        }),
    };
    check(
        either.clone(),
        E::StepStarted {
            step: StepKind::Upkeep,
        },
    );
    check(
        either,
        E::CardDrawn {
            first_in_draw_step: false,
            player,
            nth_this_turn: 1,
        },
    );

    for event in [
        E::LibrarySearched { player },
        E::Scried { player, bottom: 0 },
        E::Surveilled { player },
        E::Discovered { player, value: 3 },
        E::Connived { player },
        E::Investigated { player },
        E::Proliferated { player },
        E::FacedDilemma { player },
        E::Bent {
            player,
            kind: Bending::Water,
        },
        discard,
    ] {
        let (_, action) = performed_action(&event).unwrap();
        check(
            C::Performs {
                who,
                any_of: vec![action],
            },
            event,
        );
    }
}

// These sources have their own dispatch paths outside the battlefield event index.
#[test]
fn coarse_filter_admits_cast_graveyard_and_state_triggers() {
    let (mut game, bolt, _, Target::Permanent(permanent), Target::Permanent(land)) =
        target_authority_tests::fixture()
    else {
        unreachable!()
    };
    let cast = E::SpellCast {
        object_id: bolt,
        targets: vec![],
        caster: PlayerId(1),
        spend_before: 0,
        spend_after: 1,
    };
    assert!(condition_event_kinds(&C::YouCastThis).contains(cast.kind()));
    game.state[bolt].abilities = vec![trigger(C::YouCastThis)];
    game.cast_triggers(&cast);
    assert_eq!(game.state.pending_triggers.len(), 1);

    let upkeep = E::StepStarted {
        step: StepKind::Upkeep,
    };
    let buried = game.permanent_object(land).unwrap();
    let graveyard = C::InGraveyard {
        condition: Box::new(C::beginning_of(TurnStep::Upkeep, Actor::AnyPlayer)),
    };
    assert!(condition_event_kinds(&graveyard).contains(upkeep.kind()));
    game.state[buried].abilities = vec![trigger(graveyard)];
    game.graveyard_event_kinds(|_, _| true);
    assert!(game.state.graveyard_triggers_absent());
    let buried = game.move_object(buried, ZoneType::Graveyard);
    assert!(!game.state.graveyard_triggers_absent());
    game.graveyard_triggers(&upkeep, &[], &mut TriggerMatches::default());
    assert_eq!(game.state.pending_triggers.len(), 2);

    game.state[buried].abilities = vec![trigger(C::YouCycleThis)];
    let cycle = E::CardCycled {
        player: PlayerId(0),
        object: buried,
        x: 0,
    };
    assert!(condition_event_kinds(&C::YouCycleThis).contains(cycle.kind()));
    let sources = game.trigger_ability_sources(&cycle);
    assert_eq!(
        game.firing_triggers(&cycle, &sources, |_| true, &mut TriggerMatches::default())
            .len(),
        1
    );

    let object = game.permanent_object(permanent).unwrap();
    game.state[object].abilities = vec![trigger(C::State(Condition::YourTurn))];
    assert!(game
        .possible_trigger_kinds()
        .intersects(EventMask::STATE_TRIGGER));
    game.check_state_triggers();
    assert_eq!(game.state.pending_triggers.len(), 3);
    // Two-seat games end before this trigger can fire.
    assert_eq!(
        condition_event_kinds(&C::ChosenPlayerLoses),
        EventMask::NONE
    );
}

#[test]
fn turning_up_an_ordinary_manifest_skips_trigger_matching() {
    let (mut game, ..) = target_authority_tests::fixture();
    let player = PlayerId(0);
    let card = game
        .state
        .zones
        .zone_objects(ZoneType::Library, player)
        .iter()
        .copied()
        .find(|&id| game.state[id].name == "Gray Ogre")
        .unwrap();
    let object = game.manifest(card, player);
    game.process_game_events();
    assert!(game.turn_permanent_face_up(object, player, 0, &mut Vec::new()));
    assert!(!game.turn_permanent_face_up(object, player, 0, &mut Vec::new()));
    // Debug builds also consult the full index to validate this negative.
    assert!(!game.may_watch(EventMask::of(EventKind::PermanentTurnedFaceUp)));
    game.process_game_events();
    assert!(game.state.pending_triggers.is_empty());
}

#[test]
fn ordinary_casts_and_draws_skip_battlefield_move_listeners() {
    let (mut game, object, ..) = target_authority_tests::fixture();
    let player = PlayerId(0);
    let id = game.create_token("token.pest_1_1_bg", player).unwrap();
    let listener = game.permanent_object(id).unwrap();
    game.state[listener].abilities = vec![trigger(C::dies(This))];
    let watcher = game.create_token("token.pest_1_1_bg", player).unwrap();
    let watcher = game.permanent_object(watcher).unwrap();
    game.state[watcher].abilities = vec![trigger(C::PutIntoGraveyard {
        whose: Actor::AnyPlayer,
        predicate: CardPredicate::default(),
        except_from: None,
        per: Per::Object,
    })];
    let movement = |from, to, discarded| E::CardMoved {
        object_id: object,
        from: Some(from),
        to,
        departed: None,
        discarded,
        madness_fallback: false,
        craft_material: false,
        controller: player,
        face_down: false,
        public_source: true,
        visible: true,
    };
    let listeners =
        |from, to, discarded| game.trigger_ability_sources(&movement(from, to, discarded));
    use ZoneType::{Exile, Graveyard, Hand, Library, Stack};
    assert!(listeners(Hand, Stack, false).is_empty());
    assert!(listeners(Library, Hand, false).is_empty());
    assert!(!listeners(Hand, Exile, true).is_empty());
    let sources = listeners(Stack, Graveyard, false);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].object, watcher);
    assert_eq!(
        game.firing_triggers(
            &movement(Stack, Graveyard, false),
            &sources,
            |_| true,
            &mut TriggerMatches::default()
        )
        .len(),
        1
    );
}

#[test]
fn departure_restores_a_graveyard_observer_before_matching_the_move() {
    use crate::flow::proposed_event::ProposedEvent;
    use crate::state::effect::{EffectDuration, Modification};

    let (mut game, ..) = target_authority_tests::fixture();
    let player = PlayerId(0);
    let [suppressor, observer] = std::array::from_fn(|_| {
        game.scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap()
    });
    let source = game.permanent_object(suppressor).unwrap();
    let listener = game.permanent_object(observer).unwrap();
    game.state[listener].abilities = vec![trigger(C::PutIntoGraveyard {
        whose: Actor::AnyPlayer,
        predicate: CardPredicate::default(),
        except_from: None,
        per: Per::Object,
    })];
    game.record_continuous(
        Some(source),
        Some(source),
        player,
        [game.affected_permanent(observer).unwrap()],
        Modification::LoseAllAbilities,
        EffectDuration::WhileSourceOnBattlefield,
    );
    assert!(!game
        .snapshot_trigger_sources(|_| true)
        .iter()
        .any(|s| s.object == listener));
    assert!(game
        .apply_immediate_event(ProposedEvent::destroy(source))
        .unwrap());
    assert_eq!(
        game.state
            .pending_triggers
            .iter()
            .filter(|t| t.source_object() == Some(listener))
            .count(),
        1
    );
}

#[test]
fn departure_candidates_keep_observers_in_order_and_match_exact_appearances() {
    let (mut game, ..) = target_authority_tests::fixture();
    let player = PlayerId(0);
    let objects = std::array::from_fn(|_| {
        let id = game.create_token("token.pest_1_1_bg", player).unwrap();
        game.permanent_object(id).unwrap()
    });
    let [first, aura, victim, survivor, batch, second, other, last, detached] = objects;
    let any = TriggerSubject::any(CardPredicate::creature());
    let dies = |subject| trigger(C::dies(subject));
    game.state[survivor].abilities = vec![
        dies(This),
        trigger(C::BecomesTargeted {
            subject: This,
            by: Actor::AnyPlayer,
            spell: None,
            players: Some(Actor::AnyPlayer),
            abilities_only: false,
            spells: true,
            first_this_turn: true,
        }),
    ];
    game.state[batch].abilities = vec![
        dies(This),
        trigger(C::LeavesTheBattlefield {
            subject: any.clone(),
            to: None,
            except_to: None,
            per: Per::Batch,
            while_activating_craft: false,
        }),
    ];
    game.state[first].abilities = vec![dies(TriggerSubject::ThisOr(Box::new(any.clone())))];
    game.state[detached].abilities = vec![dies(TriggerSubject::Attached)];
    game.state[last].abilities = vec![dies(This), dies(any.clone())];
    for (listener, host) in [(aura, victim), (second, victim), (other, survivor)] {
        game.state[listener].abilities = vec![dies(TriggerSubject::Attached)];
        let id = game.state.permanent_of(listener).unwrap();
        game.state.permanents[id].as_mut().unwrap().attached_to =
            Some(crate::state::game_object::AttachmentTarget::Permanent(host));
    }
    let selected = game.snapshot_trigger_sources(|object| [victim, aura].contains(&object));
    assert_eq!(
        selected
            .iter()
            .filter(|s| objects.contains(&s.object))
            .map(|s| s.object)
            .collect::<Vec<_>>(),
        [first, aura, victim, batch, second, other, last, detached]
    );
    let mut before = game.snapshot_trigger_sources(|_| true);
    before.retain(|s| objects.contains(&s.object));
    let arrival = game.move_object(victim, ZoneType::Graveyard);
    game.move_object(aura, ZoneType::Graveyard);
    let returned = game.move_object(arrival, ZoneType::Battlefield);
    let event = |departed| E::CardMoved {
        object_id: arrival,
        from: Some(ZoneType::Battlefield),
        to: ZoneType::Graveyard,
        departed: Some(departed),
        discarded: false,
        madness_fallback: false,
        craft_material: false,
        controller: player,
        face_down: false,
        public_source: true,
        visible: true,
    };
    let candidates = |before: &[TriggerSourceSnapshot], departed| {
        DepartureSources::new(&game, before)
            .matching(&event(departed))
            .map(|s| s.object)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        candidates(&before, victim),
        [first, aura, victim, batch, second, last]
    );
    assert_eq!(candidates(&before, returned), [first, batch, last]);

    assert_eq!(
        candidates(&before, survivor),
        [first, survivor, batch, other, last]
    );
    let simultaneous = E::Simultaneous {
        events: vec![event(victim), event(aura)],
    };
    assert_eq!(
        DepartureSources::new(&game, &before)
            .matching(&simultaneous)
            .map(|s| s.object)
            .collect::<Vec<_>>(),
        [batch]
    );

    // A granted observer on a self-death source still sees another death.
    let source = before.iter_mut().find(|s| s.object == survivor).unwrap();
    Arc::make_mut(source.lki.as_mut().unwrap()).granted_abilities =
        Box::new([EffectiveTrigger::printed(1, dies(any))]);
    assert_eq!(
        candidates(&before, victim),
        [first, aura, victim, survivor, batch, second, last]
    );
}

#[test]
fn sacrifice_observer_sees_food_and_filters_but_only_the_departing_filter_draws() {
    use crate::{flow::proposed_event::ProposedEvent, state::player::PlayerConfig};
    let deck = std::collections::BTreeMap::from([
        ("Mountain".to_owned(), 24),
        ("Chromatic Star".to_owned(), 4),
        ("Wizard's Rockets".to_owned(), 4),
    ]);
    let mut game = Game::new(
        vec![
            PlayerConfig::new("a", deck.clone()),
            PlayerConfig::new("b", deck),
        ],
        42,
        false,
    );
    game.keep_opening_hands();
    let player = PlayerId(0);
    let [observer, star, rockets] =
        ["Mountain", "Chromatic Star", "Wizard's Rockets"].map(|name| {
            let id = game.scenario_force_battlefield(player, name, true).unwrap();
            game.permanent_object(id).unwrap()
        });
    let food = game.create_token("token.food", player).unwrap();
    let food = game.permanent_object(food).unwrap();
    game.state[observer].abilities = vec![trigger(C::Sacrificed {
        subject: TriggerSubject::any(CardPredicate::card_type(CardType::Artifact)),
        per: Per::Object,
    })];
    for target in [food, star, rockets] {
        let start = game.state.pending_triggers.len();
        assert!(game
            .apply_immediate_event(ProposedEvent::Sacrifice { target })
            .unwrap());
        game.process_game_events();
        let fired: Vec<_> = game
            .state
            .pending_triggers
            .iter()
            .skip(start)
            .map(|trigger| trigger.source_identity.unwrap().object())
            .collect();
        if target == food {
            assert_eq!(fired, [observer]);
        } else {
            assert_eq!(fired, [observer, target]);
        }
    }
}

#[test]
fn ordinary_unblocked_attack_skips_event_and_preserves_hash() {
    let (mut game, _, _, Target::Permanent(attacker), _) = target_authority_tests::fixture() else {
        unreachable!()
    };
    game.state.combat = Some(Box::default());
    game.state
        .combat
        .as_mut()
        .unwrap()
        .attack_targets
        .push((attacker, Some(AttackTarget::Player(PlayerId(1)))));
    assert!(game.is_unblocked_attacker(attacker));
    let before = game.state.deterministic_hash();
    let pending = game.state.pending_events.len();
    game.emit_attackers_unblocked();
    assert_eq!(pending, game.state.pending_events.len());
    assert_eq!(before, game.state.deterministic_hash());
}
