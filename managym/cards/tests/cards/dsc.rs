use crate::support::{
    game::{
        five_color_unfunded_setup, force_new_card_in_hand, move_card, pin_top, plant_in_graveyard,
        Scenario,
    },
    inspect::{
        card_of, counters_of, hand, keywords, library_card, now, offered_cards_with_aliases,
        offered_targets, permanent_of, top_spell, zone_of,
    },
    play::{
        attack_with_group, cast_card, cast_owned, castable, choose, choose_entry_value,
        pay_or_decline, resolve_top, select_card, settle,
    },
};
use managym::{
    agent::{
        action::{ActionSpaceKind, ActionType},
        observation::Observation,
    },
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{ObjectId, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

#[test]
fn ancient_cellarspawn_reads_the_receipt_of_a_countered_improvise_spell() {
    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Herald of Anguish",
        "Sol Ring",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let herald = force_new_card_in_hand(&mut s, 0, "Herald of Anguish");
    s.set_player_mana_pool(0, "BB");
    assert!(!castable(&mut s, herald));
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, herald);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let counterspell = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, counterspell);
    assert!(s.choose_target(Target::StackSpell(now(&s, herald))));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, herald)), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 18);
}

#[test]
fn ancient_cellarspawn_counts_announced_x() {
    let mut s =
        five_color_unfunded_setup(&["Ancient Cellarspawn", "Whir of Invention", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, whir);
    crate::support::play::choose_mode(&mut s, 1);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(top_spell(&s).x, 1);
    resolve_top(&mut s);
    assert_eq!(s.life(1), 19);
}

#[test]
fn ancient_cellarspawn_discounts_a_changeling_once() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Ancient Cellarspawn", "Chameleon Colossus"]);
    let changeling = force_new_card_in_hand(&mut s, 0, "Chameleon Colossus");
    assert!(!castable_with_pool(&mut s, "1GG", changeling));
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    assert!(!castable_with_pool(&mut s, "GG", changeling));
    assert!(castable_with_pool(&mut s, "1GG", changeling));
}

#[test]
fn ancient_cellarspawn_reduces_its_controllers_kindred_spell_and_respects_tax_and_floor() {
    use crate::support::play::castable_with_pool;

    for taxed in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Ancient Cellarspawn",
            "Nameless Inversion",
            "Infernal Grasp",
            "Thalia, Guardian of Thraben",
        ]);
        let source = s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
        let inversion = force_new_card_in_hand(&mut s, 0, "Nameless Inversion");
        let unlisted = force_new_card_in_hand(&mut s, 0, "Infernal Grasp");
        assert!(!castable_with_pool(&mut s, "", inversion));
        assert!(!castable_with_pool(&mut s, "B", unlisted));

        let mut opponent_cast = s.clone();
        let opposing = force_new_card_in_hand(&mut opponent_cast, 1, "Nameless Inversion");
        opponent_cast.set_player_mana_pool(1, "B");
        opponent_cast.pass_priority();
        assert!(!castable(&mut opponent_cast, opposing));
        opponent_cast.set_player_mana_pool(1, "1B");
        assert!(castable(&mut opponent_cast, opposing));

        if taxed {
            s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
            assert!(!castable_with_pool(&mut s, "B", inversion));
        }
        assert!(castable_with_pool(
            &mut s,
            if taxed { "1B" } else { "B" },
            inversion
        ));
        cast_card(&mut s, inversion);
        assert!(s.choose_target(Target::Permanent(source)));
        if !taxed {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            resolve_top(&mut s);
        }
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(top_spell(&s).spent.total(), if taxed { 2 } else { 1 });
        s.assert_life(1, if taxed { 20 } else { 19 });
        settle(&mut s);
    }
}

