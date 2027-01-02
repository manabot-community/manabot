//! Tests for cards filed in `src/aer.rs`, in card order.

use crate::support::{
    game::{five_color_setup, five_color_setup_counts, set_counters},
    inspect::keywords,
    play::{cast_owned, settle, settle_targeting_opponent},
};
use managym::state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType};

#[test]
fn heroic_intervention_protects_only_your_permanents() {
    let mut s = five_color_setup(&["Heroic Intervention", "Gray Ogre", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Heroic Intervention");
    settle(&mut s);
    for id in [ogre, ring] {
        assert!(keywords(&s, id).has(Keyword::Hexproof));
        assert!(keywords(&s, id).has(Keyword::Indestructible));
    }
    assert!(!keywords(&s, foe).has(Keyword::Hexproof));
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!keywords(&s, late).has(Keyword::Hexproof));
    assert!(!keywords(&s, late).has(Keyword::Indestructible));
}

#[test]
fn heroic_intervention_does_not_save_a_planeswalker_at_zero_loyalty() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::cast,
    };

    let mut s = five_color_setup(&[
        "Heroic Intervention",
        "Lightning Bolt",
        "Chandra, Torch of Defiance",
    ]);
    let walker = s.force_permanent_on_battlefield(0, "Chandra, Torch of Defiance");
    let card = card_of(&s, walker);
    set_counters(&mut s, walker, CounterKind::Loyalty, 3);
    cast_owned(&mut s, "Heroic Intervention");
    settle(&mut s);
    assert!(keywords(&s, walker).has(Keyword::Indestructible));
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(walker)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// "{T}: Add {G}": a 1/3 that taps for green once it is no longer
/// summoning-sick.
#[test]
fn foundations_5f_druid_of_the_cowl() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::tapped,
        play::tap_for_mana,
    };
    use managym::{
        flow::turn::StepKind,
        state::{mana::Mana, player::ManaFloats},
    };
    let mut s = five_color_unfunded_setup(&["Druid of the Cowl"]);
    s.game_mut().mana_floats[0] = ManaFloats::All;
    let druid = s.force_permanent_on_battlefield(0, "Druid of the Cowl");
    assert_eq!(s.game().characteristics(druid).pt(), (1, 3));
    clear_summoning_sickness(&mut s, druid);
    s.advance_to_active_step(0, StepKind::Upkeep);
    tap_for_mana(&mut s, druid);
    assert!(tapped(&s, druid));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("G")
    );
}

/// Fatal Push: mana value 2 or less always; with revolt (any permanent left
/// the battlefield under your control this turn) mana value 4 or less.
fn push_into(creature: &str, revolt: bool) -> Option<managym::state::zone::ZoneType> {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::bolt,
    };
    let mut s = five_color_setup(&["Fatal Push", creature, "Llanowar Elves", "Lightning Bolt"]);
    let victim = s.force_permanent_on_battlefield(1, creature);
    let card = card_of(&s, victim);
    if revolt {
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        s.game_mut().scenario_refresh_priority().unwrap();
        bolt(&mut s, elves);
        settle(&mut s);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Fatal Push");
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    zone_of(&s, card)
}

#[test]
fn fatal_push_destroys_mana_value_two_or_less_without_revolt() {
    assert_eq!(
        push_into("Llanowar Elves", false),
        Some(ZoneType::Graveyard)
    );
}

#[test]
fn fatal_push_spares_mana_value_three_without_revolt_and_kills_it_with() {
    assert_eq!(push_into("Gray Ogre", false), Some(ZoneType::Battlefield));
    assert_eq!(push_into("Gray Ogre", true), Some(ZoneType::Graveyard));
}

#[test]
fn fatal_push_with_revolt_still_spares_mana_value_five_or_more() {
    assert_eq!(push_into("Siege Wurm", true), Some(ZoneType::Battlefield));
}

/// Sram draws for each Aura, Equipment or Vehicle spell its controller
/// casts, and for nothing else.
#[test]
fn sram_draws_for_aura_equipment_and_vehicle_spells_only() {
    use crate::support::{inspect::hand, play::cast};
    for (spell, draws) in [
        ("Swiftfoot Boots", 1),
        ("Pacifism", 1),
        ("Cultivator's Caravan", 1),
        ("Gray Ogre", 0),
    ] {
        let mut s = five_color_setup(&["Sram, Senior Edificer", spell, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Sram, Senior Edificer");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let before = hand(&s, 0).len();
        cast(&mut s, spell);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + draws, "{spell}");
    }
}

/// Revolt counts a token leaving the battlefield, whatever moved it: a
/// sacrificed Treasure turns Fatal Push up to mana value 4.
#[test]
fn fatal_push_revolt_counts_a_sacrificed_token() {
    use crate::support::{
        inspect::{card_of, permanent_named, zone_of},
        play::{activate_first, choose},
    };
    use managym::{agent::action::Action, state::game_object::PlayerId};
    let mut s = five_color_setup(&["Fatal Push", "Gray Ogre"]);
    s.allow_priority_floats();
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, victim);
    s.game_mut().create_token("token.treasure", PlayerId(0));
    let treasure = permanent_named(&s, "Treasure Token");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_first(&mut s, treasure);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    cast_owned(&mut s, "Fatal Push");
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Sram's draw trigger resolves while the Equipment spell that caused it is
/// still on the stack.
#[test]
fn sram_trigger_resolves_before_the_spell_that_caused_it() {
    use crate::support::{
        inspect::{hand, zone_of},
        play::{cast, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&["Sram, Senior Edificer", "Swiftfoot Boots"]);
    s.force_permanent_on_battlefield(0, "Sram, Senior Edificer");
    let before = hand(&s, 0).len();
    let boots = cast(&mut s, "Swiftfoot Boots");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    // `cast` conjures the card into the stack, so the draw is the only gain.
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert_eq!(zone_of(&s, boots), Some(ZoneType::Stack));
}

/// Revolt counts only permanents that left under your control: an opposing
/// permanent dying leaves Fatal Push at mana value 2 or less.
#[test]
fn fatal_push_revolt_ignores_an_opponents_permanent_leaving() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::bolt,
    };
    let mut s = five_color_setup(&[
        "Fatal Push",
        "Gray Ogre",
        "Llanowar Elves",
        "Lightning Bolt",
    ]);
    let victim = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, victim);
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.game_mut().scenario_refresh_priority().unwrap();
    bolt(&mut s, elves);
    settle(&mut s);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Fatal Push");
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn metallic_mimic_adds_a_counter_only_to_later_chosen_type_creatures_you_control() {
    use crate::support::{
        inspect::{counters, permanent_named},
        play::{cast, choose_entry_value, enter_and_settle, resolve_top, spend_colorless},
    };

    let mut s = five_color_setup(&["Metallic Mimic", "Llanowar Elves", "Gray Ogre"]);
    let early = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    cast(&mut s, "Metallic Mimic");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Elf");
    let mimic = permanent_named(&s, "Metallic Mimic");
    assert!(s.game().characteristics(mimic).has_subtype("Elf"));
    assert!(s.game().characteristics(mimic).has_subtype("Shapeshifter"));
    assert_eq!(counters(&s, mimic), 0);
    assert_eq!(counters(&s, early), 0);

    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    enter_and_settle(&mut s, "Llanowar Elves");
    let mine: Vec<_> = s.battlefield_permanents_named(0, "Llanowar Elves");
    assert_eq!(mine.len(), 2);
    assert_eq!(mine.iter().map(|&id| counters(&s, id)).sum::<i32>(), 1);
    for id in s.battlefield_permanents_named(1, "Llanowar Elves") {
        assert_eq!(counters(&s, id), 0);
    }

    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(counters(&s, permanent_named(&s, "Gray Ogre")), 0);
}

