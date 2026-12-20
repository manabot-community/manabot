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

const BATROC: &str = "Batroc the Leaper";

/// Cast Batroc paying Multikicker `kicks` times (CR 702.33c) and stop at the
/// ETB trigger's target announcement, or at a settled board when X is 0.
fn cast_batroc(s: &mut Scenario, kicks: u8) {
    use crate::support::{game::move_to_hand, play::cast_card};
    s.set_player_mana_pool(0, &format!("1R{}", "C".repeat(2 * usize::from(kicks))));
    let batroc = move_to_hand(s, BATROC);
    cast_card(s, batroc);
    if kicks > 0 {
        choose(
            s,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == usize::from(kicks)),
        );
        pass_until(s, ActionSpaceKind::ChooseTarget);
    } else {
        settle(s);
    }
}

#[test]
fn batroc_the_leaper_unkicked_is_a_two_two_with_no_targets() {
    let mut s = five_color_setup(&[BATROC]);
    s.advance_to_active_step(0, StepKind::Main);
    cast_batroc(&mut s, 0);
    let batroc = permanent_named(&s, BATROC);
    assert_eq!(counters(&s, batroc), 0);
    s.assert_life(1, 20);
}

#[test]
fn batroc_the_leaper_kicked_twice_hits_up_to_two_targets_for_its_power() {
    let mut s = five_color_setup(&[BATROC, "Gray Ogre", "Craw Wurm"]);
    s.advance_to_active_step(0, StepKind::Main);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_batroc(&mut s, 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(
        !s.choose_target(Target::Permanent(wurm)),
        "a third target exceeds X = 2"
    );
    settle(&mut s);
    let batroc = permanent_named(&s, BATROC);
    assert_eq!(counters(&s, batroc), 2);
    s.assert_life(1, 16);
    assert!(s.game().permanent_object(ogre).is_none());
}

/// "Up to X targets": with X = 2, choosing one target and declining the rest
/// hits only that target; declining at once hits nothing (CR 601.2c).
#[test]
fn batroc_the_leaper_may_choose_fewer_targets_than_x() {
    for choose_ogre in [true, false] {
        let mut s = five_color_setup(&[BATROC, "Gray Ogre"]);
        s.advance_to_active_step(0, StepKind::Main);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_batroc(&mut s, 2);
        if choose_ogre {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(counters(&s, permanent_named(&s, BATROC)), 2);
        s.assert_life(1, 20);
        assert_eq!(s.game().permanent_object(ogre).is_none(), choose_ogre);
    }
}

/// Damage equals Batroc's power as the trigger resolves: a counter added
/// meanwhile counts, and if he has left the battlefield his last-known power
/// is used (CR 608.2h).
#[test]
fn batroc_the_leaper_damage_uses_live_then_last_known_power() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    for (removed, life) in [(false, 15), (true, 16)] {
        let mut s = five_color_setup(&[BATROC]);
        s.advance_to_active_step(0, StepKind::Main);
        cast_batroc(&mut s, 2);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        let batroc = permanent_named(&s, BATROC);
        if removed {
            let card = crate::support::inspect::card_of(&s, batroc);
            move_card(&mut s, card, ZoneType::Graveyard);
        } else {
            set_counters(&mut s, batroc, CounterKind::PlusOnePlusOne, 3);
        }
        settle(&mut s);
        s.assert_life(1, life);
    }
}

/// A flickered Batroc returns unkicked: no counters and no targets (CR 400.7).
#[test]
fn batroc_the_leaper_flickered_forgets_its_kicks() {
    let mut s = five_color_setup(&[BATROC, "Gray Ogre", "Unsummon"]);
    s.advance_to_active_step(0, StepKind::Main);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast_batroc(&mut s, 2);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    s.assert_life(1, 16);
    let batroc = permanent_named(&s, BATROC);
    s.set_player_mana_pool(0, "U");
    flicker_permanent(&mut s, batroc);
    settle(&mut s);
    assert_eq!(counters(&s, permanent_named(&s, BATROC)), 0);
    s.assert_life(1, 16);
}

mod the_fantasticar {
    use crate::support::{
        game::{five_color_setup, Scenario},
        inspect::permanent_named,
        play::{cast, choose_mode, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    const NAME: &str = "The Fantasticar";

    fn is_creature(s: &Scenario) -> bool {
        let id = permanent_named(s, NAME);
        s.game().characteristics(id).types.is_creature()
    }

    fn cast_ritual(s: &mut Scenario, choices: &[usize]) {
        s.set_player_mana_pool(0, "B");
        cast(s, "Dark Ritual");
        resolve_choices(s, choices);
    }

    fn resolve_choices(s: &mut Scenario, choices: &[usize]) {
        for &mode in choices {
            pass_until(s, ActionSpaceKind::Modal);
            choose_mode(s, mode);
        }
        settle(s);
    }

    const ACCEPT: usize = 0;
    const DECLINE: usize = 1;

    #[test]
    fn the_fantasticar_animates_on_a_noncreature_cast_only_when_accepted() {
        for mode in [ACCEPT, DECLINE] {
            let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
            s.force_permanent_on_battlefield(0, NAME);
            assert!(!is_creature(&s));
            cast_ritual(&mut s, &[mode]);
            assert_eq!(is_creature(&s), mode == ACCEPT);
        }
    }

    /// The fourth noncreature spell of the turn may sacrifice the Fantasticar
    /// for four 4/4 flying haste Constructs; creature spells never count.
    #[test]
    fn the_fantasticar_trades_itself_for_four_constructs_on_the_fourth_noncreature_spell() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, NAME);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Gray Ogre");
        assert_eq!(s.game().state.stack_objects.len(), 1);
        settle(&mut s);
        for _ in 0..3 {
            cast_ritual(&mut s, &[DECLINE]);
        }
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 1);
        assert_eq!(constructs(&s), 0);
        cast_ritual(&mut s, &[ACCEPT, ACCEPT]);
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
    fn declining_the_fourth_spell_sacrifice_keeps_the_car_without_a_fifth_spell_offer() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual", "Cabal Ritual"]);
        s.force_permanent_on_battlefield(0, NAME);
        for _ in 0..3 {
            cast_ritual(&mut s, &[DECLINE]);
        }
        cast_ritual(&mut s, &[DECLINE, DECLINE]);
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 1);
        assert_eq!(constructs(&s), 0);

        s.set_player_mana_pool(0, "1B");
        cast(&mut s, "Cabal Ritual");
        assert_eq!(
            s.game().state.stack_objects.len(),
            2,
            "only animation triggers"
        );
        resolve_choices(&mut s, &[ACCEPT]);
        assert!(is_creature(&s));
        assert_eq!(constructs(&s), 0);
    }

    #[test]
    fn losing_the_fantasticar_before_the_trigger_resolves_makes_no_constructs() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
        let car = s.force_permanent_on_battlefield(0, NAME);
        for _ in 0..3 {
            cast_ritual(&mut s, &[DECLINE]);
        }
        s.set_player_mana_pool(0, "B");
        cast(&mut s, "Dark Ritual");
        pass_until(&mut s, ActionSpaceKind::Priority);
        let card = crate::support::inspect::card_of(&s, car);
        crate::support::game::move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(constructs(&s), 0);
    }

    #[test]
    fn entering_after_three_noncreature_spells_still_counts_the_fourth() {
        let mut s = five_color_setup(&[NAME, "Dark Ritual"]);
        for _ in 0..3 {
            cast(&mut s, "Dark Ritual");
            settle(&mut s);
        }
        s.force_permanent_on_battlefield(0, NAME);
        cast_ritual(&mut s, &[ACCEPT, ACCEPT]);
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), 0);
        assert_eq!(constructs(&s), 4);
    }
}

mod mister_fantastic {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    const MISTER: &str = "Mister Fantastic";

    #[test]
    fn draws_at_beginning_of_combat_only_after_a_noncreature_spell() {
        for (spell, draws) in [("Lightning Bolt", 1usize), ("Gray Ogre", 0)] {
            let mut s = five_color_setup(&[MISTER, spell, "Forest"]);
            s.force_permanent_on_battlefield(0, MISTER);
            cast(&mut s, spell);
            if spell == "Lightning Bolt" {
                assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
            }
            settle(&mut s);
            let hand = s.zone_size(0, ZoneType::Hand);
            s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + draws, "{spell}");
        }
        let _ = (activate, clear_summoning_sickness);
    }

    /// Copying Mister Fantastic's own draw trigger twice draws three cards.
    #[test]
    fn copies_a_triggered_ability_twice() {
        let mut s = five_color_setup(&[MISTER, "Lightning Bolt", "Forest"]);
        let mister = s.force_permanent_on_battlefield(0, MISTER);
        clear_summoning_sickness(&mut s, mister);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        settle(&mut s);
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "WURG");
        activate(&mut s, mister, 0);
        for _ in 0..8 {
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                s.step_action(0);
            } else {
                break;
            }
        }
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3);
    }
}
