use crate::support::{
    game::{
        clear_summoning_sickness, enters_battlefield_with_triggers, five_color_setup,
        five_color_unfunded_setup, move_card, set_counters, Scenario,
    },
    inspect::{counters, counters_of, keywords, permanent, permanent_named, permanent_of},
    play::{
        attack_with, attack_with_group, cast, choose, choose_mode, flicker_permanent, pass_until,
        settle, spend_colorless, stack_departures,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::{AttackTarget, PermanentId, PlayerId, Target},
        permanent::CounterKind,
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

const ARCHNEMESIS: &str = "Archnemesis";

/// Player 0 casts Archnemesis on player 1 (CR 303.4, "Enchant opponent").
fn archnemesis_on_opponent(s: &mut Scenario) -> PermanentId {
    s.set_player_mana_pool(0, "1UB");
    let card = cast(s, ARCHNEMESIS);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(s);
    settle(s);
    let aura = permanent_of(s, card).expect("Archnemesis resolves");
    assert_eq!(permanent(s, aura).attached_player(), Some(PlayerId(1)));
    aura
}

fn archnemesis_game() -> Scenario {
    five_color_unfunded_setup(&[
        ARCHNEMESIS,
        "Gray Ogre",
        "Runeclaw Bear",
        "Ajani, Caller of the Pride",
    ])
}

/// CR 508.3d: attacking the enchanted player with several creatures triggers
/// once; the drain, draw and life gain happen on declaration.
#[test]
fn archnemesis_triggers_once_per_attack_on_the_enchanted_player() {
    let mut s = archnemesis_game();
    archnemesis_on_opponent(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
    for creature in [ogre, bear] {
        clear_summoning_sickness(&mut s, creature);
    }
    let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[ogre, bear]);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    s.assert_life(1, 18);
    s.assert_life(0, 22);
    assert_eq!(
        s.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
        hand + 1
    );
}

/// CR 508.3d: attacking the enchanted player's planeswalker is not
/// attacking the player.
#[test]
fn archnemesis_ignores_attacks_on_a_planeswalker() {
    let mut s = archnemesis_game();
    archnemesis_on_opponent(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    choose(&mut s, |action| {
        matches!(action, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(object)), .. }
            if *permanent == ogre && *object == walker_object)
    });
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        s.decline_attack();
    }
    assert!(s.game().state.stack_objects.is_empty());
    s.assert_life(1, 20);
}

/// "Whenever a player attacks you, you may attach this Aura to that player":
/// the opponent's attack offers the choice, and attaching to the player it
/// already enchants changes nothing (CR 701.3b). A creature attacking its
/// own controller's opponent never drains.
#[test]
fn archnemesis_offers_to_reattach_when_its_player_attacks_and_never_drains_on_that_attack() {
    for mode in [0, 1] {
        let mut s = archnemesis_game();
        let aura = archnemesis_on_opponent(&mut s);
        let bear = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
        clear_summoning_sickness(&mut s, bear);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, bear);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        settle(&mut s);
        assert_eq!(permanent(&s, aura).attached_player(), Some(PlayerId(1)));
        s.assert_life(1, 20);
    }
}

/// CR 303.4 / "Enchant opponent": Archnemesis cannot enchant its own caster.
#[test]
fn archnemesis_cannot_enchant_its_controller() {
    use crate::support::inspect::offered_targets;
    let mut s = archnemesis_game();
    s.set_player_mana_pool(0, "1UB");
    cast(&mut s, ARCHNEMESIS);
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Player(PlayerId(1))));
    assert!(!targets.contains(&Target::Player(PlayerId(0))));
}

/// Council of Reeds exempts creatures you control from the legend rule, so a second copy stays.
#[test]
fn council_of_reeds_lets_legendary_creatures_coexist() {
    use crate::support::play::{enter_and_settle, settle};
    let mut s = five_color_setup(&["Council of Reeds"]);
    s.force_permanent_on_battlefield(0, "Council of Reeds");
    enter_and_settle(&mut s, "Council of Reeds");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Council of Reeds").len(),
        2
    );
}

/// Doctor Doom's tap ability draws a card and costs 1 life.
#[test]
fn doctor_doom_unrivaled_draws_and_loses_life_when_tapped() {
    use crate::support::play::{activate_first, settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Doctor Doom, Unrivaled"]);
    let doom = s.force_permanent_on_battlefield(0, "Doctor Doom, Unrivaled");
    clear_summoning_sickness(&mut s, doom);
    let hand = s.zone_size(0, ZoneType::Hand);
    let life = s.game().state.players[0].life;
    activate_first(&mut s, doom);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.game().state.players[0].life, life - 1);
}

/// CR 104.2b: Doom's "then if your library has no cards" win happens during resolution,
/// even at 1 life (drawing the last card and paying the life) or with nothing left to draw.
#[test]
fn doctor_doom_unrivaled_wins_with_an_empty_library_even_at_zero_life() {
    use crate::support::game::shorten_library;
    use crate::support::play::{activate_first, settle};
    for keep in [1usize, 0] {
        let mut s = five_color_setup(&["Doctor Doom, Unrivaled"]);
        let doom = s.force_permanent_on_battlefield(0, "Doctor Doom, Unrivaled");
        clear_summoning_sickness(&mut s, doom);
        shorten_library(&mut s, 0, keep);
        s.game_mut().state.players[0].life = 1;
        activate_first(&mut s, doom);
        settle(&mut s);
        s.assert_game_over();
        s.assert_winner(0);
    }
}