/// CR 702.136a, 614.12: Riot's counter-or-haste answer is separate from the
/// entry's own creature-type choice, so Metallic Mimic under Rhythm of the
/// Wild makes both.
#[test]
fn metallic_mimic_under_rhythm_of_the_wild_makes_both_choices() {
    use crate::support::{
        inspect::{counters, permanent_named},
        play::{cast, choose_entry_value, choose_mode, resolve_top, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Metallic Mimic", "Rhythm of the Wild"]);
    s.force_permanent_on_battlefield(0, "Rhythm of the Wild");
    cast(&mut s, "Metallic Mimic");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Elf");
    choose_mode(&mut s, 0);
    settle(&mut s);
    let mimic = permanent_named(&s, "Metallic Mimic");
    assert!(s.game().characteristics(mimic).has_subtype("Elf"));
    assert_eq!(counters(&s, mimic), 1);
}

#[test]
fn metallic_mimic_offers_only_creature_types() {
    let types = managym::state::subtype::creature_type_names();
    assert!(types.contains(&"Shapeshifter"));
    assert!(!types.contains(&"Artifact"));
    assert!(!types.contains(&"Vehicle"));
}

#[test]
fn metallic_mimic_counts_a_copy_by_the_types_it_enters_with() {
    use crate::support::{
        inspect::{counters, permanent_named},
        play::{cast, cast_clone_as, choose_entry_value, resolve_top, spend_colorless},
    };

    let mut s = five_color_setup(&["Metallic Mimic", "Clone", "Clone", "Llanowar Elves"]);
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    cast(&mut s, "Metallic Mimic");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Shapeshifter");
    let mimic = permanent_named(&s, "Metallic Mimic");

    let copy = cast_clone_as(&mut s, elves);
    let copy = crate::support::inspect::permanent_of(&s, copy).unwrap();
    assert_eq!(counters(&s, copy), 0);
    assert_eq!(counters(&s, mimic), 0);
}

/// Mechanized Production copies the enchanted artifact each upkeep, and
/// wins once eight artifacts share a name (CR 201.2, 707.2).
fn cast_mechanized_production(
    s: &mut crate::support::game::Scenario,
    host: managym::state::game_object::PermanentId,
) {
    use crate::support::play::{cast, spend_colorless};
    cast(s, "Mechanized Production");
    assert!(s.choose_target(Target::Permanent(host)));
    spend_colorless(s);
    settle(s);
}

#[test]
fn mechanized_production_copies_the_enchanted_artifact_each_upkeep() {
    let mut s = five_color_setup(&["Mechanized Production", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    mechanized_production_at_upkeep(&mut s, ring);
    settle(&mut s);
    let rings = s.battlefield_permanents_named(0, "Sol Ring");
    assert_eq!(rings.len(), 2);
    assert!(!s.game().is_game_over());
}

#[test]
fn mechanized_production_wins_with_eight_artifacts_of_one_name() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Mechanized Production", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Sol Ring");
    }
    cast_mechanized_production(&mut s, ring);
    let mut upkeeps = 0;
    while !s.game().is_game_over() && upkeeps < 6 {
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        upkeeps += 1;
    }
    // Four Sol Rings plus one token per upkeep: the fourth upkeep makes the
    // eighth, and the same resolution wins ("Then if you control eight...").
    assert!(s.game().is_game_over());
    assert_eq!(upkeeps, 4);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 8);
}

/// Put Mechanized Production on `host` and stop at the opening player's
/// upkeep with its trigger on the stack.
fn mechanized_production_at_upkeep(
    s: &mut crate::support::game::Scenario,
    host: managym::state::game_object::PermanentId,
) {
    use managym::flow::turn::StepKind;
    cast_mechanized_production(s, host);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Upkeep);
}

/// The eight same-name artifacts need not share the enchanted artifact's name.
#[test]
fn mechanized_production_wins_with_eight_of_a_name_other_than_the_enchanted_one() {
    let mut s = five_color_setup_counts(&[
        ("Mechanized Production", 1),
        ("Burnished Hart", 1),
        ("Sol Ring", 8),
    ]);
    let hart = s.force_permanent_on_battlefield(0, "Burnished Hart");
    for _ in 0..8 {
        s.force_permanent_on_battlefield(0, "Sol Ring");
    }
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 8);
    mechanized_production_at_upkeep(&mut s, hart);
    settle(&mut s);
    assert!(s.game().is_game_over());
    assert_eq!(s.battlefield_permanents_named(0, "Burnished Hart").len(), 2);
}

/// Eight same-name permanents that are not artifacts do not win.
#[test]
fn mechanized_production_does_not_count_same_name_nonartifacts() {
    let mut s = five_color_setup_counts(&[
        ("Mechanized Production", 1),
        ("Sol Ring", 1),
        ("Gray Ogre", 8),
    ]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    for _ in 0..8 {
        s.force_permanent_on_battlefield(0, "Gray Ogre");
    }
    mechanized_production_at_upkeep(&mut s, ring);
    settle(&mut s);
    assert!(!s.game().is_game_over());
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 2);
}

/// With the enchanted artifact gone in response, the Aura falls off as a
/// state-based action, no token is made, and the win check still happens.
#[test]
fn mechanized_production_still_checks_for_a_win_after_its_artifact_dies() {
    use crate::support::{inspect::card_of, play::bolt};
    let mut s = five_color_setup_counts(&[
        ("Mechanized Production", 1),
        ("Burnished Hart", 1),
        ("Lightning Bolt", 1),
        ("Sol Ring", 8),
    ]);
    let hart = s.force_permanent_on_battlefield(0, "Burnished Hart");
    for _ in 0..8 {
        s.force_permanent_on_battlefield(0, "Sol Ring");
    }
    mechanized_production_at_upkeep(&mut s, hart);
    let aura = s.battlefield_permanents_named(0, "Mechanized Production")[0];
    let production = card_of(&s, aura);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    bolt(&mut s, hart);
    assert!(s
        .battlefield_permanents_named(0, "Burnished Hart")
        .is_empty());
    assert_eq!(
        crate::support::inspect::zone_of(&s, production),
        Some(ZoneType::Graveyard)
    );
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Burnished Hart")
        .is_empty());
    assert!(s.game().is_game_over());
}