#[test]
fn ancient_cellarspawn_reads_the_cast_face_and_locks_the_discount_before_payment() {
    use crate::support::play::{activate, castable_with_pool, choose_mode, pay_rest};
    use managym::{
        agent::action::Action,
        state::{card::SpellProfile, mana::Color},
    };

    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Food Chain",
        "Gollum, Silent Slinker",
        "Thalia, Guardian of Thraben",
    ]);
    let cellarspawn = s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let source = card_of(&s, cellarspawn);
    let gollum = force_new_card_in_hand(&mut s, 0, "Gollum, Silent Slinker");
    assert!(castable_with_pool(&mut s, "2B", gollum));
    s.set_player_mana_pool(0, "");
    assert!(!castable(&mut s, gollum));
    s.set_player_mana_pool(0, "B");
    assert!(castable(&mut s, gollum));
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Adventure, .. } if *object == gollum
        )));

    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Front, .. } if *object == gollum
        )));
    let mut taxed = s.clone();
    taxed.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(!castable_with_pool(&mut taxed, "B", gollum));
    assert!(castable_with_pool(&mut taxed, "1B", gollum));

    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |action| {
        matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Front, .. } if *object == gollum
        )
    });
    activate(&mut s, chain, 0);
    select_card(&mut s, source);
    choose_mode(&mut s, Color::Black as usize);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, source)), Some(ZoneType::Exile));
    assert_eq!(top_spell(&s).spent.total(), 3);
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

#[test]
fn ancient_cellarspawn_retains_the_first_cast_receipt_after_the_card_is_recast() {
    use crate::support::play::choose_mode;

    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Whir of Invention",
        "Glider Staff",
        "Counterspell",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let staff = s.force_permanent_on_battlefield(0, "Glider Staff");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "3UUU");
    cast_card(&mut s, whir);
    choose_mode(&mut s, 4);
    assert!(s.choose_waterbend_tap(staff));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let first = now(&s, whir);
    assert_eq!(s.game().state[first].mana_value_with_x(top_spell(&s).x), 7);
    assert_eq!(top_spell(&s).spent.total(), 6);

    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(first)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, whir)), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.stack_objects.len(), 1);

    // Construct the recovery and tax position with the first trigger still pending.
    let recovered = move_card(&mut s, whir, ZoneType::Hand);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    s.set_player_mana_pool(0, "2UUU");
    cast_card(&mut s, recovered);
    choose_mode(&mut s, 1);
    let second = now(&s, recovered);
    assert_ne!(first, second);
    assert_eq!(s.game().state[second].mana_value_with_x(top_spell(&s).x), 4);
    assert_eq!(top_spell(&s).spent.total(), 5);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    s.assert_life(1, 19);
}

const FANATIC: &str = "Metamorphosis Fanatic";

fn draw_fanatic(s: &mut Scenario) -> ObjectId {
    let top = pin_top(s, &[FANATIC, FANATIC]);
    s.set_player_mana_pool(0, "UCC");
    cast_owned(s, "Divination");
    resolve_top(s);
    assert_eq!(zone_of(s, top[1]), Some(ZoneType::Library));
    let prompt = s.game().decision_context(PlayerId(0)).unwrap();
    assert_eq!(prompt.stage, "miracle");
    assert!(prompt.instruction.contains("{1}{B}"));
    now(s, top[0])
}

