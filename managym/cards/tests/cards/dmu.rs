//! Tests for cards filed in `src/dmu.rs`, in card order.
use crate::support::game::five_color_setup;
use managym::agent::action::Action;
use managym::agent::action::ActionSpaceKind;
use managym::state::game_object::PlayerId;

/// Tolarian Terror costs {1} less for each instant and sorcery card in its
/// caster's graveyard, and no less for a creature card there.
#[test]
fn tolarian_terror_costs_less_per_instant_and_sorcery_in_the_graveyard() {
    use crate::support::game::plant_in_graveyard;
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable},
    };
    use managym::state::player::ManaPayment;
    let mut s = five_color_unfunded_setup(&[
        "Tolarian Terror",
        "Lightning Strike",
        "Consider",
        "Gray Ogre",
    ]);
    force_lands(&mut s, 0, "Island", 5);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let terror = force_new_card_in_hand(&mut s, 0, "Tolarian Terror");
    plant_in_graveyard(&mut s, 0, "Lightning Strike");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    assert!(!castable(&mut s, terror), "one instant: {{5}}{{U}}");
    plant_in_graveyard(&mut s, 0, "Consider");
    assert!(castable(&mut s, terror), "two spells: {{4}}{{U}}");
    cast_card(&mut s, terror);
    assert_eq!(top_spell(&s).spent.total(), 5);
}

#[test]
fn tolarian_terror_reduces_the_adjusted_cost_to_no_less_than_blue() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::top_spell,
        play::{cast_card, castable},
    };
    use managym::state::{
        ability::Condition, card::AlternativeCost, mana::ManaCost, player::ManaPayment,
    };
    let mut s = five_color_unfunded_setup(&[
        "Tolarian Terror",
        "Consider",
        "Lightning Strike",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Consider");
        plant_in_graveyard(&mut s, 0, "Lightning Strike");
    }
    let terror = force_new_card_in_hand(&mut s, 0, "Tolarian Terror");
    s.set_player_mana_pool(0, "8");
    assert!(!castable(&mut s, terror));
    let mut printed = s.clone();
    printed.set_player_mana_pool(0, "U");
    cast_card(&mut printed, terror);
    assert_eq!(top_spell(&printed).spent.total(), 1);

    use managym::state::{
        cost_modification::{CostModification, CostSubject},
        predicate::CardPredicate,
    };
    let taxer = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let taxer = crate::support::inspect::card_of(&s, taxer);
    s.game_mut().state[taxer]
        .statics
        .push(CostModification::increase(CostSubject::spells(CardPredicate::creature()), 8).into());
    s.game_mut().state[terror]
        .alternative_costs
        .push(AlternativeCost::pay_mana(
            ManaCost::parse("{1}{U}"),
            Condition::YourTurn,
        ));
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, terror);
    assert_eq!(top_spell(&s).spent.total(), 2);
    assert_eq!(s.game().state[top_spell(&s).object].mana_value_with_x(0), 7);
}

/// Ward {2}: an opponent's spell aimed at Tolarian Terror is countered unless
/// that player pays {2}.
#[test]
fn tolarian_terror_ward_counters_a_spell_unless_two_is_paid() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_lands},
        inspect::permanent,
        play::cast_only,
    };
    use managym::{
        agent::action::{ActionSpaceKind, ActionType},
        flow::turn::StepKind,
        state::game_object::PlayerId,
    };
    for pay in [false, true] {
        let mut s = five_color_unfunded_setup(&["Tolarian Terror", "Lightning Strike"]);
        let terror = s.force_permanent_on_battlefield(0, "Tolarian Terror");
        force_lands(&mut s, 1, "Mountain", 4);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        s.force_card_in_hand(1, "Lightning Strike");
        s.advance_to_active_step(1, StepKind::Main);
        cast_only(&mut s);
        s.choose_target_named("Tolarian Terror");
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(s.take_action_by_type(if pay {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        s.pass_priority();
        s.pass_priority();
        assert_eq!(permanent(&s, terror).damage, if pay { 3 } else { 0 });
    }
}

/// Garna asks whether the other creature was attacking as it last existed
/// (CR 603.10a): an attacker that dies in combat draws a card; a creature
/// that dies outside combat, or beside Garna in one event, deals 1 damage to
/// each opponent. Both seats see the departed creature's attacking status on
/// the stacked trigger, and the acting seat's text says so.
#[test]
fn garna_draws_for_a_dying_attacker_and_pings_otherwise() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::hand,
        play::{attack_with, bolt, cast, pass_until, settle},
    };
    use managym::{
        agent::{
            action::{Action, ActionSpaceKind},
            observation::Observation,
        },
        state::{game_object::PlayerId, player::ManaPayment},
    };
    let stacked = |s: &crate::support::game::Scenario| {
        [PlayerId(0), PlayerId(1)].map(|viewer| {
            Observation::for_player(s.game(), viewer)
                .continuation
                .into_iter()
                .find(|frame| frame.kind == 3)
                .expect("Garna's trigger")
                .effect_execution
        })
    };
    // An attacker blocked and killed in combat.
    let mut s = five_color_setup(&[
        "Garna, Bloodfist of Keld",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Garna, Bloodfist of Keld");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    clear_summoning_sickness(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    let block = s
        .action_space()
        .actions
        .iter()
        .position(|a| {
            matches!(a, Action::DeclareBlocker { blocker, attacker: Some(at), .. }
                if *blocker == giant && *at == ogre)
        })
        .unwrap();
    s.step_action(block);
    s.advance_until(
        |s| !s.game().state.stack_objects.is_empty(),
        "Garna's trigger".into(),
    );
    let attacking = stacked(&s);
    assert!(attacking.iter().all(|tokens| !tokens.is_empty()));
    assert_eq!(attacking[0], attacking[1], "public last known information");
    let text = s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .pending
        .join(" ");
    assert!(text.contains("attacking"), "{text}");
    let before = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    s.assert_life(1, 20);

    // A creature that was not attacking.
    let mut s = five_color_setup(&["Garna, Bloodfist of Keld", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Garna, Bloodfist of Keld");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    bolt(&mut s, ogre);
    let resting = stacked(&s);
    assert_ne!(resting[0], attacking[0]);
    let text = s
        .game()
        .decision_context(PlayerId(0))
        .unwrap()
        .pending
        .join(" ");
    assert!(!text.contains("attacking"), "{text}");
    let before = hand(&s, 0).len();
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before);
    s.assert_life(1, 19);

    // Garna dying beside another creature still sees it die (CR 603.10a),
    // and does not trigger for itself.
    let mut s = five_color_setup(&["Garna, Bloodfist of Keld", "Gray Ogre", "Fumigate"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Garna, Bloodfist of Keld");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Fumigate");
    s.advance_until(
        |s| s.game().state.stack_objects.len() == 1,
        "one Garna trigger".into(),
    );
    settle(&mut s);
    s.assert_life(1, 19);
    s.assert_life(0, 22);
}

#[test]
fn bite_down_binds_both_targets_and_damages_loyalty() {
    use crate::support::game::five_color_setup;
    use crate::support::game::move_card;
    use crate::support::inspect::card_of;
    use crate::support::inspect::permanent_of;
    use crate::support::play::settle;
    use crate::support::{
        game::{force_new_card_in_hand, set_counters},
        inspect::counters_of,
        play::cast_card,
    };
    use managym::state::zone::ZoneType;
    use managym::state::{
        card::{CardType, CardTypes},
        permanent::CounterKind,
        player::ManaPayment,
    };
    let mut s = five_color_setup(&["Bite Down", "Gray Ogre", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let source = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = card_of(&s, walker);
    s.game_mut().state[card].types = CardTypes::new([CardType::Planeswalker]);
    set_counters(&mut s, walker, CounterKind::Loyalty, 5);
    let spell = force_new_card_in_hand(&mut s, 0, "Bite Down");
    cast_card(&mut s, spell);
    s.choose_target_named("Gray Ogre");
    s.choose_target_named("Hill Giant");
    let pending = s.game().clone();
    for blink in [None, Some(source), Some(walker)] {
        *s.game_mut() = pending.clone();
        set_counters(&mut s, source, CounterKind::PlusOnePlusOne, 1);
        let mut victim = walker;
        if let Some(id) = blink {
            let card = card_of(&s, id);
            let moved = move_card(&mut s, card, ZoneType::Exile);
            let returned = move_card(&mut s, moved, ZoneType::Battlefield);
            if id == walker {
                victim = permanent_of(&s, returned).unwrap();
                set_counters(&mut s, victim, CounterKind::Loyalty, 5);
            }
        }
        settle(&mut s);
        assert_eq!(
            counters_of(&s, victim, CounterKind::Loyalty),
            if blink.is_some() { 5 } else { 2 }
        );
    }
}

#[test]
fn token_producer_resolute_reinforcements() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Resolute Reinforcements"]);
    enter_and_settle(&mut s, "Resolute Reinforcements");
    crate::assert_creature_tokens(
        &s,
        "Soldier",
        1,
        (1, 1),
        &[managym::state::mana::Color::White],
        &[],
    );
}

#[test]
fn printed_creature_magnigoth_sentry() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Magnigoth Sentry", 4, 4, &[Keyword::Reach]);
}

#[test]
fn foundations_permanent_balmor_battlemage_captain() {
    use crate::support::game::five_color_setup;
    use crate::support::play::play_and_settle;
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Balmor, Battlemage Captain", "Gray Ogre", "Scout's Warning"]);
    let source = s.force_permanent_on_battlefield(0, "Balmor, Battlemage Captain");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    play_and_settle(&mut s, "Scout's Warning");
    assert_eq!(s.game().characteristics(source).pt(), (2, 3));
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 2));
    for id in [source, ogre] {
        assert!(s.game().characteristics(id).keywords.has(Keyword::Trample));
    }
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    assert!(!s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Trample));
}

#[test]
fn balmor_resolves_above_its_spell_and_locks_in_its_creatures() {
    use crate::support::{
        game::{animate, force_new_card_in_hand, response_priority_setup},
        inspect::{keywords, zone_of},
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::{card::Keyword, zone::ZoneType};
    let mut s = response_priority_setup(&[
        "Balmor, Battlemage Captain",
        "Consider",
        "Counterspell",
        "Gray Ogre",
        "Sol Ring",
    ]);
    let balmor = s.force_permanent_on_battlefield(0, "Balmor, Battlemage Captain");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.set_player_mana_pool(0, "U");
    s.set_player_mana_pool(1, "UU");
    let spell = force_new_card_in_hand(&mut s, 0, "Consider");
    cast_card(&mut s, spell);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    let mut uncountered = s.clone();
    resolve_top(&mut uncountered);
    assert!(keywords(&uncountered, balmor).has(Keyword::Trample));
    assert_eq!(zone_of(&uncountered, spell), Some(ZoneType::Stack));
    crate::counter_pending_spell(&mut s, spell, 1);
    settle(&mut s);
    assert_eq!(s.game().characteristics(balmor).pt(), (2, 3));
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    animate(&mut s, ring);
    for id in [ogre, ring] {
        assert!(!keywords(&s, id).has(Keyword::Trample));
    }
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
}

#[test]
fn foundations_discard_pilfer() {
    crate::assert_revealed_discard("Pilfer", &["Gray Ogre", "Lightning Bolt", "Giant Growth"]);
}

#[test]
fn foundations_5d_micromancer() {
    crate::assert_optional_revealed_search(
        "Micromancer",
        &["Lightning Bolt", "Duress", "Primal Might"],
        &["Ghitu Lavarunner", "Day of Judgment"],
    );
}

/// With Doubling Season and Quina the controller orders the replacements; the
/// pending creation reads one Soldier token, in the singular.
#[test]
fn resolute_reinforcements_pending_token_is_counted_in_the_singular() {
    use crate::support::play::cast;

    let mut s = five_color_setup(&[
        "Resolute Reinforcements",
        "Doubling Season",
        "Quina, Qu Gourmet",
    ]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    s.force_permanent_on_battlefield(0, "Quina, Qu Gourmet");
    cast(&mut s, "Resolute Reinforcements");
    let mut lines = Vec::new();
    for _ in 0..20 {
        let context = s.game().decision_context(PlayerId(0));
        lines.extend(
            context
                .into_iter()
                .flat_map(|context| context.pending)
                .filter(|line| line.starts_with("Pending: create")),
        );
        let settled = s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty();
        if !lines.is_empty() || settled {
            break;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    assert_eq!(lines, ["Pending: create 1 Soldier token."], "{lines:?}");
}

#[test]
fn prayer_of_binding_exiles_its_target_until_it_leaves_and_binds_both_appearances() {
    crate::support::cards::assert_linked_exile_departure("Prayer of Binding", true, 2);
}

#[test]
fn take_up_the_shield_adds_counter_lifelink_and_indestructible() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, pay_rest, resolve_top},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Take Up the Shield", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Take Up the Shield");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    eprintln!("PRE {}", s.game().state.stack_objects.len());
    resolve_top(&mut s);
    let chars = s.game().characteristics(ogre);
    assert_eq!(chars.pt(), (3, 3));
    assert!(chars.keywords.has(Keyword::Lifelink));
    assert!(chars.keywords.has(Keyword::Indestructible));
}

#[test]
fn take_up_the_shield_fizzles_when_its_only_target_is_gone() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::card_of,
        play::{cast, pay_rest, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Take Up the Shield", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Take Up the Shield");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    let object = card_of(&s, ogre);
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.game().state.stack_objects.is_empty());
}