/// When the Aura and its artifact leave together, the token is a copy of the
/// artifact as it last existed (CR 608.2h).
#[test]
fn mechanized_production_copies_the_last_known_artifact_when_both_leave_together() {
    use crate::support::play::cast_profile;
    use managym::state::card::{SpellProfile, TextSwap};
    let mut s = five_color_setup(&["Mechanized Production", "Sol Ring", "Cyclonic Rift"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    mechanized_production_at_upkeep(&mut s, ring);
    s.pass_priority();
    let rift = crate::support::game::force_new_card_in_hand(&mut s, 1, "Cyclonic Rift");
    s.set_player_mana_pool(1, "5UU");
    cast_profile(&mut s, rift, SpellProfile::Swapped(TextSwap::Overload));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Mechanized Production")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
}

/// The win check follows the token's creation in the same resolution, before
/// any enters-the-battlefield trigger of the token resolves.
#[test]
fn mechanized_production_wins_before_the_token_enters_trigger_resolves() {
    let mut s = five_color_setup_counts(&[("Mechanized Production", 1), ("Well-Worn Spatula", 7)]);
    let spatulas: Vec<_> = (0..7)
        .map(|_| s.force_permanent_on_battlefield(0, "Well-Worn Spatula"))
        .collect();
    mechanized_production_at_upkeep(&mut s, spatulas[0]);
    settle(&mut s);
    assert!(s.game().is_game_over());
    assert_eq!(
        s.life(0),
        20,
        "the token's life-gain trigger never resolved"
    );
}

/// The token has the copied artifact's enters-the-battlefield ability.
#[test]
fn mechanized_production_token_triggers_the_copied_enters_ability() {
    let mut s = five_color_setup(&["Mechanized Production", "Well-Worn Spatula"]);
    let spatula = s.force_permanent_on_battlefield(0, "Well-Worn Spatula");
    mechanized_production_at_upkeep(&mut s, spatula);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Well-Worn Spatula").len(),
        2
    );
    assert_eq!(s.life(0), 22);
}

/// The token copies printed characteristics only: no tapped status or counters.
#[test]
fn mechanized_production_token_copies_neither_counters_nor_tapped_status() {
    use crate::support::inspect::{counters, tapped};
    let mut s = five_color_setup(&["Mechanized Production", "Burnished Hart"]);
    let hart = s.force_permanent_on_battlefield(0, "Burnished Hart");
    set_counters(&mut s, hart, CounterKind::PlusOnePlusOne, 2);
    s.game_mut().state.permanents[hart].as_mut().unwrap().tapped = true;
    mechanized_production_at_upkeep(&mut s, hart);
    settle(&mut s);
    let harts = s.battlefield_permanents_named(0, "Burnished Hart");
    assert_eq!(harts.len(), 2);
    let token = *harts.iter().find(|id| **id != hart).unwrap();
    assert_eq!(counters(&s, token), 0);
    assert!(!tapped(&s, token));
}

/// A copied {X} cost counts X as zero, so an X-counter creature enters as 0/0.
#[test]
fn mechanized_production_copies_an_x_cost_artifact_with_x_zero() {
    let mut s = five_color_setup(&["Mechanized Production", "Marketback Walker"]);
    let walker = s.force_permanent_on_battlefield(0, "Marketback Walker");
    set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 3);
    mechanized_production_at_upkeep(&mut s, walker);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Marketback Walker").len(),
        1
    );
}

/// Enchanting a token copies the token's original characteristics.
#[test]
fn mechanized_production_copies_an_enchanted_token() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Mechanized Production", "Blood Fountain"]);
    enter_and_settle(&mut s, "Blood Fountain");
    let blood = s.battlefield_permanents_named(0, "Blood Token")[0];
    mechanized_production_at_upkeep(&mut s, blood);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Blood Token").len(), 2);
}

/// Enchanting a copy of something else makes a token of what it copied.
#[test]
fn mechanized_production_copies_what_an_enchanted_clone_copied() {
    use crate::support::play::cast_clone_as;
    let mut s = five_color_setup(&["Mechanized Production", "Burnished Hart", "Clone"]);
    let hart = s.force_permanent_on_battlefield(0, "Burnished Hart");
    cast_clone_as(&mut s, hart);
    let clone = s
        .battlefield_permanents_named(0, "Burnished Hart")
        .into_iter()
        .find(|id| *id != hart)
        .expect("Clone entered as a Burnished Hart");
    mechanized_production_at_upkeep(&mut s, clone);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Clone").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Burnished Hart").len(), 3);
}

/// Whir of Invention: Improvise pays generic only and the search is capped by X.
#[test]
fn whir_of_invention_fetches_an_artifact_up_to_x_with_improvise() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{offered_cards, tapped, zone_of},
        play::{cast_card, castable_with_pool, choose, select_card, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Whir of Invention", "Sol Ring", "Glider Staff"]);
    let rings: Vec<_> = (0..2)
        .map(|_| s.force_permanent_on_battlefield(0, "Sol Ring"))
        .collect();
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    assert!(
        !castable_with_pool(&mut s, "UU", whir),
        "UUU is never improvised"
    );
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, whir);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    // {X}=1 is paid by tapping one artifact to improvise.
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == rings[0]),
    );
    assert!(tapped(&s, rings[0]));
    assert!(!tapped(&s, rings[1]));
    settle_until_offer(&mut s);
    let offered = offered_cards(&s);
    let names: Vec<_> = offered
        .iter()
        .map(|o| s.game().state[*o].name.to_string())
        .collect();
    assert!(
        names.iter().all(|n| n == "Sol Ring"),
        "MV <= 1 only: {names:?}"
    );
    assert!(!offered.is_empty());
    select_card(&mut s, offered[0]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 3);
    assert_eq!(zone_of(&s, whir), Some(ZoneType::Graveyard));
}