#[test]
fn metamorphosis_fanatic_miracle_casts_for_one_black_and_reanimates_with_lifelink() {
    let mut s = five_color_unfunded_setup(&["Metamorphosis Fanatic", "Divination", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let fanatic = draw_fanatic(&mut s);
    pay_or_decline(&mut s, true);
    assert_eq!(hand(&s, 0).len(), 2);
    s.set_player_mana_pool(0, "BC");
    resolve_top(&mut s);
    assert_eq!(offered_cards_with_aliases(&s), [fanatic]);
    select_card(&mut s, fanatic);
    assert_eq!(top_spell(&s).spent.total(), 2);
    assert_eq!(s.game().state[now(&s, fanatic)].mana_value_with_x(0), 6);
    resolve_top(&mut s);
    assert_eq!(offered_targets(&s), [Target::GraveyardCard(ogre)]);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    let returned = permanent_of(&s, ogre).unwrap();
    let cleric = permanent_of(&s, fanatic).unwrap();
    assert_eq!(counters_of(&s, returned, CounterKind::Lifelink), 1);
    assert!(keywords(&s, returned).has(Keyword::Lifelink));
    assert!(keywords(&s, cleric).has(Keyword::Lifelink));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[cleric, returned]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(0, 26);
    s.assert_life(1, 14);
}

#[test]
fn metamorphosis_fanatic_first_draw_on_opponents_turn() {
    let mut s = five_color_unfunded_setup(&[FANATIC, "Think Twice"]);
    let instant = force_new_card_in_hand(&mut s, 0, "Think Twice");
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    let card = pin_top(&mut s, &[FANATIC])[0];
    s.set_player_mana_pool(0, "UC");
    cast_card(&mut s, instant);
    resolve_top(&mut s);
    pay_or_decline(&mut s, true);
    s.set_player_mana_pool(0, "BC");
    resolve_top(&mut s);
    select_card(&mut s, card);
    settle(&mut s);
    assert_eq!(s.active_player(), 1);
    assert!(permanent_of(&s, card).is_some());
}

#[test]
fn metamorphosis_fanatic_replaced_draw_does_not_use_first_draw() {
    let mut s = five_color_unfunded_setup(&[
        FANATIC,
        "Eruth, Tormented Prophet",
        "Think Twice",
        "Divination",
    ]);
    let eruth = s.force_permanent_on_battlefield(0, "Eruth, Tormented Prophet");
    let first = pin_top(&mut s, &[FANATIC, "Island"])[0];
    s.set_player_mana_pool(0, "UC");
    cast_owned(&mut s, "Think Twice");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Exile));
    let prophet = card_of(&s, eruth);
    move_card(&mut s, prophet, ZoneType::Graveyard);
    draw_fanatic(&mut s);
}