/// The granted lifelink works: the creature's combat damage gains its
/// controller that much life (CR 702.15b).
#[test]
fn take_up_the_shield_lifelink_gains_life_from_combat_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, cast, pay_rest, resolve_top},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};
    let mut s = five_color_setup(&["Take Up the Shield", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Take Up the Shield");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    clear_summoning_sickness(&mut s, ogre);
    let lives = [s.life(0), s.life(1)];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.life(1), lives[1] - 3);
    assert_eq!(s.life(0), lives[0] + 3);
}

#[test]
fn plaza_of_heroes_reads_legends_and_restricts_its_any_color_mana() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, mana::Mana, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&[
        "Plaza of Heroes",
        "Sram, Senior Edificer",
        "Gray Ogre",
        "Forest",
    ]);
    let plaza = s.force_permanent_on_battlefield(0, "Plaza of Heroes");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let among = |s: &crate::support::game::Scenario| {
        s.game().characteristics(plaza).activated_abilities[2]
            .mana_choices()
            .unwrap()
    };
    assert_eq!(among(&s), [Mana::default()]);
    let sram = s.force_permanent_on_battlefield(0, "Sram, Senior Edificer");
    assert_eq!(among(&s), [Mana::parse("W")]);
    let restricted = s.game().characteristics(plaza).activated_abilities[1]
        .mana_choices()
        .unwrap();
    assert_eq!(restricted.len(), 5);
    let (class, _) = restricted[0].amounts_by_class().nth(1).unwrap();
    assert_eq!(
        class.unwrap().restriction.as_ref().unwrap().describe(),
        "legendary spells"
    );

    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Forest");
    }
    let card = card_of(&s, plaza);
    assert!(crate::support::play::offers_ability(&mut s, plaza, 3));
    activate(&mut s, plaza, 3);
    assert!(s.choose_target(Target::Permanent(sram)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    let keywords = s.game().characteristics(sram).keywords;
    assert!(keywords.has(managym::state::card::Keyword::Hexproof));
    assert!(keywords.has(managym::state::card::Keyword::Indestructible));
}

/// Leaf-Crowned Visionary gives other Elves +1/+1 but not itself.
#[test]
fn leaf_crowned_visionary_pumps_other_elves_only() {
    use crate::support::game::five_color_setup;

    let mut s = five_color_setup(&["Leaf-Crowned Visionary", "Llanowar Elves"]);
    let visionary = s.force_permanent_on_battlefield(0, "Leaf-Crowned Visionary");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    assert_eq!(s.game().characteristics(visionary).pt(), (1, 1));
    assert_eq!(s.game().characteristics(elves).pt(), (2, 2));
}

/// The trigger resolves before the Elf spell and still draws for {G} when
/// the Visionary has left the battlefield in response.
#[test]
fn leaf_crowned_visionary_trigger_pays_after_it_left_the_battlefield() {
    use crate::support::{game::five_color_setup, inspect::card_of, play::cast};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Leaf-Crowned Visionary", "Llanowar Elves"]);
    let visionary = s.force_permanent_on_battlefield(0, "Leaf-Crowned Visionary");
    cast(&mut s, "Llanowar Elves");
    crate::support::play::pay_rest(&mut s);
    let object = card_of(&s, visionary);
    s.game_mut().move_object(object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    s.pass_priority();
    let hand = s.zone_size(0, ZoneType::Hand);
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::PayCost { .. })
    });
    crate::support::play::pay_rest(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the Elf spell is still pending"
    );
}

/// Casting a legendary spell from hand exiles until a legendary card of
/// lesser mana value, casts it free, and bottoms the other exiled cards;
/// legendary creatures get +X/+X for the legendary creatures controlled.
#[test]
fn jodah_casts_a_lesser_legendary_card_free_and_pumps_legends() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, pin_top};
    use crate::support::inspect::{now, offered_cards, zone_of};
    use crate::support::play::{cast_card, select_card, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Jodah, the Unifier",
        "Venser, Shaper Savant",
        "Tymna the Weaver",
        "Craw Wurm",
        "Gray Ogre",
    ]);
    let jodah = s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    let venser = force_new_card_in_hand(&mut s, 0, "Venser, Shaper Savant");
    let pinned = pin_top(&mut s, &["Craw Wurm", "Tymna the Weaver"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, venser);
    for _ in 0..4 {
        if !offered_cards(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    // Mana value 4 skips the nonlegendary Wurm and finds the mana value 3 Tymna.
    let offered = offered_cards(&s);
    assert_eq!(offered, vec![now(&s, pinned[1])]);
    select_card(&mut s, offered[0]);
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Library));
    // Tymna resolves before Venser, whose enter trigger then bounces the Ogre.
    for _ in 0..6 {
        if s.choose_target(Target::Permanent(ogre)) {
            break;
        }
        s.pass_priority();
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    // Jodah, Venser and Tymna: three legends, so 5/5 becomes 8/8.
    assert_eq!(s.game().characteristics(jodah).power, 8);
}

#[test]
fn jodah_skips_a_legendary_land() {
    use crate::support::game::{force_new_card_in_hand, pin_top};
    use crate::support::inspect::{library, now, offered_cards};
    use crate::support::play::{cast_card, choose};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[
        "Jodah, the Unifier",
        "Venser, Shaper Savant",
        "Inventors' Fair",
        "Tymna the Weaver",
    ]);
    s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let venser = force_new_card_in_hand(&mut s, 0, "Venser, Shaper Savant");
    s.advance_to_active_step(0, StepKind::Main);
    let pinned = pin_top(&mut s, &["Inventors' Fair", "Tymna the Weaver"]);
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, venser);
    s.advance_until(
        |s| !offered_cards(s).is_empty(),
        "Jodah should offer Tymna".into(),
    );
    assert_eq!(offered_cards(&s), vec![now(&s, pinned[1])]);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(library(&s, 0)[0], now(&s, pinned[0]));
}

/// Jodah's exile-until finds a legendary card of lesser mana value; declining
/// the free cast leaves that card in exile (ruling 2022-09-09).
#[test]
fn jodah_declined_cast_leaves_the_legendary_card_in_exile() {
    use crate::support::game::{force_new_card_in_hand, pin_top};
    use crate::support::inspect::{now, offered_cards, zone_of};
    use crate::support::play::{cast_card, choose};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Jodah, the Unifier",
        "Venser, Shaper Savant",
        "Tymna the Weaver",
    ]);
    s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let venser = force_new_card_in_hand(&mut s, 0, "Venser, Shaper Savant");
    let pinned = pin_top(&mut s, &["Tymna the Weaver"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, venser);
    for _ in 0..4 {
        if !offered_cards(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(offered_cards(&s), vec![now(&s, pinned[0])]);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Exile));
}

/// With no legendary nonland card of lesser mana value, the whole library is
/// exiled and then returns as the library (ruling 2022-09-09).
#[test]
fn jodah_with_no_legendary_card_exiles_then_restores_the_library() {
    use crate::support::game::force_new_card_in_hand;
    use crate::support::play::{cast_card, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Jodah, the Unifier", "Venser, Shaper Savant", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let venser = force_new_card_in_hand(&mut s, 0, "Venser, Shaper Savant");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "2UU");
    let library = s.zone_size(0, ZoneType::Library);
    assert!(library > 0);
    cast_card(&mut s, venser);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0, "exiled cards returned");
    assert_eq!(s.zone_size(0, ZoneType::Library), library);
}

/// The mana value of the spell that triggered Jodah comes only from its mana
/// cost: Ragavan dashed for {1}{R} is still mana value 1, so the mana value 1
/// Basri is not "lesser" and the library comes back untouched (ruling
/// 2022-09-09).
#[test]
fn jodah_trigger_uses_printed_mana_value_of_a_dashed_spell() {
    use crate::support::game::{force_new_card_in_hand, pin_top};
    use crate::support::inspect::{offered_cards, zone_of};
    use crate::support::play::{cast_card, choose, resolve_everything, spend_colorless};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Jodah, the Unifier",
        "Ragavan, Nimble Pilferer",
        "Basri, Tomorrow's Champion",
    ]);
    s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    let pinned = pin_top(&mut s, &["Basri, Tomorrow's Champion"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    cast_card(&mut s, ragavan);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(
        offered_cards(&s).is_empty(),
        "no legendary card of mana value 0"
    );
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Library));
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
}