/// Whir of Invention rulings 2017-02-09: improvising an Equipment taps only the
/// Equipment (not its creature), the tapped artifact keeps its static ability,
/// and improvise leaves the spell's mana value at {X}{U}{U}{U}.
#[test]
fn whir_of_invention_improvising_an_equipment_taps_neither_its_creature_nor_its_static() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{observed, stack_spell_card, tapped},
        play::{cast_card, choose, equip_hammer},
    };
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Whir of Invention", "Colossus Hammer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    equip_hammer(&mut s, hammer, ogre);
    let before = observed(&s, ogre).power;
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, whir);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == hammer),
    );
    assert!(tapped(&s, hammer));
    assert!(
        !tapped(&s, ogre),
        "tapping the Equipment does not tap its creature"
    );
    assert_eq!(
        observed(&s, ogre).power,
        before,
        "a tapped Equipment still applies"
    );
    let spell = stack_spell_card(&s, "Whir of Invention");
    assert_eq!(s.game().state[spell].mana_value_with_x(1), 4);
}

/// A mana ability used mid-cast taps the artifact before improvise can use it.
#[test]
fn whir_of_invention_mana_ability_taps_artifact_before_improvise() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{stack_spell_card, tapped},
        play::{cast_card, choose},
    };
    use managym::agent::action::{Action, ActionSpaceKind};

    let mut s = five_color_unfunded_setup(&[
        "Whir of Invention",
        "Sol Ring",
        "Colossus Hammer",
        "Glider Staff",
    ]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "UUU");

    let mut ring_only = s.clone();
    cast_card(&mut ring_only, whir);
    assert_eq!(ring_only.action_space().kind, ActionSpaceKind::Modal);
    let max_x = ring_only
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .max();
    assert_eq!(max_x, Some(2));

    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    let staff = s.force_permanent_on_battlefield(0, "Glider Staff");
    cast_card(&mut s, whir);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    let ring_can_improvise = |s: &crate::support::game::Scenario| {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == ring))
    };
    assert!(ring_can_improvise(&s));
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == ring),
    );
    assert!(tapped(&s, ring));
    assert!(!ring_can_improvise(&s));
    choose(
        &mut s,
        |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == hammer),
    );
    assert!(tapped(&s, hammer));
    assert!(!tapped(&s, staff));
    let spell = stack_spell_card(&s, "Whir of Invention");
    assert_eq!(s.game().state[spell].mana_value_with_x(3), 6);
}

fn settle_until_offer(s: &mut crate::support::game::Scenario) {
    for _ in 0..4 {
        if !crate::support::inspect::offered_cards(s).is_empty() {
            return;
        }
        s.pass_priority();
    }
}

/// Rishkar, Peema Renegade: creatures with counters gain "{T}: Add {G}".
#[test]
fn rishkar_grants_mana_to_creatures_with_counters() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{enter_until_target, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Rishkar, Peema Renegade", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    assert!(s
        .game()
        .characteristics(ogre)
        .activated_abilities
        .is_empty());
    enter_until_target(&mut s, "Rishkar, Peema Renegade");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).activated_abilities.len(), 1);
}

/// Rishkar, Peema Renegade [2017-02-09]: Rishkar can target itself, a creature
/// can't be chosen twice, and any kind of counter grants the mana ability.
#[test]
fn rishkar_can_target_itself_not_twice_and_any_counter_grants_mana() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::offered_targets,
        play::{enter_until_target, settle},
    };
    let mut s = five_color_setup(&["Rishkar, Peema Renegade", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, ogre);
    set_counters(&mut s, giant, CounterKind::Loyalty, 1);
    enter_until_target(&mut s, "Rishkar, Peema Renegade");
    let rishkar = s.battlefield_permanents_named(0, "Rishkar, Peema Renegade")[0];
    let offered = offered_targets(&s);
    assert!(
        offered.contains(&Target::Permanent(rishkar)),
        "Rishkar can target itself"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(
        !offered_targets(&s).contains(&Target::Permanent(ogre)),
        "the same creature can't be targeted twice"
    );
    assert!(s.choose_target(Target::Permanent(rishkar)));
    settle(&mut s);
    assert_eq!(
        s.game().characteristics(giant).activated_abilities.len(),
        1,
        "a non-+1/+1 counter suffices"
    );
    assert_eq!(
        s.game().characteristics(rishkar).activated_abilities.len(),
        1
    );
}

#[test]
fn bastion_inventor_and_herald_of_anguish_use_improvise_for_generic_only() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{stack_spell_card, tapped},
        play::{cast_card, castable_with_pool, choose, equip_hammer},
    };
    use managym::agent::action::Action;
    for (name, short, price, mana_value) in [
        ("Bastion Inventor", "5", "4U", 6),
        ("Herald of Anguish", "5B", "4BB", 7),
    ] {
        let mut s = five_color_unfunded_setup(&[name, "Colossus Hammer", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
        equip_hammer(&mut s, hammer, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, name);
        assert!(!castable_with_pool(&mut s, short, spell));
        assert!(castable_with_pool(&mut s, price, spell));
        cast_card(&mut s, spell);
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == hammer),
        );
        assert!(tapped(&s, hammer));
        assert!(!tapped(&s, ogre));
        assert_eq!(
            s.game().state[stack_spell_card(&s, name)].mana_value_with_x(0),
            mana_value
        );
        settle(&mut s);
    }
}

#[test]
fn walking_ballista_pays_twice_x_and_dies_when_its_remaining_toughness_is_lethal() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{counters_of, now, permanent_named, zone_of},
        play::{activate, cast_card, choose_mode, target_opponent},
    };
    for x in [0, 3] {
        let mut s = five_color_unfunded_setup(&["Walking Ballista", "Lava Dart"]);
        let card = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
        s.set_player_mana_pool(0, "6");
        cast_card(&mut s, card);
        choose_mode(&mut s, x);
        settle(&mut s);
        if x == 0 {
            assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
            continue;
        }
        let ballista = permanent_named(&s, "Walking Ballista");
        assert_eq!(counters_of(&s, ballista, CounterKind::PlusOnePlusOne), 3);
        s.set_player_mana_pool(0, "R");
        let dart = force_new_card_in_hand(&mut s, 0, "Lava Dart");
        cast_card(&mut s, dart);
        assert!(s.choose_target(Target::Permanent(ballista)));
        settle(&mut s);
        for _ in 0..2 {
            activate(&mut s, ballista, 1);
            target_opponent(&mut s);
            settle(&mut s);
        }
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
        assert_eq!(s.life(1), 18);
    }
}