#[test]
fn metamorphosis_fanatic_turn_draw_is_private_until_revealed() {
    let mut s = five_color_unfunded_setup(&[FANATIC, "Gray Ogre"]);
    pin_top(&mut s, &[FANATIC]);
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::PayOrNot,
        "missing turn draw miracle".into(),
    );
    assert_eq!(s.current_step(), StepKind::Draw);
    assert!(s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .instruction
        .contains(FANATIC));
    assert!(!format!("{:?}", s.game().decision_context(PlayerId(1))).contains(FANATIC));
    pay_or_decline(&mut s, false);
    assert!(Observation::for_player(s.game(), PlayerId(1))
        .opponent
        .known_hand
        .is_empty());
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn metamorphosis_fanatic_declining_either_choice_leaves_only_normal_cast() {
    for reveal in [false, true] {
        let mut s = five_color_unfunded_setup(&[FANATIC, "Divination", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let card = draw_fanatic(&mut s);
        pay_or_decline(&mut s, reveal);
        s.set_player_mana_pool(0, "BC");
        if reveal {
            resolve_top(&mut s);
            assert_eq!(offered_cards_with_aliases(&s), [card]);
            assert!(s.take_action_by_type(ActionType::DeclineChoice));
        }
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
        assert!(!castable(&mut s, card));
        s.set_player_mana_pool(0, "BBCCCC");
        cast_card(&mut s, card);
        assert_eq!(top_spell(&s).spent.total(), 6);
        resolve_top(&mut s);
        assert!(s.take_action_by_type(ActionType::DeclineChoice));
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    }
}

#[test]
fn metamorphosis_fanatic_miracle_tracks_only_the_revealed_hand_appearance() {
    for remove_revealed in [false, true] {
        let mut s = five_color_unfunded_setup(&[FANATIC, "Divination"]);
        let other = force_new_card_in_hand(&mut s, 0, FANATIC);
        let card = draw_fanatic(&mut s);
        pay_or_decline(&mut s, true);
        assert_eq!(
            Observation::for_player(s.game(), PlayerId(1))
                .opponent
                .known_hand
                .values()
                .sum::<u32>(),
            1
        );
        let removed = if remove_revealed { card } else { other };
        let departed = move_card(&mut s, removed, ZoneType::Graveyard);
        move_card(&mut s, departed, ZoneType::Hand);
        s.set_player_mana_pool(0, "BC");
        resolve_top(&mut s);
        if remove_revealed {
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        } else {
            assert_eq!(offered_cards_with_aliases(&s), [card]);
        }
    }
}

#[test]
fn metamorphosis_fanatic_adjusts_miracle_cost_without_combining_alternatives() {
    for (modifier, mana, spent) in [
        ("Disruptor Flute", "BCCCC", 5),
        ("Heartless Summoning", "B", 1),
        ("Omniscience", "BC", 2),
        ("Omniscience", "CC", 0),
    ] {
        let mut s = five_color_unfunded_setup(&[FANATIC, "Divination", modifier]);
        let card = draw_fanatic(&mut s);
        pay_or_decline(&mut s, true);
        if modifier == "Disruptor Flute" {
            s.set_player_mana_pool(0, "CC");
            cast_owned(&mut s, modifier);
            resolve_top(&mut s);
            choose_entry_value(&mut s, FANATIC);
        } else {
            s.force_permanent_on_battlefield(0, modifier);
        }
        s.set_player_mana_pool(0, mana);
        resolve_top(&mut s);
        if spent == 0 {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
        } else {
            select_card(&mut s, card);
            assert_eq!(top_spell(&s).spent.total(), spent);
        }
    }
}

#[test]
fn metamorphosis_fanatic_tutoring_is_not_a_draw() {
    let mut s = five_color_unfunded_setup(&[FANATIC, "Demonic Tutor", "Divination"]);
    s.set_player_mana_pool(0, "BC");
    cast_owned(&mut s, "Demonic Tutor");
    resolve_top(&mut s);
    let card = library_card(&s, 0, FANATIC);
    select_card(&mut s, card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    draw_fanatic(&mut s);
}

mod ursine_monstrosity {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, set_counters, shorten_library, until_end_of_turn},
        inspect::pt_modifications,
        play::{attack_requirements, command, pay_rest},
    };
    use managym::{
        agent::action::Action,
        flow::decision_group::{DecisionChoice, DecisionSpec, PlannedAttack},
        state::{
            card::{CardType, Restriction, StaticAbility, StaticRestriction, StaticScope},
            effect::Modification,
            game_object::{AttackTarget, PermanentId},
            predicate::CardPredicate,
        },
    };

    const BEAR: &str = "Ursine Monstrosity";
    const WALKER: &str = "Ajani Resolute";
    const TAX: &str = "Dáin, Lord of the Iron Hills";
    const PLAYER: Option<AttackTarget> = Some(AttackTarget::Player(PlayerId(1)));

    fn setup() -> (Scenario, PermanentId) {
        let mut s = five_color_unfunded_setup(&[
            BEAR,
            WALKER,
            TAX,
            "Gray Ogre",
            "Ancient Cellarspawn",
            "Relentless Assault",
        ]);
        s.game_mut().skip_trivial = false;
        let bear = s.force_permanent_on_battlefield(0, BEAR);
        clear_summoning_sickness(&mut s, bear);
        (s, bear)
    }

    fn walker(s: &mut Scenario) -> Option<AttackTarget> {
        let id = s.force_permanent_on_battlefield(1, WALKER);
        set_counters(s, id, CounterKind::Loyalty, 3);
        Some(AttackTarget::Permanent(card_of(s, id)))
    }

    fn tax(s: &mut Scenario) {
        s.force_permanent_on_battlefield(1, TAX);
        s.game_mut().state.players[1].enduring_story = true;
    }

    fn offers(s: &Scenario) -> Vec<Option<AttackTarget>> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::DeclareAttacker { attack, .. } => Some(*attack),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn mill_locks_types_and_only_the_bear_must_attack_the_player() {
        let (mut s, bear) = setup();
        let ajani = walker(&mut s);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let battle = plant_in_graveyard(&mut s, 0, "Island");
        // The catalog has no Siege yet.
        s.game_mut().state[battle].types.types = [CardType::Battle].into();
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let top = pin_top(&mut s, &["Ancient Cellarspawn"])[0];
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Graveyard));
        assert_eq!(pt_modifications(&s, bear), (3, 3));
        for keyword in [Keyword::Indestructible, Keyword::Trample] {
            assert!(keywords(&s, bear).has(keyword));
        }
        move_card(&mut s, battle, ZoneType::Exile);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let d = s.game().decision(Some(PlayerId(0))).unwrap();
        let DecisionSpec::DeclareAttackers { declarable, .. } = d.spec else {
            panic!("expected attackers")
        };
        let [first, second] = declarable.as_slice() else {
            panic!("expected bear and ogre")
        };
        let (forced, free) = if first.label.contains(BEAR) {
            (first, second)
        } else {
            (second, first)
        };
        assert!(
            forced.label.contains(BEAR) && forced.must_attack && forced.can_attack.is_empty(),
            "{declarable:?}"
        );
        assert!(!free.must_attack);
        let [defender] = free.can_attack.as_slice() else {
            panic!("expected Ajani")
        };
        for attackers in [
            vec![],
            vec![PlannedAttack {
                creature: forced.item,
                defender: Some(*defender),
            }],
        ] {
            let invalid = DecisionChoice::DeclareAttackers { attackers };
            assert!(s.game_mut().submit(Some(&d.address), &invalid).is_err());
        }
        for _ in 0..2 {
            let Action::DeclareAttacker { permanent, .. } = s.action_space().actions[0] else {
                panic!("expected attack offer")
            };
            if permanent == ogre {
                assert_eq!(offers(&s), [PLAYER, None, ajani]);
                s.decline_attack();
                continue;
            }
            assert_eq!(permanent, bear);
            assert_eq!(offers(&s), [PLAYER]);
            let before = s.snapshot();
            let (_, attack) = command(&mut s, |a| {
                matches!(a, Action::DeclareAttacker { attack: PLAYER, .. })
            });
            let after = s.snapshot();
            s.restore(&before);
            s.game_mut().execute_semantic_command(&attack).unwrap();
            assert_eq!(s.snapshot().state_digest(), after.state_digest());
        }
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(s.life(1), 14);
        assert_eq!(pt_modifications(&s, bear), (3, 3));
        assert!(keywords(&s, bear).has(Keyword::Indestructible));
        assert!(!s
            .game()
            .effects_on(bear)
            .any(|e| matches!(e.modification, Modification::AttackRequirement(_))));
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(pt_modifications(&s, bear), (0, 0));
        assert!(!keywords(&s, bear).has(Keyword::Indestructible));
    }

    #[test]
    fn empty_library_still_chooses_and_pumps() {
        let (mut s, bear) = setup();
        walker(&mut s);
        plant_in_graveyard(&mut s, 0, "Forest");
        shorten_library(&mut s, 0, 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(offers(&s), [PLAYER]);
        assert_eq!(pt_modifications(&s, bear), (1, 1));
        assert!(keywords(&s, bear).has(Keyword::Indestructible));
    }

    #[test]
    fn barred_player_leaves_walker_and_decline() {
        let (mut s, _) = setup();
        let ajani = walker(&mut s);
        let source = s.force_permanent_on_battlefield(1, "Forest");
        until_end_of_turn(
            &mut s,
            source,
            Modification::GrantStatic(Box::new(StaticAbility::Restriction(StaticRestriction {
                any_zone: false,
                scope: StaticScope::matching(Default::default(), CardPredicate::creature(), false),
                kind: Restriction::CantAttackYou,
                unless: None,
            }))),
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(offers(&s), [ajani, None]);
    }

    #[test]
    fn tax_is_optional_even_when_payable_and_other_requirements_still_count() {
        for payable in [false, true] {
            for other in [
                None,
                Some(Modification::Restriction(Restriction::AttacksEachCombat)),
                Some(Modification::EachCreatureAttacksAndAvoidsController),
            ] {
                let (mut s, bear) = setup();
                let ajani = walker(&mut s);
                tax(&mut s);
                if payable {
                    s.force_permanent_on_battlefield(0, "Forest");
                }
                let must_attack = other.is_some();
                if let Some(Modification::EachCreatureAttacksAndAvoidsController) = other {
                    crate::support::game::player_effect(
                        &mut s,
                        0,
                        Modification::EachCreatureAttacksAndAvoidsController,
                        managym::state::effect::EffectDuration::EndOfTurn,
                    );
                } else if let Some(rule) = other {
                    until_end_of_turn(&mut s, bear, rule);
                }
                s.advance_to_active_step(0, StepKind::DeclareAttackers);
                let choices = offers(&s);
                assert!(choices.contains(&ajani));
                assert_eq!(choices.contains(&PLAYER), payable);
                assert_eq!(choices.contains(&None), !must_attack);
                if !must_attack {
                    s.decline_attack();
                }
            }
        }
    }

    #[test]
    fn cannot_attack_alone_requires_a_partner_only_for_a_free_attack() {
        for taxed in [false, true] {
            for partner in [false, true] {
                let (mut s, bear) = setup();
                walker(&mut s);
                until_end_of_turn(
                    &mut s,
                    bear,
                    Modification::Restriction(Restriction::CantAttackAlone),
                );
                if taxed {
                    tax(&mut s);
                }
                if partner {
                    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
                    clear_summoning_sickness(&mut s, ogre);
                }
                s.advance_to_active_step(0, StepKind::DeclareAttackers);
                let (forced, optional) = attack_requirements(&mut s);
                assert_eq!(forced.len(), if partner && !taxed { 2 } else { 0 });
                assert_eq!(optional.contains(&bear), partner && taxed);
            }
        }
    }

    #[test]
    fn unable_creatures_still_mill_and_gain_indestructible() {
        let (mut s, bear) = setup();
        let sick = s.force_permanent_on_battlefield(0, BEAR);
        let tapped = s.force_permanent_on_battlefield(0, BEAR);
        clear_summoning_sickness(&mut s, tapped);
        s.game_mut().state.permanents[tapped]
            .as_mut()
            .unwrap()
            .tapped = true;
        until_end_of_turn(
            &mut s,
            bear,
            Modification::Restriction(Restriction::CantAttack),
        );
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        let before = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(s.zone_size(0, ZoneType::Library), before - 3);
        for id in [bear, sick, tapped] {
            assert!(keywords(&s, id).has(Keyword::Indestructible));
        }
        assert_eq!(attack_requirements(&mut s), (vec![], vec![ogre]));
    }

    #[test]
    fn removing_source_in_response_keeps_mill_but_leaves_no_requirement() {
        let (mut s, bear) = setup();
        let top = pin_top(&mut s, &["Forest"])[0];
        let source = card_of(&s, bear);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        move_card(&mut s, source, ZoneType::Exile);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Graveyard));
        assert!(!s.game().state.effects.has_attack_requirement());
    }

    #[test]
    fn extra_combat_needs_a_fresh_trigger() {
        for loses_abilities in [true, false] {
            let (mut s, bear) = setup();
            walker(&mut s);
            let assault = force_new_card_in_hand(&mut s, 0, "Relentless Assault");
            pin_top(&mut s, &["Forest", "Island"]);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            assert_eq!(offers(&s), [PLAYER]);
            s.declare_attack();
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            if loses_abilities {
                until_end_of_turn(&mut s, bear, Modification::LoseAllAbilities);
            }
            s.set_player_mana_pool(0, "2RR");
            cast_card(&mut s, assault);
            pay_rest(&mut s);
            settle(&mut s);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            if loses_abilities {
                assert!(offers(&s).contains(&None));
                assert_eq!(pt_modifications(&s, bear), (1, 1));
            } else {
                assert_eq!(offers(&s), [PLAYER]);
                // The second trigger counts lands and the resolved sorcery.
                assert_eq!(pt_modifications(&s, bear), (3, 3));
            }
        }
    }
}