#[test]
fn jodah_finds_a_modal_double_faced_card_by_its_front_mana_value() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top},
        inspect::{now, offered_cards, zone_of},
        play::{cast_card, select_card, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Jodah, the Unifier", "Tymna the Weaver", "Bruce Banner"]);
    s.force_permanent_on_battlefield(0, "Jodah, the Unifier");
    let tymna = force_new_card_in_hand(&mut s, 0, "Tymna the Weaver");
    let banner = pin_top(&mut s, &["Bruce Banner"])[0];
    cast_card(&mut s, tymna);
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    // The front qualifies at one; the six-mana back face does not.
    assert_eq!(offered_cards(&s), vec![now(&s, banner)]);
    select_card(&mut s, banner);
    settle(&mut s);
    assert_eq!(zone_of(&s, banner), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(0, "Bruce Banner").len(), 1);
}

/// CR 608.2h, WotC ruling 2022-09-09: Ertai can counter an activated ability,
/// and its controller still draws the card after the ability has left the stack.
#[test]
fn ertai_resurrected_counters_an_activated_ability_and_its_controller_draws() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, cast, choose, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Ertai Resurrected", "Fanatical Firebrand"]);
    let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
    activate(&mut s, firebrand, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    cast(&mut s, "Ertai Resurrected");
    let hand_before = hand(&s, 0).len();
    crate::support::play::spend_colorless(&mut s);
    while s.action_space().kind != ActionSpaceKind::Modal {
        s.pass_priority();
    }
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    assert!(s.choose_target(ability), "{:?}", s.action_space());
    settle(&mut s);
    s.assert_life(1, 20);
    assert_eq!(hand(&s, 0).len(), hand_before + 1);
}

/// Cast Ertai Resurrected for player 0 and run until its enter trigger offers
/// its modes; its controller's mana is already spent.
fn ertai_modes(s: &mut crate::support::game::Scenario) {
    crate::support::play::cast(s, "Ertai Resurrected");
    crate::support::play::spend_colorless(s);
    while s.action_space().kind != ActionSpaceKind::Modal {
        s.pass_priority();
    }
}

/// Ertai's second mode destroys another creature or planeswalker, never Ertai
/// itself, and the destroyed permanent's controller draws a card (WotC ruling
/// 2022-09-09). An indestructible target is still legal, so its controller
/// draws even though nothing is destroyed.
#[test]
fn ertai_resurrected_destroys_another_creature_and_its_controller_draws() {
    use crate::support::{
        inspect::{hand, offered_targets, zone_of},
        play::{choose, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    for indestructible in [false, true] {
        let name = if indestructible {
            "Darksteel Colossus"
        } else {
            "Gray Ogre"
        };
        let mut s = five_color_setup(&["Ertai Resurrected", "Gray Ogre", "Darksteel Colossus"]);
        let victim = s.force_permanent_on_battlefield(1, name);
        ertai_modes(&mut s);
        let theirs = hand(&s, 1).len();
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(victim)));
        let ertai = crate::support::inspect::permanent_named(&s, "Ertai Resurrected");
        assert!(
            !offered.contains(&Target::Permanent(ertai)),
            "another creature or planeswalker"
        );
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        let object = s.game().permanent_object(victim);
        assert_eq!(
            object.is_none() || zone_of(&s, object.unwrap()) != Some(ZoneType::Battlefield),
            !indestructible,
            "indestructible={indestructible}"
        );
        assert_eq!(hand(&s, 1).len(), theirs + 1, "its controller draws");
    }
}

/// "Choose up to one" lets Ertai's controller choose no mode at all, and the
/// trigger then does nothing.
#[test]
fn ertai_resurrected_may_choose_no_mode() {
    use crate::support::{
        inspect::hand,
        play::{choose, settle},
    };
    let mut s = five_color_setup(&["Ertai Resurrected", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    ertai_modes(&mut s);
    let (mine, theirs) = (hand(&s, 0).len(), hand(&s, 1).len());
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.game().permanent_object(ogre).is_some());
    assert_eq!((hand(&s, 0).len(), hand(&s, 1).len()), (mine, theirs));
}

/// Sheoldred, the Apocalypse rulings [2022-09-08]: each draw triggers
/// separately, +2 life for you and -2 life for an opponent.
#[test]
fn sheoldred_drains_opponent_draws_and_gains_on_yours() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Sheoldred, the Apocalypse", "Divination"]);
    s.force_permanent_on_battlefield(0, "Sheoldred, the Apocalypse");
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Divination");
    settle(&mut s);
    assert_eq!(s.life(0), 24, "two draws, +2 each");
    assert_eq!(s.life(1), 20);
}

/// Cranial Insertion 4302#q3: with a Sheoldred on each side, the active
/// player's gain trigger goes on the stack first (CR 603.3b), so the
/// opponent's lose-2 trigger resolves first and a player at 2 life loses
/// before gaining.
#[test]
fn sheoldred_opposing_triggers_put_the_active_player_trigger_below() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Sheoldred, the Apocalypse"]);
    s.force_permanent_on_battlefield(0, "Sheoldred, the Apocalypse");
    s.force_permanent_on_battlefield(1, "Sheoldred, the Apocalypse");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.game_mut().state.players[0].life = 2;
    for _ in 0..8 {
        if s.game().is_game_over() {
            break;
        }
        s.pass_priority();
    }
    s.assert_game_over();
    s.assert_winner(1);
}

/// Sheoldred, the Apocalypse [2022-09-08]: each card an opponent draws costs
/// that opponent 2 life, and each card you draw gains you 2.
#[test]
fn sheoldred_drains_an_opponent_for_each_card_they_draw() {
    use crate::support::play::{cast_owned, choose_mode, settle};
    let mut s = five_color_setup(&["Sheoldred, the Apocalypse", "Prosperity"]);
    s.force_permanent_on_battlefield(0, "Sheoldred, the Apocalypse");
    s.set_player_mana_pool(0, "2U");
    cast_owned(&mut s, "Prosperity");
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(s.life(1), 20 - 2 * 2, "two draws, -2 each");
    assert_eq!(s.life(0), 20 + 2 * 2, "two draws, +2 each");
}

#[test]
fn leyline_binding_returns_its_exiled_card_and_checks_the_sources_appearance() {
    crate::support::cards::assert_linked_exile_departure("Leyline Binding", false, 0);
}

#[test]
fn leyline_binding_counts_distinct_land_types_without_changing_mana_value() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::top_spell,
        play::{cast_card, castable, pay_rest},
    };
    let mut s = five_color_unfunded_setup(&["Leyline Binding"]);
    let binding = move_to_hand(&mut s, "Leyline Binding");
    for (domain, land) in ["Island", "Swamp", "Mountain", "Forest", "Plains"]
        .into_iter()
        .enumerate()
    {
        s.set_player_mana_pool(0, &format!("{}W", 4 - domain));
        assert!(!castable(&mut s, binding));
        let land = s.force_permanent_on_battlefield(0, land);
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
        assert!(castable(&mut s, binding));
        if domain == 0 {
            let duplicate = s.force_permanent_on_battlefield(0, "Island");
            s.game_mut().state.permanents[duplicate]
                .as_mut()
                .unwrap()
                .tapped = true;
            s.set_player_mana_pool(0, "3W");
            assert!(!castable(&mut s, binding));
        }
    }
    s.set_player_mana_pool(0, "W");
    assert!(castable(&mut s, binding));
    cast_card(&mut s, binding);
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 1);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 6);
}

#[test]
fn leyline_binding_exile_clears_counters_and_attachments_and_cannot_return_a_token() {
    use crate::support::{
        game::{five_color_setup, move_card, set_counters},
        inspect::{card_of, counters, permanent, permanent_of, zone_of},
        play::{enter_until_target, settle},
    };
    use managym::state::{
        game_object::{AttachmentTarget, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Leyline Binding", "Gray Ogre", "Rancor", "Colossus Hammer"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let object = card_of(&s, ogre);
    let aura = s.force_permanent_on_battlefield(1, "Rancor");
    let aura_card = card_of(&s, aura);
    let equipment = s.force_permanent_on_battlefield(1, "Colossus Hammer");
    for attachment in [aura, equipment] {
        s.game_mut().state.permanents[attachment]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(object));
    }
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    let binding = enter_until_target(&mut s, "Leyline Binding");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    assert_eq!(
        zone_of(&s, aura_card),
        Some(ZoneType::Hand),
        "Rancor's graveyard trigger"
    );
    assert!(permanent(&s, equipment).attached_to.is_none());
    move_card(&mut s, binding, ZoneType::Hand);
    let returned = permanent_of(&s, object).unwrap();
    assert_eq!(counters(&s, returned), 0);

    let mut s = five_color_setup(&["Leyline Binding"]);
    let token = s
        .game_mut()
        .create_token("token.knight_3_3_w", PlayerId(1))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    let binding = enter_until_target(&mut s, "Leyline Binding");
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    move_card(&mut s, binding, ZoneType::Hand);
    assert!(s.battlefield_permanents_named(1, "Knight Token").is_empty());
}

/// CR 702.33b and 702.33d: each printed kicker is offered once and contributes separately.
#[test]
fn vodalian_mindsinger_counts_independent_kicker_payments() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters, permanent_named, top_spell},
        play::{cast_card, choose, settle},
    };
    use managym::state::player::ManaPayment;

    for (red, green) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut s = five_color_unfunded_setup(&["Vodalian Mindsinger"]);
        let singer = force_new_card_in_hand(&mut s, 0, "Vodalian Mindsinger");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "3UURG");
        cast_card(&mut s, singer);
        s.assert_exact_restore(|line| {
            for (pay, cost) in [(red, "{1}{R}"), (green, "{1}{G}")] {
                let prompt = line.game().decision_context(PlayerId(0)).unwrap();
                assert!(prompt.instruction.contains(cost));
                choose(line, |action| {
                    if pay {
                        matches!(action, Action::PayCost { .. })
                    } else {
                        matches!(action, Action::Decline { .. })
                    }
                });
            }
            let count = u8::from(red) + u8::from(green);
            let spell = top_spell(line);
            assert_eq!(spell.announced_costs.kicker_count(), count);
            assert_eq!(spell.announced_costs.was_kicked(), count > 0);
            assert_eq!(line.game().state[spell.object].mana_value_with_x(0), 3);
            assert_eq!(top_spell(line).spent.total(), 3 + 2 * u16::from(count));
            settle(line);
            let singer = permanent_named(line, "Vodalian Mindsinger");
            assert_eq!(counters(line, singer), i32::from(2 * count));
        });
    }
}

