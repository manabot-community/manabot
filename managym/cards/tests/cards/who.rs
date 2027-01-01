//! Tests for cards filed in `src/who.rs`, in card order.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, inject_ability, Scenario},
    inspect::{card_of, counters_of, current_object, now, permanent_of, zone_of},
    play::{cast_card, choose, resolve_top, settle},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{
        ability::{Actor, Effect, ObjectSelector, TriggerCondition, TriggeredAbility, TurnStep},
        card::StaticAbility,
        effect::{Affected, EffectDuration, Modification},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

/// Cast a Flesh Duplicate from player 0's hand and copy `creature`.
fn duplicate(s: &mut Scenario, creature: PermanentId) -> ObjectId {
    let card = force_new_card_in_hand(s, 0, "Flesh Duplicate");
    cast_card(s, card);
    resolve_top(s);
    assert!(s.choose_target(Target::Permanent(creature)));
    settle(s);
    card
}

fn time_counters(s: &Scenario, card: ObjectId) -> i32 {
    counters_of(
        s,
        permanent_of(s, card).expect("on the battlefield"),
        CounterKind::Time,
    )
}

/// The copiable values' vanishing abilities.
fn vanishing(s: &Scenario, card: ObjectId) -> Vec<StaticAbility> {
    current_object(s, card)
        .statics
        .iter()
        .filter(|ability| matches!(ability, StaticAbility::Vanishing(_)))
        .cloned()
        .collect()
}

/// Run player 0's next upkeep, resolving its triggers.
fn next_upkeep(s: &mut Scenario) {
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(s);
}

/// CR 702.63a: a copy of a creature without vanishing gains vanishing 3. It
/// enters with three time counters, loses one only in its controller's
/// upkeep, and is sacrificed as the last is removed.
#[test]
fn flesh_duplicate_vanishes_after_three_of_its_controllers_upkeeps() {
    let mut s = five_color_setup(&["Flesh Duplicate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let flesh = duplicate(&mut s, ogre);
    assert_eq!(current_object(&s, flesh).name, "Gray Ogre");
    assert_eq!(vanishing(&s, flesh), vec![StaticAbility::Vanishing(3)]);
    assert_eq!(time_counters(&s, flesh), 3);

    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(time_counters(&s, flesh), 3, "not on an opponent's upkeep");
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert_eq!(time_counters(&s, flesh), 2);
    next_upkeep(&mut s);
    assert_eq!(time_counters(&s, flesh), 1);
    next_upkeep(&mut s);
    assert_eq!(zone_of(&s, flesh), Some(ZoneType::Graveyard));
    assert_eq!(current_object(&s, flesh).name, "Flesh Duplicate");
    assert!(s.game().state.permanents[ogre].is_some());
}

/// CR 702.63a: removing every remaining time counter at once is the last
/// removal too, and sacrifices it once.
#[test]
fn flesh_duplicate_is_sacrificed_when_another_effect_removes_its_last_counters() {
    let mut s = five_color_setup(&["Flesh Duplicate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let flesh = duplicate(&mut s, ogre);
    let object = now(&s, flesh);
    inject_ability(
        &mut s,
        object,
        TriggeredAbility {
            intervening_if: None,
            condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
            program: vec![Effect::RemoveAllCounters {
                from: ObjectSelector::This,
                kind: Some(CounterKind::Time),
            }]
            .into(),
        },
    );
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, flesh), Some(ZoneType::Graveyard));
}

/// Copying a creature that already has vanishing adds none (Flesh
/// Duplicate's exception, CR 707.9b): a duplicate of a duplicate has one
/// vanishing 3, enters with three counters and loses one per upkeep.
#[test]
fn flesh_duplicate_of_a_flesh_duplicate_keeps_a_single_vanishing() {
    let mut s = five_color_setup(&["Flesh Duplicate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let first = duplicate(&mut s, ogre);
    let copied = permanent_of(&s, first).unwrap();
    let second = duplicate(&mut s, copied);
    assert_eq!(current_object(&s, second).name, "Gray Ogre");
    assert_eq!(vanishing(&s, second), vec![StaticAbility::Vanishing(3)]);
    assert_eq!(time_counters(&s, second), 3);
    next_upkeep(&mut s);
    assert_eq!(time_counters(&s, first), 2);
    assert_eq!(time_counters(&s, second), 2);
}

/// Vanishing granted by a continuous effect (layer 6) brings both of its
/// triggers (CR 702.63a), each its own ability of the grant.
#[test]
fn granted_vanishing_triggers_are_distinct_abilities_of_the_grant() {
    let mut s = five_color_setup(&["Flesh Duplicate", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, ogre);
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Object(object)],
        Modification::GrantStatic(Box::new(StaticAbility::Vanishing(0))),
        EffectDuration::EndOfTurn,
    );
    let characteristics = s.game().characteristics(ogre);
    let indices: Vec<_> = characteristics
        .triggered_abilities
        .iter()
        .filter(|trigger| trigger.acquired.is_some())
        .map(|trigger| trigger.slot)
        .collect();
    assert_eq!(indices, vec![0, 1]);
}

/// Declining the copy leaves a 0/0 Flesh Duplicate without vanishing, which
/// dies to state-based actions.
#[test]
fn flesh_duplicate_declined_enters_as_itself_and_dies() {
    let mut s = five_color_setup(&["Flesh Duplicate", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Flesh Duplicate");
    cast_card(&mut s, card);
    resolve_top(&mut s);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(current_object(&s, card).name, "Flesh Duplicate");
}

mod astrid_peth {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{counters, hand},
        play::{activate_first, enter_and_settle, settle},
    };

    const ASTRID: &str = "Astrid Peth";

    #[test]
    fn entering_makes_a_food_and_sacrificing_it_explores_a_land_into_hand() {
        let mut s = five_color_setup(&[ASTRID, "Forest"]);
        pin_top(&mut s, &["Forest"]);
        enter_and_settle(&mut s, ASTRID);
        let astrid = crate::support::inspect::permanent_named(&s, ASTRID);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        let food = crate::support::inspect::permanent_named(&s, "Food Token");
        s.set_player_mana_pool(0, "2");
        let before = hand(&s, 0).len();
        activate_first(&mut s, food);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(counters(&s, astrid), 0);
    }

    /// Ruling 467dbf: an explore instructed for a creature that has since left
    /// the battlefield still reveals and resolves, with no counter to place.
    #[test]
    fn explore_still_happens_after_astrid_has_left_the_battlefield() {
        let mut s = five_color_setup(&[ASTRID, "Forest"]);
        pin_top(&mut s, &["Forest"]);
        enter_and_settle(&mut s, ASTRID);
        let astrid = crate::support::inspect::permanent_named(&s, ASTRID);
        let food = crate::support::inspect::permanent_named(&s, "Food Token");
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, food);
        crate::support::play::spend_colorless(&mut s);
        let astrid_object = s.game().state.permanents[astrid].as_ref().unwrap().object;
        crate::support::game::move_card(
            &mut s,
            astrid_object,
            managym::state::zone::ZoneType::Graveyard,
        );
        let before = hand(&s, 0).len();
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "the land still goes to hand");
    }

    #[test]
    fn exploring_a_nonland_puts_a_counter_on_astrid() {
        let mut s = five_color_setup(&[ASTRID, "Gray Ogre"]);
        pin_top(&mut s, &["Gray Ogre"]);
        enter_and_settle(&mut s, ASTRID);
        let astrid = crate::support::inspect::permanent_named(&s, ASTRID);
        let food = crate::support::inspect::permanent_named(&s, "Food Token");
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, food);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(counters(&s, astrid), 1);
    }

    /// Sacrifice a Food Astrid just made, answering the explore's graveyard
    /// choice, and return the scenario with Astrid's permanent and the top card.
    fn explore_nonland(
        put_into_graveyard: bool,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
        managym::state::game_object::ObjectId,
    ) {
        use crate::support::play::{settle_answering_may, spend_colorless};
        let mut s = five_color_setup(&[ASTRID, "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"])[0];
        enter_and_settle(&mut s, ASTRID);
        let astrid = crate::support::inspect::permanent_named(&s, ASTRID);
        let food = crate::support::inspect::permanent_named(&s, "Food Token");
        s.set_player_mana_pool(0, "2");
        activate_first(&mut s, food);
        spend_colorless(&mut s);
        settle_answering_may(&mut s, put_into_graveyard);
        (s, astrid, top)
    }

    #[test]
    fn a_nonland_may_go_to_the_graveyard_or_stay_on_top() {
        use crate::support::inspect::zone_of;
        use managym::state::zone::ZoneType;
        let (s, astrid, top) = explore_nonland(true);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
        assert_eq!(counters(&s, astrid), 1);
        let (s, astrid, top) = explore_nonland(false);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
        assert_eq!(counters(&s, astrid), 1, "the counter is not optional");
    }

    /// The Clue draws and Astrid explores a land into hand.
    #[test]
    fn sacrificing_a_clue_explores() {
        use crate::support::play::spend_colorless;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&[ASTRID, "Forest"]);
        pin_top(&mut s, &["Forest", "Forest"]);
        s.force_permanent_on_battlefield(0, ASTRID);
        s.game_mut().create_token("token.clue", PlayerId(0));
        s.game_mut().scenario_refresh_priority().unwrap();
        let clue = crate::support::inspect::permanent_named(&s, "Clue Token");
        s.set_player_mana_pool(0, "2");
        let before = hand(&s, 0).len();
        activate_first(&mut s, clue);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            hand(&s, 0).len(),
            before + 2,
            "Clue draw plus the explored land"
        );
    }

    /// A Treasure is neither Clue nor Food: sacrificing it does not explore.
    #[test]
    fn sacrificing_a_treasure_does_not_explore() {
        use managym::{agent::action::Action, state::game_object::PlayerId};
        let mut s = five_color_setup(&[ASTRID, "Forest"]);
        s.allow_priority_floats();
        pin_top(&mut s, &["Forest", "Forest"]);
        s.force_permanent_on_battlefield(0, ASTRID);
        s.game_mut().create_token("token.treasure", PlayerId(0));
        s.game_mut().scenario_refresh_priority().unwrap();
        let treasure = crate::support::inspect::permanent_named(&s, "Treasure Token");
        let before = hand(&s, 0).len();
        activate_first(&mut s, treasure);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
        assert_eq!(hand(&s, 0).len(), before);
    }
}