/// Doom does not win while the library still has cards.
#[test]
fn doctor_doom_unrivaled_does_not_win_with_cards_left() {
    use crate::support::game::shorten_library;
    use crate::support::play::{activate_first, settle};
    let mut s = five_color_setup(&["Doctor Doom, Unrivaled"]);
    let doom = s.force_permanent_on_battlefield(0, "Doctor Doom, Unrivaled");
    clear_summoning_sickness(&mut s, doom);
    shorten_library(&mut s, 0, 3);
    activate_first(&mut s, doom);
    settle(&mut s);
    assert!(!s.game().is_game_over());
}

/// Council of Reeds copies itself at beginning of combat only after a noncreature spell;
/// the copy and original coexist (the legend rule is off for creatures you control).
#[test]
fn council_of_reeds_copies_itself_only_after_a_noncreature_spell() {
    use managym::state::game_object::PlayerId;
    for (spell, copies) in [("Lightning Bolt", 2usize), ("Gray Ogre", 1)] {
        let mut s = five_color_setup(&["Council of Reeds", spell]);
        s.force_permanent_on_battlefield(0, "Council of Reeds");
        cast(&mut s, spell);
        if spell == "Lightning Bolt" {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        }
        settle(&mut s);
        s.advance_to_step(StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Council of Reeds").len(),
            copies,
            "{spell}"
        );
    }
}

mod sauron {
    use super::*;
    use managym::flow::turn::StepKind;
    use managym::state::permanent::CounterKind;

    fn attack_with_sauron(s: &mut Scenario, mode: usize) {
        let sauron = s.force_permanent_on_battlefield(0, "Sauron, Dino Devotee");
        clear_summoning_sickness(s, sauron);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(s, sauron);
        choose_mode(s, mode);
    }

    /// Cure Cancer: gain 3 life.
    #[test]
    fn the_first_mode_gains_three_life() {
        let mut s = five_color_setup(&["Sauron, Dino Devotee"]);
        let before = s.game().state.players[0].life;
        attack_with_sauron(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].life, before + 3);
    }

    /// The saurian counter makes another creature a green Dinosaur 5/5 for as
    /// long as it has the counter (CR 611.2b), and removing it ends the effect.
    #[test]
    fn the_second_mode_turns_another_creature_into_a_dinosaur_until_the_counter_leaves() {
        use managym::state::mana::Color;
        let mut s = five_color_setup(&["Sauron, Dino Devotee", "Steel Hellkite"]);
        let dragon = s.force_permanent_on_battlefield(0, "Steel Hellkite");
        set_counters(&mut s, dragon, CounterKind::PlusOnePlusOne, 1);
        attack_with_sauron(&mut s, 1);
        assert!(!s.choose_target(Target::Permanent(permanent_named(
            &s,
            "Sauron, Dino Devotee"
        ))));
        assert!(s.choose_target(Target::Permanent(dragon)));
        settle(&mut s);
        assert_eq!(counters_of(&s, dragon, CounterKind::Saurian), 1);
        let view = s.game().characteristics(dragon);
        assert_eq!(view.pt(), (6, 6));
        assert_eq!(view.colors, [Color::Green].into());
        assert!(view.types.is_artifact() && view.keywords.has(Keyword::Flying));
        assert!(view.subtypes.iter().any(|t| t == "Dinosaur"));
        assert!(!view.subtypes.iter().any(|t| t == "Dragon"));
        set_counters(&mut s, dragon, CounterKind::Saurian, 0);
        let restored = s.game().characteristics(dragon);
        assert!(restored.subtypes.iter().any(|t| t == "Dragon"));
        assert!(restored.colors.is_empty());
    }

    /// The enters trigger offers the same modes: Cure Cancer gains 3 life.
    #[test]
    fn entering_the_battlefield_also_offers_the_modes() {
        use crate::support::game::enters_battlefield_with_triggers;
        let mut s = five_color_setup(&["Sauron, Dino Devotee"]);
        let before = s.game().state.players[0].life;
        enters_battlefield_with_triggers(&mut s, 0, "Sauron, Dino Devotee");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].life, before + 3);
    }

    /// CR 611.2b: re-adding a saurian counter after the effect ended does not revive it.
    #[test]
    fn re_adding_the_counter_does_not_restore_the_ended_effect() {
        let mut s = five_color_setup(&["Sauron, Dino Devotee", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        attack_with_sauron(&mut s, 1);
        s.choose_target_named("Gray Ogre");
        settle(&mut s);
        set_counters(&mut s, ogre, CounterKind::Saurian, 0);
        set_counters(&mut s, ogre, CounterKind::Saurian, 1);
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }
}

mod queen_mother_ramonda {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{enter_and_settle, offers_attack},
    };
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    fn opponent_offers_attack(monarch: Option<usize>, attacker: &str) -> bool {
        let mut s = five_color_setup(&["Queen Mother Ramonda", attacker]);
        enter_and_settle(&mut s, "Queen Mother Ramonda");
        s.game_mut().state.monarch = monarch.map(PlayerId);
        let attacker = s.force_permanent_on_battlefield(1, attacker);
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        offers_attack(&mut s, attacker)
    }

    #[test]
    fn enters_and_makes_you_the_monarch() {
        let mut s = five_color_setup(&["Queen Mother Ramonda"]);
        enter_and_settle(&mut s, "Queen Mother Ramonda");
        assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    }

    #[test]
    fn small_creatures_cannot_attack_you_while_you_are_the_monarch() {
        assert!(!opponent_offers_attack(Some(0), "Gray Ogre"));
    }

    #[test]
    fn power_three_creatures_can_still_attack_you() {
        assert!(opponent_offers_attack(Some(0), "Renegade Rallier"));
    }

    #[test]
    fn small_creatures_can_attack_once_you_lose_the_monarchy() {
        assert!(opponent_offers_attack(Some(1), "Gray Ogre"));
    }
}