/// CR 608.2b and 611.2b: recheck the power restriction at resolution;
/// after the effect begins, its duration tracks control of the source.
#[test]
fn vodalian_mindsinger_rechecks_power_then_tracks_control_of_its_source() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, until_end_of_turn},
        inspect::{card_of, permanent, permanent_named},
        play::{cast_card, choose, move_and_settle, resolve_top, settle},
    };
    use managym::state::{
        effect::Modification, game_object::Target, player::ManaPayment, zone::ZoneType,
    };

    for pump_before_resolution in [false, true] {
        let mut s = five_color_unfunded_setup(&["Vodalian Mindsinger", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let singer = force_new_card_in_hand(&mut s, 0, "Vodalian Mindsinger");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.set_player_mana_pool(0, "2UUR");
        cast_card(&mut s, singer);
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
        resolve_top(&mut s);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        if pump_before_resolution {
            until_end_of_turn(&mut s, ogre, Modification::pump(2, 2));
        }
        settle(&mut s);
        if pump_before_resolution {
            assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
        } else {
            until_end_of_turn(&mut s, ogre, Modification::pump(2, 2));
            assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
            let singer = card_of(&s, permanent_named(&s, "Vodalian Mindsinger"));
            move_and_settle(&mut s, singer, ZoneType::Graveyard);
            assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
        }
    }
}

/// CR 707.2, 707.10 and 702.33e: the spell copy inherits paid kicker
/// slots, while a copy of a battlefield permanent has no cast information.
#[test]
fn vodalian_mindsinger_spell_copy_keeps_kicker_and_permanent_copy_does_not() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_card},
        inspect::{counters, permanent_of, top_spell},
        play::{cast_card, cast_clone_as, choose, resolve_top, settle},
    };
    use managym::state::{
        ability::{CopyTargets, Effect, ObjectSelector, TargetSpec},
        game_object::Target,
        player::ManaPayment,
        zone::ZoneType,
    };

    let mut s = five_color_unfunded_setup(&["Vodalian Mindsinger", "Counterspell", "Clone"]);
    let uncast = force_new_card_in_hand(&mut s, 0, "Vodalian Mindsinger");
    let uncast = move_card(&mut s, uncast, ZoneType::Battlefield);
    assert_eq!(counters(&s, permanent_of(&s, uncast).unwrap()), 0);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "3UURG");
    let singer = force_new_card_in_hand(&mut s, 0, "Vodalian Mindsinger");
    let copy_spell = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.game_mut().state[copy_spell].spell_effects = vec![Effect::CopySpell {
        what: ObjectSelector::target(TargetSpec::spell()),
        exceptions: vec![],
        targets: CopyTargets::MayChooseNew,
    }]
    .into();

    cast_card(&mut s, singer);
    for _ in 0..2 {
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    }
    let original = top_spell(&s).object;
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, copy_spell);
    assert!(s.choose_target(Target::StackSpell(original)));
    resolve_top(&mut s);
    let copy = top_spell(&s).object;
    assert_ne!(copy, original);
    assert_eq!(top_spell(&s).announced_costs.kicker_count(), 2);
    resolve_top(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Vodalian Mindsinger")
        .into_iter()
        .any(|id| counters(&s, id) == 4));
    settle(&mut s);
    let singer = permanent_of(&s, singer).unwrap();
    assert_eq!(counters(&s, singer), 4);

    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    s.set_player_mana_pool(0, "3U");
    let clone = cast_clone_as(&mut s, singer);
    assert_eq!(counters(&s, permanent_of(&s, clone).unwrap()), 0);
}

#[test]
fn crucible_twinferno_copies_only_the_next_instant_or_sorcery() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, pay_rest, settle, target_opponent},
    };
    let mut s = five_color_setup(&["Twinferno", "Lightning Bolt"]);
    cast(&mut s, "Twinferno");
    choose_mode(&mut s, 0);
    pay_rest(&mut s);
    settle(&mut s);
    for life in [14, 11] {
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, life);
    }
}

/// Cut Down's total power and toughness test (2/2 is 4, 3/3 is 6) is part of
/// its target restriction, so the larger creature is never offered.
#[test]
fn cut_down_offers_only_creatures_with_total_power_and_toughness_five_or_less() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Cut Down", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Cut Down");
    assert_eq!(offered_targets(&s), vec![Target::Permanent(ogre)]);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant"), vec![giant]);
}

/// Tear Asunder exiles an artifact or enchantment; kicked, any nonland
/// permanent instead (CR 702.33a): the kicked state picks the target clause.
#[test]
fn tear_asunder_targets_nonland_permanents_only_when_kicked() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_targets, zone_of},
        play::{cast, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, zone::ZoneType},
    };
    for kicked in [false, true] {
        let mut s = five_color_setup(&["Tear Asunder", "Sol Ring", "Hill Giant", "Forest"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(1, "Forest");
        cast(&mut s, "Tear Asunder");
        let prompt = s.game().decision_context(PlayerId(0)).unwrap().pending;
        assert!(
            prompt
                .iter()
                .any(|line| line.contains("If it was kicked, instead")),
            "{prompt:?}"
        );
        assert!(s
            .game()
            .decision_context(PlayerId(1))
            .unwrap()
            .pending
            .is_empty());
        assert!(s.take_action_by_type(if kicked {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        // Control: a single selected mode is displayed by index.
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert_eq!(context.chosen_mode.0, Some(u32::from(kicked)));
        assert!(!context
            .pending
            .iter()
            .any(|line| line.contains("If it was kicked")));
        let view = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(view.continuation[0].mode, Some(usize::from(kicked)));
        assert!(view.continuation[0].program_description.is_none());
        let mut offered = offered_targets(&s);
        offered.sort();
        let mut expected = vec![Target::Permanent(ring)];
        if kicked {
            expected.push(Target::Permanent(giant));
        }
        expected.sort();
        assert_eq!(offered, expected, "kicked: {kicked}");
        let victim = if kicked { giant } else { ring };
        let object = s.game().state.permanents[victim].as_ref().unwrap().object;
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    }
}

mod the_elder_dragon_war {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, Scenario},
        inspect::{counters_of, hand, permanent_named},
        play::{cast, choose_entry_value, resolve_top, settle},
    };
    use managym::state::permanent::CounterKind;

    fn enter_with(s: &mut Scenario, chapter: &str) {
        cast(s, "The Elder Dragon War");
        resolve_top(s);
        choose_entry_value(s, chapter);
    }

    fn setup() -> Scenario {
        let mut s = five_color_setup(&["The Elder Dragon War", "Gray Ogre", "Mountain"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s
    }

    /// CR 702.155a: read ahead offers every chapter number from I to the last.
    #[test]
    fn read_ahead_offers_each_chapter() {
        let mut s = setup();
        cast(&mut s, "The Elder Dragon War");
        resolve_top(&mut s);
        let labels: Vec<_> = s
            .game()
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .map(|offer| offer.label.clone())
            .collect();
        assert_eq!(labels, ["Choose 1", "Choose 2", "Choose 3"]);
    }

    /// Choosing I enters with one lore counter and chapter I triggers.
    #[test]
    fn chapter_one_damages_every_creature_and_each_opponent() {
        let mut s = setup();
        enter_with(&mut s, "1");
        settle(&mut s);
        let saga = permanent_named(&s, "The Elder Dragon War");
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 1);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(s.life(1), 18);
        assert_eq!(s.life(0), 20);
    }

    /// Choosing II skips chapter I: no damage, and chapter II lets you discard
    /// any number of cards and draw that many.
    #[test]
    fn choosing_two_skips_chapter_one() {
        let mut s = setup();
        let extra = force_new_card_in_hand(&mut s, 0, "Mountain");
        let _ = extra;
        let before = hand(&s, 0).len();
        enter_with(&mut s, "2");
        settle(&mut s);
        let saga = permanent_named(&s, "The Elder Dragon War");
        assert_eq!(counters_of(&s, saga, CounterKind::Lore), 2);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len()
                + s.battlefield_permanents_named(1, "Gray Ogre").len(),
            2
        );
        assert_eq!(s.life(1), 20);
        assert!(hand(&s, 0).len() >= before - 1);
    }

    /// Choosing III creates the Dragon and the Saga is sacrificed after the
    /// final chapter leaves the stack (CR 714.4).
    #[test]
    fn choosing_three_makes_a_dragon_and_finishes() {
        let mut s = setup();
        enter_with(&mut s, "3");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "The Elder Dragon War")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Dragon Token").len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len()
                + s.battlefield_permanents_named(1, "Gray Ogre").len(),
            2
        );
        assert_eq!(s.life(1), 20);
    }

    /// CR 702.155a: on its entry turn the Saga triggers only the chapter its
    /// lore total names, so Doubling Season turning a chosen II into four
    /// counters triggers nothing.
    #[test]
    fn entry_turn_chapters_need_an_exact_lore_total() {
        let mut s = five_color_setup(&["The Elder Dragon War", "Gray Ogre", "Doubling Season"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_with(&mut s, "2");
        settle(&mut s);
        // Four lore counters meets the last chapter with none on the stack, so
        // the Saga is sacrificed (CR 714.4) without any chapter having fired.
        assert!(s
            .battlefield_permanents_named(0, "The Elder Dragon War")
            .is_empty());
        assert!(s.battlefield_permanents_named(0, "Dragon Token").is_empty());
        assert_eq!(s.life(1), 20);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }
}

/// Each end step, if a player discarded this turn, a flying Bird that can't
/// block is made; with no discard there is none.
#[test]
fn the_raven_man_makes_a_bird_only_after_a_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand},
        play::{activate, settle},
    };
    for discard in [false, true] {
        let mut s = five_color_setup(&["The Raven Man", "Gray Ogre"]);
        let raven = s.force_permanent_on_battlefield(0, "The Raven Man");
        clear_summoning_sickness(&mut s, raven);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        if discard {
            activate(&mut s, raven, 0);
            settle(&mut s);
            assert_eq!(s.zone_size(1, managym::state::zone::ZoneType::Hand), 0);
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        settle(&mut s);
        let birds = s.battlefield_permanents_named(0, "Bird Token").len();
        assert_eq!(birds, usize::from(discard));
    }
}

/// The Raven Man triggers once per end step, not once per discard or per
/// discarding player, and still triggers when its own controller discarded.
#[test]
fn the_raven_man_triggers_once_when_both_players_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, force_new_card_in_hand, move_to_hand},
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::ability::{Effect, PlayerSelector};
    let mut s = five_color_setup(&["The Raven Man", "Gray Ogre", "Unsummon"]);
    let raven = s.force_permanent_on_battlefield(0, "The Raven Man");
    clear_summoning_sickness(&mut s, raven);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let spell = move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![Effect::Discard {
        who: PlayerSelector::EachPlayer,
        count: 1.into(),
    }]
    .into();
    cast_card(&mut s, spell);
    resolve_top(&mut s);
    while s.action_space().kind == ActionSpaceKind::Discard {
        s.step_action(0);
    }
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