#[test]
fn improvise_composes_with_flashback_but_cannot_pay_a_resolution_fee() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, tapped, top_spell, zone_of},
        play::{cast_card, choose, resolve_top},
    };
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&[
        "Ironheart, Clever Champion",
        "Think Twice",
        "Mirrorshell Crab",
        "Glider Staff",
    ]);
    let ironheart = s.force_permanent_on_battlefield(0, "Ironheart, Clever Champion");
    let staff = s.force_permanent_on_battlefield(0, "Glider Staff");
    let spares: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Glider Staff"))
        .collect();
    let think = plant_in_graveyard(&mut s, 0, "Think Twice");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, think);
    for artifact in [ironheart, staff] {
        choose(
            &mut s,
            |a| matches!(a, Action::WaterbendTap { permanent, .. } if *permanent == artifact),
        );
    }
    assert_eq!(top_spell(&s).spent.total(), 1);
    let crab = force_new_card_in_hand(&mut s, 0, "Mirrorshell Crab");
    s.set_player_mana_pool(0, "2U");
    crate::support::play::activate_card(&mut s, crab, 0);
    assert!(s.choose_target(Target::StackSpell(now(&s, think))));
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, think)), Some(ZoneType::Exile));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before);
    assert!(spares.iter().all(|spare| !tapped(&s, *spare)));
}

#[test]
fn walking_ballista_dies_to_its_own_cost_and_only_the_spell_copy_fizzles() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, now, permanent_named, zone_of},
        play::{activate, cast_card, choose_mode, resolve_top},
    };

    let mut s = five_color_unfunded_setup(&[
        "Walking Ballista",
        "Lightning Bolt",
        "Dualcaster Mage",
        "Hill Giant",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    let ballista_card = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    s.set_player_mana_pool(0, "4");
    cast_card(&mut s, ballista_card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    let ballista = permanent_named(&s, "Walking Ballista");

    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(giant)));

    let mage = force_new_card_in_hand(&mut s, 0, "Dualcaster Mage");
    s.set_player_mana_pool(0, "1RR");
    cast_card(&mut s, mage);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ballista)));
    assert_eq!(s.game().state.stack_objects.len(), 2);

    for _ in 0..2 {
        activate(&mut s, ballista, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    assert_eq!(
        zone_of(&s, now(&s, ballista_card)),
        Some(ZoneType::Graveyard)
    );
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Battlefield));
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, giant_card)),
        Some(ZoneType::Battlefield)
    );
    assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Stack));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Graveyard));
}

#[test]
fn improvise_cannot_pay_a_colorless_symbol_after_paying_the_generic_cost() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{tapped, top_spell},
        play::{cast_card, castable, choose_mode},
    };
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&[
        "Ironheart, Clever Champion",
        "Thalia, Guardian of Thraben",
        "Warping Wail",
        "Glider Staff",
        "Wastes",
    ]);
    let ironheart = s.force_permanent_on_battlefield(0, "Ironheart, Clever Champion");
    let first = s.force_permanent_on_battlefield(0, "Glider Staff");
    let spare = s.force_permanent_on_battlefield(0, "Glider Staff");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let spell = force_new_card_in_hand(&mut s, 0, "Warping Wail");
    assert!(!castable(&mut s, spell));
    let wastes = s.force_permanent_on_battlefield(0, "Wastes");
    assert!(castable(&mut s, spell));

    cast_card(&mut s, spell);
    choose_mode(&mut s, 2);
    assert!(s.choose_waterbend_tap(ironheart));
    assert!(s.choose_waterbend_tap(first));
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::WaterbendTap { .. })));
    // The remaining fixed payment taps Wastes for the colorless symbol.
    assert_eq!(top_spell(&s).spent.total(), 1);
    assert!(tapped(&s, ironheart));
    assert!(tapped(&s, first));
    assert!(tapped(&s, wastes));
    assert!(!tapped(&s, spare));
}

/// Tezzeret's Touch returns the enchanted artifact to its owner's hand when it
/// is put into a graveyard.
#[test]
fn tezzerets_touch_returns_the_enchanted_artifact_to_its_owners_hand() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, move_card, move_to_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, resolve_everything, spend_colorless},
    };

    let mut s = five_color_setup(&["Tezzeret's Touch", "Sol Ring"]);
    let ring = enter_battlefield(&mut s, "Sol Ring");
    let spell = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let card = card_of(&s, ring);
    assert_eq!(s.game().characteristics(ring).pt(), (5, 5));
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
}

/// An artifact creature enchanted by Tezzeret's Touch becomes 5/5 instead of
/// its normal size (CR 613.4b); counters still apply on top.
#[test]
fn tezzerets_touch_overwrites_an_artifact_creatures_base_size() {
    use crate::support::{
        game::{enter_battlefield, move_to_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };

    let mut s = five_color_setup(&["Tezzeret's Touch", "Walking Ballista"]);
    let ballista = enter_battlefield(&mut s, "Walking Ballista");
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(ballista).pt(), (1, 1));
    let spell = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ballista)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.game().characteristics(ballista).pt(), (6, 6));
    set_counters(&mut s, ballista, CounterKind::PlusOnePlusOne, 3);
    assert_eq!(s.game().characteristics(ballista).pt(), (8, 8));
}

/// Tezzeret's Touch ruling 2017-02-09: an Equipment it enchants becomes a
/// creature, so it becomes unattached (CR 301.5c) and cannot be re-equipped.
#[test]
fn tezzerets_touch_unattaches_an_equipment_that_becomes_a_creature() {
    use crate::support::{
        game::move_to_hand,
        inspect::permanent,
        play::{cast_card, equip_hammer, resolve_everything, spend_colorless},
    };

    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Tezzeret's Touch",
        "Colossus Hammer",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    equip_hammer(&mut s, hammer, ogre);
    assert!(permanent(&s, hammer).attached_to.is_some());
    s.set_player_mana_pool(0, "3UB");
    let spell = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(hammer)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(permanent(&s, hammer).attached_to.is_none());
}

/// Tezzeret's Touch ruling 2017-02-09: a Vehicle it enchants is already a 5/5
/// creature, and crewing it does not change that size (CR 613.4b).
#[test]
fn tezzerets_touch_on_a_vehicle_keeps_five_by_five_through_crew() {
    use crate::support::{
        game::move_to_hand,
        inspect::{card_of, tapped},
        play::{activate, cast_card, resolve_everything, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Tezzeret's Touch", "Smuggler's Copter", "Gray Ogre"]);
    let copter = s.force_permanent_on_battlefield(0, "Smuggler's Copter");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!s.game().characteristics(copter).is_creature());
    let spell = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(copter)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s.game().characteristics(copter).is_creature());
    assert_eq!(s.game().characteristics(copter).pt(), (5, 5));
    activate(&mut s, copter, 0);
    let ogre_card = card_of(&s, ogre);
    select_card(&mut s, ogre_card);
    resolve_everything(&mut s);
    assert!(tapped(&s, ogre));
    assert!(s.game().characteristics(copter).is_creature());
    assert_eq!(s.game().characteristics(copter).pt(), (5, 5));
}

