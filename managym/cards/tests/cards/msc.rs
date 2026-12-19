use crate::support::{
    game::{
        clear_summoning_sickness, enters_battlefield_with_triggers, five_color_setup, move_card,
        Scenario,
    },
    inspect::{counters, keywords, permanent_named},
    play::{attack_with, choose, flicker_permanent, pass_until, settle, stack_departures},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{AttackTarget, PermanentId, PlayerId, Target},
        zone::ZoneType,
    },
};

const OKOYE: &str = "Okoye, Mighty and Adored";

#[test]
fn okoye_mighty_and_adored_crowns_each_controller_on_entry() {
    let mut s = five_color_setup(&[OKOYE]);
    for seat in [0, 1] {
        enters_battlefield_with_triggers(&mut s, seat, OKOYE);
        stack_departures(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.monarch, Some(PlayerId(seat)));
    }
}

fn choose_at_combat(s: &mut Scenario, seat: usize, target: PermanentId) {
    s.advance_to_active_step(seat, StepKind::BeginningOfCombat);
    pass_until(s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(target)));
}

fn watched(seat: usize) -> (Scenario, PermanentId) {
    let mut s = five_color_setup(&[
        OKOYE,
        "Gray Ogre",
        "Unsummon",
        "Chandra, Chill of Compliance",
        "Seize the Day",
    ]);
    s.advance_to_active_step(seat, StepKind::Main);
    let okoye = s.force_permanent_on_battlefield(seat, OKOYE);
    let ogre = s.force_permanent_on_battlefield(seat, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.game_mut().state.monarch = Some(PlayerId(seat));
    choose_at_combat(&mut s, seat, ogre);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    let source = s.game().permanent_object(okoye).unwrap();
    move_card(&mut s, source, ZoneType::Graveyard);
    s.game_mut().state.monarch = Some(PlayerId(1 - seat));
    (s, ogre)
}

fn assert_bonus(s: &Scenario, id: PermanentId, expected: bool) {
    for keyword in [Keyword::DoubleStrike, Keyword::Trample] {
        assert_eq!(keywords(s, id).has(keyword), expected, "{keyword:?}");
    }
}

#[test]
fn okoye_checks_the_crown_at_declaration_and_outlives_her_source() {
    for seat in [0, 1] {
        let (mut s, ogre) = watched(seat);
        s.advance_to_step(StepKind::DeclareAttackers);
        for monarch in [None, Some(PlayerId(seat))] {
            let mut miss = s.clone();
            miss.game_mut().state.monarch = monarch;
            attack_with(&mut miss, ogre);
            assert!(miss.game().state.stack_objects.is_empty());
            assert_bonus(&miss, ogre, false);
        }
        attack_with(&mut s, ogre);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        let mut changed = s.clone();
        changed.game_mut().state.monarch = Some(PlayerId(seat));
        settle(&mut changed);
        assert_bonus(&changed, ogre, true);

        settle(&mut s);
        assert_bonus(&s, ogre, true);
        s.advance_to_step(StepKind::CombatDamage);
        assert_eq!(
            managym::agent::observation::Observation::for_player(s.game(), PlayerId(seat))
                .turn
                .step,
            StepKind::FirstStrikeCombatDamage
        );
        s.assert_life(1 - seat, 17);
        settle(&mut s);
        assert_eq!(s.game().state.monarch, Some(PlayerId(seat)));
        s.advance_to_step(StepKind::EndOfCombat);
        s.assert_life(1 - seat, 14);
        s.advance_to_active_step(1 - seat, StepKind::Main);
        assert_bonus(&s, ogre, false);
        assert_eq!(counters(&s, ogre), 1);
        assert!(s.game().state.delayed_triggers.is_empty());
    }
}

#[test]
fn okoye_can_target_herself_or_an_opponent_and_requires_a_legal_target() {
    let mut s = five_color_setup(&[OKOYE, "Gray Ogre"]);
    let okoye = s.force_permanent_on_battlefield(0, OKOYE);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    for target in [okoye, ogre] {
        let mut line = s.clone();
        choose_at_combat(&mut line, 0, target);
        let mut gone = line.clone();
        let object = gone.game().permanent_object(target).unwrap();
        move_card(&mut gone, object, ZoneType::Exile);
        settle(&mut gone);
        assert!(gone.game().state.delayed_triggers.is_empty());
        settle(&mut line);
        assert_eq!(counters(&line, target), 1);
        assert_eq!(
            line.game().state.delayed_triggers[0].remembered[0].object,
            object
        );
    }
}

#[test]
fn okoye_ignores_another_ogre_and_a_planeswalker() {
    let (mut s, ogre) = watched(0);
    let mut other = s.clone();
    let twin = other.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut other, twin);
    other.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut other, twin);
    assert!(other.game().state.stack_objects.is_empty());

    let token = other
        .game_mut()
        .create_token_attacking(
            "token.soldier",
            PlayerId(0),
            AttackTarget::Player(PlayerId(1)),
        )
        .unwrap();
    other.game_mut().scenario_refresh_priority().unwrap();
    assert!(other.game().state.pending_triggers.is_empty());
    assert_bonus(&other, token, false);

    let walker = s.force_permanent_on_battlefield(1, "Chandra, Chill of Compliance");
    crate::support::game::set_counters(
        &mut s,
        walker,
        managym::state::permanent::CounterKind::Loyalty,
        3,
    );
    let object = s.game().permanent_object(walker).unwrap();
    s.advance_to_step(StepKind::DeclareAttackers);
    choose(
        &mut s,
        |action| matches!(action, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(id)), .. } if *permanent == ogre && *id == object),
    );
    assert!(s.game().state.stack_objects.is_empty());
    assert_bonus(&s, ogre, false);
}