mod serra_paragon {
    use crate::support::{
        game::{move_from_library, response_priority_setup, Scenario},
        inspect::{can_cast, permanent_of, zone_of},
        play::{bolt, cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::ObjectId, zone::ZoneType},
    };

    fn paragon_setup(cards: &[&str]) -> Scenario {
        let mut names = vec!["Serra Paragon"];
        names.extend_from_slice(cards);
        let mut s = response_priority_setup(&names);
        s.force_permanent_on_battlefield(0, "Serra Paragon");
        s.force_permanent_on_battlefield(0, "Plains");
        s.force_permanent_on_battlefield(0, "Plains");
        s.game_mut().scenario_refresh_priority().unwrap();
        s
    }

    fn offers_land(s: &Scenario, land: ObjectId) -> bool {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == land))
    }

    /// A land played from the graveyard gains the exile trigger (CR 611.2a).
    #[test]
    fn a_land_played_from_the_graveyard_is_exiled_with_two_life_when_it_dies() {
        let mut s = paragon_setup(&["Dryad Arbor", "Lightning Bolt", "Forest"]);
        let land = move_from_library(&mut s, 0, "Dryad Arbor", ZoneType::Graveyard);
        let second = move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(offers_land(&s, second));
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == land),
        );
        assert!(!offers_land(&s, second));
        let permanent = permanent_of(&s, land).unwrap();
        let life = s.life(0);
        bolt(&mut s, permanent);
        settle(&mut s);
        assert_eq!(s.life(0), life + 2);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
    }

    /// A permanent spell with mana value 3 or less cast from the graveyard
    /// gains the same trigger; the once-each-turn allowance is shared with
    /// lands.
    #[test]
    fn a_spell_cast_from_the_graveyard_is_exiled_and_shares_the_turn_allowance() {
        let mut s = paragon_setup(&["Runeclaw Bear", "Mountain", "Gray Ogre", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Mountain");
        let bear = move_from_library(&mut s, 0, "Runeclaw Bear", ZoneType::Graveyard);
        let land = move_from_library(&mut s, 0, "Mountain", ZoneType::Graveyard);
        let other = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.set_player_mana_pool(0, FLUSH);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, other));
        cast_card(&mut s, bear);
        settle(&mut s);
        let permanent = permanent_of(&s, bear).unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_land(&s, land), "one use per turn");
        assert!(!can_cast(&s, other), "one use per turn");
        let life = s.life(0);
        bolt(&mut s, permanent);
        settle(&mut s);
        assert_eq!(s.life(0), life + 2);
        assert_eq!(zone_of(&s, bear), Some(ZoneType::Exile));
    }

    /// Mana value 4 permanent spells are not offered.
    #[test]
    fn a_four_mana_permanent_is_not_castable_from_the_graveyard() {
        let mut s = paragon_setup(&["Serra Angel", "Gray Ogre"]);
        let angel = move_from_library(&mut s, 0, "Serra Angel", ZoneType::Graveyard);
        let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ogre));
        assert!(!can_cast(&s, angel));
    }

    const FLUSH: &str = "20WWWWUUUUBBBBRRRRGGGG";

    fn cast_from_graveyard(s: &mut Scenario, name: &str) -> ObjectId {
        let card = move_from_library(s, 0, name, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, card);
        settle(s);
        card
    }

    /// XMage `testAetherworksMarvel`: a board wipe that kills Serra Paragon
    /// and the permanent played with it together still exiles that permanent
    /// and gains 2 life, because the granted ability looks back (CR 603.10a).
    #[test]
    fn a_simultaneous_wipe_still_exiles_the_played_permanent() {
        let mut s = paragon_setup(&["Summit Sentinel", "Day of Judgment"]);
        let sentinel = cast_from_graveyard(&mut s, "Summit Sentinel");
        let wipe = crate::support::game::force_new_card_in_hand(&mut s, 0, "Day of Judgment");
        let life = s.life(0);
        s.set_player_mana_pool(0, FLUSH);
        cast_card(&mut s, wipe);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Serra Paragon")
            .is_empty());
        assert_eq!(zone_of(&s, sentinel), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + 2);
    }

    /// XMage `testChromaticStar`: a sacrificed permanent fires both its own
    /// dies trigger and the granted exile trigger.
    #[test]
    fn a_sacrificed_permanent_fires_its_own_trigger_and_the_granted_one() {
        use crate::support::{inspect::hand, play::activate};
        let mut s = paragon_setup(&["Chromatic Star"]);
        let star = cast_from_graveyard(&mut s, "Chromatic Star");
        let permanent = permanent_of(&s, star).unwrap();
        s.set_player_mana_pool(0, "1");
        let (life, cards) = (s.life(0), hand(&s, 0).len());
        activate(&mut s, permanent, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, star), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + 2, "granted trigger");
        assert_eq!(hand(&s, 0).len(), cards + 1, "its own dies trigger");
    }

    /// A countered spell never becomes a permanent, so nothing triggers.
    #[test]
    fn a_countered_spell_gains_no_life() {
        let mut s = paragon_setup(&["Gray Ogre", "Counterspell"]);
        let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, ogre);
        let life = s.life(0);
        crate::support::cards::counter_pending_spell(&mut s, ogre, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(s.life(0), life);
    }

    /// Only your own turn, and only permanent spells: an opponent's turn and
    /// an instant are both rejected, while the same card is offered on your turn.
    #[test]
    fn it_rejects_opponents_turns_and_instants_and_sorceries() {
        use managym::flow::turn::StepKind;
        let mut s = paragon_setup(&["Brazen Borrower", "Lightning Bolt"]);
        let borrower = move_from_library(&mut s, 0, "Brazen Borrower", ZoneType::Graveyard);
        let bolt = move_from_library(&mut s, 0, "Lightning Bolt", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, borrower), "own turn");
        assert!(!can_cast(&s, bolt), "an instant is not a permanent spell");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(0, FLUSH);
        s.set_player_mana_pool(1, FLUSH);
        s.game_mut().scenario_refresh_priority().unwrap();
        while s.action_space().player != Some(managym::state::game_object::PlayerId(0))
            || s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority
        {
            s.pass_priority();
        }
        s.set_player_mana_pool(0, FLUSH);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, borrower), "not your turn");
    }

    /// Ruling: the exile trigger still gains the 2 life when the permanent
    /// was already exiled from the graveyard in response.
    #[test]
    fn it_still_gains_life_when_the_card_is_exiled_in_response() {
        let mut s = paragon_setup(&["Runeclaw Bear", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Forest");
        let bear = cast_from_graveyard(&mut s, "Runeclaw Bear");
        let permanent = permanent_of(&s, bear).unwrap();
        let life = s.life(0);
        bolt(&mut s, permanent);
        crate::support::game::move_card(&mut s, bear, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(zone_of(&s, bear), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + 2);
    }

    /// Flickering Serra Paragon makes a new object, which has its own
    /// once-each-turn allowance.
    #[test]
    fn flickering_serra_paragon_resets_the_turn_allowance() {
        let mut s = paragon_setup(&["Runeclaw Bear", "Gray Ogre", "Unsummon"]);
        s.force_permanent_on_battlefield(0, "Forest");
        cast_from_graveyard(&mut s, "Runeclaw Bear");
        let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, ogre), "allowance spent");
        let [paragon] = s.battlefield_permanents_named(0, "Serra Paragon")[..] else {
            panic!("one Paragon");
        };
        s.set_player_mana_pool(0, FLUSH);
        crate::support::play::flicker_permanent(&mut s, paragon);
        settle(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ogre), "a new Serra Paragon is a new allowance");
    }

    /// An Adventure card's instant half is not a permanent spell, so only
    /// the creature face is offered from the graveyard.
    #[test]
    fn only_the_creature_face_of_an_adventure_card_is_castable() {
        use managym::state::card::SpellProfile;
        let mut s = paragon_setup(&["Brazen Borrower"]);
        let borrower = move_from_library(&mut s, 0, "Brazen Borrower", ZoneType::Graveyard);
        s.set_player_mana_pool(0, FLUSH);
        let profiles = crate::support::play::cast_profiles(&mut s, borrower);
        assert_eq!(profiles, [SpellProfile::Front]);
    }

    /// A Room's graveyard cast is judged by the door being cast alone
    /// (ruling 05ef3c): Unholy Annex's mana value 3 passes the "3 or
    /// less" limit while Ritual Chamber's 5 does not, and Spiked Corridor
    /// (4 on both doors) offers nothing.
    #[test]
    fn a_room_door_is_judged_by_its_own_mana_value() {
        use managym::state::card::SpellProfile;
        let mut s = paragon_setup(&[
            "Spiked Corridor // Torture Pit",
            "Unholy Annex // Ritual Chamber",
        ]);
        let corridor = move_from_library(
            &mut s,
            0,
            "Spiked Corridor // Torture Pit",
            ZoneType::Graveyard,
        );
        let annex = move_from_library(
            &mut s,
            0,
            "Unholy Annex // Ritual Chamber",
            ZoneType::Graveyard,
        );
        s.set_player_mana_pool(0, FLUSH);
        assert_eq!(crate::support::play::cast_profiles(&mut s, corridor), []);
        assert_eq!(
            crate::support::play::cast_profiles(&mut s, annex),
            [SpellProfile::SplitLeft]
        );
    }
}

fn activate_sleeper(
    s: &mut crate::support::game::Scenario,
    sleeper: managym::state::game_object::PermanentId,
    ability: usize,
) {
    use crate::support::play::{activate, pay_rest, resolve_everything};

    s.set_player_mana_pool(0, "20BBBB");
    activate(s, sleeper, ability);
    pay_rest(s);
    resolve_everything(s);
}

/// Evolved Sleeper's three abilities step it through Cleric and Phyrexian;
/// the later ones do nothing without the type they check.
#[test]
fn evolved_sleeper_evolves_in_order_and_later_steps_need_the_type() {
    use crate::support::inspect::counters_of;
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Evolved Sleeper"]);
    let sleeper = s.force_permanent_on_battlefield(0, "Evolved Sleeper");
    activate_sleeper(&mut s, sleeper, 2);
    activate_sleeper(&mut s, sleeper, 1);
    assert_eq!(s.game().characteristics(sleeper).pt(), (1, 1));
    assert_eq!(counters_of(&s, sleeper, CounterKind::Deathtouch), 0);
    assert_eq!((s.life(0), s.zone_size(0, ZoneType::Hand)), (20, 0));

    activate_sleeper(&mut s, sleeper, 0);
    assert_eq!(s.game().characteristics(sleeper).pt(), (2, 2));
    activate_sleeper(&mut s, sleeper, 1);
    assert_eq!(s.game().characteristics(sleeper).pt(), (3, 3));
    assert_eq!(counters_of(&s, sleeper, CounterKind::Deathtouch), 1);
    activate_sleeper(&mut s, sleeper, 2);
    assert_eq!(s.game().characteristics(sleeper).pt(), (4, 4));
    assert_eq!((s.life(0), s.zone_size(0, ZoneType::Hand)), (19, 1));

    activate_sleeper(&mut s, sleeper, 0);
    assert_eq!(s.game().characteristics(sleeper).pt(), (3, 3));
}