/// Tezzeret's Touch ruling 2017-02-09: when the Aura leaves, an artifact that
/// is attacking and is not otherwise a creature is removed from combat
/// (CR 506.4).
#[test]
fn tezzerets_touch_leaving_removes_its_artifact_from_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card, move_to_hand},
        inspect::{card_of, permanent_named},
        play::{attack_with, cast_card, resolve_everything, spend_colorless},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Tezzeret's Touch", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    clear_summoning_sickness(&mut s, ring);
    let spell = move_to_hand(&mut s, "Tezzeret's Touch");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ring);
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .attackers()
        .any(|a| a == ring));
    let touch = card_of(&s, permanent_named(&s, "Tezzeret's Touch"));
    move_card(&mut s, touch, ZoneType::Graveyard);
    s.pass_priority();
    assert!(!s.game().characteristics(ring).is_creature());
    let combat = s.game().state.combat.as_ref();
    assert!(combat.is_none_or(|c| !c.attackers().any(|a| a == ring)));
}

/// WotC ruling 2017-02-09: the target needs a strictly lesser mana value than the
/// dying artifact had on the battlefield (CR 603.10a), so a mana value 3 Scrap
/// Trawler offers mana value 1 and 2 artifact cards and never 3 or more.
#[test]
fn scrap_trawler_returns_only_strictly_lesser_artifact_cards() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now, offered_targets},
    };
    let mut s = five_color_setup(&["Scrap Trawler", "Sol Ring", "Myr Retriever", "Gilded Lotus"]);
    let trawler = s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let retriever = plant_in_graveyard(&mut s, 0, "Myr Retriever");
    let lotus = plant_in_graveyard(&mut s, 0, "Gilded Lotus");
    let trawler = card_of(&s, trawler);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, trawler, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(now(&s, ring))));
    assert!(offered.contains(&Target::GraveyardCard(now(&s, retriever))));
    assert!(!offered.contains(&Target::GraveyardCard(now(&s, lotus))));
    // Scrap Trawler itself reached the graveyard at mana value 3, so it is not lesser.
    assert_eq!(offered.len(), 2);
}

/// A mana value 0 artifact leaving the battlefield gives Scrap Trawler no legal
/// target, so its trigger is removed from the stack (CR 603.3d, CR 608.2b).
#[test]
fn scrap_trawler_trigger_is_removed_when_the_artifact_has_mana_value_zero() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, stack_text},
    };
    let mut s = five_color_setup(&["Scrap Trawler", "Mox Opal", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let opal = s.force_permanent_on_battlefield(0, "Mox Opal");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    let opal = card_of(&s, opal);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, opal, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_ne!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::ChooseTarget
    );
    assert!(
        !stack_text(&s).contains("Scrap Trawler"),
        "trigger should be gone: {}",
        stack_text(&s)
    );
}

/// WotC ruling 2017-02-09: {X} in an object's mana cost is 0 on the battlefield
/// and in a graveyard, so a Walking Ballista leaving gives Scrap Trawler no
/// lesser target (CR 107.3m, CR 603.3d).
#[test]
fn scrap_trawler_treats_a_departed_walking_ballista_as_mana_value_zero() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, stack_text},
    };
    let mut s = five_color_setup(&["Scrap Trawler", "Walking Ballista", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let ballista = s.force_permanent_on_battlefield(0, "Walking Ballista");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    let ballista = card_of(&s, ballista);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, ballista, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !stack_text(&s).contains("Scrap Trawler"),
        "no target is lesser than {{X}} = 0: {}",
        stack_text(&s)
    );
}

/// WotC ruling 2017-02-09: each artifact (and Scrap Trawler itself) that goes to
/// a graveyard triggers it separately, each bounded by its own mana value.
#[test]
fn scrap_trawler_triggers_once_per_artifact_that_goes_to_a_graveyard() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, offered_targets},
    };
    let mut s = five_color_setup(&["Scrap Trawler", "Sol Ring", "Mox Opal", "Myr Retriever"]);
    let trawler = s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    plant_in_graveyard(&mut s, 0, "Myr Retriever");
    let (trawler, ring) = (card_of(&s, trawler), card_of(&s, ring));
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, ring, ZoneType::Graveyard);
    move_card(&mut s, trawler, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    use managym::agent::action::ActionSpaceKind::ChooseTarget;
    // Sol Ring (mana value 1) offers nothing lesser than 1 but Scrap Trawler's own
    // trigger (mana value 3) still finds Myr Retriever: two triggers, one target.
    crate::support::play::pass_until(&mut s, ChooseTarget);
    let offered = offered_targets(&s);
    assert!(!offered.is_empty());
    assert!(s.choose_target(offered[0]));
}

/// WotC ruling 2017-02-09: a copy of a greater-mana-value artifact keeps that
/// mana value for the trigger's target bound (CR 603.10a, CR 707.2). A Clone
/// that entered as Wurmcoil Engine (mana value 6) dies with last-known mana
/// value 6, not Clone's printed 4, so a mana value 5 artifact card is offered.
#[test]
fn scrap_trawler_bounds_a_dying_copy_by_the_mana_value_it_had_as_a_copy() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now, offered_targets},
        play::{cast_clone_as, pass_until},
    };
    use managym::agent::action::ActionSpaceKind::ChooseTarget;
    let mut s = five_color_setup(&["Scrap Trawler", "Wurmcoil Engine", "Clone", "Gilded Lotus"]);
    s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let wurmcoil = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    cast_clone_as(&mut s, wurmcoil);
    let lotus = plant_in_graveyard(&mut s, 0, "Gilded Lotus");
    let copy = s
        .battlefield_permanents_named(0, "Wurmcoil Engine")
        .into_iter()
        .find(|id| *id != wurmcoil)
        .expect("Clone entered as Wurmcoil Engine");
    let copy_card = card_of(&s, copy);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, copy_card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ChooseTarget);
    assert!(offered_targets(&s).contains(&Target::GraveyardCard(now(&s, lotus))));
}

/// Changing the target of a Scrap Trawler trigger keeps the departed artifact's
/// last-known mana value as the bound (CR 115.7a, CR 603.10a): Scrap Trawler
/// itself left at mana value 3, so Bolt Bend may move the trigger to another
/// mana value 2 card but never to a mana value 5 card.
#[test]
fn bolt_bend_retargets_a_scrap_trawler_trigger_within_the_same_mana_value_bound() {
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now, offered_targets},
        play::{cast, pass_until, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind::ChooseTarget;
    use managym::state::player::ManaPayment;
    let mut s = five_color_setup(&[
        "Scrap Trawler",
        "Sol Ring",
        "Myr Retriever",
        "Gilded Lotus",
        "Bolt Bend",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let trawler = s.force_permanent_on_battlefield(0, "Scrap Trawler");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let retriever = plant_in_graveyard(&mut s, 0, "Myr Retriever");
    let lotus = plant_in_graveyard(&mut s, 0, "Gilded Lotus");
    let trawler = card_of(&s, trawler);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, trawler, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(now(&s, ring))));
    let trigger = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    // The trigger was put on the stack during the pass; the opponent holds priority first.
    s.pass_priority();
    cast(&mut s, "Bolt Bend");
    assert!(s.choose_target(trigger));
    resolve_top(&mut s);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(now(&s, retriever))));
    assert!(!offered.contains(&Target::GraveyardCard(now(&s, lotus))));
}