#[test]
fn okoye_does_not_follow_a_blink_before_declaration_or_resolution() {
    for stacked in [false, true] {
        let (mut s, ogre) = watched(0);
        let old = s.game().permanent_object(ogre).unwrap();
        if stacked {
            s.advance_to_step(StepKind::DeclareAttackers);
            attack_with(&mut s, ogre);
            assert_eq!(s.game().state.stack_objects.len(), 1);
        }
        s.set_player_mana_pool(0, "U");
        flicker_permanent(&mut s, ogre);
        settle(&mut s);
        let returned = permanent_named(&s, "Gray Ogre");
        assert_ne!(s.game().permanent_object(returned).unwrap(), old);
        if !stacked {
            clear_summoning_sickness(&mut s, returned);
            s.advance_to_step(StepKind::DeclareAttackers);
            attack_with(&mut s, returned);
            assert!(s.game().state.stack_objects.is_empty());
        }
        assert_bonus(&s, returned, false);
    }
}

#[test]
fn okoye_watches_again_in_an_extra_combat_after_trampling_twice() {
    use crate::support::play::cast;

    let (mut s, ogre) = watched(0);
    let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    settle(&mut s);
    s.advance_to_step(StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_until(
        |s| s.game().state.permanents[blocker].is_none(),
        "first strike kills the blocker".into(),
    );
    s.assert_life(1, 19);
    settle(&mut s);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    s.advance_to_step(StepKind::EndOfCombat);
    s.assert_life(1, 16);

    s.advance_to_step(StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Seize the Day");
    settle(&mut s);
    s.game_mut().state.monarch = Some(PlayerId(1));
    s.advance_to_step(StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(counters(&s, ogre), 1);
}

mod the_fantasticar {
    use crate::support::{
        game::{five_color_setup, Scenario},
        inspect::permanent_named,
        play::{cast, choose_mode, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    const NAME: &str = "The Fantasticar";

    fn is_creature(s: &Scenario) -> bool {
        let id = permanent_named(s, NAME);
        s.game().characteristics(id).types.is_creature()
    }

    /// Cast Dark Ritual (a noncreature spell), then answer every "you may"
    /// with `accept`.
    fn cast_noncreature(s: &mut Scenario, accept: bool) {
        cast_spell(s, "Dark Ritual", "B", accept);
    }

    fn cast_spell(s: &mut Scenario, name: &str, pool: &str, accept: bool) {
        s.set_player_mana_pool(0, pool);
        cast(s, name);
        for _ in 0..8 {
            match s.action_space().kind {
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => return,
                ActionSpaceKind::Modal => choose_mode(s, if accept { 0 } else { 1 }),
                _ => s.step_action(0),
            }
        }
        settle(s);
    }

    #[test]
    fn the_fantasticar_animates_on_a_noncreature_cast_only_when_accepted() {
        for accept in [true, false] {
            let mut s = five_color_setup(&[NAME, "Dark Ritual", "Gray Ogre"]);
            s.force_permanent_on_battlefield(0, NAME);
            assert!(!is_creature(&s));
            cast_noncreature(&mut s, accept);
            assert_eq!(is_creature(&s), accept);
        }
    }

    /// The fourth noncreature spell of the turn may sacrifice the Fantasticar
    /// for four 4/4 flying haste Constructs; creature spells never count.
    #[test]
    fn the_fantasticar_trades_itself_for_four_constructs_on_the_fourth_noncreature_spell() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, NAME);
        cast_spell(&mut s, "Gray Ogre", "2R", false);
        for _ in 0..3 {
            cast_noncreature(&mut s, false);
        }
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Construct Token").len(),
            0
        );
        cast_noncreature(&mut s, true);
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 0);
        let constructs = s.battlefield_permanents_named(0, "Construct Token");
        assert_eq!(constructs.len(), 4);
        let kw = crate::support::inspect::keywords(&s, constructs[0]);
        assert!(kw.has(managym::state::card::Keyword::Flying));
        assert!(kw.has(managym::state::card::Keyword::Haste));
    }

    fn constructs(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Construct Token").len()
    }

    #[test]
    fn declining_the_sacrifice_keeps_the_fantasticar_and_makes_no_constructs() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
        s.force_permanent_on_battlefield(0, NAME);
        for _ in 0..4 {
            cast_noncreature(&mut s, false);
        }
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 1);
        assert_eq!(constructs(&s), 0);
    }

    #[test]
    fn a_fifth_noncreature_spell_does_not_offer_the_sacrifice_again() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual", "Cabal Ritual"]);
        s.force_permanent_on_battlefield(0, NAME);
        for _ in 0..4 {
            cast_noncreature(&mut s, false);
        }
        cast_spell(&mut s, "Cabal Ritual", "1B", true);
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 1);
        assert_eq!(constructs(&s), 0);
    }

    #[test]
    fn losing_the_fantasticar_before_the_trigger_resolves_makes_no_constructs() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
        let car = s.force_permanent_on_battlefield(0, NAME);
        for _ in 0..3 {
            cast_noncreature(&mut s, false);
        }
        s.set_player_mana_pool(0, "B");
        cast(&mut s, "Dark Ritual");
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        let card = crate::support::inspect::card_of(&s, car);
        crate::support::game::move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
        for _ in 0..8 {
            if s.action_space().kind == ActionSpaceKind::Modal {
                choose_mode(&mut s, 0);
            } else {
                s.step_action(0);
            }
            if s.game().state.stack_objects.is_empty() {
                break;
            }
        }
        settle(&mut s);
        assert_eq!(constructs(&s), 0);
    }

    #[test]
    fn entering_after_three_noncreature_spells_still_counts_the_fourth() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
        for _ in 0..3 {
            cast_noncreature(&mut s, false);
        }
        s.force_permanent_on_battlefield(0, NAME);
        cast_noncreature(&mut s, true);
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 0);
        assert_eq!(constructs(&s), 4);
    }
}