/// Nishoba Brawler's power is the number of basic land types among lands you
/// control, each type counted once however many lands share it.
#[test]
fn nishoba_brawler_counts_distinct_basic_land_types_you_control() {
    let mut s = five_color_setup(&["Nishoba Brawler"]);
    let brawler = s.force_permanent_on_battlefield(0, "Nishoba Brawler");
    assert_eq!(s.game().characteristics(brawler).pt(), (0, 3));
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Forest");
    assert_eq!(s.game().characteristics(brawler).pt(), (1, 3));
    s.force_permanent_on_battlefield(0, "Island");
    s.force_permanent_on_battlefield(1, "Mountain");
    assert_eq!(s.game().characteristics(brawler).pt(), (2, 3));
}

/// Evolved Sleeper's changes have no duration: its Cleric type and 2/2 base
/// persist into later turns until another activation overwrites them.
#[test]
fn evolved_sleeper_effects_persist_across_turns() {
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Evolved Sleeper"]);
    let sleeper = s.force_permanent_on_battlefield(0, "Evolved Sleeper");
    activate_sleeper(&mut s, sleeper, 0);
    assert_eq!(s.game().characteristics(sleeper).pt(), (2, 2));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.game().characteristics(sleeper).pt(), (2, 2));
}

mod anointed_peacekeeper {
    //! The chosen name taxes activated abilities of either player's sources, but
    //! never mana abilities (CR 602.2b, 605.1a).
    use crate::support::{
        game::{five_color_setup, Scenario},
        play::{cast, choose_entry_value, offers_ability, resolve_top, spend_colorless},
    };
    use managym::state::{game_object::PlayerId, mana::Mana};

    fn name_with_peacekeeper(s: &mut Scenario, name: &str) {
        cast(s, "Anointed Peacekeeper");
        spend_colorless(s);
        resolve_top(s);
        choose_entry_value(s, name);
    }

    #[test]
    fn taxes_activated_abilities_of_either_player_by_two() {
        let mut s = five_color_setup(&["Anointed Peacekeeper", "Scrap Compactor"]);
        let compactor = s.force_permanent_on_battlefield(0, "Scrap Compactor");
        crate::support::game::clear_summoning_sickness(&mut s, compactor);
        name_with_peacekeeper(&mut s, "Scrap Compactor");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "3");
        assert!(!offers_ability(&mut s, compactor, 0), "taxed to {{5}}");
        s.set_player_mana_pool(0, "5");
        assert!(offers_ability(&mut s, compactor, 0));
    }

    /// The tax reaches cards in every zone (2022 ruling): a hand card's
    /// cycling costs {2} more.
    #[test]
    fn taxes_activated_abilities_of_cards_in_hand() {
        use crate::support::{game::force_new_card_in_hand, inspect::can_activate_card};
        let mut s = five_color_setup(&["Anointed Peacekeeper", "Timeless Dragon"]);
        name_with_peacekeeper(&mut s, "Timeless Dragon");
        let dragon = force_new_card_in_hand(&mut s, 0, "Timeless Dragon");
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_activate_card(&s, dragon),
            "plainscycling {{2}} taxed to {{4}}"
        );
        s.set_player_mana_pool(0, "4");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate_card(&s, dragon));
    }

    /// Spells an opponent casts with the chosen name cost {2} more; yours
    /// do not.
    #[test]
    fn taxes_opposing_spells_but_not_your_own() {
        use crate::support::{game::force_new_card_in_hand, play::castable};
        let mut s = five_color_setup(&["Anointed Peacekeeper", "Gray Ogre"]);
        name_with_peacekeeper(&mut s, "Gray Ogre");
        let mine = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, mine), "your own copy is untaxed");

        let mut s = five_color_setup(&["Anointed Peacekeeper", "Gray Ogre"]);
        name_with_peacekeeper(&mut s, "Gray Ogre");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        let theirs = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(1, "2R");
        assert!(!castable(&mut s, theirs), "taxed to {{4}}{{R}}");
        s.set_player_mana_pool(1, "4R");
        assert!(castable(&mut s, theirs));
    }

    #[test]
    fn leaves_mana_abilities_untaxed() {
        for player in [0, 1] {
            let mut s = five_color_setup(&["Anointed Peacekeeper", "Llanowar Elves"]);
            let elves = s.force_permanent_on_battlefield(player, "Llanowar Elves");
            crate::support::game::clear_summoning_sickness(&mut s, elves);
            name_with_peacekeeper(&mut s, "Llanowar Elves");
            s.game_mut().scenario_refresh_priority().unwrap();
            assert_eq!(
                s.game().producible_mana(PlayerId(player)),
                Mana::parse("G"),
                "Elves of player {player} still tap for G"
            );
        }
    }
}

mod quirion_beastcaller {
    use crate::support::{
        game::{five_color_setup, move_to_hand, set_counters, Scenario},
        inspect::counters_of,
        play::{bolt, cast_card, settle, spend_colorless},
    };
    use managym::state::{
        game_object::{PermanentId, Target},
        permanent::CounterKind,
    };

    const DECK: [&str; 5] = [
        "Lightning Bolt",
        "Quirion Beastcaller",
        "Gray Ogre",
        "Hill Giant",
        "Divination",
    ];

    fn plus(s: &Scenario, id: PermanentId) -> i32 {
        counters_of(s, id, CounterKind::PlusOnePlusOne)
    }

    /// Only creature spells grow it.
    #[test]
    fn grows_for_creature_spells_only() {
        let mut s = five_color_setup(&DECK);
        let caller = s.force_permanent_on_battlefield(0, "Quirion Beastcaller");
        for name in ["Divination", "Gray Ogre"] {
            let card = move_to_hand(&mut s, name);
            cast_card(&mut s, card);
            spend_colorless(&mut s);
            settle(&mut s);
        }
        assert_eq!(plus(&s, caller), 1);
    }

    /// Its dying counters are the budget (last known information); each
    /// chosen creature gets its announced share.
    #[test]
    fn death_divides_its_counters_among_targets() {
        let mut s = five_color_setup(&DECK);
        let caller = s.force_permanent_on_battlefield(0, "Quirion Beastcaller");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        set_counters(&mut s, caller, CounterKind::PlusOnePlusOne, 2);
        bolt(&mut s, caller);
        bolt(&mut s, caller);
        settle_with_targets(&mut s, &[ogre, giant]);
        assert_eq!((plus(&s, ogre), plus(&s, giant)), (1, 1));
    }

    /// Counters are divided on announcement; a target that is gone on
    /// resolution loses its share and the rest is not redistributed.
    #[test]
    fn counters_for_an_illegal_target_are_lost() {
        let mut s = five_color_setup(&DECK);
        let caller = s.force_permanent_on_battlefield(0, "Quirion Beastcaller");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        set_counters(&mut s, caller, CounterKind::PlusOnePlusOne, 2);
        bolt(&mut s, caller);
        bolt(&mut s, caller);
        choose_all(&mut s, &[ogre, giant]);
        bolt(&mut s, giant);
        settle(&mut s);
        assert_eq!(plus(&s, ogre), 1);
        assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    }

    /// With no counters the trigger still goes on the stack, targetless.
    #[test]
    fn death_without_counters_has_nothing_to_divide() {
        let mut s = five_color_setup(&DECK);
        let caller = s.force_permanent_on_battlefield(0, "Quirion Beastcaller");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        bolt(&mut s, caller);
        settle(&mut s);
        assert_eq!(plus(&s, ogre), 0);
    }

    fn settle_with_targets(s: &mut Scenario, targets: &[PermanentId]) {
        choose_all(s, targets);
        settle(s);
    }

    fn choose_all(s: &mut Scenario, targets: &[PermanentId]) {
        for _ in 0..20 {
            let offered = crate::support::inspect::offered_targets(s);
            let Some(&t) = targets
                .iter()
                .map(|t| Target::Permanent(*t))
                .collect::<Vec<_>>()
                .iter()
                .find(|t| offered.contains(t))
            else {
                break;
            };
            if !s.choose_target(t) {
                break;
            }
        }
    }
}

mod the_cruelty_of_gix {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{card_of, zone_of},
        play::{reach_chapter, resolve_everything, resolve_top, search_select, select_card},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    /// Chapter I discards a chosen creature or planeswalker card, never a land.
    #[test]
    fn chapter_one_discards_a_chosen_creature_from_the_revealed_hand() {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "The Cruelty of Gix",
            "Gray Ogre",
            "Plains",
        ]);
        let saga = s.force_permanent_on_battlefield(0, "The Cruelty of Gix");
        clear_hand(&mut s, 1);
        let land = force_new_card_in_hand(&mut s, 1, "Plains");
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        reach_chapter(&mut s, saga, 1);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        select_card(&mut s, ogre);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
    }

    /// Chapter II tutors any card and costs 3 life.
    #[test]
    fn chapter_two_searches_for_any_card_and_loses_three_life() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Cruelty of Gix", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "The Cruelty of Gix");
        reach_chapter(&mut s, saga, 2);
        resolve_top(&mut s);
        let names = search_select(&mut s, |n| n == "Gray Ogre");
        assert!(names.iter().any(|n| n == "Gray Ogre"));
        resolve_everything(&mut s);
        assert_eq!(s.life(0), 17);
    }

    /// Chapter III reanimates from any graveyard under your control.
    #[test]
    fn chapter_three_reanimates_from_an_opponents_graveyard() {
        let mut s = five_color_setup(&["Lightning Bolt", "The Cruelty of Gix", "Gray Ogre"]);
        let saga = s.force_permanent_on_battlefield(0, "The Cruelty of Gix");
        let dead = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        reach_chapter(&mut s, saga, 3);
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, dead), Some(ZoneType::Battlefield));
        let back = crate::support::inspect::permanent_of(&s, dead).unwrap();
        assert_eq!(
            s.game().state.permanents[back].as_ref().unwrap().controller,
            PlayerId(0)
        );
        let _ = card_of;
    }
}

mod guardian_of_new_benalia {
    use crate::support::game::{clear_summoning_sickness, five_color_setup, Scenario};
    use crate::support::inspect::{observed, permanent_named, tapped};
    use crate::support::play::settle;
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PermanentId;