/// Kari Zev: Ragavan enters tapped and attacking, and is exiled at end of
/// combat.
#[test]
fn kari_zev_attacks_with_ragavan_who_leaves_at_end_of_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::tapped,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Kari Zev, Skyship Raider"]);
    let kari = s.force_permanent_on_battlefield(0, "Kari Zev, Skyship Raider");
    clear_summoning_sickness(&mut s, kari);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, kari);
    settle(&mut s);
    let ragavan = s.battlefield_permanents_named(0, "Ragavan");
    assert_eq!(ragavan.len(), 1);
    assert!(tapped(&s, ragavan[0]));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(s.battlefield_permanents_named(0, "Ragavan").is_empty());
}

fn kari_attacking(
    extra: &[&str],
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
) {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    let mut cards = vec!["Kari Zev, Skyship Raider"];
    cards.extend_from_slice(extra);
    let mut s = combat_priority_setup(&cards);
    let kari = s.force_permanent_on_battlefield(0, "Kari Zev, Skyship Raider");
    clear_summoning_sickness(&mut s, kari);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, kari);
    (s, kari)
}

/// CR 508.4: Ragavan enters attacking without being declared as an attacker,
/// so "whenever a creature you control attacks" fires once for Kari Zev alone.
#[test]
fn kari_zev_ragavan_does_not_trigger_attack_watchers() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::attack_with,
    };
    let mut s = combat_priority_setup(&["Kari Zev, Skyship Raider", "Ingris Stingerquill"]);
    let kari = s.force_permanent_on_battlefield(0, "Kari Zev, Skyship Raider");
    s.force_permanent_on_battlefield(0, "Ingris Stingerquill");
    clear_summoning_sickness(&mut s, kari);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, kari);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Ragavan").len(), 1);
    s.assert_life(1, 19);
}

/// Ruling 2017-02-09: Ragavan is exiled at end of combat even when Kari Zev
/// has already left the battlefield.
#[test]
fn kari_zev_ragavan_is_exiled_at_end_of_combat_after_kari_dies() {
    use crate::support::play::{bolt, settle};
    use managym::flow::turn::StepKind;
    let (mut s, kari) = kari_attacking(&["Lightning Bolt"]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Ragavan").len(), 1);
    bolt(&mut s, kari);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Kari Zev, Skyship Raider")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Ragavan").len(), 1);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(s.battlefield_permanents_named(0, "Ragavan").is_empty());
}

/// CR 508.4, ruling 2017-02-09: Ragavan chooses its defender as it enters,
/// independently of Kari Zev's, and was never declared as an attacker.
#[test]
fn kari_zev_ragavan_chooses_a_planeswalker_independently_of_kari() {
    use crate::support::game::put_onto_battlefield;
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::game_object::{AttackTarget, PlayerId, Target},
    };
    let (mut s, kari) = {
        use crate::support::game::{clear_summoning_sickness, combat_priority_setup};
        let mut s = combat_priority_setup(&["Kari Zev, Skyship Raider", "Ajani Resolute"]);
        let kari = s.force_permanent_on_battlefield(0, "Kari Zev, Skyship Raider");
        let _ = put_onto_battlefield(&mut s, 1, "Ajani Resolute");
        clear_summoning_sickness(&mut s, kari);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        // Kari attacks the player.
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Player(_)), .. } if *permanent == kari))
            .unwrap();
        s.step_action(i);
        (s, kari)
    };
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let i = s
        .action_space()
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Permanent(_),
                    ..
                }
            )
        })
        .expect("the planeswalker is offered");
    assert!(s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::ChooseTarget {
            target: Target::Player(PlayerId(1)),
            ..
        }
    )));
    s.step_action(i);
    crate::support::play::settle(&mut s);
    let ragavan = s.battlefield_permanents_named(0, "Ragavan")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(matches!(
        combat.defender(ragavan),
        Some(AttackTarget::Permanent(_))
    ));
    assert!(matches!(
        combat.defender(kari),
        Some(AttackTarget::Player(_))
    ));
}

/// Spire of Industry's colored mana needs an artifact and 1 life; its {C}
/// ability has neither requirement.
#[test]
fn spire_of_industry_makes_color_only_while_you_control_an_artifact() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::tapped,
        play::{cast_card, castable, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Spire of Industry", "Healer's Hawk", "Sol Ring"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let spire = s.force_permanent_on_battlefield(0, "Spire of Industry");
    let hawk = move_to_hand(&mut s, "Healer's Hawk");
    assert!(!castable(&mut s, hawk), "no artifact, colorless only");

    s.force_permanent_on_battlefield(0, "Sol Ring");
    assert!(castable(&mut s, hawk));
    cast_card(&mut s, hawk);
    settle(&mut s);
    assert!(tapped(&s, spire));
    s.assert_life(0, 19);
}