mod rooms {
    use super::*;
    use managym::state::card::SpellProfile;

    const CORRIDOR: &str = "Spiked Corridor // Torture Pit";

    #[test]
    fn spiked_corridor_makes_three_devils_that_ping_when_they_die() {
        let mut s = five_color_unfunded_setup(&[CORRIDOR]);
        s.set_player_mana_pool(0, "3R");
        let card = crate::support::game::move_to_hand(&mut s, CORRIDOR);
        crate::support::play::cast_profile(&mut s, card, SpellProfile::SplitLeft);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Devil Token").len(), 3);
        let room = permanent_of(&s, card).unwrap();
        let object = s.game().state.permanents[room].as_ref().unwrap().object;
        assert_eq!(s.game().state[object].name, "Spiked Corridor");
        assert_eq!(s.game().state[object].mana_value_with_x(0), 4);
    }

    #[test]
    fn torture_pit_adds_two_to_noncombat_damage_to_an_opponent_only() {
        let mut s = five_color_unfunded_setup(&[CORRIDOR, "Lightning Bolt"]);
        s.set_player_mana_pool(0, "3R");
        let card = crate::support::game::move_to_hand(&mut s, CORRIDOR);
        crate::support::play::cast_profile(&mut s, card, SpellProfile::SplitRight);
        settle(&mut s);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.life(1), 20 - 5);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(s.life(0), 17);
    }

    /// The Pit's extra damage comes from the original source (ruling
    /// 4b72dd): Merciless Enforcers' ping becomes 3, and its lifelink
    /// gains 3.
    #[test]
    fn torture_pit_damage_is_dealt_by_the_original_source() {
        use crate::support::play::{activate_named, resolve_top};
        let mut s = five_color_unfunded_setup(&[CORRIDOR, "Merciless Enforcers"]);
        s.force_permanent_on_battlefield(0, "Merciless Enforcers");
        pit(&mut s);
        s.set_player_mana_pool(0, "3B");
        activate_named(&mut s, "Merciless Enforcers", 0);
        resolve_top(&mut s);
        settle(&mut s);
        s.assert_life(1, 17);
        s.assert_life(0, 23);
    }

    /// Fire's 2 damage is divided first (CR 601.2d), then the Pit adds 2
    /// to the part dealt to the opponent only (ruling affa51).
    #[test]
    fn torture_pit_adds_two_after_fire_divides_its_damage() {
        use crate::support::{game::move_to_hand, play::cast_profile};
        let mut s = five_color_unfunded_setup(&[CORRIDOR, "Fire // Ice", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        pit(&mut s);
        let card = move_to_hand(&mut s, "Fire // Ice");
        s.set_player_mana_pool(0, "1R");
        cast_profile(&mut s, card, SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(s.choose_target(Target::Permanent(ogre)));
        while s.action_space().kind != ActionSpaceKind::Priority {
            s.step_action(0);
        }
        resolve_top(&mut s);
        s.assert_life(1, 20 - 3);
        assert_eq!(s.game().state.permanents[ogre].as_ref().unwrap().damage, 1);
    }

    /// The damaged player orders prevention and the Pit (ruling 7d9528):
    /// prevention first leaves nothing for the Pit to add, the Pit first
    /// makes Deflecting Palm prevent and return all 5.
    #[test]
    fn the_damaged_player_orders_deflecting_palm_and_the_pit() {
        let mut results = Vec::new();
        for pick in 0..2 {
            let mut s = five_color_unfunded_setup(&[CORRIDOR, "Lightning Bolt", "Deflecting Palm"]);
            pit(&mut s);
            let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
            s.set_player_mana_pool(0, "R");
            cast_card(&mut s, bolt);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            s.advance_until(
                |s| {
                    s.action_space().kind == ActionSpaceKind::Priority
                        && s.action_space().player == Some(PlayerId(1))
                },
                "no priority".into(),
            );
            let palm = force_new_card_in_hand(&mut s, 1, "Deflecting Palm");
            s.set_player_mana_pool(1, "RW");
            s.game_mut().scenario_refresh_priority().unwrap();
            cast_card(&mut s, palm);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
                "no source choice".into(),
            );
            select_card(&mut s, bolt);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "no replacement order".into(),
            );
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            s.step_action(pick);
            settle(&mut s);
            results.push((s.life(0), s.life(1)));
        }
        results.sort();
        assert_eq!(results, [(15, 20), (17, 20)]);
    }

    fn pit(s: &mut Scenario) {
        s.set_player_mana_pool(0, "3R");
        let card = crate::support::game::move_to_hand(s, CORRIDOR);
        crate::support::play::cast_profile(s, card, SpellProfile::SplitRight);
        settle(s);
    }
}