    fn setup(helpers: &[&str]) -> (Scenario, PermanentId) {
        let mut deck = vec!["Guardian of New Benalia"];
        deck.extend_from_slice(helpers);
        let mut s = five_color_setup(&deck);
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        clear_summoning_sickness(&mut s, guardian);
        for name in helpers {
            let id = s.force_permanent_on_battlefield(0, name);
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        (s, guardian)
    }

    /// Declare `attacker` attacking and decline every other creature.
    fn attack_with(s: &mut Scenario, attacker: PermanentId) {
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let index = s.action_space().actions.iter().position(|action| {
                matches!(action, Action::DeclareAttacker { permanent, attack: Some(_), .. }
                    if *permanent == attacker)
            });
            match index {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
    }

    fn enlist_offers(s: &Scenario) -> Vec<Action> {
        if s.action_space().kind != ActionSpaceKind::LookAndSelect {
            return Vec::new();
        }
        s.action_space().actions.clone()
    }

    fn resolve_triggers(s: &mut Scenario) {
        for _ in 0..20 {
            match s.action_space().kind {
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => return,
                _ => {
                    let index = s
                        .action_space()
                        .actions
                        .iter()
                        .position(|a| matches!(a, Action::PassPriority { .. }))
                        .unwrap_or(0);
                    s.step_action(index);
                }
            }
        }
    }

    /// CR 702.154a–b: enlisting taps the helper, and the reflexive trigger
    /// adds its power to the attacker until end of turn.
    #[test]
    fn enlisting_taps_the_helper_and_adds_its_power() {
        let (mut s, guardian) = setup(&["Gray Ogre"]);
        let ogre = permanent_named(&s, "Gray Ogre");
        attack_with(&mut s, guardian);
        let offers = enlist_offers(&s);
        assert!(
            offers
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })),
            "{offers:?}"
        );
        assert!(offers.iter().any(|a| matches!(a, Action::Decline { .. })));
        let pick = offers
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap();
        s.step_action(pick);
        assert!(tapped(&s, ogre));
        resolve_triggers(&mut s);
        assert_eq!(observed(&s, guardian).power, 4);
        assert!(tapped(&s, guardian));
    }

    /// Declining the optional cost taps nothing and adds no power.
    #[test]
    fn declining_to_enlist_adds_no_power() {
        let (mut s, guardian) = setup(&["Gray Ogre"]);
        let ogre = permanent_named(&s, "Gray Ogre");
        attack_with(&mut s, guardian);
        let decline = enlist_offers(&s)
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("enlist is optional");
        s.step_action(decline);
        resolve_triggers(&mut s);
        assert!(!tapped(&s, ogre));
        assert_eq!(observed(&s, guardian).power, 2);
    }

    /// A creature that came under its controller's control this turn
    /// can't pay the {T}-style cost, so no enlist offer appears.
    #[test]
    fn summoning_sick_creatures_are_not_offered() {
        let mut s = five_color_setup(&["Guardian of New Benalia", "Gray Ogre"]);
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        clear_summoning_sickness(&mut s, guardian);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, guardian);
        assert!(enlist_offers(&s).is_empty());
    }

    /// CR 702.154a: a tapped creature can't be tapped again, so one helper
    /// can enlist for only one of two attacking Guardians.
    #[test]
    fn two_attackers_cannot_share_one_helper() {
        let mut s = five_color_setup(&[
            "Guardian of New Benalia",
            "Guardian of New Benalia",
            "Gray Ogre",
        ]);
        let first = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        let second = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for id in [first, second, ogre] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let index = s.action_space().actions.iter().position(|a| {
                matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. }
                    if *permanent == first || *permanent == second)
            });
            match index {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
        let mut enlisted = 0;
        for _ in 0..4 {
            let offers = enlist_offers(&s);
            let Some(pick) = offers
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
            else {
                break;
            };
            s.step_action(pick);
            enlisted += 1;
        }
        assert_eq!(enlisted, 1, "the lone helper taps once");
        assert!(tapped(&s, ogre));
    }

    /// CR 508.1g–h: enlist is paid before the attack tax, so a creature
    /// whose tap would leave the tax unpayable (the lone mana source) is not
    /// offered, while a creature that doesn't produce mana still is.
    #[test]
    fn enlist_candidates_must_leave_the_attack_tax_payable() {
        use crate::support::game::five_color_unfunded_setup;
        let dain = "Dáin, Lord of the Iron Hills";
        let mut s = five_color_unfunded_setup(&[
            "Guardian of New Benalia",
            "Gray Ogre",
            "Llanowar Elves",
            dain,
        ]);
        s.force_permanent_on_battlefield(1, dain);
        s.game_mut().state.players[1].enduring_story = true;
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        for id in [guardian, ogre, elves] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, guardian);
        let offers = enlist_offers(&s);
        let offered = offers
            .iter()
            .filter(|a| matches!(a, Action::SelectCard { .. }))
            .count();
        assert_eq!(offered, 1, "only the Ogre may enlist");
        let pick = offers
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap();
        s.step_action(pick);
        assert!(tapped(&s, ogre), "the offered helper is Gray Ogre");
        assert!(!tapped(&s, elves), "Llanowar Elves keeps the tax payable");
    }

    #[test]
    fn declining_one_instance_preserves_helpers_until_the_last_affordable_tap() {
        use crate::support::game::{five_color_unfunded_setup, until_end_of_turn};
        use managym::state::{card::StaticAbility, effect::Modification};

        let guardian = "Guardian of New Benalia";
        let elves = "Llanowar Elves";
        let dain = "Dáin, Lord of the Iron Hills";
        let mut s = five_color_unfunded_setup(&[guardian, elves, dain, "Forest"]);
        s.force_permanent_on_battlefield(1, dain);
        s.game_mut().state.players[1].enduring_story = true;
        s.force_permanent_on_battlefield(0, "Forest");
        let attackers = [guardian; 3].map(|name| s.force_permanent_on_battlefield(0, name));
        let helpers = [elves; 3].map(|name| s.force_permanent_on_battlefield(0, name));
        for id in attackers.into_iter().chain(helpers) {
            clear_summoning_sickness(&mut s, id);
        }
        for attacker in attackers {
            until_end_of_turn(
                &mut s,
                attacker,
                Modification::GrantStatic(Box::new(StaticAbility::Enlist)),
            );
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let attack = s.action_space().actions.iter().position(|action| {
                matches!(action, Action::DeclareAttacker { permanent, attack: Some(_), .. }
                    if attackers.contains(permanent))
            });
            match attack {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
        let expected: Vec<_> = s
            .game()
            .state
            .combat
            .as_ref()
            .unwrap()
            .attackers()
            .flat_map(|id| [id, id])
            .collect();
        assert_eq!(expected.len(), 6);
        let offers = enlist_offers(&s);
        let decline = offers
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .unwrap();
        let pick = offers
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap();
        s.assert_exact_restore(|s| {
            assert_eq!(enlist_offers(s), offers);
            s.step_action(decline);
            assert_eq!(enlist_offers(s), offers);
            assert_eq!(
                s.game().state.combat.as_ref().unwrap().enlist_asked,
                expected[..2]
            );
            s.step_action(pick);
            assert!(enlist_offers(s).is_empty());
            assert_eq!(helpers.iter().filter(|&&id| tapped(s, id)).count(), 1);
            assert_eq!(
                s.game().state.combat.as_ref().unwrap().enlist_asked,
                expected
            );
        });
    }

    /// CR 107.1b + CR 702.154a: an enlisted creature with negative power adds
    /// 0, not a reduction.
    #[test]
    fn enlisting_a_negative_power_creature_adds_nothing() {
        use crate::support::game::until_end_of_turn;
        use managym::state::effect::Modification;
        let (mut s, guardian) = setup(&["Gray Ogre"]);
        let ogre = permanent_named(&s, "Gray Ogre");
        until_end_of_turn(&mut s, ogre, Modification::pump(-6, 0));
        assert!(observed(&s, ogre).power < 0);
        attack_with(&mut s, guardian);
        let pick = enlist_offers(&s)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .expect("a negative-power creature may still enlist");
        s.step_action(pick);
        resolve_triggers(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(observed(&s, guardian).power, 2);
    }

    /// CR 702.154a + CR 302.6: a creature with haste that came under control
    /// this turn can be enlisted; its power joins the attacker.
    #[test]
    fn a_hasty_new_creature_may_be_enlisted() {
        let mut s = five_color_setup(&["Guardian of New Benalia", "Raging Goblin"]);
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        clear_summoning_sickness(&mut s, guardian);
        let goblin = s.force_permanent_on_battlefield(0, "Raging Goblin");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, guardian);
        let pick = enlist_offers(&s)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .expect("haste lets a new creature enlist");
        s.step_action(pick);
        resolve_triggers(&mut s);
        assert!(tapped(&s, goblin));
        assert_eq!(observed(&s, guardian).power, 3);
    }

    /// Ruling 2022-09-09: tapping another creature for enlist triggers
    /// "whenever this creature enlists a creature" (scry 2).
    #[test]
    fn enlisting_triggers_the_scry() {
        let (mut s, guardian) = setup(&["Gray Ogre"]);
        attack_with(&mut s, guardian);
        let pick = enlist_offers(&s)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap();
        s.step_action(pick);
        let mut scried = false;
        for _ in 0..20 {
            match s.action_space().kind {
                ActionSpaceKind::Scry => {
                    scried = true;
                    s.step_action(0);
                }
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        assert!(scried, "enlisting scries");
    }

    /// Ruling 2022-09-09: the discard ability may be activated while the
    /// Guardian is tapped, and more than once.
    #[test]
    fn the_discard_ability_works_while_tapped_and_repeatedly() {
        use crate::support::inspect::{hand, keywords};
        use crate::support::play::{activate, select_cost_cards};
        let mut s = five_color_setup(&["Guardian of New Benalia", "Lightning Bolt"]);
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        s.advance_to_step(StepKind::Main);
        s.game_mut().state.permanents[guardian]
            .as_mut()
            .unwrap()
            .tapped = true;
        for _ in 0..2 {
            crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        }
        let before = hand(&s, 0).len();
        for round in 1..=2 {
            activate(&mut s, guardian, 0);
            select_cost_cards(&mut s);
            settle(&mut s);
            assert_eq!(hand(&s, 0).len(), before - round);
        }
        assert!(tapped(&s, guardian));
        let _ = keywords(&s, guardian);
    }

    /// CR 508.1g: a grouped `DeclareAttackers` command raises the same enlist
    /// offer as the per-creature path, and enlisting still taps the helper.
    #[test]
    fn a_grouped_attack_declaration_raises_the_enlist_offer() {
        use managym::flow::decision_group::{DecisionChoice, DecisionSpec, PlannedAttack};
        let (mut s, guardian) = setup(&["Gray Ogre"]);
        let ogre = permanent_named(&s, "Gray Ogre");
        let decision = s.game().decision(None).expect("attack decision");
        let DecisionSpec::DeclareAttackers { declarable, .. } = &decision.spec else {
            panic!("grouped attacker declaration");
        };
        let entity = s.game().state.permanents[guardian].as_ref().unwrap().id.0;
        let candidate = declarable
            .iter()
            .find(|c| c.item.entity == entity)
            .unwrap_or_else(|| panic!("{declarable:?} lacks {entity}"));
        let attackers = vec![PlannedAttack {
            creature: candidate.item,
            defender: None,
        }];
        s.game_mut()
            .submit(
                Some(&decision.address),
                &DecisionChoice::DeclareAttackers { attackers },
            )
            .unwrap();
        let offers = enlist_offers(&s);
        let pick = offers
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .expect("grouped declaration offers enlist");
        s.step_action(pick);
        assert!(tapped(&s, ogre));
        resolve_triggers(&mut s);
        assert_eq!(observed(&s, guardian).power, 4);
    }

    /// CR 608.2h: the reflexive trigger uses the enlisted creature's last
    /// known power when it dies before the trigger resolves.
    #[test]
    fn enlisted_power_survives_the_helper_dying_in_response() {
        use crate::support::play::bolt;
        let mut s = five_color_setup(&["Guardian of New Benalia", "Gray Ogre", "Lightning Bolt"]);
        let guardian = s.force_permanent_on_battlefield(0, "Guardian of New Benalia");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for id in [guardian, ogre] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, guardian);
        let pick = enlist_offers(&s)
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap();
        s.step_action(pick);
        while s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        }
        assert!(!s.game().state.stack_objects.is_empty());
        bolt(&mut s, ogre);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        resolve_triggers(&mut s);
        assert_eq!(observed(&s, guardian).power, 4);
    }

    /// A creature declared attacking alongside the Guardian isn't a legal
    /// helper (CR 702.154a), so no enlist offer appears.
    #[test]
    fn attacking_creatures_are_not_offered() {
        let (mut s, guardian) = setup(&["Serra Angel"]);
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let index = s.action_space().actions.iter().position(|a| {
                matches!(
                    a,
                    Action::DeclareAttacker {
                        attack: Some(_),
                        ..
                    }
                )
            });
            match index {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
        let _ = guardian;
        assert!(
            enlist_offers(&s).is_empty(),
            "{:?}",
            s.action_space().actions
        );
        settle(&mut s);
    }
}

/// Elas il-Kor gains 1 life for each other creature entering under its
/// controller, and drains each opponent 1 whenever another of them dies; its
/// own entering and the opponent's creatures do nothing.
#[test]
fn elas_il_kor_gains_on_entering_creatures_and_drains_on_dying_ones() {
    use crate::support::{
        game::put_onto_battlefield,
        play::{bolt, resolve_everything},
    };

    let mut s = five_color_setup(&[
        "Elas il-Kor, Sadistic Pilgrim",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let elas = put_onto_battlefield(&mut s, 0, "Elas il-Kor, Sadistic Pilgrim");
    resolve_everything(&mut s);
    s.assert_life(0, 20);

    put_onto_battlefield(&mut s, 1, "Gray Ogre");
    resolve_everything(&mut s);
    s.assert_life(0, 20);
    s.assert_life(1, 20);

    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    resolve_everything(&mut s);
    s.assert_life(0, 21);

    bolt(&mut s, ogre);
    resolve_everything(&mut s);
    s.assert_life(1, 19);
    s.assert_life(0, 21);

    bolt(&mut s, elas);
    resolve_everything(&mut s);
    s.assert_life(1, 19);
}

/// Elas il-Kor sees the other creatures that enter with it (CR 603.6a) and the other
/// creatures that die with it (CR 603.10a): one trigger for each.
#[test]
fn elas_il_kor_triggers_for_each_creature_entering_or_dying_at_the_same_time() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{cast, settle, spend_colorless},
    };
    const ELAS: &str = "Elas il-Kor, Sadistic Pilgrim";
    let mut s = five_color_setup(&[
        ELAS,
        "Gray Ogre",
        "Savannah Lions",
        "Rise of the Dark Realms",
        "Damnation",
    ]);
    for name in [ELAS, "Gray Ogre", "Savannah Lions"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    cast(&mut s, "Rise of the Dark Realms");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, ELAS).len(), 1);
    s.assert_life(0, 22);
    cast(&mut s, "Damnation");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, ELAS).is_empty());
    s.assert_life(1, 18);
    s.assert_life(0, 22);
}