/// CR 119.4: a player may pay life only if their life total is at least the
/// payment, so Spire of Industry's colored ability is still legal at 1 life
/// (and costs the game); a player already at 0 could not pay it.
#[test]
fn spire_of_industry_colored_mana_is_payable_at_one_life() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, castable, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_unfunded_setup(&["Spire of Industry", "Healer's Hawk", "Sol Ring"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Spire of Industry");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let hawk = move_to_hand(&mut s, "Healer's Hawk");
    s.game_mut().state.players[0].life = 1;
    assert!(castable(&mut s, hawk), "1 life covers the 1-life payment");
    cast_card(&mut s, hawk);
    settle(&mut s);
    s.assert_life(0, 0);
    s.assert_game_over();
    s.assert_winner(1);
}

mod renegade_rallier {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, offered_targets, zone_of},
        play::{bolt, enter_and_settle, enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// A permanent leaving first turns revolt on; only MV 2 or less is offered.
    #[test]
    fn revolt_returns_a_cheap_permanent_card() {
        let mut s = five_color_setup(&[
            "Renegade Rallier",
            "Lightning Bolt",
            "Hill Giant",
            "Llanowar Elves",
            "Gray Ogre",
        ]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        bolt(&mut s, giant);
        settle(&mut s);
        enter_until_target(&mut s, "Renegade Rallier");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(elves)));
        assert!(!offered.contains(&Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(elves)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, elves)), Some(ZoneType::Battlefield));
    }

    /// With nothing having left, the trigger is never put on the stack.
    #[test]
    fn without_revolt_nothing_returns() {
        let mut s = five_color_setup(&["Renegade Rallier", "Llanowar Elves"]);
        let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        enter_and_settle(&mut s, "Renegade Rallier");
        assert_eq!(zone_of(&s, now(&s, elves)), Some(ZoneType::Graveyard));
    }

    /// Revolt is checked when Rallier enters: a permanent leaving afterwards
    /// returns nothing.
    #[test]
    fn a_departure_after_entry_returns_nothing() {
        let mut s = five_color_setup(&[
            "Renegade Rallier",
            "Llanowar Elves",
            "Hill Giant",
            "Lightning Bolt",
        ]);
        let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        enter_and_settle(&mut s, "Renegade Rallier");
        bolt(&mut s, giant);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, elves)), Some(ZoneType::Graveyard));
    }

    /// A land card has mana value 0, each colored symbol counts, and {X} is 0
    /// in the graveyard; a three-mana card is still out of range.
    #[test]
    fn graveyard_mana_value_reads_the_printed_cost() {
        let mut s = five_color_setup(&[
            "Renegade Rallier",
            "Lightning Bolt",
            "Hill Giant",
            "Plains",
            "Baleful Strix",
            "Walking Ballista",
            "Gray Ogre",
        ]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let plains = plant_in_graveyard(&mut s, 0, "Plains");
        let strix = plant_in_graveyard(&mut s, 0, "Baleful Strix");
        let ballista = plant_in_graveyard(&mut s, 0, "Walking Ballista");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        bolt(&mut s, giant);
        settle(&mut s);
        enter_until_target(&mut s, "Renegade Rallier");
        let offered = offered_targets(&s);
        for card in [plains, strix, ballista] {
            assert!(offered.contains(&Target::GraveyardCard(card)));
        }
        assert!(!offered.contains(&Target::GraveyardCard(ogre)));
    }

    /// Revolt is a yes-or-no check: two permanents leaving still return one card.
    #[test]
    fn revolt_with_two_departures_returns_one_card() {
        let mut s = five_color_setup(&[
            "Renegade Rallier",
            "Lightning Bolt",
            "Hill Giant",
            "Llanowar Elves",
            "Baleful Strix",
        ]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let second = s.force_permanent_on_battlefield(0, "Hill Giant");
        let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
        let strix = plant_in_graveyard(&mut s, 0, "Baleful Strix");
        bolt(&mut s, giant);
        settle(&mut s);
        bolt(&mut s, second);
        settle(&mut s);
        enter_until_target(&mut s, "Renegade Rallier");
        assert!(s.choose_target(Target::GraveyardCard(elves)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, elves)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, strix)), Some(ZoneType::Graveyard));
    }
}

/// Glint-Sleeve Siphoner earns energy on entering and attacking and may spend two at upkeep.
mod glint_sleeve_siphoner {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, pay_or_decline, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    fn energy(s: &crate::support::game::Scenario) -> i32 {
        s.game().state.players[0].counters.get(CounterKind::Energy)
    }

    #[test]
    fn entering_gives_energy_and_upkeep_pays_two_to_draw() {
        let mut s = five_color_setup(&["Glint-Sleeve Siphoner"]);
        enter_and_settle(&mut s, "Glint-Sleeve Siphoner");
        assert_eq!(energy(&s), 1);
        s.game_mut().state.players[0]
            .counters
            .change(CounterKind::Energy, 1);
        let hand = crate::support::inspect::hand(&s, 0).len();
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        crate::support::play::pass_until(&mut s, managym::agent::action::ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, true);
        resolve_everything(&mut s);
        assert_eq!(energy(&s), 0);
        assert_eq!(s.life(0), 19);
        assert!(crate::support::inspect::hand(&s, 0).len() > hand);
    }

    #[test]
    fn attacking_gives_energy() {
        use crate::support::{game::clear_summoning_sickness, play::attack_with};
        let mut s = five_color_setup(&["Glint-Sleeve Siphoner"]);
        let siphoner = s.force_permanent_on_battlefield(0, "Glint-Sleeve Siphoner");
        clear_summoning_sickness(&mut s, siphoner);
        assert_eq!(energy(&s), 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, siphoner);
        resolve_everything(&mut s);
        assert_eq!(energy(&s), 1);
    }
}

/// Metallic Rebuke counters unless its controller pays {3}; Improvise taps
/// artifacts for generic mana only.
#[test]
fn metallic_rebuke_counters_unless_three_is_paid_and_improvises() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand},
        inspect::top_spell,
        play::{cast_card, pay_rest, settle, spend_colorless},
    };
    use managym::agent::action::{ActionSpaceKind, ActionType};
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Gray Ogre", "Metallic Rebuke"]);
    s.set_player_mana_pool(0, "2R");
    s.set_player_mana_pool(1, "2U");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let rebuke = force_new_card_in_hand(&mut s, 1, "Metallic Rebuke");
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    let target = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, rebuke);
    assert!(s.choose_target(Target::StackSpell(target)));
    pay_rest(&mut s);
    s.set_player_mana_pool(0, "3");
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    // Improvise: an artifact plus {U}{U} pays for {2}{U}.
    let mut s = five_color_unfunded_setup(&["Gray Ogre", "Metallic Rebuke", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "2R");
    s.set_player_mana_pool(1, "UU");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let rebuke = force_new_card_in_hand(&mut s, 1, "Metallic Rebuke");
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    let target = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, rebuke);
    assert!(s.choose_target(Target::StackSpell(target)));
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(crate::support::inspect::tapped(&s, ring));
    assert_eq!(s.game().state.players[1].mana_pool.total(), 0);
}

/// Ruling 2020-08-07: improvise pays only the generic part of Metallic
/// Rebuke's cost, never its {U}.
#[test]
fn metallic_rebuke_improvise_cannot_pay_the_blue_symbol() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand},
        play::{cast_card, castable, pay_rest},
    };
    let mut s = five_color_unfunded_setup(&["Gray Ogre", "Metallic Rebuke", "Sol Ring"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Sol Ring");
    }
    s.set_player_mana_pool(0, "2R");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let rebuke = force_new_card_in_hand(&mut s, 1, "Metallic Rebuke");
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    s.pass_priority();
    s.set_player_mana_pool(1, "");
    assert!(
        !castable(&mut s, rebuke),
        "three artifacts cannot pay {{U}}"
    );
    s.set_player_mana_pool(1, "U");
    assert!(
        castable(&mut s, rebuke),
        "{{U}} plus improvise pays {{2}}{{U}}"
    );
}