mod zur_eternal_schemer {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };
    use managym::state::{card::Keyword, target::Target};

    /// Zur animates a non-Aura enchantment with base P/T equal to its mana
    /// value, and only enchantment creatures gain the three keywords.
    #[test]
    fn animates_an_enchantment_that_then_gains_zurs_keywords() {
        let mut s =
            five_color_setup(&["Zur, Eternal Schemer", "Kumano Faces Kakkazan", "Gray Ogre"]);
        let zur = s.force_permanent_on_battlefield(0, "Zur, Eternal Schemer");
        clear_summoning_sickness(&mut s, zur);
        let saga = s.force_permanent_on_battlefield(0, "Kumano Faces Kakkazan");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(!s
            .game()
            .characteristics(saga)
            .keywords
            .has(Keyword::Lifelink));
        assert!(!s
            .game()
            .characteristics(ogre)
            .keywords
            .has(Keyword::Lifelink));
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, zur, 0);
        assert!(s.choose_target(Target::Permanent(saga)));
        settle(&mut s);
        let c = s.game().characteristics(saga);
        assert!(c.types.is_creature());
        assert_eq!((c.power, c.toughness), (1, 1));
        for k in [Keyword::Deathtouch, Keyword::Lifelink, Keyword::Hexproof] {
            assert!(c.keywords.has(k));
        }
        assert!(!s
            .game()
            .characteristics(ogre)
            .keywords
            .has(Keyword::Hexproof));
    }

    /// An {X} in a battlefield permanent's mana cost is zero, so Zur makes
    /// The Meathook Massacre a 2/2 (ruling 2022-09-09).
    #[test]
    fn an_x_in_the_animated_enchantments_cost_counts_as_zero() {
        let mut s = five_color_setup(&["Zur, Eternal Schemer", "The Meathook Massacre"]);
        let zur = s.force_permanent_on_battlefield(0, "Zur, Eternal Schemer");
        clear_summoning_sickness(&mut s, zur);
        let massacre = s.force_permanent_on_battlefield(0, "The Meathook Massacre");
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, zur, 0);
        assert!(s.choose_target(Target::Permanent(massacre)));
        settle(&mut s);
        let c = s.game().characteristics(massacre);
        assert!(c.types.is_creature());
        assert_eq!((c.power, c.toughness), (2, 2));
    }

    /// The animation has no duration: it outlasts the turn (ruling 2022-09-09).
    #[test]
    fn the_animation_lasts_past_end_of_turn() {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Zur, Eternal Schemer", "Kumano Faces Kakkazan"]);
        let zur = s.force_permanent_on_battlefield(0, "Zur, Eternal Schemer");
        clear_summoning_sickness(&mut s, zur);
        let saga = s.force_permanent_on_battlefield(0, "Kumano Faces Kakkazan");
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, zur, 0);
        assert!(s.choose_target(Target::Permanent(saga)));
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert!(s.game().characteristics(saga).types.is_creature());
    }
}

/// Crystal Grotto taps for {C}; {1},{T} turns that mana into any one color.
#[test]
fn crystal_grotto_taps_for_colorless_and_filters_into_any_color() {
    use crate::support::{
        inspect::tapped,
        play::{activate, choose_mode, spend_colorless, tap_for_mana},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_setup(&["Crystal Grotto"]);
    let grotto = s.force_permanent_on_battlefield(0, "Crystal Grotto");
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    tap_for_mana(&mut s, grotto);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("C")
    );

    s.game_mut().state.permanents[grotto]
        .as_mut()
        .unwrap()
        .tapped = false;
    activate(&mut s, grotto, 0);
    spend_colorless(&mut s);
    choose_mode(&mut s, 2);
    crate::support::play::settle(&mut s);
    assert!(tapped(&s, grotto));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("B")
    );
}

/// Crystal Grotto offers a scry decision for the top card as it enters.
#[test]
fn crystal_grotto_scries_when_it_enters() {
    use crate::support::{game::move_card, inspect::library_card, play::pass_until};
    let mut s = five_color_setup(&["Crystal Grotto"]);
    let grotto = library_card(&s, 0, "Crystal Grotto");
    move_card(&mut s, grotto, managym::state::zone::ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Scry);
}

/// Shore Up pumps and untaps only your own creature, which gains hexproof.
#[test]
fn shore_up_pumps_untaps_and_protects_your_creature() {
    use crate::support::play::{cast, settle};
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Shore Up", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    let base = s.game().characteristics(ogre).power;
    cast(&mut s, "Shore Up");
    assert!(!s.choose_target(Target::Permanent(theirs)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let c = s.game().characteristics(ogre);
    assert_eq!(c.power, base + 1);
    assert!(c.keywords.has(Keyword::Hexproof));
    assert!(!s.game().state.permanents[ogre].as_ref().unwrap().tapped);
}

mod serra_redeemer {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_named},
        play::{cast, resolve_top, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    /// WotC ruling: the power check happens as the creature enters.
    #[test]
    fn serra_redeemer_checks_power_only_as_the_creature_enters() {
        let mut s = five_color_setup(&["Serra Redeemer", "Gray Ogre", "Stickytongue Sentinel"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let redeemer = s.force_permanent_on_battlefield(0, "Serra Redeemer");
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert_eq!(counters(&s, ogre), 2);
        assert_eq!(s.game().characteristics(ogre).power, 4);
        cast(&mut s, "Stickytongue Sentinel");
        settle(&mut s);
        let sentinel = permanent_named(&s, "Stickytongue Sentinel");
        assert_eq!(counters(&s, sentinel), 0, "power 3 on entering");
        assert_eq!(counters(&s, redeemer), 0, "never triggers on itself");
    }

    /// The power is read as the creature enters, so an anthem that already
    /// lifts the 2/2 to power 3 means no counters.
    #[test]
    fn serra_redeemer_sees_anthem_power_on_entering() {
        let mut s = five_color_setup(&["Serra Redeemer", "Moonrise Cleric", "Honor of the Pure"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Serra Redeemer");
        s.force_permanent_on_battlefield(0, "Honor of the Pure");
        cast(&mut s, "Moonrise Cleric");
        settle(&mut s);
        let cleric = permanent_named(&s, "Moonrise Cleric");
        assert_eq!(counters(&s, cleric), 0, "power 3 on entering");
    }

    /// Pumping the 2/2 above power 2 in response does not stop the trigger.
    #[test]
    fn serra_redeemer_trigger_still_resolves_after_a_response_pump() {
        let mut s = five_color_setup(&["Serra Redeemer", "Gray Ogre", "Giant Growth"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Serra Redeemer");
        cast(&mut s, "Gray Ogre");
        resolve_top(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert_eq!(s.game().state.stack_objects.len(), 1, "trigger waits");
        cast(&mut s, "Giant Growth");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, 5);
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 2);
    }
}
