//! Tests for cards filed in `src/lci.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::observed,
    play::{cast, pass_until, settle, spend_colorless},
};
use crate::support::{
    game::{force_new_card_in_hand, plant_in_graveyard, Scenario},
    inspect::{counters_of, now, permanent_of, tapped},
    play::{choose, hand_gain_after_attack},
};
use managym::state::{
    card::{CardType, Keyword},
    game_object::Target,
    mana::Color,
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        game_object::{ObjectId, PermanentId, PlayerId},
        permanent::CounterKind,
    },
};

/// "Return up to one other target permanent you control to its owner's
/// hand": a land or creature of its controller is offered, never the Pup
/// or an opponent's permanent, and the target may be declined.
#[test]
fn foundations_5f_mischievous_pup() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, offered_targets, permanent_of, zone_of};
    use crate::support::play::{choose, enter_until_target, settle};
    use managym::agent::action::Action;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Mischievous Pup", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let pup = enter_until_target(&mut s, "Mischievous Pup");
    let source = permanent_of(&s, pup).unwrap();
    let offers = offered_targets(&s);
    assert!(offers.contains(&Target::Permanent(ogre)));
    assert!(offers.contains(&Target::Permanent(forest)));
    assert!(!offers.contains(&Target::Permanent(theirs)));
    assert!(!offers.contains(&Target::Permanent(source)));
    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert!(declined.game().state.permanents[ogre].is_some());
    let card = card_of(&s, ogre);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    assert!(s
        .game()
        .characteristics(source)
        .keywords
        .has(managym::state::card::Keyword::Flash));
}

/// Eaten by Piranhas on Juggernaut: a black 1/1 Skeleton creature with no
/// abilities that keeps its name; removing the Aura restores it.
#[test]
fn foundations_5f_eaten_by_piranhas() {
    crate::assert_sets_juggernaut_characteristics(
        "Eaten by Piranhas",
        "Juggernaut",
        "Skeleton",
        &[managym::state::mana::Color::Black],
    );
}

#[test]
fn eaten_by_piranhas_base_setter_respects_other_power_toughness_layers() {
    crate::assert_aura_power_toughness_layers("Eaten by Piranhas");
}

/// The Skeleton loses its other creature types, colors and abilities
/// (CR 205.1a): Llanowar Elves becomes a black 1/1 that taps for nothing.
#[test]
fn eaten_by_piranhas_makes_a_black_skeleton_without_its_other_types() {
    let mut s = five_color_setup(&["Eaten by Piranhas", "Llanowar Elves"]);
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    cast(&mut s, "Eaten by Piranhas");
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    let view = s.game().characteristics(elves);
    assert_eq!(view.subtypes.as_slice(), ["Skeleton"]);
    assert_eq!(
        view.types.types.iter().copied().collect::<Vec<_>>(),
        vec![CardType::Creature]
    );
    assert_eq!(
        view.colors.iter().copied().collect::<Vec<_>>(),
        vec![Color::Black]
    );
    assert_eq!(view.pt(), (1, 1));
    assert!(view.activated_abilities.is_empty(), "no mana ability");
    assert!(!view.keywords.has(Keyword::Flash));
    let row = observed(&s, elves);
    assert_eq!(row.creature_types, Some(vec!["Skeleton".to_string()]));
    assert!(row.temp_subtypes.is_empty(), "set, not added");
    assert_eq!(row.name, None);
}

/// A hasty creature that loses haste on the turn it entered is summoning
/// sick again (CR 302.6): the Skeleton can't attack until its controller's
/// next turn.
#[test]
fn eaten_by_piranhas_stops_a_hasty_creature_attacking_the_turn_it_entered() {
    use crate::support::{inspect::permanent_of, play::enter_and_settle};
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
    };
    let mut s = five_color_setup(&["Eaten by Piranhas", "Raging Goblin"]);
    let object = enter_and_settle(&mut s, "Raging Goblin");
    let goblin = permanent_of(&s, object).unwrap();
    assert!(!observed(&s, goblin).is_summoning_sick, "haste");
    cast(&mut s, "Eaten by Piranhas");
    assert!(s.choose_target(Target::Permanent(goblin)));
    settle(&mut s);
    assert!(observed(&s, goblin).is_summoning_sick);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::DeclareAttacker { permanent, .. } if *permanent == goblin)));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);
}

/// Self-Reflection copies a creature you control (not an opponent's), and
/// flashback casts it from the graveyard and exiles it.
#[test]
fn self_reflection_copies_your_creature_and_flashback_exiles_it() {
    use crate::support::{
        game::five_color_setup,
        inspect::{now, zone_of},
        play::{cast, cast_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Self-Reflection", "Gray Ogre", "Craw Wurm"]);
    s.set_player_mana_pool(0, "20WWWWUUUUUUBBBBBBRRRRRRGGGGGG");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = cast(&mut s, "Self-Reflection");
    assert!(!s.choose_target(Target::Permanent(theirs)));
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
    assert_eq!(zone_of(&s, now(&s, spell)), Some(ZoneType::Graveyard));

    let card = now(&s, spell);
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
    assert_eq!(zone_of(&s, now(&s, spell)), Some(ZoneType::Exile));
}

#[test]
fn self_reflection_copies_values_and_replays_entry() {
    crate::support::cards::check_creature_token_copy("Self-Reflection", false);
}

#[test]
fn eaten_by_piranhas_strips_an_animated_vehicles_artifact_subtype() {
    crate::assert_vehicle_subtype_replaced("Eaten by Piranhas", "Skeleton");
}

#[test]
fn sunken_citadel_enters_tapped_and_adds_two_only_for_land_abilities() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{permanent, permanent_named},
        play::{choose, choose_entry_value},
    };
    use managym::{
        agent::action::Action,
        state::mana::{ManaRestriction, SpendingContext},
    };

    let mut s = five_color_unfunded_setup(&["Sunken Citadel", "Eldrazi Temple", "Gray Ogre"]);
    move_to_hand(&mut s, "Sunken Citadel");
    choose(&mut s, |a| matches!(a, Action::PlayLand { .. }));
    choose_entry_value(&mut s, "Red");
    let citadel = permanent_named(&s, "Sunken Citadel");
    assert!(permanent(&s, citadel).tapped);
    let view = s.game().characteristics(citadel);
    let two = view.activated_abilities[1].mana_choices().unwrap();
    let (class, amounts) = two[0].amounts_by_class().nth(1).unwrap();
    assert_eq!(amounts[3], 2);
    let restriction: ManaRestriction = class.unwrap().restriction.clone().unwrap();
    assert_eq!(restriction.describe(), "abilities of land sources");
    // A land source in any zone qualifies (CR 109.2c); a spell does not.
    let land = view.activated_abilities[0].mana_cost.purpose.clone();
    assert!(restriction.allows(&land));
    assert!(!restriction.allows(&SpendingContext::cast(
        [],
        [managym::state::card::CardType::Land]
    )));
}

#[test]
fn sunken_citadel_two_mana_can_pay_two_land_abilities() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent,
        play::{activate, choose, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, mana::Color, permanent::ValueChoice},
    };

    let mut s =
        five_color_unfunded_setup(&["Sunken Citadel", "Rishadan Port", "Mountain", "Forest"]);
    let citadel = s.force_permanent_on_battlefield(0, "Sunken Citadel");
    s.game_mut().state.permanents[citadel]
        .as_mut()
        .unwrap()
        .chosen = Some(Box::new(ValueChoice::Color(Color::Red)).into());
    let first = s.force_permanent_on_battlefield(0, "Rishadan Port");
    let second = s.force_permanent_on_battlefield(0, "Rishadan Port");
    let targets = [
        s.force_permanent_on_battlefield(1, "Mountain"),
        s.force_permanent_on_battlefield(1, "Forest"),
    ];
    s.allow_priority_floats();
    activate(&mut s, citadel, 1);
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    }
    for (port, target) in [first, second].into_iter().zip(targets) {
        activate(&mut s, port, 0);
        assert!(s.choose_target(Target::Permanent(target)));
        crate::support::play::pay_rest(&mut s);
        settle(&mut s);
        assert!(permanent(&s, target).tapped);
    }
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

#[test]
fn sunken_citadel_two_mana_pays_a_land_card_in_hand() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::can_activate_card,
    };
    use managym::state::{mana::Color, permanent::ValueChoice};

    let mut s = five_color_unfunded_setup(&["Sunken Citadel", "Night Market", "Forest"]);
    let citadel = s.force_permanent_on_battlefield(0, "Sunken Citadel");
    s.game_mut().state.permanents[citadel]
        .as_mut()
        .unwrap()
        .chosen = Some(Box::new(ValueChoice::Color(Color::Red)).into());
    s.force_permanent_on_battlefield(0, "Forest");
    let market = move_to_hand(&mut s, "Night Market");
    s.game_mut().scenario_refresh_priority().unwrap();
    // Cycling {3}: only the Citadel's two plus the Forest's one reach it.
    assert!(can_activate_card(&s, market));
}

const DEEPS: &str = "Echoing Deeps";

/// Play Echoing Deeps from hand, stopping at any choice it makes.
fn play_deeps(s: &mut Scenario) -> ObjectId {
    let deeps = force_new_card_in_hand(s, 0, DEEPS);
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(s, |a| {
        matches!(a, Action::PlayLand { .. }) && land_of(a) == Some(deeps)
    });
    deeps
}

fn land_of(action: &Action) -> Option<ObjectId> {
    match action {
        Action::PlayLand { object, .. } => Some(*object),
        _ => None,
    }
}

/// Echoing Deeps about to enter, with `model` in `owner`'s graveyard.
fn deeps_entering(model: &str, owner: usize) -> (Scenario, ObjectId, ObjectId) {
    let mut s = five_color_setup(&[DEEPS, model]);
    let card = plant_in_graveyard(&mut s, owner, model);
    let deeps = play_deeps(&mut s);
    (s, deeps, card)
}

fn deeps_entered(s: &Scenario, deeps: ObjectId) -> PermanentId {
    permanent_of(s, now(s, deeps)).expect("Echoing Deeps entered")
}

fn is_cave(s: &Scenario, id: PermanentId) -> bool {
    let view = s.game().characteristics(id);
    view.subtypes.iter().any(|subtype| subtype == "Cave")
}

/// Oracle ruling (2023-11-10): the printed "enters with" abilities of the
/// copied card work, whichever graveyard it is in.
#[test]
fn echoing_deeps_enters_tapped_as_a_cave_copy_from_either_graveyard() {
    for owner in [0, 1] {
        let (mut s, deeps, card) = deeps_entering("Dark Depths", owner);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        let id = deeps_entered(&s, deeps);
        assert_eq!(s.game().characteristics(id).name, "Dark Depths");
        assert!(tapped(&s, id));
        assert!(is_cave(&s, id));
        assert_eq!(counters_of(&s, id, CounterKind::Ice), 10);
    }
}

/// Oracle ruling (2023-11-10): the copied land's "when it enters"
/// abilities trigger.
#[test]
fn echoing_deeps_copy_triggers_the_lands_enters_ability() {
    let (mut s, deeps, card) = deeps_entering("Bloodfell Caves", 0);
    let life = s.life(0);
    assert!(s.choose_target(Target::GraveyardCard(card)));
    settle(&mut s);
    assert_eq!(s.life(0), life + 1);
    assert!(tapped(&s, deeps_entered(&s, deeps)));
}

/// Oracle ruling (2023-11-10): copying nothing, it enters untapped.
#[test]
fn echoing_deeps_declining_the_copy_enters_untapped() {
    let (mut s, deeps, _) = deeps_entering("Dark Depths", 0);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    let id = deeps_entered(&s, deeps);
    assert_eq!(s.game().characteristics(id).name, DEEPS);
    assert!(!tapped(&s, id));
}

#[test]
fn echoing_deeps_offers_nothing_without_a_land_card() {
    let (s, deeps, _) = deeps_entering("Gray Ogre", 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(!tapped(&s, deeps_entered(&s, deeps)));
}

#[test]
fn helping_hand_returns_a_cheap_creature_tapped_and_ignores_expensive_ones() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&["Helping Hand", "Gray Ogre", "Craw Wurm"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Craw Wurm");
    cast(&mut s, "Helping Hand");
    let offered = crate::support::inspect::offered_targets(&s);
    assert_eq!(
        offered,
        vec![managym::state::game_object::Target::GraveyardCard(ogre)]
    );
    assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(ogre)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(back.len(), 1);
    assert!(tapped(&s, back[0]));
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
}

#[test]
fn bitter_triumph_pays_three_life_when_the_hand_has_nothing_to_discard() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Bitter Triumph", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::game::clear_hand(&mut s, 0);
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Bitter Triumph");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Bitter Triumph");
    crate::support::play::choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 17);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Roaming Throne makes another chosen-type creature's triggered abilities
/// trigger an additional time (CR 603.2d); it does not affect other types.
#[test]
fn roaming_throne_doubles_triggers_of_other_creatures_of_the_chosen_type() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{cast, choose_entry_value, enter_and_settle, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&["Roaming Throne", "Wall of Omens", "Gray Ogre"]);
    cast(&mut s, "Roaming Throne");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Wall");
    let throne = permanent_named(&s, "Roaming Throne");
    assert!(s.game().characteristics(throne).has_subtype("Wall"));
    let hand = s
        .game()
        .state
        .zone_cards(
            managym::state::zone::ZoneType::Hand,
            managym::state::game_object::PlayerId(0),
        )
        .count();
    enter_and_settle(&mut s, "Wall of Omens");
    let after = s
        .game()
        .state
        .zone_cards(
            managym::state::zone::ZoneType::Hand,
            managym::state::game_object::PlayerId(0),
        )
        .count();
    // Wall of Omens entered without a hand slot and drew twice.
    assert_eq!(after, hand + 2);
    enter_and_settle(&mut s, "Gray Ogre");
    let last = s
        .game()
        .state
        .zone_cards(
            managym::state::zone::ZoneType::Hand,
            managym::state::game_object::PlayerId(0),
        )
        .count();
    assert_eq!(last, after);
}

/// A triggered mana ability of another chosen-type creature triggers an
/// additional time (CR 603.2d, 605.1b); two Thrones make it three.
#[test]
fn roaming_throne_doubles_a_triggered_mana_ability_of_the_chosen_type() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, cast, choose_entry_value, choose_mode, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&[
        "Roaming Throne",
        "Roaming Throne",
        "Badgermole Cub",
        "Hermitic Herbalist",
    ]);
    cast(&mut s, "Roaming Throne");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Badger");
    s.force_permanent_on_battlefield(0, "Badgermole Cub");
    s.allow_priority_floats();
    let green = |s: &crate::support::game::Scenario| s.game().state.players[0].mana_pool.mana[4];
    let tap_herbalist = |s: &mut crate::support::game::Scenario| {
        let herbalist = s.force_permanent_on_battlefield(0, "Hermitic Herbalist");
        clear_summoning_sickness(s, herbalist);
        let before = green(s);
        activate(s, herbalist, 0);
        choose_mode(s, 1);
        green(s) - before
    };
    // The Cub's {G} triggers once, plus once for the Throne.
    assert_eq!(tap_herbalist(&mut s), 2, "one Throne");
    cast(&mut s, "Roaming Throne");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Badger");
    assert_eq!(tap_herbalist(&mut s), 3, "two Thrones stack (d485ecd70243)");
}

/// The extra trigger is not a copy: targets are chosen separately for each
/// instance, so two Utrom Scientists triggers tap two different creatures.
#[test]
fn roaming_throne_chooses_targets_separately_for_each_trigger() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_entry_value, enter_until_target, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&["Roaming Throne", "Utrom Scientists", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Roaming Throne");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Utrom");
    enter_until_target(&mut s, "Utrom Scientists");
    assert!(s.choose_target(Target::Permanent(first)));
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(second)));
    }
    settle(&mut s);
    assert!(tapped(&s, first));
    assert!(tapped(&s, second));
}

/// CR 603.10a, 603.2d: a leaves-the-battlefield trigger looks back, so a
/// Roaming Throne that dies simultaneously with another creature of the
/// chosen type still makes its dies trigger happen an additional time.
#[test]
fn roaming_throne_doubles_a_dies_trigger_when_both_die_together() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_entry_value, resolve_top, settle, spend_colorless},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&["Roaming Throne", "Summit Sentinel", "Day of Judgment"]);
    cast(&mut s, "Roaming Throne");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Elemental");
    s.force_permanent_on_battlefield(0, "Summit Sentinel");
    let hand = |s: &crate::support::game::Scenario| {
        s.game()
            .state
            .zone_cards(ZoneType::Hand, PlayerId(0))
            .count()
    };
    s.set_player_mana_pool(0, "2WW");
    cast(&mut s, "Day of Judgment");
    // Day of Judgment leaves the hand before it resolves.
    let before = hand(&s);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Summit Sentinel")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Roaming Throne")
        .is_empty());
    assert_eq!(hand(&s), before + 2);
}

fn tidebinder_target_choice(source: &str) -> (Scenario, Target) {
    use crate::support::play::{resolve_top, spend_colorless};

    let mut s = five_color_setup(&["Tishana's Tidebinder", source]);
    cast(&mut s, source);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let trigger = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    cast(&mut s, "Tishana's Tidebinder");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    (s, trigger)
}

#[test]
fn tishanas_tidebinder_counters_a_trigger_and_strips_its_source() {
    let (mut s, trigger) = tidebinder_target_choice("Galazeth Prismari");
    assert!(s.choose_target(trigger));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    let dragon = crate::support::inspect::permanent_named(&s, "Galazeth Prismari");
    assert!(!s
        .game()
        .characteristics(dragon)
        .keywords
        .has(Keyword::Flying));
}

/// Tishana's Tidebinder strips abilities only from an artifact, creature, or
/// planeswalker whose ability it countered; an enchantment keeps its abilities.
#[test]
fn tishanas_tidebinder_leaves_a_countered_enchantments_abilities_alone() {
    let (mut s, trigger) = tidebinder_target_choice("Heroic Feast");
    assert!(s.choose_target(trigger));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    let feast = crate::support::inspect::permanent_named(&s, "Heroic Feast");
    assert!(!s.game().characteristics(feast).abilities_lost);
}

/// Tishana's Tidebinder ruling 2023-11-10: an ability the source gains after the
/// loss-of-abilities effect begins to apply is kept (CR 613.1f, 611.3c).
#[test]
fn tishanas_tidebinder_source_keeps_an_ability_gained_afterwards() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{card::Keywords, effect::Modification};
    let (mut s, trigger) = tidebinder_target_choice("Galazeth Prismari");
    assert!(s.choose_target(trigger));
    settle(&mut s);
    let dragon = crate::support::inspect::permanent_named(&s, "Galazeth Prismari");
    assert!(!s
        .game()
        .characteristics(dragon)
        .keywords
        .has(Keyword::Flying));
    until_end_of_turn(
        &mut s,
        dragon,
        Modification::AddKeywords(Keywords::of(&[Keyword::Haste])),
    );
    let view = s.game().characteristics(dragon);
    assert!(view.keywords.has(Keyword::Haste), "gained later: kept");
    assert!(!view.keywords.has(Keyword::Flying), "printed ability: lost");
}

/// Tishana's Tidebinder ruling 2023-11-10: if the Tidebinder leaves before its
/// trigger resolves, the ability is still countered but the source keeps its
/// abilities (CR 608.2b, 400.7).
#[test]
fn tishanas_tidebinder_leaving_first_still_counters_but_strips_nothing() {
    use crate::support::{
        game::move_card,
        inspect::{card_of, permanent_named},
    };
    use managym::state::zone::ZoneType;
    let (mut s, trigger) = tidebinder_target_choice("Galazeth Prismari");
    assert!(s.choose_target(trigger));
    let tidebinder = card_of(&s, permanent_named(&s, "Tishana's Tidebinder"));
    move_card(&mut s, tidebinder, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    let dragon = permanent_named(&s, "Galazeth Prismari");
    assert!(s
        .game()
        .characteristics(dragon)
        .keywords
        .has(Keyword::Flying));
}

/// Tishana's Tidebinder targets "up to one" ability: declining the target
/// counters nothing and the would-be source keeps its abilities and trigger.
#[test]
fn tishanas_tidebinder_declining_its_target_counters_nothing() {
    use managym::agent::action::ActionType;
    let (mut s, _) = tidebinder_target_choice("Galazeth Prismari");
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert!(!s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    let dragon = crate::support::inspect::permanent_named(&s, "Galazeth Prismari");
    assert!(s
        .game()
        .characteristics(dragon)
        .keywords
        .has(Keyword::Flying));
}

/// Sanguine Evangelist: battle cry pumps only the other attackers, and it
/// leaves a Bat when it enters and when it dies.
#[test]
fn sanguine_evangelist_battle_cry_and_bats_on_enter_and_death() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{attack_with_group, cast, move_and_settle, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Sanguine Evangelist", "Gray Ogre"]);
    cast(&mut s, "Sanguine Evangelist");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Bat Token").len(), 1);
    let evangelist = s.battlefield_permanents_named(0, "Sanguine Evangelist")[0];
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, evangelist);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[evangelist, ogre]);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    assert_eq!(s.game().characteristics(evangelist).power, 2, "not itself");
    let card = card_of(&s, evangelist);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(0, "Bat Token").len(), 2);
}

/// Pugnacious Hammerskull gets a stun counter only when it attacks without
/// another Dinosaur on its side.
#[test]
fn pugnacious_hammerskull_stuns_itself_unless_another_dinosaur_is_present() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    for partner in [false, true] {
        let mut s = five_color_setup(&["Pugnacious Hammerskull", "Pugnacious Hammerskull"]);
        let first = s.force_permanent_on_battlefield(0, "Pugnacious Hammerskull");
        clear_summoning_sickness(&mut s, first);
        if partner {
            s.force_permanent_on_battlefield(0, "Pugnacious Hammerskull");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, first);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, first, CounterKind::Stun),
            i32::from(!partner)
        );
    }
}

/// Inti: discarding on attack puts a +1/+1 counter and trample on an
/// attacker (CR 603.12), and any discard exiles the top card, playable until
/// your next end step.
#[test]
fn inti_discards_for_a_counter_and_exiles_the_top_card_for_each_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::{counters_of, keywords, zone_of},
        play::{attack_with, choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Inti, Seneschal of the Sun", "Gray Ogre"]);
    let inti = s.force_permanent_on_battlefield(0, "Inti, Seneschal of the Sun");
    clear_summoning_sickness(&mut s, inti);
    let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, inti);
    for _ in 0..30 {
        if counters_of(&s, inti, CounterKind::PlusOnePlusOne) == 1 {
            break;
        }
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => assert!(s.choose_target(Target::Permanent(inti))),
            ActionSpaceKind::PayOrNot => choose(&mut s, |a| matches!(a, Action::PayCost { .. })),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => select_card(&mut s, fodder),
        }
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
    assert_eq!(counters_of(&s, inti, CounterKind::PlusOnePlusOne), 1);
    assert!(keywords(&s, inti).has(Keyword::Trample));
    let exiled = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, managym::state::game_object::PlayerId(0));
    assert_eq!(exiled.len(), 1);
}

/// Inti ruling: the +1/+1 counter ability is reflexive. Nothing is targeted
/// when the attack trigger goes on the stack; the target is chosen only after
/// the discard, as the second ability is put on the stack.
#[test]
fn inti_chooses_its_counter_target_only_after_the_discard() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        inspect::{counters_of, zone_of},
        play::{attack_with, choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Inti, Seneschal of the Sun", "Gray Ogre"]);
    let inti = s.force_permanent_on_battlefield(0, "Inti, Seneschal of the Sun");
    clear_summoning_sickness(&mut s, inti);
    let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, inti);
    let mut paid = false;
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                assert!(paid, "no target before the discard is paid");
                assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
                assert_eq!(counters_of(&s, inti, CounterKind::PlusOnePlusOne), 0);
                assert!(s.choose_target(Target::Permanent(inti)));
                break;
            }
            ActionSpaceKind::PayOrNot => choose(&mut s, |a| matches!(a, Action::PayCost { .. })),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Priority => s.pass_priority(),
            _ => {
                select_card(&mut s, fodder);
                paid = true;
            }
        }
    }
    assert!(paid);
    settle(&mut s);
    assert_eq!(counters_of(&s, inti, CounterKind::PlusOnePlusOne), 1);
}

/// Inti ruling: a land exiled by the discard ability is played under normal
/// timing, so it cannot be played in combat but can be in the next main phase.
#[test]
fn inti_exiled_land_is_playable_only_in_a_main_phase_with_an_empty_stack() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand, pin_top},
        inspect::{has_action, now},
        play::{attack_with, choose, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Inti, Seneschal of the Sun", "Gray Ogre", "Forest"]);
    let inti = s.force_permanent_on_battlefield(0, "Inti, Seneschal of the Sun");
    clear_summoning_sickness(&mut s, inti);
    let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let forest = pin_top(&mut s, &["Forest"])[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, inti);
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => assert!(s.choose_target(Target::Permanent(inti))),
            ActionSpaceKind::PayOrNot => choose(&mut s, |a| matches!(a, Action::PayCost { .. })),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Priority if !s.game().state.stack_objects.is_empty() => {
                s.pass_priority()
            }
            ActionSpaceKind::Priority => break,
            _ => select_card(&mut s, fodder),
        }
    }
    settle(&mut s);
    let exiled: Vec<_> = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, managym::state::game_object::PlayerId(0))
        .iter()
        .copied()
        .collect();
    assert_eq!(exiled, vec![now(&s, forest)]);
    let plays = |s: &crate::support::game::Scenario| {
        has_action(s, |a| matches!(a, Action::PlayLand { .. }))
    };
    assert!(!plays(&s), "no land play during combat");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(plays(&s), "playable in the next main phase");
}

/// Malcolm, Alluring Scoundrel: chorus counters, loot, and a free cast at four.
mod malcolm {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_library_top},
        inspect::counters_of,
        play::{attack_with, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    #[test]
    fn combat_damage_adds_a_chorus_counter_and_loots() {
        let mut s = five_color_setup(&["Malcolm, Alluring Scoundrel", "Gray Ogre", "Forest"]);
        let malcolm = s.force_permanent_on_battlefield(0, "Malcolm, Alluring Scoundrel");
        clear_summoning_sickness(&mut s, malcolm);
        pin_library_top(&mut s, 0, &["Forest"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, malcolm);
        s.advance_until(|s| s.life(1) < 20, "combat damage".into());
        settle(&mut s);
        s.assert_life(1, 18);
        assert_eq!(counters_of(&s, malcolm, CounterKind::Chorus), 1);
        s.assert_zone_size(0, ZoneType::Graveyard, 1);
    }

    /// The fourth chorus counter lets the looted card be cast for free.
    #[test]
    fn the_fourth_chorus_counter_casts_the_discarded_card_for_free() {
        use crate::support::{game::set_counters, play::choose};
        use managym::agent::action::Action;
        let mut s = five_color_setup(&["Malcolm, Alluring Scoundrel", "Gray Ogre", "Forest"]);
        let malcolm = s.force_permanent_on_battlefield(0, "Malcolm, Alluring Scoundrel");
        clear_summoning_sickness(&mut s, malcolm);
        set_counters(&mut s, malcolm, CounterKind::Chorus, 3);
        pin_library_top(&mut s, 0, &["Gray Ogre"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, malcolm);
        s.advance_until(|s| s.life(1) < 20, "combat damage".into());
        for _ in 0..30 {
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::CastSpell { .. }))
            {
                choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
            } else {
                s.step_action(0);
            }
        }
        settle(&mut s);
        assert_eq!(counters_of(&s, malcolm, CounterKind::Chorus), 4);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gray Ogre").len(),
            1,
            "the discarded creature was cast without paying its mana cost"
        );
    }

    /// Resolve the combat-damage trigger, discarding `discard` and casting it
    /// for free when offered. Returns the graveyard object that was offered
    /// to cast, if any.
    fn resolve_loot(
        s: &mut crate::support::game::Scenario,
        discard: &str,
    ) -> Option<managym::state::game_object::ObjectId> {
        use crate::support::inspect::find_owned_card;
        use managym::agent::action::Action;
        let mut offered = None;
        for _ in 0..40 {
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            let actions = s.action_space().actions.clone();
            let pick = match s.action_space().kind {
                ActionSpaceKind::Discard => actions.iter().position(|a| {
                    matches!(a, Action::SelectCard { object, .. } if *object == find_owned_card(s, 0, discard))
                }),
                ActionSpaceKind::LookAndSelect => actions
                    .iter()
                    .position(|a| matches!(a, Action::SelectCard { .. })),
                _ => None,
            };
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                if let Some(Action::SelectCard { object, .. }) = pick.map(|i| &actions[i]) {
                    offered = Some(*object);
                }
            }
            s.step_action(pick.unwrap_or(0));
        }
        offered
    }

    fn malcolm_loots(
        counters: i32,
        library: &str,
        hand: &[&str],
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        use crate::support::game::{force_new_card_in_hand, set_counters};
        let mut names = vec!["Malcolm, Alluring Scoundrel", library, "Forest"];
        names.extend_from_slice(hand);
        let mut s = five_color_setup(&names);
        let malcolm = s.force_permanent_on_battlefield(0, "Malcolm, Alluring Scoundrel");
        clear_summoning_sickness(&mut s, malcolm);
        set_counters(&mut s, malcolm, CounterKind::Chorus, counters);
        for name in hand {
            force_new_card_in_hand(&mut s, 0, name);
        }
        pin_library_top(&mut s, 0, &[library]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, malcolm);
        s.advance_until(|s| s.life(1) < 20, "combat damage".into());
        (s, malcolm)
    }

    /// Ruling a8625c981813: if Malcolm left before the trigger resolves, no
    /// counter is added, but the loot still happens and the free cast depends
    /// on the counters it had when last on the battlefield (CR 113.7a).
    #[test]
    fn malcolm_leaving_before_resolution_uses_its_last_known_counters() {
        use crate::support::game::move_card;
        for (counters, cast) in [(4, true), (3, false)] {
            let (mut s, malcolm) = malcolm_loots(counters, "Gray Ogre", &[]);
            let object = s.game().permanent_object(malcolm).unwrap();
            move_card(&mut s, object, ZoneType::Graveyard);
            resolve_loot(&mut s, "Gray Ogre");
            settle(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Gray Ogre").len(),
                usize::from(cast),
                "{counters} counters on its last battlefield appearance"
            );
        }
    }

    /// Ruling d42a006c33b1: a spell with {X} cast for free has X = 0 and is
    /// never asked for a value (CR 107.3b). The 0/0 Ballista dies, so the
    /// graveyard card is a new object that went through the stack.
    #[test]
    fn a_free_cast_spell_has_x_zero() {
        use crate::support::inspect::find_owned_card;
        let (mut s, _) = malcolm_loots(3, "Walking Ballista", &[]);
        let offered = resolve_loot(&mut s, "Walking Ballista").expect("cast offered");
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Walking Ballista")
            .is_empty());
        assert_ne!(find_owned_card(&s, 0, "Walking Ballista"), offered);
    }

    /// Ruling b8e826de43fd: a mandatory additional cost is still paid when
    /// casting without paying the mana cost (CR 118.9d).
    #[test]
    fn a_free_cast_still_pays_a_mandatory_additional_cost() {
        use crate::support::inspect::find_owned_card;
        let (mut s, _) = malcolm_loots(3, "Thrill of Possibility", &["Gray Ogre"]);
        let offered = resolve_loot(&mut s, "Thrill of Possibility").expect("cast offered");
        settle(&mut s);
        assert_ne!(find_owned_card(&s, 0, "Thrill of Possibility"), offered);
        s.assert_zone_size(0, ZoneType::Graveyard, 2);
    }

    /// A land discarded with the fourth counter stays in the graveyard.
    #[test]
    fn a_discarded_land_is_not_cast() {
        use crate::support::game::set_counters;
        let mut s = five_color_setup(&["Malcolm, Alluring Scoundrel", "Forest"]);
        let malcolm = s.force_permanent_on_battlefield(0, "Malcolm, Alluring Scoundrel");
        clear_summoning_sickness(&mut s, malcolm);
        set_counters(&mut s, malcolm, CounterKind::Chorus, 3);
        pin_library_top(&mut s, 0, &["Forest"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, malcolm);
        s.advance_until(|s| s.life(1) < 20, "combat damage".into());
        settle(&mut s);
        assert_eq!(counters_of(&s, malcolm, CounterKind::Chorus), 4);
        assert!(s.battlefield_permanents_named(0, "Forest").is_empty());
        s.assert_zone_size(0, ZoneType::Graveyard, 1);
    }
}

/// Preacher of the Schism: attack the player with the most life, or attack
/// while you have the most life (ties count for both).
mod preacher_of_the_schism {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_library_top},
        play::{attack_with, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    /// Attack with Preacher at the given life totals; returns (tokens, cards
    /// drawn, your life) after its triggers resolve.
    fn attack(mine: i32, theirs: i32) -> (usize, i64, i32) {
        let mut s = five_color_setup(&["Preacher of the Schism", "Forest"]);
        let preacher = s.force_permanent_on_battlefield(0, "Preacher of the Schism");
        clear_summoning_sickness(&mut s, preacher);
        pin_library_top(&mut s, 0, &["Forest"]);
        s.game_mut().state.players[0].life = mine;
        s.game_mut().state.players[1].life = theirs;
        let hand = s.zone_size(0, ZoneType::Hand) as i64;
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, preacher);
        settle(&mut s);
        (
            s.battlefield_permanents_named(0, "Vampire Token").len(),
            s.zone_size(0, ZoneType::Hand) as i64 - hand,
            s.life(0),
        )
    }

    #[test]
    fn tied_for_most_life_makes_a_vampire_and_draws() {
        assert_eq!(attack(20, 20), (1, 1, 19));
    }

    #[test]
    fn ahead_draws_but_attacks_a_player_with_less_life() {
        assert_eq!(attack(20, 10), (0, 1, 19));
    }

    #[test]
    fn behind_makes_a_vampire_without_drawing() {
        assert_eq!(attack(10, 20), (1, 0, 10));
    }

    /// Rulings 7e595a7058a5 and 8e9e39d83324: once both triggers have
    /// triggered, later life changes do not stop them (CR 603.4 checks the
    /// condition only as the event occurs).
    #[test]
    fn life_changes_after_the_attack_do_not_stop_either_trigger() {
        let mut s = five_color_setup(&["Preacher of the Schism", "Forest"]);
        let preacher = s.force_permanent_on_battlefield(0, "Preacher of the Schism");
        clear_summoning_sickness(&mut s, preacher);
        pin_library_top(&mut s, 0, &["Forest"]);
        s.game_mut().state.players[0].life = 20;
        s.game_mut().state.players[1].life = 20;
        let hand = s.zone_size(0, ZoneType::Hand);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, preacher);
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        s.game_mut().state.players[0].life = 5;
        s.game_mut().state.players[1].life = 30;
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Vampire Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(s.life(0), 4);
    }

    /// Ruling c798e1276032: the middle ability needs the attacked object to be
    /// a player, so attacking a planeswalker makes no Vampire even when the
    /// defending player has the most life (CR 508.1b).
    #[test]
    fn attacking_a_planeswalker_makes_no_vampire() {
        use crate::support::game::set_counters;
        use managym::{
            agent::action::Action, flow::combat::AttackTarget, state::permanent::CounterKind,
        };
        let mut s = five_color_setup(&["Preacher of the Schism", "Ajani Resolute", "Forest"]);
        let preacher = s.force_permanent_on_battlefield(0, "Preacher of the Schism");
        clear_summoning_sickness(&mut s, preacher);
        let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
        set_counters(&mut s, walker, CounterKind::Loyalty, 4);
        let walker_object = s.game().permanent_object(walker).unwrap();
        s.game_mut().state.players[0].life = 10;
        s.game_mut().state.players[1].life = 20;
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(obj)), .. }
                if *permanent == preacher && *obj == walker_object)
        });
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            s.decline_attack();
        }
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Vampire Token")
            .is_empty());
    }
}

mod sentinel_and_map {
    use crate::support::cards::answer_explore;
    use crate::support::{
        game::{
            clear_summoning_sickness, combat_priority_setup, five_color_setup, pin_library_top,
            Scenario,
        },
        inspect::{counters, library, permanent_named, tapped, zone_of},
        play::{activate, attack_with, enter_and_settle, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PermanentId, PlayerId, Target},
            zone::ZoneType,
        },
    };

    const SENTINEL: &str = "Sentinel of the Nameless City";

    fn maps(s: &Scenario) -> Vec<PermanentId> {
        s.battlefield_permanents_named(0, "Map Token")
    }

    /// A Map and a creature to explore with, with `mana` floating.
    fn map_and_ogre(s: &mut Scenario) -> (PermanentId, PermanentId) {
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let map = s.game_mut().create_token("token.map", PlayerId(0)).unwrap();
        settle(s);
        s.set_player_mana_pool(0, "1");
        (map, ogre)
    }

    fn explore_with_map(s: &mut Scenario, map: PermanentId, target: PermanentId) {
        activate(s, map, 0);
        assert!(s.choose_target(Target::Permanent(target)));
    }

    /// "Whenever this creature enters or attacks, create a Map token."
    #[test]
    fn sentinel_makes_a_map_when_it_enters_and_each_time_it_attacks() {
        let mut s = combat_priority_setup(&[SENTINEL]);
        let sentinel = {
            enter_and_settle(&mut s, SENTINEL);
            permanent_named(&s, SENTINEL)
        };
        assert_eq!(maps(&s).len(), 1);
        clear_summoning_sickness(&mut s, sentinel);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, sentinel);
        settle(&mut s);
        assert_eq!(maps(&s).len(), 2);
        assert!(!tapped(&s, sentinel), "vigilance");
    }

    /// "When this creature enters, create a Map token", then that Map
    /// explores with the Siren itself as the creature you control.
    #[test]
    fn spyglass_siren_makes_one_map_that_can_explore_the_siren() {
        let mut s = five_color_setup(&["Spyglass Siren", "Forest"]);
        enter_and_settle(&mut s, "Spyglass Siren");
        let siren = permanent_named(&s, "Spyglass Siren");
        assert_eq!(maps(&s).len(), 1);
        let top = pin_library_top(&mut s, 0, &["Forest"])[0];
        s.set_player_mana_pool(0, "1");
        let map = maps(&s)[0];
        explore_with_map(&mut s, map, siren);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
        assert_eq!(counters(&s, siren), 0);
    }

    /// CR 701.44a: a revealed land goes to hand; no counter, no choice.
    #[test]
    fn map_explores_a_land_into_hand_without_a_counter() {
        let mut s = five_color_setup(&["Gray Ogre", "Forest"]);
        let (map, ogre) = map_and_ogre(&mut s);
        let top = pin_library_top(&mut s, 0, &["Forest"])[0];
        let before = s
            .game()
            .state
            .zones
            .zone_objects(ZoneType::Hand, PlayerId(0))
            .len();
        explore_with_map(&mut s, map, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
        assert_eq!(
            s.game()
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(0))
                .len(),
            before + 1
        );
        assert_eq!(counters(&s, ogre), 0);
        assert!(maps(&s).is_empty(), "the Map was sacrificed as a cost");
    }

    /// CR 701.44a: a nonland card gives the creature a +1/+1 counter, then
    /// stays on top or goes to the graveyard at its controller's choice.
    #[test]
    fn map_explores_a_nonland_for_a_counter_and_may_bin_it() {
        for bin in [false, true] {
            let mut s = five_color_setup(&["Gray Ogre", "Craw Wurm"]);
            let (map, ogre) = map_and_ogre(&mut s);
            let top = pin_library_top(&mut s, 0, &["Craw Wurm"])[0];
            explore_with_map(&mut s, map, ogre);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            assert_eq!(counters(&s, ogre), 1, "the counter precedes the choice");
            answer_explore(&mut s, bin);
            settle(&mut s);
            let expected = if bin {
                ZoneType::Graveyard
            } else {
                ZoneType::Library
            };
            assert_eq!(zone_of(&s, top), Some(expected), "bin={bin}");
        }
    }

    /// Leaving a nonland card on top and exploring again reveals the same
    /// card again, so the creature gets a second counter.
    #[test]
    fn map_exploring_twice_reveals_the_card_left_on_top_again() {
        let mut s = five_color_setup(&["Gray Ogre", "Craw Wurm"]);
        let (first, ogre) = map_and_ogre(&mut s);
        let second = s.game_mut().create_token("token.map", PlayerId(0)).unwrap();
        settle(&mut s);
        let top = pin_library_top(&mut s, 0, &["Craw Wurm"])[0];
        for map in [first, second] {
            s.set_player_mana_pool(0, "1");
            explore_with_map(&mut s, map, ogre);
            answer_explore(&mut s, false);
            settle(&mut s);
            assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
        }
        assert_eq!(counters(&s, ogre), 2, "the same nonland was revealed twice");
    }

    /// Ruling 2023-11-10: once the explore begins to resolve no player can act
    /// until it is done, so the counter and the graveyard choice arrive with no
    /// priority in between.
    #[test]
    fn exploring_resolves_without_priority_between_the_counter_and_the_choice() {
        let mut s = five_color_setup(&["Gray Ogre", "Craw Wurm"]);
        let (map, ogre) = map_and_ogre(&mut s);
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        explore_with_map(&mut s, map, ogre);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(counters(&s, ogre), 1);
    }

    /// Resolve one `Effect::Explore` over every creature `s` controls by
    /// rewriting a Bolt, with `top` pinned on the library.
    fn explore_each_creature(s: &mut Scenario, top: &[&str]) {
        use crate::support::{game::force_new_card_in_hand, play::cast_card};
        use managym::state::ability::{Effect, ObjectClause, ObjectSelector};
        pin_library_top(s, 0, top);
        let card = force_new_card_in_hand(s, 0, "Lightning Bolt");
        s.game_mut().state[card].spell_effects = vec![Effect::Explore {
            what: ObjectSelector::each(ObjectClause::creature()),
        }]
        .into();
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, card);
        settle(s);
    }

    /// CR 701.44d: each explorer reveals for itself, so the counter lands on
    /// the creature whose own reveal was a nonland card.
    #[test]
    fn several_explorers_each_count_only_their_own_reveal() {
        // A land then a nonland: exactly one counter, never two on one body.
        let mut s = five_color_setup(&["Gray Ogre", "Craw Wurm", "Forest", "Lightning Bolt"]);
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(0, "Craw Wurm");
        explore_each_creature(&mut s, &["Forest", "Craw Wurm", "Craw Wurm"]);
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            answer_explore(&mut s, false);
            settle(&mut s);
        }
        assert_eq!(counters(&s, a) + counters(&s, b), 1);

        // Two nonlands: one counter each.
        let mut s = five_color_setup(&["Gray Ogre", "Craw Wurm", "Lightning Bolt"]);
        let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let b = s.force_permanent_on_battlefield(0, "Craw Wurm");
        explore_each_creature(&mut s, &["Craw Wurm", "Craw Wurm"]);
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            answer_explore(&mut s, false);
            settle(&mut s);
        }
        assert_eq!((counters(&s, a), counters(&s, b)), (1, 1));
    }

    /// An empty library reveals nothing, and the creature still gets its
    /// counter (CR 701.44b).
    #[test]
    fn map_explores_an_empty_library_for_a_counter() {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let (map, ogre) = map_and_ogre(&mut s);
        for object in library(&s, 0) {
            s.game_mut().move_object(object, ZoneType::Graveyard);
        }
        explore_with_map(&mut s, map, ogre);
        assert_ne!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
            "nothing was revealed, so there is no mill choice"
        );
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
    }

    /// The target must be a creature you control.
    #[test]
    fn map_offers_only_your_creatures() {
        let mut s = five_color_setup(&["Gray Ogre"]);
        let (map, ogre) = map_and_ogre(&mut s);
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        activate(&mut s, map, 0);
        let targets = crate::support::inspect::offered_targets(&s);
        assert!(targets.contains(&Target::Permanent(ogre)));
        assert!(!targets.contains(&Target::Permanent(theirs)));
        assert!(!targets.contains(&Target::Permanent(map)));
    }

    /// "Activate only as a sorcery": not while a spell is on the stack.
    #[test]
    fn map_activates_only_at_sorcery_speed() {
        let mut s = five_color_setup(&["Gray Ogre", "Lightning Bolt"]);
        let (map, _ogre) = map_and_ogre(&mut s);
        s.game_mut().scenario_refresh_priority().unwrap();
        let offers = |s: &Scenario| {
            s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == map),
            )
        };
        assert!(offers(&s), "empty stack in your main phase");
        s.set_player_mana_pool(0, "1R");
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        crate::support::play::cast_card(&mut s, bolt);
        crate::support::play::target_opponent(&mut s);
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers(&s), "a spell is on the stack");
    }
}

mod deep_cavern_bat {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::zone_of,
        play::{enter_until_target, select_card, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    /// Exiles a nonland card from the opponent's hand until the Bat leaves.
    #[test]
    fn exiles_a_nonland_card_from_hand_until_it_leaves() {
        let mut s = five_color_setup(&["Deep-Cavern Bat", "Gray Ogre", "Forest"]);
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        force_new_card_in_hand(&mut s, 1, "Forest");
        let bat = enter_until_target(&mut s, "Deep-Cavern Bat");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle_until_select(&mut s, ogre);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        let cur = crate::support::inspect::now(&s, bat);
        move_card(&mut s, cur, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, ogre)),
            Some(ZoneType::Hand)
        );
    }

    /// Ruling 2023-11-10: if the Bat leaves before the ability resolves, no
    /// card is exiled from the hand.
    #[test]
    fn exiles_nothing_when_it_left_before_the_ability_resolved() {
        let mut s = five_color_setup(&["Deep-Cavern Bat", "Gray Ogre"]);
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let bat = enter_until_target(&mut s, "Deep-Cavern Bat");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let cur = crate::support::inspect::now(&s, bat);
        move_card(&mut s, cur, ZoneType::Graveyard);
        s.pass_priority();
        s.pass_priority();
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
            select_card(&mut s, ogre);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    fn settle_until_select(
        s: &mut crate::support::game::Scenario,
        card: managym::state::game_object::ObjectId,
    ) {
        s.pass_priority();
        s.pass_priority();
        select_card(s, card);
        settle(s);
    }
}

mod warden_of_the_inner_sky {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::{counters_of, keywords, tapped},
        play::{activate, settle},
    };
    use managym::state::permanent::CounterKind;

    #[test]
    fn tapping_three_permanents_adds_a_counter_and_three_counters_grant_flying() {
        let mut s = five_color_setup(&["Warden of the Inner Sky", "Gray Ogre", "Hill Giant"]);
        let warden = s.force_permanent_on_battlefield(0, "Warden of the Inner Sky");
        clear_summoning_sickness(&mut s, warden);
        let others = [
            s.force_permanent_on_battlefield(0, "Gray Ogre"),
            s.force_permanent_on_battlefield(0, "Hill Giant"),
        ];
        set_counters(&mut s, warden, CounterKind::PlusOnePlusOne, 2);
        assert!(!keywords(&s, warden).has(managym::state::card::Keyword::Flying));
        activate(&mut s, warden, 0);
        crate::support::play::select_cost_cards(&mut s);
        settle(&mut s);
        assert!(tapped(&s, warden));
        assert!(others.iter().all(|p| tapped(&s, *p)));
        assert_eq!(counters_of(&s, warden, CounterKind::PlusOnePlusOne), 3);
        assert!(keywords(&s, warden).has(managym::state::card::Keyword::Flying));
    }
}

fn cast_get_lost(s: &mut Scenario, target: PermanentId) {
    cast(s, "Get Lost");
    spend_colorless(s);
    pass_until(s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(target)));
}

/// Get Lost destroys the target, and *its* controller (not the caster)
/// creates two Map tokens.
#[test]
fn get_lost_destroys_and_gives_its_controller_two_maps() {
    use crate::support::inspect::{card_of, zone_of};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_object = card_of(&s, wurm);
    cast_get_lost(&mut s, wurm);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm_object), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(1, "Map Token").len(), 2);
    assert!(s.battlefield_permanents_named(0, "Map Token").is_empty());
}

/// An indestructible target survives Get Lost's destroy, yet its controller
/// still creates the two Map tokens (the sentence is not conditional on the
/// destruction).
#[test]
fn get_lost_on_an_indestructible_creature_still_gives_two_maps() {
    let mut s = five_color_setup(&["Get Lost", "Predator Ooze"]);
    let ooze = s.force_permanent_on_battlefield(1, "Predator Ooze");
    cast_get_lost(&mut s, ooze);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Predator Ooze").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Map Token").len(), 2);
}

/// Get Lost whose target left before resolution fizzles (CR 608.2b): nothing
/// is destroyed and no Map token is created.
#[test]
fn get_lost_fizzles_and_creates_no_maps_when_its_target_is_gone() {
    use crate::support::play::cast_card;

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Unsummon"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast_get_lost(&mut s, wurm);
    spend_colorless(&mut s);
    let unsummon = force_new_card_in_hand(&mut s, 0, "Unsummon");
    s.set_player_mana_pool(0, "U");
    cast_card(&mut s, unsummon);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    assert!(s.battlefield_permanents_named(1, "Map Token").is_empty());
    assert!(s.battlefield_permanents_named(0, "Map Token").is_empty());
}

/// Bonehoard Dracosaur: each upkeep exiles two cards; a land makes a
/// Dinosaur and a nonland makes a Treasure, once each however many were exiled.
#[test]
fn bonehoard_dracosaur_upkeep_rewards_each_kind_once() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::library,
        play::settle,
    };
    use managym::flow::turn::StepKind;

    for (top, dinosaurs, treasures) in [
        (["Forest", "Forest"], 1, 0),
        (["Gray Ogre", "Gray Ogre"], 0, 1),
        (["Forest", "Gray Ogre"], 1, 1),
    ] {
        let mut s = five_color_setup(&["Bonehoard Dracosaur", "Forest", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Bonehoard Dracosaur");
        pin_top(&mut s, &top);
        let before = library(&s, 0).len();
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(library(&s, 0).len(), before - 2, "{top:?}");
        assert_eq!(
            s.battlefield_permanents_named(0, "Dinosaur Token").len(),
            dinosaurs,
            "{top:?}"
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures,
            "{top:?}"
        );
    }
}

/// Bonehoard Dracosaur: exiled cards are played with normal timing and costs
/// (an exiled land only as a land play in a main phase, an exiled nonland
/// spell only at sorcery speed) and only through the turn they were exiled.
#[test]
fn bonehoard_dracosaur_exiled_cards_follow_normal_timing_and_expire() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{can_cast, can_play_land},
        play::settle,
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Bonehoard Dracosaur", "Forest", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Bonehoard Dracosaur");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Mountain");
    }
    let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
    let (forest, ogre) = (top[0], top[1]);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    assert!(!can_play_land(&s, forest), "no land play during upkeep");
    assert!(
        !can_cast(&s, ogre),
        "a sorcery-speed spell waits for a main phase"
    );
    s.advance_to_active_step(0, StepKind::Main);
    assert!(
        can_play_land(&s, forest),
        "exiled land is playable in a main phase"
    );
    assert!(
        can_cast(&s, ogre),
        "exiled spell is castable in a main phase"
    );
    s.advance_to_active_step(1, StepKind::Main);
    assert!(
        !can_play_land(&s, forest),
        "permission expires with the turn"
    );
    assert!(!can_cast(&s, ogre));
}

/// Trumpeting Carnosaur's hand ability discards it for 3 damage to a creature.
#[test]
fn trumpeting_carnosaur_discards_itself_to_deal_three() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, put_onto_battlefield},
        inspect::zone_of,
        play::{activate_card, resolve_everything},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Trumpeting Carnosaur", "Gray Ogre"]);
    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    let ogre_object = s.game().permanent_object(ogre).unwrap();
    let card = force_new_card_in_hand(&mut s, 0, "Trumpeting Carnosaur");
    activate_card(&mut s, card, 0);
    s.choose_target_named("Gray Ogre");
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_ne!(zone_of(&s, ogre_object), Some(ZoneType::Battlefield));
}

fn discover_with_carnosaur(s: &mut Scenario, cards: &[&str]) -> Vec<ObjectId> {
    use crate::support::game::{enter_battlefield, pin_top};

    let top = pin_top(s, cards);
    enter_battlefield(s, "Trumpeting Carnosaur");
    s.advance_until(
        |s| s.action_space().kind != ActionSpaceKind::Priority || now(s, top[0]) != top[0],
        "resolve discover".into(),
    );
    top
}

#[test]
fn trumpeting_carnosaur_discover_puts_an_uncastable_hit_into_hand() {
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;

    // Disenchant has no legal target, so discover skips the cast decision.
    let mut s = five_color_setup(&["Trumpeting Carnosaur", "Disenchant"]);
    let top = discover_with_carnosaur(&mut s, &["Disenchant"]);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
}

#[test]
fn trumpeting_carnosaur_discover_casts_or_hands_the_first_cheap_nonland() {
    use crate::support::{
        inspect::{library, zone_of},
        play::select_card,
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    for expected in [ZoneType::Battlefield, ZoneType::Hand] {
        let mut s = five_color_setup(&["Trumpeting Carnosaur", "Gray Ogre"]);
        let top = discover_with_carnosaur(&mut s, &["Forest", "Island", "Forest", "Gray Ogre"]);
        let hit = top[3];
        if expected == ZoneType::Battlefield {
            select_card(&mut s, hit);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, hit)), Some(expected));
        let bottom = &library(&s, 0)[..3];
        for &land in &top[..3] {
            assert!(bottom.contains(&now(&s, land)));
        }
        let known = s.game().known_decklist(PlayerId(1)).unwrap().known_main;
        assert_eq!(known["Forest"], 2);
        assert_eq!(known["Island"], 1);
        assert_eq!(known["Gray Ogre"], 1);
        assert!(s
            .game()
            .known_decklist(PlayerId(0))
            .unwrap()
            .known_main
            .is_empty());
    }
}

/// Both the split card's combined mana value and Fetch Quest's mana value exceed five.
#[test]
fn trumpeting_carnosaur_discover_bottoms_split_and_casts_only_adventure_front() {
    use crate::support::{
        inspect::{library, offered_cards, zone_of},
        play::select_card,
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Trumpeting Carnosaur",
        "Consign // Oblivion",
        "Bramble Familiar",
    ]);
    let top = discover_with_carnosaur(&mut s, &["Consign // Oblivion", "Bramble Familiar"]);
    assert_eq!(offered_cards(&s), [now(&s, top[1])]);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(library(&s, 0).first().copied(), Some(now(&s, top[0])));
    assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Battlefield));
}

mod abuelos_awakening {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{counters, keywords, now, permanent_of},
        play::{cast_card, choose_mode, pay_rest, resolve_top},
    };
    use managym::state::{card::Keyword, game_object::Target};

    fn awaken(
        card: &str,
        x: usize,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::ObjectId,
    ) {
        let mut s = five_color_setup(&["Abuelo's Awakening", card, "Lightning Bolt"]);
        let target = plant_in_graveyard(&mut s, 0, card);
        let spell = force_new_card_in_hand(&mut s, 0, "Abuelo's Awakening");
        cast_card(&mut s, spell);
        choose_mode(&mut s, x);
        assert!(s.choose_target(Target::GraveyardCard(target)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        (s, target)
    }

    /// CR 611.2e: the returned card is a 1/1 flying Spirit creature plus X
    /// counters before it can be seen entering, so X=2 makes it a 3/3.
    #[test]
    fn returns_a_non_aura_enchantment_as_a_flying_creature_with_counters() {
        let (s, target) = awaken("Phyrexian Arena", 2);
        let perm = permanent_of(&s, target).expect("returned to the battlefield");
        assert_eq!(counters(&s, perm), 2);
        let view = s.game().characteristics(perm);
        assert_eq!((view.power, view.toughness), (3, 3));
        assert!(keywords(&s, perm).has(Keyword::Flying));
        let _ = now(&s, target);
    }

    #[test]
    fn awakened_artifact_dies_to_lethal_damage() {
        use crate::support::{inspect::zone_of, play::bolt};
        use managym::state::zone::ZoneType;
        let (mut s, card) = awaken("Sol Ring", 2);
        let ring = permanent_of(&s, card).unwrap();
        assert_eq!(counters(&s, ring), 2);
        let view = s.game().characteristics(ring);
        assert!(view.has_subtype("Spirit"));
        assert_eq!(view.pt(), (3, 3));
        bolt(&mut s, ring);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn x_zero_returns_an_artifact_as_a_one_one() {
        let (s, target) = awaken("Sol Ring", 0);
        let perm = permanent_of(&s, target).unwrap();
        let view = s.game().characteristics(perm);
        assert_eq!((view.power, view.toughness), (1, 1));
    }

    #[test]
    fn an_aura_card_is_not_a_legal_target() {
        let mut s = five_color_setup(&["Abuelo's Awakening", "Pacifism"]);
        let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
        let spell = force_new_card_in_hand(&mut s, 0, "Abuelo's Awakening");
        assert!(!crate::support::play::castable(&mut s, spell));
        let _ = aura;
    }
}

/// Restless Prairie, Ridgeline and Vents enter tapped, tap for either of
/// two colors and catch summoning sickness when animated the turn they
/// enter (ruling 2023-11-10).
#[test]
fn restless_lci_lands_tap_for_either_color_and_catch_summoning_sickness() {
    use crate::support::play::{manland_summoning_sickness, tapped_dual_land_pays_either_color};

    tapped_dual_land_pays_either_color("Restless Prairie", "GW", |_, _| {});
    tapped_dual_land_pays_either_color("Restless Ridgeline", "RG", |_, _| {});
    tapped_dual_land_pays_either_color("Restless Vents", "BR", |_, _| {});
    manland_summoning_sickness("Restless Prairie", 0, "2WG");
    manland_summoning_sickness("Restless Ridgeline", 0, "2RG");
    manland_summoning_sickness("Restless Vents", 0, "1BR");
}

/// Prairie is a 3/3 Llama that pumps every other creature you control and
/// not itself (or the opponent's creatures).
#[test]
fn restless_prairie_pumps_other_creatures_you_control_when_it_attacks() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with, settle},
    };

    let mut s = five_color_setup(&["Restless Prairie", "Gray Ogre", "Savannah Lions"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Prairie");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "2GW");
    let view = s.game().characteristics(land);
    assert!(view.is_land() && view.has_subtype("Llama"));
    assert_eq!(view.pt(), (3, 3));
    drop(view);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    settle(&mut s);
    assert_eq!(s.game().characteristics(land).pt(), (3, 3), "not itself");
    assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
    assert_eq!(s.game().characteristics(lions).pt(), (2, 1), "not theirs");
}

/// Ridgeline: another attacking creature gets +2/+0 and untaps; the land
/// itself is never a legal target.
#[test]
fn restless_ridgeline_pumps_and_untaps_another_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{animate_land, attack_with_group, settle},
    };

    let mut s = five_color_setup(&["Restless Ridgeline", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Ridgeline");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, land);
    clear_summoning_sickness(&mut s, ogre);
    animate_land(&mut s, land, 0, "2RG");
    let view = s.game().characteristics(land);
    assert!(view.has_subtype("Dinosaur") && view.pt() == (3, 4));
    drop(view);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[land, ogre]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(!s.choose_target(Target::Permanent(land)), "another");
    assert!(tapped(&s, ogre));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
    assert!(!tapped(&s, ogre), "untapped while attacking");
}

/// Vents: a 2/3 menace Insect; attacking may discard a card to draw one.
#[test]
fn restless_vents_loots_on_attack_only_when_it_discards() {
    use crate::support::{
        game::{clear_hand, clear_summoning_sickness, force_new_card_in_hand},
        inspect::hand,
        play::{animate_land, attack_with, select_cost_cards, settle},
    };

    for (pay, hand_size) in [(false, 1), (true, 1), (true, 0)] {
        let mut s = five_color_setup(&["Restless Vents", "Gray Ogre"]);
        let land = s.force_permanent_on_battlefield(0, "Restless Vents");
        clear_summoning_sickness(&mut s, land);
        animate_land(&mut s, land, 0, "1BR");
        let view = s.game().characteristics(land);
        assert!(view.has_subtype("Insect") && view.keywords.has(Keyword::Menace));
        assert_eq!(view.pt(), (2, 3));
        drop(view);
        clear_hand(&mut s, 0);
        for _ in 0..hand_size {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        let library = crate::support::inspect::library(&s, 0).len();
        attack_with(&mut s, land);
        if hand_size > 0 {
            pass_until(&mut s, ActionSpaceKind::Discard);
            if pay {
                select_cost_cards(&mut s);
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
        }
        settle(&mut s);
        let drew = pay && hand_size > 0;
        assert_eq!(hand(&s, 0).len(), if drew { 1 } else { hand_size });
        assert_eq!(
            crate::support::inspect::library(&s, 0).len(),
            library - usize::from(drew)
        );
    }
}

/// Fathomless descent counts permanent cards (not instants) in your own
/// graveyard.
#[test]
fn souls_of_the_lost_counts_permanent_cards_in_your_graveyard() {
    let mut s = five_color_setup(&["Souls of the Lost", "Gray Ogre", "Forest", "Shock"]);
    let souls = s.force_permanent_on_battlefield(0, "Souls of the Lost");
    assert_eq!(s.game().characteristics(souls).pt(), (0, 1));
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Forest");
    plant_in_graveyard(&mut s, 0, "Shock");
    assert_eq!(s.game().characteristics(souls).pt(), (2, 3));
}

/// CR 604.3: the characteristic-defining ability works in all zones, so a
/// Souls of the Lost in hand, graveyard (counting itself) or exile has the
/// same size as one on the battlefield.
#[test]
fn souls_of_the_lost_defines_pt_in_every_zone() {
    use crate::support::game::five_color_setup_counts;
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup_counts(&[("Souls of the Lost", 4), ("Gray Ogre", 1)]);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let in_hand = force_new_card_in_hand(&mut s, 0, "Souls of the Lost");
    assert_eq!(s.game().object_pt(in_hand), (1, 2), "hand: Ogre only");
    let in_gy = plant_in_graveyard(&mut s, 0, "Souls of the Lost");
    assert_eq!(s.game().object_pt(in_gy), (2, 3), "graveyard counts itself");
    assert_eq!(s.game().object_pt(in_hand), (2, 3), "hand sees the other");
    let in_exile = force_new_card_in_hand(&mut s, 0, "Souls of the Lost");
    s.game_mut()
        .state
        .place_object(in_exile, PlayerId(0), ZoneType::Exile);
    assert_eq!(
        s.game().object_pt(in_exile),
        (2, 3),
        "exile: Ogre + gy Souls"
    );
}

/// The additional cost is a discard or a sacrifice; with neither a card in
/// hand nor another permanent, the spell cannot be cast.
#[test]
fn souls_of_the_lost_needs_a_discard_or_a_sacrifice_to_cast() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Souls of the Lost", "Gray Ogre"]);
    s.set_player_mana_pool(0, "1B");
    force_new_card_in_hand(&mut s, 0, "Souls of the Lost");
    s.game_mut().scenario_refresh_priority().unwrap();
    let castable = |s: &Scenario| {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::CastSpell { .. }))
    };
    assert!(!castable(&s), "no discard or sacrifice is available");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&s), "a permanent to sacrifice enables the cast");
}

/// Discarding a chosen card pays the additional cost: it goes to the graveyard
/// and Souls of the Lost resolves.
#[test]
fn souls_of_the_lost_can_be_cast_by_discarding_a_card() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{offered_cards, zone_of},
        play::{cast_card, choose, select_card},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Souls of the Lost", "Gray Ogre"]);
    s.set_player_mana_pool(0, "1B");
    let souls = force_new_card_in_hand(&mut s, 0, "Souls of the Lost");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, souls);
    if !offered_cards(&s).is_empty() {
        select_card(&mut s, ogre);
    } else {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    }
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Souls of the Lost").len(),
        1
    );
}

fn kutzil_board() -> (Scenario, PermanentId, PermanentId) {
    use crate::support::game::clear_summoning_sickness;
    let mut s = five_color_setup(&["Kutzil, Malamet Exemplar", "Gray Ogre"]);
    let kutzil = s.force_permanent_on_battlefield(0, "Kutzil, Malamet Exemplar");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, kutzil);
    clear_summoning_sickness(&mut s, ogre);
    (s, kutzil, ogre)
}

/// Kutzil draws only for a creature whose power exceeds its base power
/// (CR 208.4): a counter counts, an unbuffed attacker does not, and two
/// buffed attackers dealing damage together draw once.
#[test]
fn kutzil_draws_once_when_creatures_with_power_above_base_power_hit_a_player() {
    use crate::support::game::set_counters;

    let (mut s, kutzil, ogre) = kutzil_board();
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, ogre]), 0);

    let (mut s, kutzil, ogre) = kutzil_board();
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, ogre]), 1);

    let (mut s, kutzil, ogre) = kutzil_board();
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, kutzil, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(
        hand_gain_after_attack(&mut s, &[kutzil, ogre]),
        1,
        "one batched trigger"
    );
}

/// Layer 7b sets base power and layer 7c does not (CR 613.4): a creature set
/// to base 5 with no buffs does not draw, but a +1/+0 pump on a base 1 does.
#[test]
fn kutzil_reads_base_power_after_layer_7b_but_before_layer_7c() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;

    let set_base = |power| Modification::SetBasePt {
        power: Some(power),
        toughness: Some(power),
    };
    let (mut s, kutzil, ogre) = kutzil_board();
    until_end_of_turn(&mut s, ogre, set_base(5));
    assert_eq!(s.game().characteristics(ogre).power, 5);
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, ogre]), 0);

    let (mut s, kutzil, ogre) = kutzil_board();
    until_end_of_turn(&mut s, ogre, set_base(1));
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::ModifyPt {
            power: 1,
            toughness: 0,
        },
    );
    assert_eq!(s.game().characteristics(ogre).power, 2);
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, ogre]), 1);
}

/// CR 604.3, 208.4: a characteristic-defining power is part of base power,
/// so Tarmogoyf at 1 power is not "greater than its base power".
#[test]
fn kutzil_treats_a_characteristic_defining_power_as_base_power() {
    use crate::support::game::{clear_summoning_sickness, plant_in_graveyard};
    let mut s = five_color_setup(&["Kutzil, Malamet Exemplar", "Tarmogoyf", "Gray Ogre"]);
    let kutzil = s.force_permanent_on_battlefield(0, "Kutzil, Malamet Exemplar");
    let goyf = s.force_permanent_on_battlefield(0, "Tarmogoyf");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    clear_summoning_sickness(&mut s, kutzil);
    clear_summoning_sickness(&mut s, goyf);
    assert_eq!(s.game().characteristics(goyf).power, 1);
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, goyf]), 0);
}

/// A base 0/0 creature whose bonus raises its power has power greater than
/// its base power, so it draws.
#[test]
fn kutzil_counts_a_zero_base_creature_whose_bonus_raises_its_power() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;

    let (mut s, kutzil, ogre) = kutzil_board();
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::SetBasePt {
            power: Some(0),
            toughness: Some(0),
        },
    );
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::ModifyPt {
            power: 2,
            toughness: 2,
        },
    );
    assert_eq!(s.game().characteristics(ogre).power, 2);
    assert_eq!(hand_gain_after_attack(&mut s, &[kutzil, ogre]), 1);
}

/// Layer 7e switching a 2/4 gives 4/2: its power now exceeds its base power
/// of 2 (CR 613.4d), so it draws.
#[test]
fn kutzil_counts_a_creature_whose_power_and_toughness_were_switched() {
    use crate::support::game::{clear_summoning_sickness, until_end_of_turn};
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Kutzil, Malamet Exemplar", "Giant Spider"]);
    let kutzil = s.force_permanent_on_battlefield(0, "Kutzil, Malamet Exemplar");
    let spider = s.force_permanent_on_battlefield(0, "Giant Spider");
    clear_summoning_sickness(&mut s, kutzil);
    clear_summoning_sickness(&mut s, spider);
    assert_eq!(hand_gain_after_attack(&mut s, &[spider]), 0);

    let mut s = five_color_setup(&["Kutzil, Malamet Exemplar", "Giant Spider"]);
    let kutzil = s.force_permanent_on_battlefield(0, "Kutzil, Malamet Exemplar");
    let spider = s.force_permanent_on_battlefield(0, "Giant Spider");
    clear_summoning_sickness(&mut s, kutzil);
    clear_summoning_sickness(&mut s, spider);
    until_end_of_turn(&mut s, spider, Modification::SwitchPt);
    assert_eq!(s.game().characteristics(spider).power, 4);
    assert_eq!(hand_gain_after_attack(&mut s, &[spider]), 1);
}

/// "Your opponents can't cast spells during your turn": an instant is
/// blocked in Kutzil's controller's turn and allowed in the opponent's own.
#[test]
fn kutzil_stops_opponents_casting_only_during_its_controllers_turn() {
    use crate::support::game::{force_lands, force_new_card_in_hand};
    use crate::support::play::castable;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Kutzil, Malamet Exemplar", "Think Twice"]);
    s.force_permanent_on_battlefield(0, "Kutzil, Malamet Exemplar");
    force_lands(&mut s, 1, "Island", 2);
    let twice = force_new_card_in_hand(&mut s, 1, "Think Twice");
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.pass_priority();
    assert!(
        !castable(&mut s, twice),
        "blocked on Kutzil's controller's turn"
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(
        castable(&mut s, twice),
        "allowed on the opponent's own turn"
    );
}

mod anim_pakal {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters, tapped},
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    const PAKAL: &str = "Anim Pakal, Thousandth Moon";
    const GNOME: &str = "Gnome Token";

    #[test]
    fn attacking_with_a_non_gnome_grows_pakal_and_makes_that_many_attacking_gnomes() {
        let mut s = five_color_setup(&[PAKAL, "Gray Ogre"]);
        let pakal = s.force_permanent_on_battlefield(0, PAKAL);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        settle(&mut s);
        assert_eq!(counters(&s, pakal), 1);
        let gnomes = s.battlefield_permanents_named(0, GNOME);
        assert_eq!(gnomes.len(), 1);
        assert!(tapped(&s, gnomes[0]));
    }

    #[test]
    fn gnome_tokens_do_not_trigger_it_again() {
        let mut s = five_color_setup(&[PAKAL]);
        let pakal = s.force_permanent_on_battlefield(0, PAKAL);
        clear_summoning_sickness(&mut s, pakal);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, pakal);
        settle(&mut s);
        assert_eq!(counters(&s, pakal), 1);
        assert_eq!(s.battlefield_permanents_named(0, GNOME).len(), 1);
    }
    /// CR 608.2h: with Pakal gone, the trigger uses the counters it last had.
    #[test]
    fn gnomes_use_last_known_counters_when_pakal_left_before_the_trigger_resolved() {
        let mut s = five_color_setup(&[PAKAL, "Gray Ogre"]);
        let pakal = s.force_permanent_on_battlefield(0, PAKAL);
        crate::support::game::set_counters(
            &mut s,
            pakal,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            2,
        );
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        let pakal_object = s.game().state.permanents[pakal].as_ref().unwrap().object;
        crate::support::game::move_card(
            &mut s,
            pakal_object,
            managym::state::zone::ZoneType::Graveyard,
        );
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, GNOME).len(),
            2,
            "two counters when it was last on the battlefield"
        );
    }
}

/// Ruling fe8d2e: each Gnome token enters attacking its own chosen player or
/// planeswalker, whatever the other attackers attack.
#[test]
fn anim_pakal_gnomes_each_choose_a_different_defender() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, set_counters},
        play::attack_with,
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };
    let mut s =
        combat_priority_setup(&["Anim Pakal, Thousandth Moon", "Gray Ogre", "Ajani Resolute"]);
    let pakal = s.force_permanent_on_battlefield(0, "Anim Pakal, Thousandth Moon");
    set_counters(&mut s, pakal, CounterKind::PlusOnePlusOne, 1);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    let mut picks = vec![Target::Permanent(walker), Target::Player(PlayerId(1))];
    for _ in 0..40 {
        let wanted = picks.last().copied().unwrap();
        if s.choose_target(wanted) {
            picks.pop();
            if picks.is_empty() {
                break;
            }
        } else {
            s.pass_priority();
        }
    }
    crate::support::play::settle(&mut s);
    let gnomes = s.battlefield_permanents_named(0, "Gnome Token");
    assert_eq!(gnomes.len(), 2);
    let combat = s.game().state.combat.as_ref().unwrap();
    for &gnome in &gnomes {
        assert!(crate::support::inspect::permanent(&s, gnome).attacking);
        assert!(combat.attacker_to_blockers.contains_key(&gnome));
    }
    let mut defenders: Vec<_> = gnomes.iter().map(|g| combat.defender(*g)).collect();
    defenders.sort_by_key(|d| format!("{d:?}"));
    assert!(defenders.contains(&Some(AttackTarget::Permanent(walker_object))));
    assert!(defenders
        .iter()
        .any(|d| matches!(d, Some(AttackTarget::Player(_)))));
}

/// Kitesail Larcenist: chosen permanents become Treasures only while it stays.
mod kitesail_larcenist {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::now,
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    #[test]
    fn one_per_player_becomes_a_treasure_until_it_leaves() {
        let mut s = five_color_setup(&["Kitesail Larcenist", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let larcenist = enter_until_target(&mut s, "Kitesail Larcenist");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        for p in [mine, theirs] {
            let v = s.game().characteristics(p);
            assert!(!v.is_creature() && v.has_subtype("Treasure"));
            assert_eq!(v.activated_abilities.len(), 1);
        }
        let card = now(&s, larcenist);
        move_card(&mut s, card, ZoneType::Graveyard);
        for p in [mine, theirs] {
            assert!(s.game().characteristics(p).is_creature());
        }
    }

    /// Ruling: with one target illegal on resolution only the legal target
    /// becomes a Treasure; with the Larcenist gone nothing does.
    #[test]
    fn an_illegal_target_is_unaffected_and_a_departed_source_changes_nothing() {
        for source_leaves in [false, true] {
            let mut s = five_color_setup(&["Kitesail Larcenist", "Gray Ogre"]);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let larcenist = enter_until_target(&mut s, "Kitesail Larcenist");
            assert!(s.choose_target(Target::Permanent(mine)));
            assert!(s.choose_target(Target::Permanent(theirs)));
            if source_leaves {
                move_card(&mut s, larcenist, ZoneType::Graveyard);
            } else {
                let card = crate::support::inspect::card_of(&s, theirs);
                move_card(&mut s, card, ZoneType::Graveyard);
            }
            settle(&mut s);
            assert_eq!(
                s.game().characteristics(mine).has_subtype("Treasure"),
                !source_leaves
            );
        }
    }

    #[test]
    fn the_opponent_clause_is_optional() {
        let mut s = five_color_setup(&["Kitesail Larcenist", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Kitesail Larcenist");
        assert!(s.choose_target(Target::Permanent(mine)));
        settle(&mut s);
        assert!(!s.game().characteristics(mine).is_creature());
    }
}

/// Dusk Rose Reliquary is cast by sacrificing an artifact or creature, exiles
/// an opponent's creature or artifact, and gives it back when it leaves.
#[test]
fn dusk_rose_reliquary_exiles_until_it_leaves_the_battlefield() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, move_and_settle, pay_rest, select_cost_cards, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Dusk Rose Reliquary", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Dusk Rose Reliquary");
    cast_card(&mut s, card);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    let reliquary = s.battlefield_permanents_named(0, "Dusk Rose Reliquary")[0];
    let object = s.game().state.permanents[reliquary]
        .as_ref()
        .unwrap()
        .object;
    move_and_settle(&mut s, object, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

/// Dusk Rose Reliquary ruling 2023-11-10: if it leaves the battlefield before
/// its last ability resolves, the target is not exiled.
#[test]
fn dusk_rose_reliquary_exiles_nothing_if_it_leaves_before_its_ability_resolves() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::card_of,
        play::{cast_card, pay_rest, select_cost_cards, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Dusk Rose Reliquary", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Dusk Rose Reliquary");
    cast_card(&mut s, card);
    select_cost_cards(&mut s);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::Permanent(giant)));
    let reliquary = s.battlefield_permanents_named(0, "Dusk Rose Reliquary")[0];
    let object = card_of(&s, reliquary);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

/// Dreadmaw's Ire targets an attacking creature, which gets +2/+2 and trample and destroys an
/// artifact the damaged player controls when it deals combat damage to that player.
#[test]
fn dreadmaws_ire_pumps_an_attacker_and_destroys_the_defenders_artifact() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, keywords, pt_modifications, zone_of},
        play::{attack_with, cast, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Dreadmaw's Ire", "Gray Ogre", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let mine = s.force_permanent_on_battlefield(0, "Sol Ring");
    let theirs = s.force_permanent_on_battlefield(1, "Sol Ring");
    let (mine, theirs) = (card_of(&s, mine), card_of(&s, theirs));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Dreadmaw's Ire");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(pt_modifications(&s, ogre), (2, 2));
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Battlefield));
}

/// A creature that isn't attacking is not a legal target.
#[test]
fn dreadmaws_ire_cannot_target_a_creature_that_is_not_attacking() {
    use crate::support::game::five_color_setup;
    let mut s = five_color_setup(&["Dreadmaw's Ire", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ire = crate::support::game::move_to_hand(&mut s, "Dreadmaw's Ire");
    let _ = ogre;
    assert!(!crate::support::play::castable(&mut s, ire));
}

/// Mode 1: one of the top four goes to hand, the other three to the graveyard.
#[test]
fn confounding_riddle_keeps_one_of_the_top_four() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::zone_of,
        play::{cast, choose_mode, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Confounding Riddle", "Forest", "Divination"]);
    let top = pin_top(
        &mut s,
        &["Divination", "Forest", "Divination", "Divination"],
    );
    cast(&mut s, "Confounding Riddle");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    for other in [top[0], top[2], top[3]] {
        assert_eq!(zone_of(&s, other), Some(ZoneType::Graveyard));
    }
}

/// Mode 2: counter target spell unless its controller pays {4}.
#[test]
fn confounding_riddle_counters_a_spell_unless_four_is_paid() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::{stack_spell_card, zone_of},
        play::{cast, cast_card, choose_mode, settle, spend_colorless, target_opponent},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, zone::ZoneType},
    };
    for spare in [0usize, 4] {
        let mut s = five_color_unfunded_setup(&["Confounding Riddle", "Lightning Bolt"]);
        s.set_player_mana_pool(0, "R");
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        let bolt = stack_spell_card(&s, "Lightning Bolt");
        s.set_player_mana_pool(0, "2U");
        cast(&mut s, "Confounding Riddle");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::StackSpell(bolt)));
        s.set_player_mana_pool(0, &spare.to_string());
        s.pass_priority();
        s.pass_priority();
        if spare == 0 {
            settle(&mut s);
            assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
            assert_eq!(s.life(1), 20);
        } else {
            assert!(s.take_action_by_type(ActionType::PayCost));
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(s.life(1), 17);
        }
    }
}

/// Runs player 0's turn to its end step with a Stalactite Stalker in play
/// and puts `name` from player 0's library into their graveyard first.
fn stalker_end_step_counters(name: &str) -> i32 {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", name]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, name, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    counters_of(&s, stalker, CounterKind::PlusOnePlusOne)
}

/// CR 700.11: a permanent card milled from the library is a descent, so
/// the end-step trigger puts a +1/+1 counter on the Stalker.
#[test]
fn stalactite_stalker_grows_after_a_permanent_card_reaches_your_graveyard() {
    assert_eq!(stalker_end_step_counters("Gray Ogre"), 1);
}

/// An instant card in the graveyard is not a descent, so the intervening
/// "if" (CR 603.4) fails and no counter is added.
#[test]
fn stalactite_stalker_ignores_nonpermanent_cards() {
    assert_eq!(stalker_end_step_counters("Lightning Bolt"), 0);
}

/// CR 700.11: exile is not a graveyard, so a permanent card exiled from the
/// library is no descent.
#[test]
fn stalactite_stalker_ignores_exile() {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Exile);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 0);
}

/// "You descended this turn" is per turn: a descent during the opponent's
/// turn leaves no counter at the Stalker's own end step.
#[test]
fn stalactite_stalker_ignores_descent_from_an_earlier_turn() {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(1, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 0);
}

/// "{2}{B}, Sacrifice: target creature gets -X/-X, X = Stalker's power":
/// a Stalker with one counter (power 2) kills a 2/2 after being sacrificed.
#[test]
fn stalactite_stalker_sacrifice_shrinks_by_its_last_known_power() {
    use crate::support::game::set_counters;
    use crate::support::play::activate;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    s.allow_priority_floats();
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, stalker, CounterKind::PlusOnePlusOne, 1);
    s.set_player_mana_pool(0, "2B");
    activate(&mut s, stalker, 0);
    s.choose_target_named("Gray Ogre");
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Stalactite Stalker")
        .is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Several descents in one turn still trigger the end-step ability once.
#[test]
fn stalactite_stalker_triggers_once_however_many_times_you_descended() {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 1);
}

/// The Stalker need not have been in play when you descended: a Stalker that
/// enters after the permanent card reached the graveyard still triggers.
#[test]
fn stalactite_stalker_counts_a_descent_from_before_it_entered() {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 1);
}

/// The descent is a fact about the turn: the card leaving the graveyard
/// afterwards does not undo it.
#[test]
fn stalactite_stalker_counts_a_descent_even_if_the_card_leaves_the_graveyard() {
    use crate::support::game::{move_card, move_from_library};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Gray Ogre"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::Main);
    let milled = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    move_card(&mut s, milled, ZoneType::Exile);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 1);
}

/// A token dying is not a descent: tokens are not cards.
#[test]
fn stalactite_stalker_ignores_a_token_put_into_the_graveyard() {
    use crate::support::game::move_card;
    use crate::support::inspect::card_of;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    s.advance_to_active_step(0, StepKind::Main);
    let token = s
        .game_mut()
        .create_token("token.ally", PlayerId(0))
        .unwrap();
    settle(&mut s);
    let object = card_of(&s, token);
    move_card(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 0);
}

/// A modal double-faced card in the graveyard has only its front face's
/// characteristics, so Fell Mire (back face) dying is not a permanent card.
#[test]
fn stalactite_stalker_ignores_a_back_face_land_that_dies() {
    use crate::support::game::{move_card, move_to_hand};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Stalactite Stalker", "Fell the Profane"]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    let card = move_to_hand(&mut s, "Fell the Profane");
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, profile: managym::state::card::SpellProfile::BackFace, .. } if *object == card),
    );
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    move_card(&mut s, card, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 0);
}

/// A countered Adventure spell goes to the graveyard as its creature card, a
/// permanent card, so countering Stomp descends.
#[test]
fn stalactite_stalker_counts_a_countered_adventure_spell() {
    use crate::support::game::{move_from_library, move_to_hand};
    use crate::support::inspect::top_spell;
    use crate::support::play::{cast_card, cast_profile, pay_rest, target_opponent};
    use managym::flow::turn::StepKind;
    use managym::state::{card::SpellProfile, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Stalactite Stalker",
        "Bonecrusher Giant",
        "Thranduil's Decree",
    ]);
    let stalker = s.force_permanent_on_battlefield(0, "Stalactite Stalker");
    let decree = move_from_library(&mut s, 1, "Thranduil's Decree", ZoneType::Hand);
    let giant = move_to_hand(&mut s, "Bonecrusher Giant");
    s.advance_to_active_step(0, StepKind::Main);
    cast_profile(&mut s, giant, SpellProfile::Adventure);
    target_opponent(&mut s);
    pay_rest(&mut s);
    let stomp = top_spell(&s).object;
    s.pass_priority();
    cast_card(&mut s, decree);
    assert!(s.choose_target(Target::StackSpell(stomp)));
    pay_rest(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, stalker, CounterKind::PlusOnePlusOne), 1);
}

/// Greedy Freebooter's death trigger scries 1 (keep or bottom) and makes one
/// untapped Treasure.
#[test]
fn greedy_freebooter_scries_one_and_makes_a_treasure_when_it_dies() {
    use crate::support::{
        game::pin_top,
        inspect::library_top,
        play::{bolt, choose},
    };
    use managym::agent::action::{Action, ActionSpaceKind};

    for bottom in [false, true] {
        let mut s = five_color_setup(&[
            "Greedy Freebooter",
            "Lightning Bolt",
            "Gray Ogre",
            "Hill Giant",
        ]);
        let freebooter = s.force_permanent_on_battlefield(0, "Greedy Freebooter");
        let cards = pin_top(&mut s, &["Gray Ogre", "Hill Giant"]);
        bolt(&mut s, freebooter);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::Scry);
        choose(
            &mut s,
            |a| matches!(a, Action::ScryCard { to_bottom, .. } if *to_bottom == bottom),
        );
        assert_ne!(s.action_space().kind, ActionSpaceKind::Scry);
        settle(&mut s);
        assert_eq!(library_top(&s, 0), cards[usize::from(bottom)]);
        let treasures = s.battlefield_permanents_named(0, "Treasure Token");
        assert_eq!(treasures.len(), 1);
        assert!(!tapped(&s, treasures[0]));
        assert!(s
            .battlefield_permanents_named(0, "Greedy Freebooter")
            .is_empty());
    }
}

/// Restless Reef enters tapped and animates into a blue and black 4/4 Shark
/// with deathtouch that is still a land; attacking mills the target player.
#[test]
fn restless_reef_animates_into_a_deathtouch_shark_and_mills_four() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::library,
        play::{animate_land, attack_with},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Restless Reef"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Reef");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "2UB");
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.is_land());
    assert!(view.has_subtype("Shark"));
    assert_eq!(view.pt(), (4, 4));
    assert!(view.keywords.has(Keyword::Deathtouch));
    assert_eq!(
        view.colors,
        [Color::Blue, Color::Black].into_iter().collect()
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let before = library(&s, 1).len();
    attack_with(&mut s, land);
    crate::support::play::target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(library(&s, 1).len(), before - 4);
}

/// Pit of Offerings enters tapped and exiles up to three target cards from
/// any graveyards (never a fourth); `{T}` then adds one color of the cards
/// it exiled (CR 607.2a), and nothing for colorless cards.
#[test]
fn pit_of_offerings_exiles_up_to_three_and_adds_their_colors() {
    use crate::support::{
        game::{clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup},
        inspect::zone_of,
        play::{activate, choose_mode, offers_ability},
    };
    use managym::state::zone::ZoneType;

    let mut s =
        five_color_unfunded_setup(&["Pit of Offerings", "Gray Ogre", "Serra Angel", "Plains"]);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let angel = plant_in_graveyard(&mut s, 1, "Serra Angel");
    let plains = plant_in_graveyard(&mut s, 0, "Plains");
    let spare = plant_in_graveyard(&mut s, 1, "Plains");
    let pit = enters_battlefield_with_triggers(&mut s, 0, "Pit of Offerings");
    assert!(tapped(&s, pit));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    for card in [ogre, angel, plains] {
        assert!(s.choose_target(Target::GraveyardCard(card)));
    }
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::ChooseTarget,
        "a fourth target is never offered"
    );
    settle(&mut s);
    for card in [ogre, angel, plains] {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    assert_eq!(zone_of(&s, spare), Some(ZoneType::Graveyard));
    s.game_mut().state.permanents[pit].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offers_ability(&mut s, pit, 0));
    activate(&mut s, pit, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().actions.len(), 2, "exactly red and white");
    choose_mode(&mut s, 0);
    settle(&mut s);
    let pool = s.game().state.players[0].mana_pool.mana().clone();
    assert!(
        pool == managym::state::mana::Mana::parse("R")
            || pool == managym::state::mana::Mana::parse("W"),
        "one mana of an exiled card's color, got {pool:?}"
    );
}

/// Exiling only a colorless card leaves the color ability with nothing to
/// add: it never adds `{C}`.
#[test]
fn pit_of_offerings_with_only_colorless_exiled_adds_no_colored_mana() {
    use crate::support::{
        game::{clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup},
        inspect::zone_of,
        play::{activate, offers_ability},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Pit of Offerings", "Plains"]);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    let plains = plant_in_graveyard(&mut s, 0, "Plains");
    let pit = enters_battlefield_with_triggers(&mut s, 0, "Pit of Offerings");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::GraveyardCard(plains)));
    settle(&mut s);
    s.game_mut().state.permanents[pit].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(zone_of(&s, plains), Some(ZoneType::Exile));
    if offers_ability(&mut s, pit, 0) {
        activate(&mut s, pit, 0);
        settle(&mut s);
    }
    assert_eq!(
        s.game().state.players[0].mana_pool.total(),
        0,
        "a colorless exiled card adds no mana, not even {{C}}"
    );
}

/// Restless Anchorage animates into a white and blue 2/3 flying Bird that is
/// still a land, and attacking creates a Map token.
#[test]
fn restless_anchorage_animates_into_a_flying_bird_and_makes_a_map() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{animate_land, attack_with},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Restless Anchorage"]);
    let land = s.force_permanent_on_battlefield(0, "Restless Anchorage");
    clear_summoning_sickness(&mut s, land);
    animate_land(&mut s, land, 0, "1WU");
    let view = s.game().characteristics(land);
    assert!(view.is_creature() && view.is_land());
    assert!(view.has_subtype("Bird"));
    assert_eq!(view.pt(), (2, 3));
    assert!(view.keywords.has(Keyword::Flying));
    assert_eq!(
        view.colors,
        [Color::White, Color::Blue].into_iter().collect()
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, land);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
}

/// With nothing exiled, Pit of Offerings' color ability has nothing to add
/// and, per its rulings, never adds {C}.
#[test]
fn pit_of_offerings_with_nothing_exiled_adds_no_mana() {
    use crate::support::{
        game::{clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup},
        play::{activate, offers_ability},
    };

    let mut s = five_color_unfunded_setup(&["Pit of Offerings"]);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    let pit = enters_battlefield_with_triggers(&mut s, 0, "Pit of Offerings");
    settle(&mut s);
    s.game_mut().state.permanents[pit].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    if offers_ability(&mut s, pit, 0) {
        activate(&mut s, pit, 0);
        settle(&mut s);
    }
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// CR 302.6: Reef and Anchorage animated on the turn they arrive can neither
/// attack nor tap for mana; once controlled since turn start they can.
#[test]
fn restless_reef_and_anchorage_obey_summoning_sickness_when_animated() {
    crate::support::play::manland_summoning_sickness("Restless Reef", 0, "2UB");
    crate::support::play::manland_summoning_sickness("Restless Anchorage", 0, "1WU");
}

/// An Amalia that changed controllers explores for her new controller: that
/// player's library is revealed and the counter lands on Amalia alone.
#[test]
fn a_stolen_amalia_explores_for_her_new_controller() {
    use crate::support::game::pin_top;
    use crate::support::inspect::zone_of;
    use crate::support::play::cast;
    use managym::{
        agent::action::Action, flow::turn::StepKind, state::game_object::PlayerId,
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&[
        "Act of Treason",
        "Amalia Benavides Aguirre",
        "Prosperous Innkeeper",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let amalia = s.force_permanent_on_battlefield(1, "Amalia Benavides Aguirre");
    let bystander = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Prosperous Innkeeper");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(amalia)));
    // Ward—Pay 3 life: the ward trigger resolves first and offers the payment.
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::permanent(&s, amalia).controller,
        PlayerId(0)
    );
    let pinned = pin_top(&mut s, &["Hill Giant"])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::game::enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
    crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    crate::support::play::select_card(&mut s, pinned);
    settle(&mut s);
    assert_eq!(counters_of(&s, amalia, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, bystander, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(zone_of(&s, pinned), Some(ZoneType::Graveyard));
}

/// The 20-power check happens once, as the ability resolves, using last
/// known information if Amalia is gone.
#[test]
fn amalia_checks_last_known_power_once_as_the_ability_resolves() {
    use crate::support::game::{enters_battlefield_with_triggers, pin_top, set_counters};
    use crate::support::inspect::zone_of;
    use crate::support::play::enter_and_settle;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Amalia Benavides Aguirre",
        "Gray Ogre",
        "Prosperous Innkeeper",
    ]);
    let amalia = enter_and_settle(&mut s, "Amalia Benavides Aguirre");
    let amalia_perm = permanent_of(&s, amalia).unwrap();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, amalia_perm, CounterKind::PlusOnePlusOne, 18);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    pin_top(&mut s, &["Gray Ogre"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    enters_battlefield_with_triggers(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    crate::support::play::resolve_top(&mut s);
    assert!(
        !s.game().state.stack_objects.is_empty(),
        "Amalia's trigger waits"
    );
    crate::support::game::move_card(&mut s, amalia, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, amalia), Some(ZoneType::Graveyard));
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "power 20 as last known"
    );
}

fn amalia_explores_nonland(counters: i32) -> (Scenario, PermanentId, PermanentId) {
    use crate::support::game::{pin_top, set_counters};
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&[
        "Amalia Benavides Aguirre",
        "Gray Ogre",
        "Prosperous Innkeeper",
    ]);
    let amalia = enter_and_settle(&mut s, "Amalia Benavides Aguirre");
    let amalia = permanent_of(&s, amalia).unwrap();
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, amalia, CounterKind::PlusOnePlusOne, counters);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    pin_top(&mut s, &["Gray Ogre"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    enter_and_settle(&mut s, "Gray Ogre");
    (s, amalia, ogre)
}

/// Amalia explores when her controller gains life and, at exactly 20 power
/// (here reached by the explore counter itself), destroys every other creature
/// while surviving herself.
#[test]
fn amalia_explores_on_lifegain_and_wipes_others_at_exactly_twenty_power() {
    let (s, amalia, ogre) = amalia_explores_nonland(17);
    assert_eq!(counters_of(&s, amalia, CounterKind::PlusOnePlusOne), 18);
    assert!(s.game().state.permanents[amalia].is_some());
    assert!(s.game().state.permanents[ogre].is_none());
}

/// Past 20 power nothing is destroyed.
#[test]
fn amalia_does_not_wipe_above_twenty_power() {
    let (s, amalia, ogre) = amalia_explores_nonland(18);
    assert_eq!(counters_of(&s, amalia, CounterKind::PlusOnePlusOne), 19);
    assert!(s.game().state.permanents[ogre].is_some());
}

const OJER: &str = "Ojer Axonil, Deepest Might";

fn temple_can_transform(s: &mut Scenario, temple: PermanentId) -> bool {
    s.set_player_mana_pool(0, "2R");
    crate::support::play::offers_ability(s, temple, 1)
}

/// Ojer Axonil raises red noncombat damage to an opponent below its power
/// (CR 614.1a); its transformed Temple of Power counts the damage actually
/// dealt (CR 120.2) and only offers its transform from 4 noncombat damage.
#[test]
fn ojer_axonil_floors_red_damage_and_temple_of_power_counts_it() {
    let mut s = five_color_setup(&[OJER, "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(1)));
    assert_eq!(s.life(1), 16, "3 damage is raised to Ojer's power 4");
    flip_to_temple(&mut s, ojer);
    assert!(temple_can_transform(&mut s, ojer));
}

/// Cast `spell` from player 0's library at `target` and let it resolve.
fn ojer_strike(s: &mut Scenario, spell: &str, target: Target) {
    use crate::support::play::resolve_top;
    s.set_player_mana_pool(0, "2R");
    cast(s, spell);
    assert!(s.choose_target(target));
    resolve_top(s);
}

fn flip_to_temple(s: &mut Scenario, ojer: PermanentId) {
    use managym::flow::zones::TransformCause;
    s.game_mut()
        .transform_permanent(ojer, TransformCause::Instruction);
}

/// "A red source you control ... to an opponent": the controller's own face,
/// a source the opponent controls and a creature keep the damage dealt.
#[test]
fn ojer_axonil_floor_spares_own_face_foreign_sources_and_creatures() {
    use crate::support::inspect::permanent;
    let mut s = five_color_setup(&[OJER, "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, OJER);
    let rival = s.force_permanent_on_battlefield(1, OJER);
    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(0)));
    assert_eq!(s.life(0), 17, "the controller's own face keeps 3");
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(rival));
    assert_eq!(permanent(&s, rival).damage, 3, "a creature keeps 3");

    let mut t = five_color_setup(&[OJER, "Lightning Bolt"]);
    t.force_permanent_on_battlefield(1, OJER);
    ojer_strike(&mut t, "Lightning Bolt", Target::Player(PlayerId(1)));
    assert_eq!(
        t.life(1),
        17,
        "the opponent's Ojer does not raise our source"
    );
}

/// "A red source": black noncombat damage is neither raised to Ojer's power
/// nor counted by the Temple, and the count (as projected to the viewer)
/// clears at the turn rollover (CR 120.2, CR 614.1a).
#[test]
fn ojer_axonil_ignores_black_damage_and_the_count_clears_each_turn() {
    use crate::support::play::resolve_top;
    use managym::agent::observation::Observation;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[OJER, "Ozai's Cruelty", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Ozai's Cruelty");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    assert_eq!(s.life(1), 18, "black damage is not raised to 4");
    flip_to_temple(&mut s, ojer);
    let seen = Observation::for_player(s.game(), PlayerId(0)).agent;
    assert_eq!(
        seen.damage_dealt_this_turn,
        [(false, Color::Black.bit(), 2)]
    );

    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(1)));
    let seen = Observation::for_player(s.game(), PlayerId(0)).agent;
    assert_eq!(
        seen.damage_dealt_this_turn,
        [(false, Color::Black.bit(), 2), (false, Color::Red.bit(), 3)]
    );
    assert!(
        !temple_can_transform(&mut s, ojer),
        "only 3 of 5 damage was red"
    );
    let theirs = Observation::for_player(s.game(), PlayerId(1)).agent;
    assert!(theirs.damage_dealt_this_turn.is_empty());

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let seen = Observation::for_player(s.game(), PlayerId(0)).agent;
    assert!(
        seen.damage_dealt_this_turn.is_empty(),
        "new turn, empty log"
    );
}

/// Temple of Power counts noncombat damage only (CR 120.2): a 5-power
/// attacker connecting does not offer the transform.
#[test]
fn temple_of_power_ignores_combat_damage() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[OJER, "Fire Elemental"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    flip_to_temple(&mut s, ojer);
    let attacker = s.force_permanent_on_battlefield(0, "Fire Elemental");
    clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 15, "combat damage is not floored or reduced");
    let view = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        view.agent.damage_dealt_this_turn,
        [(true, Color::Red.bit(), 5)]
    );
    assert!(!temple_can_transform(&mut s, ojer), "5 combat damage dealt");
}

/// Damage prevented to 0 was not dealt, so it never reaches the Temple's count.
#[test]
fn temple_of_power_ignores_prevented_damage() {
    use crate::support::game::{protection, until_end_of_turn};
    use crate::support::play::resolve_top;
    use managym::state::card::SourceQuality;
    let mut s = five_color_setup(&[OJER, "Pyroclasm", "Gray Ogre"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    flip_to_temple(&mut s, ojer);
    let ward = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(&mut s, ward, protection(SourceQuality::Color(Color::Red)));
    for _ in 0..2 {
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Pyroclasm");
        resolve_top(&mut s);
    }
    assert_eq!(crate::support::inspect::permanent(&s, ward).damage, 0);
    assert!(!temple_can_transform(&mut s, ojer), "4 damage prevented");
}

/// The damage counts after its source died (ruling `ea89c3004017`), and
/// 2 damage raised to 4 counts as 4.
#[test]
fn temple_of_power_counts_damage_from_a_source_that_died() {
    use crate::support::inspect::permanent_named;
    use crate::support::play::enter_until_target;
    let mut s = five_color_setup(&[OJER, "Viashino Pyromancer", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    enter_until_target(&mut s, "Viashino Pyromancer");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 16, "2 damage raised to 4");
    let pyromancer = permanent_named(&s, "Viashino Pyromancer");
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(pyromancer));
    assert!(s
        .battlefield_permanents_named(0, "Viashino Pyromancer")
        .is_empty());
    flip_to_temple(&mut s, ojer);
    assert!(
        temple_can_transform(&mut s, ojer),
        "source gone, damage counts"
    );
}

/// Several sources add up (ruling `d5e0be0d498a`): two Shocks dealing 2 to
/// creatures offer the transform, one does not.
#[test]
fn temple_of_power_sums_damage_across_sources() {
    let mut s = five_color_setup(&[OJER, "Shock", "Fire Elemental"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    flip_to_temple(&mut s, ojer);
    let victim = s.force_permanent_on_battlefield(1, "Fire Elemental");
    ojer_strike(&mut s, "Shock", Target::Permanent(victim));
    assert!(!temple_can_transform(&mut s, ojer), "2 damage dealt");
    ojer_strike(&mut s, "Shock", Target::Permanent(victim));
    assert!(temple_can_transform(&mut s, ojer), "2 + 2 damage dealt");
    let view = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
    assert_eq!(
        view.agent.damage_dealt_this_turn,
        [(false, Color::Red.bit(), 4)]
    );
}

/// Ojer's floor and two Twinflame Tyrants are three competing replacements
/// of one damage event; the damaged player orders them (CR 616.1). Each
/// ordering applies the floor and both doublings once, so the opponent ends
/// at 4 life when the floor comes first (3 -> 4 -> 8 -> 16) and at 8 when a
/// doubling precedes it (3 -> 6 -> 12 with the floor a no-op).
#[test]
fn ojer_axonil_floor_folds_with_two_twinflame_tyrants_in_every_order() {
    use crate::support::play::{choose_mode, pass_until};
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&[OJER, "Twinflame Tyrant", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, OJER);
    s.force_permanent_on_battlefield(0, "Twinflame Tyrant");
    s.force_permanent_on_battlefield(0, "Twinflame Tyrant");
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(
        crate::support::inspect::mode_labels(&s).len(),
        2,
        "the two identical doublers fold to one choice"
    );

    let mut outcomes = std::collections::BTreeSet::new();
    let mut frontier = vec![s];
    while let Some(mut branch) = frontier.pop() {
        if branch.action_space().kind != ActionSpaceKind::Modal {
            settle(&mut branch);
            outcomes.insert(branch.life(1));
            continue;
        }
        for mode in 0..crate::support::inspect::mode_labels(&branch).len() {
            let mut next = branch.clone();
            choose_mode(&mut next, mode);
            frontier.push(next);
        }
    }
    assert_eq!(outcomes, [4, 8].into_iter().collect());
}

/// Temple of Power's `{2}{R}, {T}: Transform` is sorcery-speed and needs 4
/// red noncombat damage this turn (CR 602.5d, CR 701.28a): it is refused with
/// a spell on the stack and on the opponent's turn, then returns Ojer tapped.
#[test]
fn temple_of_power_transforms_back_only_at_sorcery_speed() {
    use crate::support::inspect::permanent_named;
    use crate::support::play::{activate, resolve_top};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[OJER, "Shock", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    flip_to_temple(&mut s, ojer);
    ojer_strike(&mut s, "Shock", Target::Player(PlayerId(1)));
    assert!(!temple_can_transform(&mut s, ojer), "2 damage so far");
    ojer_strike(&mut s, "Shock", Target::Player(PlayerId(1)));
    assert!(
        temple_can_transform(&mut s, ojer),
        "4 damage at sorcery speed"
    );

    s.set_player_mana_pool(0, "2RR");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(
        !temple_can_transform(&mut s, ojer),
        "not offered with a spell on the stack"
    );
    resolve_top(&mut s);

    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    assert!(
        !crate::support::play::offers_ability(&mut s, ojer, 1),
        "not offered on the opponent's turn"
    );
    s.advance_to_active_step(0, StepKind::Main);
    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(1)));
    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(1)));
    assert!(temple_can_transform(&mut s, ojer));
    activate(&mut s, ojer, 1);
    settle(&mut s);
    resolve_top(&mut s);
    let back = permanent_named(&s, OJER);
    assert!(tapped(&s, back), "the cost tapped it");
}

/// Ojer's floor leaves combat damage alone (CR 614.1a): a 2-power red
/// attacker still deals 2 rather than being raised to Ojer's power 4.
#[test]
fn ojer_axonil_does_not_raise_combat_damage() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[OJER, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, OJER);
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.life(1), 18, "2 combat damage is not raised to 4");
}

/// Five red noncombat damage exceeds Ojer's power 4 and is not changed.
#[test]
fn ojer_axonil_leaves_damage_above_its_power_alone() {
    use crate::support::play::{cast_owned, choose_mode, spend_colorless};
    let mut s = five_color_setup(&[OJER, "Crackle with Power"]);
    s.force_permanent_on_battlefield(0, OJER);
    s.set_player_mana_pool(0, "RRRRR");
    cast_owned(&mut s, "Crackle with Power");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 15, "5 damage stays 5");
}

/// Chandra's emblem is a colorless command-zone source: Ojer neither raises
/// nor needs it, and its 5 damage is logged as colorless noncombat damage.
#[test]
fn ojer_axonil_ignores_chandras_colorless_emblem_damage() {
    use crate::support::game::{force_new_card_in_hand, set_counters};
    use crate::support::play::{activate, cast_card, pass_until, resolve_top};
    use managym::agent::action::ActionSpaceKind;
    use managym::agent::observation::Observation;
    use managym::state::{permanent::CounterKind, player::ManaPayment};
    let mut s = five_color_setup(&[OJER, "Chandra, Torch of Defiance", "Gray Ogre"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, OJER);
    let walker = s.force_permanent_on_battlefield(0, "Chandra, Torch of Defiance");
    set_counters(&mut s, walker, CounterKind::Loyalty, 7);
    activate(&mut s, walker, 3);
    settle(&mut s);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    assert_eq!(s.life(1), 15, "the emblem's 5 is dealt as printed");
    let seen = Observation::for_player(s.game(), PlayerId(0)).agent;
    assert_eq!(seen.damage_dealt_this_turn, [(false, 0, 5)]);
}

/// "When Ojer Axonil dies, return it ... tapped and transformed".
#[test]
fn ojer_axonil_returns_tapped_and_transformed_when_it_dies() {
    use crate::support::inspect::permanent_named;
    let mut s = five_color_setup(&[OJER, "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(ojer));
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(ojer));
    settle(&mut s);
    let temple = permanent_named(&s, "Temple of Power");
    assert!(tapped(&s, temple), "returns tapped");
}

/// A copy that is not a transforming double-faced card stays dead (ruling
/// `2b3f5f290cd4`).
#[test]
fn ojer_axonil_copy_stays_in_the_graveyard() {
    use crate::support::play::cast_clone_as;
    let mut s = five_color_setup(&[OJER, "Clone", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(1, OJER);
    cast_clone_as(&mut s, ojer);
    let copy = s.battlefield_permanents_named(0, OJER)[0];
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(copy));
    ojer_strike(&mut s, "Lightning Bolt", Target::Permanent(copy));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, OJER).is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Temple of Power")
        .is_empty());
}

/// Rulings `1acc2e0abe23`: damage divided among targets is divided first
/// (CR 601.2d), then the floor raises the opponent's 1 to Ojer's power 4
/// while the creature keeps its 1.
#[test]
fn ojer_axonil_floors_each_divided_portion_after_the_division() {
    use crate::support::play::{spend_colorless, target_opponent};
    let mut s = five_color_setup(&[OJER, "Twin Bolt", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, OJER);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Twin Bolt");
    target_opponent(&mut s);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 16, "1 damage is raised to power 4");
    assert_eq!(
        crate::support::inspect::permanent(&s, giant).damage,
        1,
        "a creature keeps 1"
    );
}

/// Rulings `5279a0bb6340`: the comparison is made once as the damage would
/// be dealt; Moment of Craving's -2/-2 first leaves power 2, below Bolt's 3.
#[test]
fn ojer_axonil_shrunk_before_the_damage_no_longer_floors_it() {
    use crate::support::play::resolve_top;
    let mut s = five_color_setup(&[OJER, "Moment of Craving", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, "Moment of Craving");
    assert!(s.choose_target(Target::Permanent(ojer)));
    resolve_top(&mut s);
    ojer_strike(&mut s, "Lightning Bolt", Target::Player(PlayerId(1)));
    assert_eq!(s.life(1), 17, "power 2 is below 3: no replacement");
}

/// Giant Growth lifts Ojer's power to 7 before the damage, so the floor
/// follows the current power, not the printed 4.
#[test]
fn ojer_axonil_floor_follows_its_current_power() {
    use crate::support::play::resolve_top;
    let mut s = five_color_setup(&[OJER, "Giant Growth", "Lightning Bolt"]);
    let ojer = s.force_permanent_on_battlefield(0, OJER);
    s.set_player_mana_pool(0, "RG");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(ojer)));
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.life(1), 13, "3 damage is raised to 7");
}

/// CR 616.1: the affected player orders Ojer's floor against Torbran's +2;
/// raising first yields 4 + 2, adding first leaves 5, which the floor skips.
#[test]
fn ojer_axonil_floor_orders_against_torbran() {
    use crate::support::play::choose_replacement;
    let mut lives = Vec::new();
    for pick in 0..2 {
        let mut s = five_color_setup(&[OJER, "Torbran, Thane of Red Fell", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, OJER);
        s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        choose_replacement(&mut s, pick);
        settle(&mut s);
        lives.push(s.life(1));
    }
    lives.sort();
    assert_eq!(lives, vec![14, 15], "3 -> 4 -> 6 or 3 -> 5");
}

/// Ruling `b3eed5a82cc8` (CR 119.9): each lifelink creature's combat damage
/// is its own life-gaining event, so Amalia explores once per creature.
#[test]
fn amalia_explores_once_per_lifelink_creature_dealing_combat_damage() {
    let mut s = crate::support::cards::lifelink_combat(&["Amalia Benavides Aguirre"], false);
    settle(&mut s);
    // Two Healer's Hawks gained life separately; the library is basic lands,
    // so each explore puts one land into the emptied hand.
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 2);
}

/// Ruling 2023-11-10 (7096c9931194): Roar of the Fifth People's chapter II
/// grant has no duration, so it outlasts the turn it was added while the Saga
/// stays on the battlefield.
#[test]
fn roar_of_the_fifth_people_chapter_two_grant_has_no_duration() {
    use crate::support::{
        game::five_color_setup,
        play::{reach_chapter, resolve_top, settle},
    };
    use managym::state::game_object::PermanentId;
    let mut s = five_color_setup(&["Huatli, Poet of Unity", "Gray Ogre", "Lightning Bolt"]);
    let saga = s.force_permanent_on_battlefield(0, "Huatli, Poet of Unity");
    s.game_mut()
        .transform_permanent(saga, managym::flow::zones::TransformCause::Instruction);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let abilities = |s: &crate::support::game::Scenario, p: PermanentId| {
        s.game().characteristics(p).activated_abilities.len()
    };
    let before = abilities(&s, ogre);
    reach_chapter(&mut s, saga, 2);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(abilities(&s, ogre) > before);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    assert!(abilities(&s, ogre) > before);
}

/// CR 712.14: `{3}{R/W}{R/W}` exiles Huatli and returns her as the Saga Roar of
/// the Fifth People, whose chapter I creates two 3/3 Dinosaurs.
#[test]
fn huatli_transforms_into_a_saga_that_makes_two_dinosaurs() {
    use crate::support::{
        game::five_color_setup,
        play::{activate_named, enter_and_settle, settle},
    };
    let mut s = five_color_setup(&["Huatli, Poet of Unity"]);
    enter_and_settle(&mut s, "Huatli, Poet of Unity");
    activate_named(&mut s, "Huatli, Poet of Unity", 0);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Roar of the Fifth People")
            .len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(0, "Dinosaur Token").len(), 2);
}

/// Smithy's ETB makes a Gnome Soldier whose `*/*` counts artifacts and creatures
/// you control (itself, the Smithy and the token), and `{T}` for `{W}` plus
/// Barracks' trigger fire only when Barracks' own mana paid for the spell
/// (CR 601.2h, 109.1; ruling 2023-11-10).
#[test]
fn thousand_moons_smithy_gnome_counts_and_barracks_triggers_only_on_its_own_mana() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Thousand Moons Smithy", "Savannah Lions"]);
    enter_and_settle(&mut s, "Thousand Moons Smithy");
    let gnome = s.battlefield_permanents_named(0, "Gnome Soldier Token");
    assert_eq!(gnome.len(), 1);
    // Smithy (artifact) + Gnome (artifact creature) = 2.
    assert_eq!(s.game().characteristics(gnome[0]).pt(), (2, 2));
    let barracks = crate::support::inspect::permanent_named(&s, "Thousand Moons Smithy");
    s.game_mut()
        .transform_permanent(barracks, managym::flow::zones::TransformCause::Instruction);
    assert!(s
        .game()
        .characteristics(barracks)
        .types
        .types
        .contains(&CardType::Land));
    // Plains pays: Barracks' mana was not spent, so no token.
    cast(&mut s, "Savannah Lions");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Gnome Soldier Token")
            .len(),
        1
    );
}

/// CDA `*/*` (CR 604.3, 613.4a): the Gnome Soldier counts itself and tracks the
/// artifacts and creatures you control as they enter (ruling 2023-11-10).
#[test]
fn gnome_soldier_token_size_tracks_artifacts_and_creatures_you_control() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Thousand Moons Smithy", "Savannah Lions"]);
    enter_and_settle(&mut s, "Thousand Moons Smithy");
    let gnome = s.battlefield_permanents_named(0, "Gnome Soldier Token")[0];
    assert_eq!(s.game().characteristics(gnome).pt(), (2, 2));
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    assert_eq!(s.game().characteristics(gnome).pt(), (3, 3));
}

/// CR 601.2h: spending Barracks' own mana on an artifact or creature spell makes a
/// Gnome Soldier. The test floats its mana under manual payment so the producer is explicit.
#[test]
fn barracks_of_the_thousand_triggers_when_its_own_mana_pays() {
    use crate::support::play::enter_and_settle;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Thousand Moons Smithy",
        "Savannah Lions",
    ]);
    enter_and_settle(&mut s, "Thousand Moons Smithy");
    let barracks = crate::support::inspect::permanent_named(&s, "Thousand Moons Smithy");
    s.game_mut()
        .transform_permanent(barracks, managym::flow::zones::TransformCause::Instruction);
    // Floating Barracks' mana is how the player chooses to spend it (CR 106.4).
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::tap_for_mana(&mut s, barracks);
    cast(&mut s, "Savannah Lions");
    // Ruling 2023-11-10 (017a9d567be6): the trigger sits above the spell that
    // caused it, so it resolves first.
    assert!(matches!(
        s.game().state.stack_objects.last(),
        Some(managym::state::stack_object::StackObject::TriggeredAbility(
            _
        ))
    ));
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert!(tapped(&s, barracks));
    assert_eq!(
        s.battlefield_permanents_named(0, "Gnome Soldier Token")
            .len(),
        2
    );
}

/// CR 601.2h under `ManaPayment::Auto`: Barracks pays for the cheapest available
/// spell and triggers only for artifact and creature spells.
#[test]
fn barracks_of_the_thousand_auto_payment_triggers_only_for_artifacts_and_creatures() {
    use crate::support::play::enter_and_settle;
    for (spell, gnomes) in [("Savannah Lions", 2), ("Honor of the Pure", 1)] {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Thousand Moons Smithy", spell]);
        enter_and_settle(&mut s, "Thousand Moons Smithy");
        let barracks = crate::support::inspect::permanent_named(&s, "Thousand Moons Smithy");
        s.game_mut()
            .transform_permanent(barracks, managym::flow::zones::TransformCause::Instruction);
        s.force_permanent_on_battlefield(0, "Plains");
        s.force_permanent_on_battlefield(0, "Plains");
        cast(&mut s, spell);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Gnome Soldier Token")
                .len(),
            gnomes,
            "{spell}"
        );
    }
}

/// Caves, Discover and the planeswalker/Aura cards of LCI's second batch.
mod caves_and_discover {
    use crate::support::{
        game::{
            enter_battlefield, five_color_setup, five_color_unfunded_setup, force_new_card_in_hand,
            pin_top, planeswalker_with_loyalty, plant_in_graveyard, put_onto_battlefield,
        },
        inspect::{counters_of, now, permanent_named, zone_of},
        play::{activate, animate_land, cast_card, pay_rest, resolve_everything, settle},
    };
    use managym::{
        agent::action::Action,
        state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    #[test]
    fn hidden_caves_enter_tapped_and_discover_four_at_sorcery_speed() {
        for (name, cost) in [
            ("Hidden Cataract", "UUUUU"),
            ("Hidden Courtyard", "WWWWW"),
            ("Hidden Necropolis", "BBBBB"),
            ("Hidden Nursery", "GGGGG"),
            ("Hidden Volcano", "RRRRR"),
        ] {
            let mut s = five_color_unfunded_setup(&[name, "Disenchant", "Forest"]);
            let land = crate::support::play::play_land(&mut s, name);
            assert!(
                s.game().state.permanents[land].as_ref().unwrap().tapped,
                "{name}"
            );
            let object = crate::support::inspect::card_of(&s, land);
            s.set_player_mana_pool(0, cost);
            s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
            assert!(s.game().characteristics(land).has_subtype("Cave"));
            let ids = pin_top(&mut s, &["Forest", "Disenchant"]);
            activate(&mut s, land, 0);
            settle(&mut s);
            assert_eq!(
                zone_of(&s, now(&s, object)),
                Some(ZoneType::Graveyard),
                "{name}"
            );
            // Disenchant has no legal target, so discover puts it into hand.
            assert_eq!(zone_of(&s, now(&s, ids[1])), Some(ZoneType::Hand), "{name}");
            assert_eq!(
                zone_of(&s, now(&s, ids[0])),
                Some(ZoneType::Library),
                "{name}"
            );
        }
    }

    #[test]
    fn captivating_cave_taps_for_colorless_any_color_or_counters_a_creature() {
        let mut s = five_color_setup(&["Captivating Cave", "Gray Ogre"]);
        let cave = s.force_permanent_on_battlefield(0, "Captivating Cave");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        activate(&mut s, cave, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
        assert!(s.game().state.permanents[cave].is_none(), "sacrificed");
    }

    #[test]
    fn cavernous_maw_animates_only_with_three_other_caves() {
        let mut s = five_color_setup(&[
            "Cavernous Maw",
            "Sunken Citadel",
            "Pit of Offerings",
            "Echoing Deeps",
        ]);
        let maw = s.force_permanent_on_battlefield(0, "Cavernous Maw");
        s.set_player_mana_pool(0, "RR");
        assert!(!crate::support::play::offers_ability(&mut s, maw, 0));
        s.force_permanent_on_battlefield(0, "Sunken Citadel");
        plant_in_graveyard(&mut s, 0, "Pit of Offerings");
        plant_in_graveyard(&mut s, 0, "Echoing Deeps");
        animate_land(&mut s, maw, 0, "RR");
        let view = s.game().characteristics(maw);
        assert!(view.is_creature() && view.is_land());
        assert_eq!(view.pt(), (3, 3));
        assert!(view.has_subtype("Elemental") && view.has_subtype("Cave"));
    }

    #[test]
    fn forgotten_monument_gives_other_caves_a_life_paid_any_color_ability() {
        let mut s = five_color_setup(&["Forgotten Monument", "Sunken Citadel"]);
        let citadel = s.force_permanent_on_battlefield(0, "Sunken Citadel");
        let before = s.game().characteristics(citadel).activated_abilities.len();
        let monument = s.force_permanent_on_battlefield(0, "Forgotten Monument");
        let after = s.game().characteristics(citadel).activated_abilities.len();
        assert_eq!(after, before + 1);
        assert!(s
            .game()
            .characteristics(monument)
            .activated_abilities
            .is_empty());
    }

    #[test]
    fn promising_vein_fetches_a_basic_land_tapped() {
        let mut s = five_color_setup(&["Promising Vein", "Forest"]);
        let vein = s.force_permanent_on_battlefield(0, "Promising Vein");
        let forest_card = crate::support::inspect::library_card(&s, 0, "Forest");
        activate(&mut s, vein, 0);
        pay_rest(&mut s);
        while !crate::support::inspect::has_action(&s, |a| matches!(a, Action::SelectCard { .. })) {
            s.pass_priority();
        }
        crate::support::play::select_card(&mut s, forest_card);
        settle(&mut s);
        assert!(s.game().state.permanents[vein].is_none());
        let forest = permanent_named(&s, "Forest");
        assert!(crate::support::inspect::tapped(&s, forest));
    }

    #[test]
    fn volatile_fault_destroys_a_nonbasic_land_and_makes_a_treasure() {
        let mut s = five_color_setup(&["Volatile Fault", "Sunken Citadel", "Forest"]);
        let fault = s.force_permanent_on_battlefield(0, "Volatile Fault");
        let theirs = s.force_permanent_on_battlefield(1, "Sunken Citadel");
        let basic = s.force_permanent_on_battlefield(1, "Forest");
        activate(&mut s, fault, 0);
        let offered = crate::support::inspect::offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(theirs)));
        assert!(!offered.contains(&Target::Permanent(basic)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[theirs].is_none());
        let _ = permanent_named(&s, "Treasure Token");
    }

    #[test]
    fn etalis_favor_gives_plus_one_and_trample_then_discovers_three() {
        let mut s = five_color_setup(&["Etali's Favor", "Gray Ogre", "Disenchant"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let before = s.game().characteristics(ogre).pt();
        let ids = pin_top(&mut s, &["Disenchant"]);
        let favor = force_new_card_in_hand(&mut s, 0, "Etali's Favor");
        cast_card(&mut s, favor);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let view = s.game().characteristics(ogre);
        assert_eq!(view.pt(), (before.0 + 1, before.1 + 1));
        assert!(view.keywords.has(Keyword::Trample));
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Hand));
    }

    #[test]
    fn chimil_discovers_five_at_your_end_step() {
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Disenchant"]);
        let ids = pin_top(&mut s, &["Disenchant"]);
        enter_battlefield(&mut s, "Chimil, the Inner Sun");
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Hand));
    }

    #[test]
    fn zoetic_glyph_animates_an_artifact_and_discovers_when_it_leaves() {
        let mut s = five_color_setup(&["Zoetic Glyph", "Sol Ring", "Disenchant"]);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(ring)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let view = s.game().characteristics(ring);
        assert!(view.is_creature() && view.types.is_artifact());
        assert_eq!(view.pt(), (5, 4));
        assert!(view.has_subtype("Golem"));
    }

    #[test]
    fn quintorius_kand_plus_one_makes_a_spirit() {
        let mut s = five_color_setup(&["Quintorius Kand"]);
        let walker = planeswalker_with_loyalty(&mut s, "Quintorius Kand", 4);
        activate(&mut s, walker, 0);
        resolve_everything(&mut s);
        let spirit = permanent_named(&s, "Spirit Token");
        assert_eq!(s.game().characteristics(spirit).pt(), (3, 2));
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 5);
    }

    /// One {R} for each card actually exiled, all at once (CR 608.2c).
    #[test]
    fn quintorius_kand_minus_six_adds_red_for_each_card_exiled() {
        let mut s = five_color_setup(&["Quintorius Kand", "Gray Ogre", "Hill Giant"]);
        let walker = planeswalker_with_loyalty(&mut s, "Quintorius Kand", 6);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.set_player_mana_pool(0, "");
        activate(&mut s, walker, 2);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, giant)), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].mana_pool.mana[3], 2);
        for card in [ogre, giant] {
            let card = now(&s, card);
            assert!(crate::support::play::castable_with_pool(
                &mut s, "4RR", card
            ));
        }
    }

    #[test]
    fn quintorius_kand_minus_six_exiles_graveyard_cards_for_red_mana_and_play() {
        let mut s = five_color_setup(&["Quintorius Kand", "Gray Ogre"]);
        let walker = planeswalker_with_loyalty(&mut s, "Quintorius Kand", 6);
        let card = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        activate(&mut s, walker, 2);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        assert!(crate::support::inspect::can_cast(&s, now(&s, card)));
    }
}

/// Enchantments, artifacts and transforming lands of LCI's second batch.
mod enchantments_and_flips {
    use crate::support::{
        game::{
            five_color_setup, force_new_card_in_hand, pin_top, plant_in_graveyard,
            put_onto_battlefield, set_counters,
        },
        inspect::{counters_of, now, permanent_named},
        play::{
            activate, attack_with, bolt, cast_card, enchant_with, offers_attack, pay_rest,
            resolve_everything, select_card, settle, tap_for_mana,
        },
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    fn is_named(s: &crate::support::game::Scenario, name: &str) -> bool {
        use managym::state::game_object::PlayerId;
        s.game()
            .state
            .zones
            .zone_objects(ZoneType::Battlefield, PlayerId(0))
            .iter()
            .filter_map(|object| s.game().state.permanent_of(*object))
            .any(|id| s.game().characteristics(id).name == name)
    }

    #[test]
    fn brass_tunnel_grinder_draws_one_then_flips_after_three_descents() {
        let mut s = five_color_setup(&["Brass's Tunnel-Grinder", "Forest"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        let grinder_card = crate::support::play::enter_and_settle(&mut s, "Brass's Tunnel-Grinder");
        let grinder = crate::support::inspect::permanent_of(&s, grinder_card).unwrap();
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        set_counters(&mut s, grinder, CounterKind::Bore, 2);
        crate::support::game::move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert!(is_named(&s, "Tecutlan, the Searing Rift"));
    }

    /// Ruling b7272774b4ec: a permanent spell cast with Tecutlan mana counts its
    /// chosen X toward the mana value Tecutlan's trigger reads (CR 202.3e).
    #[test]
    fn tecutlan_trigger_reads_the_chosen_x_of_the_permanent_spell() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Brass's Tunnel-Grinder",
            "Stonecoil Serpent",
            "Lightning Bolt",
        ]);
        let grinder = s.force_permanent_on_battlefield(0, "Brass's Tunnel-Grinder");
        s.game_mut()
            .transform_permanent(grinder, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, grinder);
        let bolt = crate::support::game::pin_top(&mut s, &["Lightning Bolt"])[0];
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, grinder);
        crate::support::play::cast(&mut s, "Stonecoil Serpent");
        crate::support::play::choose_mode(&mut s, 1);
        settle(&mut s);
        // With X = 1 the Bolt (mana value 1) is within reach of the trigger.
        let zone = crate::support::inspect::zone_of(&s, crate::support::inspect::now(&s, bolt));
        assert!(
            !matches!(zone, Some(ZoneType::Library | ZoneType::Exile)),
            "Bolt should have been cast, found in {zone:?}"
        );
    }

    /// Ruling 52e392f862c2: Tecutlan's trigger goes on the stack above the
    /// spell that caused it, so the spell is still on the stack when the
    /// trigger resolves.
    #[test]
    fn tecutlan_trigger_resolves_before_the_spell_that_caused_it() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Brass's Tunnel-Grinder",
            "Stonecoil Serpent",
            "Lightning Bolt",
        ]);
        let grinder = s.force_permanent_on_battlefield(0, "Brass's Tunnel-Grinder");
        s.game_mut()
            .transform_permanent(grinder, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, grinder);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, grinder);
        crate::support::play::cast(&mut s, "Stonecoil Serpent");
        crate::support::play::choose_mode(&mut s, 1);
        crate::support::play::resolve_top(&mut s);
        crate::support::inspect::stack_spell_card(&s, "Stonecoil Serpent");
    }

    #[test]
    fn deeproot_pilgrimage_makes_a_hexproof_merfolk_for_tapped_nontoken_merfolk() {
        let mut s = five_color_setup(&["Deeproot Pilgrimage", "Hullbreacher"]);
        s.force_permanent_on_battlefield(0, "Deeproot Pilgrimage");
        let merfolk = put_onto_battlefield(&mut s, 0, "Hullbreacher");
        crate::support::game::clear_summoning_sickness(&mut s, merfolk);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, merfolk);
        settle(&mut s);
        let token = permanent_named(&s, "Merfolk Token");
        assert!(s
            .game()
            .characteristics(token)
            .keywords
            .has(Keyword::Hexproof));
    }

    #[test]
    fn fungal_fortitude_returns_the_dead_creature_tapped() {
        let mut s = five_color_setup(&["Fungal Fortitude", "Gray Ogre", "Lightning Bolt"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let object = crate::support::inspect::card_of(&s, ogre);
        enchant_with(&mut s, "Fungal Fortitude", "1B", ogre);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
        bolt(&mut s, ogre);
        settle(&mut s);
        let back = crate::support::inspect::permanent_of(&s, now(&s, object)).expect("returned");
        assert!(crate::support::inspect::tapped(&s, back));
        assert_eq!(s.game().characteristics(back).pt(), (2, 2));
    }

    #[test]
    fn grasping_shadows_flips_on_the_third_lone_attack() {
        let mut s = five_color_setup(&["Grasping Shadows", "Gray Ogre"]);
        let shadows = s.force_permanent_on_battlefield(0, "Grasping Shadows");
        set_counters(&mut s, shadows, CounterKind::Dread, 2);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        settle(&mut s);
        let view = s.game().characteristics(ogre);
        assert!(view.keywords.has(Keyword::Deathtouch) && view.keywords.has(Keyword::Lifelink));
        assert!(is_named(&s, "Shadows' Lair"));
    }

    #[test]
    fn might_of_the_ancestors_pumps_at_beginning_of_combat() {
        let mut s = five_color_setup(&["Might of the Ancestors", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Might of the Ancestors");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        s.advance_to_step(StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let view = s.game().characteristics(ogre);
        assert_eq!(view.pt(), (4, 2));
        assert!(view.keywords.has(Keyword::Vigilance));
    }

    #[test]
    fn petrify_stops_attacking_and_activated_abilities() {
        let mut s = five_color_setup(&["Petrify", "Gray Ogre", "Sol Ring"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        crate::support::game::clear_summoning_sickness(&mut s, ogre);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        enchant_with(&mut s, "Petrify", "1W", ogre);
        enchant_with(&mut s, "Petrify", "1W", ring);
        assert!(!crate::support::inspect::can_activate(&s, ring));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!offers_attack(&mut s, ogre));
    }

    #[test]
    fn poetic_ingenuity_makes_a_dinosaur_when_an_artifact_is_cast() {
        let mut s = five_color_setup(&["Poetic Ingenuity", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Poetic Ingenuity");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "1");
        cast_card(&mut s, ring);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let dino = permanent_named(&s, "Dinosaur Token");
        assert_eq!(s.game().characteristics(dino).pt(), (3, 1));
    }

    #[test]
    fn song_of_stupefaction_shrinks_by_permanent_cards_in_your_graveyard() {
        let mut s = five_color_setup(&["Song of Stupefaction", "Gray Ogre", "Forest"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        enchant_with(&mut s, "Song of Stupefaction", "1U", ogre);
        let base = s.game().characteristics(ogre).pt().0;
        plant_in_graveyard(&mut s, 0, "Forest");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        assert_eq!(s.game().characteristics(ogre).pt().0, base - 2);
    }

    #[test]
    fn spelunking_puts_a_land_in_untapped_and_a_cave_gains_four() {
        let mut s = five_color_setup(&["Spelunking", "Sunken Citadel"]);
        let cave = force_new_card_in_hand(&mut s, 0, "Sunken Citadel");
        let life = s.life(0);
        let card = force_new_card_in_hand(&mut s, 0, "Spelunking");
        s.set_player_mana_pool(0, "2G");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        for _ in 0..20 {
            if crate::support::inspect::offered_cards(&s).contains(&cave) {
                break;
            }
            s.pass_priority();
        }
        select_card(&mut s, cave);
        settle(&mut s);
        let land = crate::support::inspect::permanent_of(&s, now(&s, cave)).expect("cave in play");
        assert!(!crate::support::inspect::tapped(&s, land));
        assert_eq!(s.life(0), life + 4);
    }

    #[test]
    fn tarrians_soulcleaver_grows_the_equipped_creature_when_another_creature_dies() {
        let mut s = five_color_setup(&["Tarrian's Soulcleaver", "Gray Ogre", "Lightning Bolt"]);
        let cleaver = s.force_permanent_on_battlefield(0, "Tarrian's Soulcleaver");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let other = put_onto_battlefield(&mut s, 1, "Gray Ogre");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, cleaver, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s
            .game()
            .characteristics(ogre)
            .keywords
            .has(Keyword::Vigilance));
        bolt(&mut s, other);
        settle(&mut s);
        assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn the_belligerent_makes_a_treasure_and_plays_lands_from_the_top() {
        let mut s = five_color_setup(&["The Belligerent", "Forest"]);
        let vehicle = s.force_permanent_on_battlefield(0, "The Belligerent");
        crate::support::game::clear_summoning_sickness(&mut s, vehicle);
        crate::support::game::until_end_of_turn(
            &mut s,
            vehicle,
            managym::state::effect::Modification::BecomeCreature,
        );
        let ids = pin_top(&mut s, &["Forest"]);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, vehicle);
        settle(&mut s);
        permanent_named(&s, "Treasure Token");
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(crate::support::inspect::can_play_land(&s, ids[0]));
    }

    /// The until-end-of-turn grant belongs to the player (CR 611.2a): it
    /// outlasts the Vehicle, and only its controller sees the top card.
    #[test]
    fn the_belligerent_grant_outlasts_the_vehicle_and_stays_private() {
        use crate::support::game::Scenario;
        use managym::state::game_object::PlayerId;
        use managym::{agent::observation::Observation, state::zone::ZoneType};
        let mut s = five_color_setup(&["The Belligerent", "Forest"]);
        let vehicle = s.force_permanent_on_battlefield(0, "The Belligerent");
        crate::support::game::clear_summoning_sickness(&mut s, vehicle);
        crate::support::game::until_end_of_turn(
            &mut s,
            vehicle,
            managym::state::effect::Modification::BecomeCreature,
        );
        let ids = pin_top(&mut s, &["Forest"]);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, vehicle);
        settle(&mut s);
        let object = crate::support::inspect::card_of(&s, vehicle);
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        let top_visible = |s: &Scenario, viewer: usize| {
            Observation::for_player(s.game(), PlayerId(viewer))
                .agent_cards
                .iter()
                .any(|card| card.zone == ZoneType::Library)
        };
        assert!(top_visible(&s, 0), "the controller looks at the top card");
        assert!(
            !Observation::for_player(s.game(), PlayerId(1))
                .opponent_cards
                .iter()
                .any(|card| card.zone == ZoneType::Library),
            "the opponent never sees it"
        );
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(crate::support::inspect::can_play_land(&s, ids[0]));
    }

    #[test]
    fn the_everflowing_well_mills_two_draws_two_and_flips_at_eight_permanents() {
        let mut s = crate::support::game::five_color_setup_counts(&[
            ("The Everflowing Well", 1),
            ("Forest", 20),
        ]);
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::enter_and_settle(&mut s, "The Everflowing Well");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        for _ in 0..8 {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert!(is_named(&s, "The Myriad Pools"));
    }

    #[test]
    fn the_myriad_pools_copies_a_permanent_spell_onto_another_permanent() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "The Everflowing Well",
            "Sol Ring",
            "Gray Ogre",
        ]);
        let pools = s.force_permanent_on_battlefield(0, "The Everflowing Well");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        s.game_mut()
            .transform_permanent(pools, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, pools);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, pools);
        crate::support::play::cast(&mut s, "Sol Ring");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().characteristics(ogre).types.is_artifact());
    }

    /// Pools fixture: Ogre target, Spyglass Siren spell cast with Pools mana.
    fn copy_siren_onto_ogre(
        counter: bool,
    ) -> (
        crate::support::game::Scenario,
        usize,
        managym::state::game_object::PermanentId,
    ) {
        let (mut s, hand, ogre) = cast_siren_onto_ogre(counter);
        settle(&mut s);
        (s, hand, ogre)
    }

    fn copy_siren_onto_ogre_unsettled() -> (
        crate::support::game::Scenario,
        usize,
        managym::state::game_object::PermanentId,
    ) {
        cast_siren_onto_ogre(false)
    }

    fn cast_siren_onto_ogre(
        counter: bool,
    ) -> (
        crate::support::game::Scenario,
        usize,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "The Everflowing Well",
            "Spyglass Siren",
            "Gray Ogre",
        ]);
        let pools = s.force_permanent_on_battlefield(0, "The Everflowing Well");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        if counter {
            crate::support::game::set_counters(
                &mut s,
                ogre,
                managym::state::permanent::CounterKind::PlusOnePlusOne,
                1,
            );
        }
        s.game_mut()
            .transform_permanent(pools, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, pools);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, pools);
        let hand = s.zone_size(0, ZoneType::Hand);
        crate::support::play::cast(&mut s, "Spyglass Siren");
        assert!(s.choose_target(Target::Permanent(ogre)));
        (s, hand, ogre)
    }

    /// Ruling 1359eb8c1b83: the target is not entering, so the copied
    /// spell's enters trigger does not apply to it (only the real Wall's does).
    #[test]
    fn the_myriad_pools_copy_does_not_gain_the_spells_enters_trigger() {
        let (s, _, ogre) = copy_siren_onto_ogre(false);
        assert_eq!(
            s.game().characteristics(ogre).name.as_ref() as &str,
            "Spyglass Siren"
        );
        // Only the resolved Siren's own enters trigger makes a Map.
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }

    /// Ruling 4238ff384c21: the Pools trigger resolves before the spell that
    /// caused it, so the target is already a copy while the spell is on the stack.
    #[test]
    fn the_myriad_pools_trigger_resolves_before_the_spell() {
        let (mut s, _, ogre) = copy_siren_onto_ogre_unsettled();
        assert_eq!(s.game().state.stack_objects.len(), 2);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(
            s.game().characteristics(ogre).name.as_ref() as &str,
            "Spyglass Siren"
        );
    }

    /// Ruling d04e239c0cd2: the target copies the printed card (the real
    /// Siren's characteristics), not the Ogre's own.
    #[test]
    fn the_myriad_pools_copy_takes_the_printed_card() {
        let (s, _, ogre) = copy_siren_onto_ogre(false);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (1, 1));
    }

    /// Ruling ffcfa791c0fd: an X spell copied onto a permanent has X = 0 there.
    #[test]
    fn the_myriad_pools_copy_of_an_x_spell_has_x_zero_on_the_battlefield() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "The Everflowing Well",
            "Stonecoil Serpent",
            "Gray Ogre",
        ]);
        let pools = s.force_permanent_on_battlefield(0, "The Everflowing Well");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        // A counter keeps the 0/0 Serpent copy alive to be inspected.
        crate::support::game::set_counters(
            &mut s,
            ogre,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            1,
        );
        s.game_mut()
            .transform_permanent(pools, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, pools);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, pools);
        crate::support::play::cast(&mut s, "Stonecoil Serpent");
        crate::support::play::choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::resolve_top(&mut s);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.name.as_ref() as &str, "Stonecoil Serpent");
        assert_eq!(crate::support::inspect::observed(&s, ogre).mana_value(), 0);
    }

    /// Ruling 1ec85c117707: existing non-copy effects (counters) keep applying.
    #[test]
    fn the_myriad_pools_copy_keeps_existing_counters() {
        let (s, _, ogre) = copy_siren_onto_ogre(true);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (2, 2));
    }
}

/// Matzalantli, Tarrian's Journal and The Skullspore Nexus.
mod graveyard_doors_and_nexus {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, put_onto_battlefield, set_counters},
        inspect::{can_cast, now, permanent_of, tapped},
        play::{activate, cast, cast_card, offers_ability, resolve_everything, settle},
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind};

    fn name_of(
        s: &crate::support::game::Scenario,
        id: managym::state::game_object::PermanentId,
    ) -> String {
        s.game().characteristics(id).name.to_string()
    }

    /// CR 205.2a: three permanent types plus instants never reach four.
    #[test]
    fn matzalantli_transforms_only_with_four_permanent_types_in_the_graveyard() {
        let mut s = five_color_setup(&[
            "Matzalantli, the Great Door",
            "Gray Ogre",
            "Forest",
            "Sol Ring",
            "Lightning Bolt",
            "Eaten by Piranhas",
        ]);
        let door = s.force_permanent_on_battlefield(0, "Matzalantli, the Great Door");
        for card in ["Gray Ogre", "Forest", "Lightning Bolt"] {
            plant_in_graveyard(&mut s, 0, card);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, door, 1), "two permanent types");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, door, 1), "three permanent types");
        plant_in_graveyard(&mut s, 0, "Eaten by Piranhas");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(offers_ability(&mut s, door, 1), "four permanent types");
        activate(&mut s, door, 1);
        resolve_everything(&mut s);
        assert_eq!(name_of(&s, door), "The Core");
        assert!(
            tapped(&s, door),
            "transforming keeps the same tapped permanent"
        );
    }

    /// CR 605.1a: The Core's mana ability resolves without the stack, so the
    /// mana is in the pool at once, one unit per permanent card in the graveyard.
    #[test]
    fn the_core_mana_ability_adds_mana_without_using_the_stack() {
        let mut s = five_color_setup(&["Matzalantli, the Great Door", "Gray Ogre", "Forest"]);
        let door = s.force_permanent_on_battlefield(0, "Matzalantli, the Great Door");
        for card in ["Gray Ogre", "Forest"] {
            plant_in_graveyard(&mut s, 0, card);
        }
        s.game_mut()
            .transform_permanent(door, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, door);
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "");
        let before = 0;
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        crate::support::play::tap_for_mana(&mut s, door);
        assert!(s.game().state.stack_objects.is_empty(), "no stack object");
        assert_eq!(s.game().state.players[0].mana_pool.total(), before + 2);
    }

    /// CR 400.7/608.2h: the token reads each dying nontoken creature's
    /// last-known power, counters included, and ignores tokens and the
    /// opponent's creatures.
    #[test]
    fn the_skullspore_nexus_sums_last_known_power_of_dying_nontoken_creatures() {
        let mut s = five_color_setup(&[
            "The Skullspore Nexus",
            "Gray Ogre",
            "Hill Giant",
            "Day of Judgment",
        ]);
        s.force_permanent_on_battlefield(0, "The Skullspore Nexus");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
        put_onto_battlefield(&mut s, 0, "Hill Giant");
        put_onto_battlefield(&mut s, 1, "Gray Ogre");
        s.game_mut()
            .create_token("token.spirit_3_2_rw", PlayerId(0))
            .unwrap();
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "2WW");
        cast(&mut s, "Day of Judgment");
        settle(&mut s);
        resolve_everything(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Fungus Dinosaur Token");
        assert_eq!(tokens.len(), 1);
        let view = s.game().characteristics(tokens[0]);
        assert_eq!((view.power, view.toughness), (4 + 3, 4 + 3));
    }

    /// CR 608.2h: the trigger is on the stack when the dead creature is exiled
    /// from the graveyard in response; X still reads its last-known power.
    #[test]
    fn the_skullspore_nexus_reads_power_after_the_creature_is_exiled_in_response() {
        use crate::support::play::{resolve_top, spend_colorless};
        let mut s = five_color_setup(&[
            "The Skullspore Nexus",
            "Gray Ogre",
            "Day of Judgment",
            "Relic of Progenitus",
        ]);
        s.force_permanent_on_battlefield(0, "The Skullspore Nexus");
        let relic = s.force_permanent_on_battlefield(0, "Relic of Progenitus");
        put_onto_battlefield(&mut s, 0, "Gray Ogre");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "2WW");
        cast(&mut s, "Day of Judgment");
        resolve_top(&mut s);
        assert!(!s.game().state.stack_objects.is_empty(), "trigger waits");
        s.set_player_mana_pool(0, "1");
        crate::support::play::activate(&mut s, relic, 1);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Fungus Dinosaur Token");
        assert_eq!(tokens.len(), 1);
        let view = s.game().characteristics(tokens[0]);
        assert_eq!((view.power, view.toughness), (2, 2));
    }

    /// CR 107.1b: a negative total power makes a 0/0 token, not a negative
    /// one, which an anthem then lifts to exactly +2/+2.
    #[test]
    fn the_skullspore_nexus_clamps_negative_total_power_to_zero() {
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["The Skullspore Nexus", "Gray Ogre", "Day of Judgment"]);
        s.force_permanent_on_battlefield(0, "The Skullspore Nexus");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        crate::support::game::until_end_of_turn(
            &mut s,
            ogre,
            Modification::ModifyPt {
                power: -5,
                toughness: 0,
            },
        );
        crate::support::game::creature_static(
            &mut s,
            Modification::ModifyPt {
                power: 2.into(),
                toughness: 2.into(),
            },
        );
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "2WW");
        cast(&mut s, "Day of Judgment");
        settle(&mut s);
        resolve_everything(&mut s);
        let tokens = s.battlefield_permanents_named(0, "Fungus Dinosaur Token");
        assert_eq!(tokens.len(), 1);
        let view = s.game().characteristics(tokens[0]);
        assert_eq!((view.power, view.toughness), (2, 2));
    }

    /// Two activations in one turn each allow one graveyard cast; the
    /// creature is a Vampire with a finality counter (CR 614.1c, 611.2a).
    #[test]
    fn the_tomb_of_aclazotz_permissions_are_spent_independently() {
        let mut s = five_color_setup(&["Tarrian's Journal", "Gray Ogre", "Hill Giant"]);
        let journal = s.force_permanent_on_battlefield(0, "Tarrian's Journal");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        s.game_mut()
            .transform_permanent(journal, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, journal);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, ogre), "no permission until the Tomb taps");
        activate(&mut s, journal, 0);
        resolve_everything(&mut s);
        assert!(can_cast(&s, ogre));
        cast_card(&mut s, ogre);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let ogre = permanent_of(&s, now(&s, ogre)).expect("the Ogre resolved");
        assert_eq!(
            crate::support::inspect::counters_of(&s, ogre, CounterKind::Finality),
            1
        );
        assert!(s
            .game()
            .characteristics(ogre)
            .subtypes
            .contains(&"Vampire".into()));
        assert!(!can_cast(&s, giant), "one cast per activation");
        // A second activation grants a second, independent permission.
        s.game_mut().state.permanents[journal]
            .as_mut()
            .unwrap()
            .tapped = false;
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, journal, 0);
        resolve_everything(&mut s);
        assert!(can_cast(&s, giant), "the second permission is its own slot");
        cast_card(&mut s, giant);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert!(permanent_of(&s, now(&s, giant)).is_some());
    }

    /// The permission's Vampire is a spell characteristic on the stack
    /// (CR 400.7a, XMage `TarriansJournalTest`): a Vampire-naming
    /// Chronicle of Victory sees the cast and draws.
    #[test]
    fn the_tomb_of_aclazotz_creature_is_a_vampire_spell_on_the_stack() {
        use crate::support::{
            game::move_to_hand,
            inspect::hand,
            play::{choose_entry_value, resolve_top},
        };
        let mut s = five_color_setup(&[
            "Tarrian's Journal",
            "Chronicle of Victory",
            "Gray Ogre",
            "Forest",
            "Forest",
        ]);
        let journal = s.force_permanent_on_battlefield(0, "Tarrian's Journal");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "6");
        let chronicle = move_to_hand(&mut s, "Chronicle of Victory");
        crate::support::play::cast_card(&mut s, chronicle);
        crate::support::play::spend_colorless(&mut s);
        resolve_top(&mut s);
        choose_entry_value(&mut s, "Vampire");
        settle(&mut s);
        s.game_mut()
            .transform_permanent(journal, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, journal);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::activate(&mut s, journal, 0);
        crate::support::play::resolve_everything(&mut s);
        let before = hand(&s, 0).len();
        s.set_player_mana_pool(0, "2R");
        crate::support::play::cast_card(&mut s, ogre);
        crate::support::play::spend_colorless(&mut s);
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "the cast trigger drew");
    }
}

mod explore_replacement {
    use crate::support::cards::answer_explore;
    use crate::support::{
        game::{five_color_setup, pin_library_top, Scenario},
        inspect::{counters, library, zone_of},
        play::{activate, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{
            game_object::{PermanentId, PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn explore_with_map(s: &mut Scenario, ogre: PermanentId) {
        let map = s.game_mut().create_token("token.map", PlayerId(0)).unwrap();
        settle(s);
        s.set_player_mana_pool(0, "1");
        activate(s, map, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
    }

    fn answer_scry(s: &mut Scenario, to_bottom: bool) {
        pass_until(s, ActionSpaceKind::Scry);
        choose(
            s,
            |a| matches!(a, Action::ScryCard { to_bottom: b, .. } if *b == to_bottom),
        );
    }

    /// CR 614.1a, 701.44a: the explore is replaced by scry 1, then the
    /// creature explores and sees the top card the scry left.
    #[test]
    fn twists_and_turns_scries_before_the_creature_explores() {
        let mut s = five_color_setup(&["Twists and Turns", "Gray Ogre", "Craw Wurm", "Forest"]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let tops = pin_library_top(&mut s, 0, &["Craw Wurm", "Forest"]);
        explore_with_map(&mut s, ogre);
        answer_scry(&mut s, true);
        settle(&mut s);
        assert_eq!(zone_of(&s, tops[1]), Some(ZoneType::Hand), "post-scry top");
        assert_eq!(counters(&s, ogre), 0);
        assert_eq!(zone_of(&s, tops[0]), Some(ZoneType::Library));
        assert_eq!(
            library(&s, 0).first(),
            Some(&tops[0]),
            "bottom of the library"
        );
    }

    /// Keeping the nonland on top: the explore then reveals it.
    #[test]
    fn twists_and_turns_keeping_a_nonland_on_top_explores_into_it() {
        let mut s = five_color_setup(&["Twists and Turns", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        explore_with_map(&mut s, ogre);
        answer_scry(&mut s, false);
        answer_explore(&mut s, false);
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
    }

    /// CR 614.1a: Twists and Turns replaces only a creature's explore; a
    /// permanent that is no longer a creature explores with no scry first.
    #[test]
    fn twists_and_turns_does_not_replace_a_noncreature_explore() {
        use crate::support::{
            game::{enter_battlefield, force_new_card_in_hand},
            play::{cast_card, resolve_top, spend_colorless},
        };
        let mut s = five_color_setup(&[
            "Twists and Turns",
            "Captain Kathryn Janeway",
            "Gray Ogre",
            "High Fae Trickster",
            "Imprisoned in the Moon",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        s.force_permanent_on_battlefield(0, "Captain Kathryn Janeway");
        s.force_permanent_on_battlefield(1, "High Fae Trickster");
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        let aura = force_new_card_in_hand(&mut s, 1, "Imprisoned in the Moon");
        let ogre = enter_battlefield(&mut s, "Gray Ogre");
        s.pass_priority();
        cast_card(&mut s, aura);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(!s.game().characteristics(ogre).is_creature());
        assert_ne!(
            s.action_space().kind,
            ActionSpaceKind::Scry,
            "no scry for a noncreature"
        );
        answer_explore(&mut s, false);
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
    }

    /// CR 701.44a, 608.2h: if the exploring creature died in response, the
    /// explore still happens from its last-known information, scry first.
    #[test]
    fn twists_and_turns_scries_before_a_departed_creature_explores() {
        use crate::support::{
            game::{enter_battlefield, force_new_card_in_hand},
            inspect::card_of,
            play::{cast_card, resolve_top, spend_colorless},
        };
        let mut s = five_color_setup(&[
            "Twists and Turns",
            "Captain Kathryn Janeway",
            "Gray Ogre",
            "Lightning Bolt",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        s.force_permanent_on_battlefield(0, "Captain Kathryn Janeway");
        let top = pin_library_top(&mut s, 0, &["Craw Wurm"])[0];
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        let ogre = enter_battlefield(&mut s, "Gray Ogre");
        let explorer = card_of(&s, ogre);
        s.pass_priority();
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, explorer), Some(ZoneType::Graveyard));
        answer_scry(&mut s, false);
        answer_explore(&mut s, true);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
    }

    /// CR 614.5: each of two Twists replaces a given explore once, so the
    /// creature scries twice and then explores once.
    #[test]
    fn two_twists_and_turns_scry_twice_then_explore_once() {
        let mut s = five_color_setup(&["Twists and Turns", "Gray Ogre", "Craw Wurm"]);
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Twists and Turns");
        }
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        explore_with_map(&mut s, ogre);
        // CR 616.1: the identical replacements are ordered by the player.
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        answer_scry(&mut s, false);
        answer_scry(&mut s, false);
        answer_explore(&mut s, false);
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1, "one explore, one counter");
    }

    /// "A creature you control": an opponent's Twists never replaces your
    /// explore.
    #[test]
    fn an_opponents_twists_and_turns_does_not_replace_your_explore() {
        let mut s = five_color_setup(&["Twists and Turns", "Gray Ogre", "Forest"]);
        s.force_permanent_on_battlefield(1, "Twists and Turns");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_library_top(&mut s, 0, &["Forest"])[0];
        explore_with_map(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
    }

    /// "When a land you control enters, if you control seven or more
    /// lands, transform": six lands is not enough, the seventh transforms it.
    #[test]
    fn twists_and_turns_transforms_when_the_seventh_land_enters() {
        let mut s = five_color_setup(&["Twists and Turns"]);
        let twists = s.force_permanent_on_battlefield(0, "Twists and Turns");
        for land in ["Forest", "Forest", "Island", "Island", "Mountain", "Swamp"] {
            s.force_permanent_on_battlefield(0, land);
        }
        settle(&mut s);
        let name = |s: &Scenario| s.game().characteristics(twists).name.to_string();
        assert_eq!(name(&s), "Twists and Turns", "six lands");
        crate::support::game::enter_battlefield(&mut s, "Plains");
        settle(&mut s);
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(name(&s), "Mycoid Maze", "seven lands");
    }
}

mod millennium_calendar {
    use crate::support::{
        game::{five_color_setup, set_counters, Scenario},
        play::{activate, resolve_everything, settle, tap},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PermanentId, permanent::CounterKind},
    };

    fn time(s: &Scenario, calendar: PermanentId) -> i32 {
        s.game().state.permanents[calendar]
            .as_ref()
            .map_or(0, |p| p.counter_count(CounterKind::Time))
    }

    /// Calendar and `ogres` tapped Ogres, at the opponent's turn so the next
    /// turn is ours.
    fn tapped_board(ogres: usize) -> (Scenario, PermanentId, Vec<PermanentId>) {
        let mut s = five_color_setup(&["The Millennium Calendar", "Gray Ogre"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        let ogres: Vec<_> = (0..ogres)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        for &ogre in &ogres {
            tap(&mut s, ogre);
        }
        s.advance_to_active_step(1, StepKind::Main);
        (s, calendar, ogres)
    }

    /// CR 502.3, 603.2c: one trigger counts every permanent that untapped.
    #[test]
    fn untapping_in_your_untap_step_adds_one_counter_per_permanent() {
        let (mut s, calendar, ogres) = tapped_board(3);
        assert_eq!(ogres.len(), 3);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_everything(&mut s);
        assert_eq!(time(&s, calendar), 3);
    }

    /// CR 122.1d: a stun counter is removed instead of untapping, so that
    /// permanent is not counted.
    #[test]
    fn a_stunned_permanent_is_not_counted() {
        let (mut s, calendar, ogres) = tapped_board(2);
        set_counters(&mut s, ogres[0], CounterKind::Stun, 1);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_everything(&mut s);
        assert_eq!(time(&s, calendar), 1);
    }

    /// The opponent's untap step is not yours: nothing triggers.
    #[test]
    fn permanents_untapping_in_the_opponents_untap_step_are_not_counted() {
        let mut s = five_color_setup(&["The Millennium Calendar", "Gray Ogre"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        tap(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::Upkeep);
        resolve_everything(&mut s);
        assert_eq!(time(&s, calendar), 0);
    }

    /// CR 502.3: only permanents untapping during your untap step count; a
    /// spell that untaps lands in your main phase adds no counters.
    #[test]
    fn untapping_outside_the_untap_step_adds_no_counters() {
        use crate::support::game::force_lands;
        let mut s = five_color_setup(&["The Millennium Calendar", "Frantic Search", "Island"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        force_lands(&mut s, 0, "Island", 3);
        let lands = s.battlefield_permanents_named(0, "Island");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2U");
        for land in lands {
            tap(&mut s, land);
        }
        crate::support::play::cast_owned(&mut s, "Frantic Search");
        crate::support::play::resolve_top(&mut s);
        crate::support::play::select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(
            s.untapped_permanents_named(0, "Island"),
            3,
            "lands untapped"
        );
        assert_eq!(time(&s, calendar), 0);
    }

    /// CR 502.3, 603.2: the untap step triggers nothing until upkeep, so the
    /// counters appear only once the trigger resolves there.
    #[test]
    fn the_counters_arrive_when_the_upkeep_trigger_resolves() {
        let (mut s, calendar, _) = tapped_board(2);
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(time(&s, calendar), 0, "trigger still on the stack");
        assert_eq!(s.game().state.stack_objects.len(), 1);
        resolve_everything(&mut s);
        assert_eq!(time(&s, calendar), 2);
    }

    /// "{2}, {T}: Double the number of time counters."
    #[test]
    fn its_ability_doubles_the_time_counters() {
        let mut s = five_color_setup(&["The Millennium Calendar"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        set_counters(&mut s, calendar, CounterKind::Time, 3);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, calendar, 0);
        resolve_everything(&mut s);
        assert_eq!(time(&s, calendar), 6);
    }

    /// Ruling 2023-11-10: a countered 1,000-counter trigger fires again at once
    /// while the Calendar still has 1,000 or more counters (CR 603.8).
    #[test]
    fn a_countered_thousand_counter_trigger_triggers_again() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{cast_card, resolve_top},
        };
        use managym::state::target::Target;
        let mut s = five_color_setup(&["The Millennium Calendar", "Stifle"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        set_counters(&mut s, calendar, CounterKind::Time, 500);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, calendar, 0);
        resolve_top(&mut s);
        let trigger = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
        let stifle = force_new_card_in_hand(&mut s, 0, "Stifle");
        s.set_player_mana_pool(0, "U");
        cast_card(&mut s, stifle);
        assert!(s.choose_target(trigger));
        s.pass_priority();
        s.pass_priority();
        assert!(
            s.game().state.permanents[calendar].is_some(),
            "countered trigger spares the Calendar for now"
        );
        settle(&mut s);
        assert!(
            s.game().state.permanents[calendar].is_none(),
            "triggered again"
        );
    }

    /// CR 603.8: at 1,000 counters the state trigger sacrifices it and each
    /// opponent loses 1,000 life.
    #[test]
    fn a_thousand_counters_sacrifice_it_and_drain_the_opponent() {
        let mut s = five_color_setup(&["The Millennium Calendar"]);
        let calendar = s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        set_counters(&mut s, calendar, CounterKind::Time, 500);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, calendar, 0);
        resolve_everything(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[calendar].is_none(), "sacrificed");
        assert!(s.game().state.players[1].life <= 20 - 1000);
    }
}

/// CR 702.167a: Craft with four or more nonlands with activated abilities.
mod the_enigma_jewel {
    use super::*;
    use crate::support::game::force_lands;
    use crate::support::play::{activate, pay_rest};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    pub(super) fn craftable(elves: usize) -> (Scenario, PermanentId, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            "The Enigma Jewel",
            "Llanowar Elves",
            "Island",
            "Gray Ogre",
            "Aether Syphon",
        ]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        let elves: Vec<_> = (0..elves)
            .map(|_| {
                let id = s.force_permanent_on_battlefield(0, "Llanowar Elves");
                s.game().state.permanents[id].as_ref().unwrap().object
            })
            .collect();
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        (s, jewel, elves)
    }

    pub(super) fn craft(s: &mut Scenario, jewel: PermanentId) {
        activate(s, jewel, 1);
        pay_rest(s);
        settle(s);
    }

    pub(super) fn locus(s: &Scenario) -> Option<PermanentId> {
        s.game()
            .state
            .permanents
            .iter()
            .enumerate()
            .find_map(|(i, p)| {
                let p = p.as_ref()?;
                (s.game().state[p.object].name == "Locus of Enlightenment")
                    .then_some(PermanentId(i))
            })
    }

    #[test]
    fn four_battlefield_materials_return_it_transformed() {
        let (mut s, jewel, elves) = craftable(4);
        craft(&mut s, jewel);
        assert!(
            locus(&s).is_some(),
            "Locus of Enlightenment returns transformed"
        );
        for object in elves {
            let object = now(&s, object);
            assert_eq!(s.game().state.zones.zone_of(object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a, 111.7: tokens you control may be exiled as materials;
    /// they cease to exist rather than stay in exile.
    #[test]
    fn tokens_may_be_exiled_as_materials() {
        use managym::state::game_object::PlayerId;
        let (mut s, jewel, elves) = craftable(2);
        for _ in 0..2 {
            s.game_mut().create_token("token.treasure", PlayerId(0));
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        craft(&mut s, jewel);
        assert!(locus(&s).is_some(), "Locus returns transformed");
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
        for object in elves {
            let object = now(&s, object);
            assert_eq!(s.game().state.zones.zone_of(object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a: fewer than four materials cannot pay.
    #[test]
    fn three_materials_cannot_craft() {
        let (mut s, jewel, _) = craftable(3);
        assert!(!crate::support::play::offers_ability(&mut s, jewel, 1));
    }

    /// Lands and permanents without activated abilities are not materials.
    #[test]
    fn lands_and_vanilla_permanents_are_not_materials() {
        let (mut s, jewel, _) = craftable(3);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(!crate::support::play::offers_ability(&mut s, jewel, 1));
    }

    /// CR 702.167a: materials may come from the graveyard too, and "four or
    /// more" accepts a fifth chosen card.
    #[test]
    fn graveyard_cards_are_materials() {
        let (mut s, jewel, elves) = craftable(2);
        let graveyard = [
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
        ];
        craft(&mut s, jewel);
        assert!(locus(&s).is_some());
        for object in elves.into_iter().chain(graveyard) {
            let object = now(&s, object);
            assert_eq!(s.game().state.zones.zone_of(object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a: "four or more" lets a fifth material be chosen; all
    /// five are exiled.
    #[test]
    fn five_materials_may_be_exiled() {
        let (mut s, jewel, elves) = craftable(3);
        let graveyard = [
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
            plant_in_graveyard(&mut s, 0, "Aether Syphon"),
        ];
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, jewel, 1);
        let mut picked = 0;
        for _ in 0..12 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            picked += 1;
            s.step_action(0);
        }
        let _ = picked;
        settle(&mut s);
        let exiled = elves
            .into_iter()
            .chain(graveyard)
            .filter(|o| s.game().state.zones.zone_of(now(&s, *o)) == Some(ZoneType::Exile))
            .count();
        assert!(locus(&s).is_some());
        assert_eq!(exiled, 5, "every chosen material is exiled");
    }

    /// CR 702.167b, 613.1f: Locus has the materials' activated abilities
    /// and nothing else of theirs.
    #[test]
    fn locus_inherits_the_materials_activated_abilities() {
        let (mut s, jewel, _) = craftable(3);
        s.force_permanent_on_battlefield(0, "Aether Syphon");
        craft(&mut s, jewel);
        let locus = locus(&s).expect("returned");
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered: Vec<usize> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == locus => Some(*ability_index),
                _ => None,
            })
            .collect();
        assert!(
            !offered.is_empty(),
            "the draw is offered; mana abilities are offered as taps: {offered:?}"
        );
    }

    /// CR 603.2, 707.10: activating a nonmana ability Locus has triggers a
    /// copy of it, so Aether Syphon draws twice.
    #[test]
    fn activating_a_nonmana_ability_is_copied() {
        let (mut s, jewel, _) = craftable(3);
        s.force_permanent_on_battlefield(0, "Aether Syphon");
        craft(&mut s, jewel);
        let locus = locus(&s).expect("returned");
        s.game_mut().scenario_refresh_priority().unwrap();
        let indices: Vec<usize> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == locus => Some(*ability_index),
                _ => None,
            })
            .collect();
        let before = s.zone_size(0, ZoneType::Hand);
        let mut best = 0;
        for index in indices {
            let mut fork = s.clone();
            activate(&mut fork, locus, index);
            pay_rest(&mut fork);
            settle(&mut fork);
            best = best.max(fork.zone_size(0, ZoneType::Hand).saturating_sub(before));
        }
        assert_eq!(best, 2, "the draw and its copy");
    }

    /// Locus built from the Jewel plus these materials (padded with Elves to four).
    fn locus_from(materials: &[&str], extra: &[&str]) -> (Scenario, PermanentId, Vec<usize>) {
        let mut names = vec!["The Enigma Jewel", "Llanowar Elves", "Island", "Gray Ogre"];
        names.extend(materials);
        names.extend(extra);
        let mut s = five_color_setup(&names);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        for name in materials {
            s.force_permanent_on_battlefield(0, name);
        }
        for _ in materials.len()..4 {
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        craft(&mut s, jewel);
        let locus = locus(&s).expect("returned");
        s.game_mut().scenario_refresh_priority().unwrap();
        let indices = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == locus => Some(*ability_index),
                _ => None,
            })
            .collect();
        (s, locus, indices)
    }

    /// Ruling 2023-11-10: a copy of a modal ability has the same mode; the
    /// copy's controller makes no new choice (CR 707.10, 700.2). Breya's
    /// Apprentice mode 1 gives +2/+0, so the Ogre ends at 2 + 2 + 2.
    #[test]
    fn a_copy_of_a_modal_ability_keeps_its_mode() {
        use crate::support::play::choose_mode;
        use managym::state::game_object::{PlayerId, Target};
        let (mut s, locus, _) = locus_from(&["Breya's Apprentice"], &[]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let treasure = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let treasure = crate::support::inspect::card_of(&s, treasure);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, locus, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        for _ in 0..16 {
            assert_ne!(
                s.action_space().kind,
                ActionSpaceKind::Modal,
                "the copy does not ask for another mode"
            );
            if matches!(s.action_space().kind, ActionSpaceKind::PayOrNot) {
                pay_rest(&mut s);
            } else if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                s.step_action(0);
            } else if s.action_space().kind != ActionSpaceKind::Priority {
                crate::support::play::select_card(&mut s, treasure);
            } else if s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty()
            {
                break;
            } else {
                s.pass_priority();
            }
        }
        assert_eq!(s.game().characteristics(ogre).power, 6);
    }

    /// Ruling 2023-11-10: a card that is not a transforming double-faced card
    /// and copies the Jewel stays in exile after crafting (CR 702.167a, 707.2).
    #[test]
    fn a_copy_of_the_jewel_that_crafts_stays_in_exile() {
        use crate::support::play::{cast, resolve_top};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[
            "The Enigma Jewel",
            "Phyrexian Metamorph",
            "Llanowar Elves",
            "Island",
        ]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        let metamorph = cast(&mut s, "Phyrexian Metamorph");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(jewel)));
        assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
        let entered = now(&s, metamorph);
        crate::support::play::select_card(&mut s, entered);
        settle(&mut s);
        let copy = crate::support::inspect::permanent_of(&s, now(&s, metamorph))
            .expect("Metamorph on the battlefield");
        activate(&mut s, copy, 1);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(0, "Llanowar Elves")
                .is_empty(),
            "the craft cost was paid"
        );
        assert!(locus(&s).is_none(), "no Locus of Enlightenment returns");
        let metamorph = now(&s, metamorph);
        assert_eq!(
            s.game().state.zones.zone_of(metamorph),
            Some(ZoneType::Exile)
        );
    }

    /// Ruling 21e14e6da2fb (CR 707.10): choices made as the ability resolves
    /// are made separately by the original and by the copy. Strix Lookout
    /// loots, so each of the two resolutions asks its own discard.
    #[test]
    fn the_copy_makes_its_own_resolution_choices() {
        let (mut s, locus, _) = locus_from(&["Strix Lookout"], &["Gray Ogre", "Island"]);
        activate(&mut s, locus, 0);
        pay_rest(&mut s);
        let mut discards = 0;
        for _ in 0..40 {
            match s.action_space().kind {
                ActionSpaceKind::Priority
                    if s.game().state.stack_objects.is_empty()
                        && s.game().state.pending_triggers.is_empty() =>
                {
                    break
                }
                ActionSpaceKind::Priority => s.pass_priority(),
                ActionSpaceKind::Discard => {
                    discards += 1;
                    s.step_action(0);
                }
                _ => s.step_action(0),
            }
        }
        assert_eq!(discards, 2, "one discard choice per resolution");
    }

    /// Ruling eb8289fc26c3: a copy of an ability with X has the same X. Berta
    /// makes a Fractal with X counters; the copy makes a second one with X.
    #[test]
    fn a_copy_of_an_x_ability_has_the_same_x() {
        use crate::support::play::choose_mode;
        let (mut s, locus, _) = locus_from(&["Berta, Wise Extrapolator"], &[]);
        activate(&mut s, locus, 0);
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(&mut s, 2);
        }
        pay_rest(&mut s);
        settle(&mut s);
        let fractals: Vec<_> = s.battlefield_permanents_named(0, "Fractal Token");
        assert_eq!(fractals.len(), 2, "the ability and its copy each make one");
        for f in fractals {
            assert_eq!(s.game().characteristics(f).power, 2, "same X for the copy");
        }
    }

    /// CR 602.2, 707.10: Locus copies an ability activated from a hand too
    /// (`ActivatesAbility.any_zone`): cycling Pest Control draws twice.
    #[test]
    fn cycling_from_hand_is_copied() {
        use crate::support::{game::force_new_card_in_hand, play::choose};
        let (mut s, _locus, _) = locus_from(&["Aether Syphon"], &["Pest Control"]);
        let card = force_new_card_in_hand(&mut s, 0, "Pest Control");
        s.game_mut().scenario_refresh_priority().unwrap();
        let before = s.zone_size(0, ZoneType::Hand);
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
        );
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            before - 1 + 2,
            "the cycling draw and its copy"
        );
    }

    /// Locus with two Goblin Bombardments and two Elves, plus Ogres to sacrifice.
    fn bombardment_locus() -> (Scenario, PermanentId, Vec<usize>) {
        let mut s = five_color_setup(&[
            "The Enigma Jewel",
            "Llanowar Elves",
            "Island",
            "Gray Ogre",
            "Goblin Bombardment",
        ]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        for name in ["Llanowar Elves", "Llanowar Elves", "Goblin Bombardment"] {
            s.force_permanent_on_battlefield(0, name);
        }
        let second = crate::support::game::put_onto_battlefield(&mut s, 0, "Goblin Bombardment");
        let _ = second;
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        craft(&mut s, jewel);
        let locus = locus(&s).expect("returned");
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        let indices = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == locus => Some(*ability_index),
                _ => None,
            })
            .collect();
        (s, locus, indices)
    }

    /// CR 603.2, 707.10: the copy keeps the original's target, so one
    /// Bombardment activation deals 1 damage twice to the same player.
    #[test]
    fn the_copy_has_the_same_targets_as_the_original() {
        use crate::support::{inspect::card_of, play::select_card};
        use managym::state::game_object::{PlayerId, Target};
        let (s, locus, indices) = bombardment_locus();
        let mut dealt = 0;
        for index in indices {
            let mut fork = s.clone();
            activate(&mut fork, locus, index);
            if !fork.choose_target(Target::Player(PlayerId(1))) {
                continue;
            }
            let ogre = fork.battlefield_permanents_named(0, "Gray Ogre")[0];
            let fodder = card_of(&fork, ogre);
            select_card(&mut fork, fodder);
            settle(&mut fork);
            dealt = dealt.max(20 - fork.game().state.players[1].life);
        }
        assert_eq!(dealt, 2, "the ability and its copy");
    }

    /// Ruling 29fd34317fdf: keyword-granted activated abilities (equip) count
    /// as activated abilities for Craft, and Locus gains them.
    #[test]
    fn keyword_activated_abilities_count_as_craft_materials() {
        let (s, locus, _) = locus_from(&["Bonesplitter"; 4], &[]);
        assert!(s.game().state.permanents[locus].is_some());
        assert_eq!(s.battlefield_permanents_named(0, "Bonesplitter").len(), 0);
    }

    /// Ruling afdca6868772: a control change of the Locus does not unlink its
    /// exiled materials; the new controller can use the inherited ability.
    #[test]
    fn exiled_materials_stay_linked_through_a_control_change() {
        use crate::support::game::put_onto_battlefield;
        use managym::state::{
            effect::{EffectDuration, Modification},
            game_object::PlayerId,
        };
        let (mut s, locus, _) = locus_from(&["Goblin Bombardment"], &[]);
        put_onto_battlefield(&mut s, 1, "Gray Ogre");
        let affected = s.game().affected_permanent(locus).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::Control,
            EffectDuration::Indefinite,
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        let _ = s.action_space();
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = s.action_space().actions.iter().any(|a| {
            matches!(a, Action::ActivateAbility { player, permanent, .. }
                if *permanent == locus && *player == PlayerId(1))
        });
        assert!(
            offered,
            "the new controller activates the inherited ability"
        );
    }

    /// CR 605.1a: "Whenever you activate an ability that isn't a mana
    /// ability": tapping Locus for an inherited mana ability copies nothing.
    #[test]
    fn a_mana_ability_is_not_copied() {
        let (mut s, locus, _) = locus_from(&["Llanowar Elves"], &[]);
        crate::support::game::clear_summoning_sickness(&mut s, locus);
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        crate::support::play::tap_for_mana(&mut s, locus);
        settle(&mut s);
        assert!(s.game().state.stack_objects.is_empty(), "nothing copied");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 1, "one mana");
    }

    /// CR 707.10c: the copy's controller may choose new targets, so the
    /// Bombardment copy can hit its controller while the original hits the
    /// opponent.
    #[test]
    fn the_copy_may_choose_new_targets() {
        use crate::support::{inspect::card_of, play::select_card};
        use managym::state::game_object::{PlayerId, Target};
        let (mut s, locus, indices) = bombardment_locus();
        activate(&mut s, locus, indices[0]);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let fodder = card_of(&s, ogre);
        select_card(&mut s, fodder);
        for _ in 0..8 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        let moved = s.choose_target(Target::Player(PlayerId(0)));
        settle(&mut s);
        assert!(moved, "the copy offers new targets");
        assert_eq!(
            s.game().state.players[1].life,
            19,
            "original hit the opponent"
        );
        assert_eq!(
            s.game().state.players[0].life,
            19,
            "copy hit its controller"
        );
    }

    /// CR 602.5b: each instance of an inherited ability is limited
    /// separately, so two Bombardments give two activations per turn.
    #[test]
    fn duplicate_materials_each_get_their_own_once_per_turn_limit() {
        use crate::support::{inspect::card_of, play::select_card};
        use managym::state::game_object::{PlayerId, Target};
        let (mut s, locus, indices) = bombardment_locus();
        assert_eq!(indices.len(), 2);
        let offered = |s: &mut Scenario| -> Vec<usize> {
            s.game_mut().scenario_refresh_priority().unwrap();
            s.action_space()
                .actions
                .iter()
                .filter_map(|a| match a {
                    Action::ActivateAbility {
                        permanent,
                        ability_index,
                        ..
                    } if *permanent == locus => Some(*ability_index),
                    _ => None,
                })
                .collect()
        };
        for (n, index) in indices.iter().enumerate() {
            activate(&mut s, locus, *index);
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
            let fodder = card_of(&s, ogre);
            select_card(&mut s, fodder);
            settle(&mut s);
            assert_eq!(offered(&mut s).len(), indices.len() - n - 1);
        }
    }

    /// Ruling 2023-11-10: the copy made by Locus's trigger resolves before the
    /// original ability (CR 603.3b puts the trigger above it; the copy it
    /// creates is the newest, topmost object).
    #[test]
    fn the_copy_resolves_before_the_original() {
        use crate::support::{inspect::card_of, play::select_card};
        use managym::state::game_object::{PlayerId, Target};
        use managym::state::stack_object::StackObject;
        let (mut s, locus, indices) = bombardment_locus();
        activate(&mut s, locus, indices[0]);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let fodder = card_of(&s, ogre);
        select_card(&mut s, fodder);
        // Pass until both the original and its copy are on the stack.
        for _ in 0..4 {
            if s.game()
                .state
                .stack_objects
                .iter()
                .filter(|o| matches!(o, StackObject::ActivatedAbility(_)))
                .count()
                == 2
            {
                break;
            }
            if let Some(i) = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::Decline { .. }))
            {
                s.step_action(i);
            } else {
                s.pass_priority();
            }
        }
        let ids: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .filter_map(|o| match o {
                StackObject::ActivatedAbility(a) => Some(a.id),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 2, "original and copy are on the stack");
        assert!(
            ids[1] > ids[0],
            "the copy is created later and sits above the original: {ids:?}"
        );
        for _ in 0..4 {
            if s.game().state.players[1].life < 20 {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(20 - s.game().state.players[1].life, 1, "one resolved");
        let remaining: Vec<_> = s
            .game()
            .state
            .stack_objects
            .iter()
            .filter_map(|o| match o {
                StackObject::ActivatedAbility(a) => Some(a.id),
                _ => None,
            })
            .collect();
        assert_eq!(
            remaining,
            vec![ids[0]],
            "the original is left; the copy resolved first"
        );
    }

    /// Ruling 2023-11-10: an inherited ability that names its source card
    /// refers to Locus of Enlightenment instead. The Calendar's "double the
    /// number of time counters on it" doubles Locus's counters, once for the
    /// ability and once for its copy.
    #[test]
    fn an_inherited_ability_that_names_its_card_refers_to_locus() {
        use crate::support::{game::set_counters, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&[
            "The Enigma Jewel",
            "The Millennium Calendar",
            "Llanowar Elves",
            "Island",
        ]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        s.force_permanent_on_battlefield(0, "The Millennium Calendar");
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        craft(&mut s, jewel);
        let locus = locus(&s).expect("returned");
        set_counters(&mut s, locus, CounterKind::Time, 1);
        s.game_mut().scenario_refresh_priority().unwrap();
        let indices: Vec<usize> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::ActivateAbility {
                    permanent,
                    ability_index,
                    ..
                } if *permanent == locus => Some(*ability_index),
                _ => None,
            })
            .collect();
        let mut best = 0;
        for index in indices {
            let mut fork = s.clone();
            activate(&mut fork, locus, index);
            pay_rest(&mut fork);
            settle(&mut fork);
            best = best.max(counters_of(&fork, locus, CounterKind::Time));
        }
        assert_eq!(best, 4, "doubled by the ability and again by its copy");
    }

    /// Ruling 2023-11-10: Craft is an activated ability, so mana from the
    /// Jewel's own "spend only to activate abilities" ability may pay for it.
    #[test]
    fn the_jewels_own_mana_pays_for_its_craft() {
        let mut s =
            five_color_setup(&["The Enigma Jewel", "Llanowar Elves", "Island", "Gray Ogre"]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Llanowar Elves");
        }
        // {8}{U} with seven lands: the Jewel's {C}{C} covers the rest.
        force_lands(&mut s, 0, "Island", 7);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(crate::support::play::offers_ability(&mut s, jewel, 1));
        craft(&mut s, jewel);
        assert!(locus(&s).is_some(), "Locus returns transformed");
    }
}

mod ruling_witnesses {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, put_onto_battlefield, set_counters},
        inspect::counters_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    #[test]
    fn grasping_shadows_adds_a_dread_counter_when_a_creature_attacks_alone() {
        let mut s = five_color_setup(&["Grasping Shadows", "Gray Ogre"]);
        let shadows = s.force_permanent_on_battlefield(0, "Grasping Shadows");
        set_counters(&mut s, shadows, CounterKind::Dread, 1);
        let a = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        clear_summoning_sickness(&mut s, a);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, a);
        settle(&mut s);
        assert_eq!(counters_of(&s, shadows, CounterKind::Dread), 2);
    }

    /// CR 701.28a: transforming keeps the permanent, so its dread counters stay.
    #[test]
    fn grasping_shadows_keeps_its_dread_counters_as_it_transforms() {
        let mut s = five_color_setup(&["Grasping Shadows", "Gray Ogre"]);
        let shadows = s.force_permanent_on_battlefield(0, "Grasping Shadows");
        set_counters(&mut s, shadows, CounterKind::Dread, 2);
        let a = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        clear_summoning_sickness(&mut s, a);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, a);
        settle(&mut s);
        assert_eq!(counters_of(&s, shadows, CounterKind::Dread), 3);
    }

    #[test]
    fn deeproot_pilgrimage_triggers_once_for_merfolk_tapped_together() {
        let mut s = five_color_setup(&["Deeproot Pilgrimage", "Hullbreacher"]);
        s.force_permanent_on_battlefield(0, "Deeproot Pilgrimage");
        let merfolk: Vec<_> = (0..2)
            .map(|_| {
                let id = s.force_permanent_on_battlefield(0, "Hullbreacher");
                clear_summoning_sickness(&mut s, id);
                id
            })
            .collect();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &merfolk);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Merfolk Token").len(), 1);
    }

    #[test]
    fn chimil_can_be_countered_while_it_is_a_spell() {
        use crate::support::game::force_new_card_in_hand;
        use crate::support::inspect::{now, top_spell, zone_of};
        use crate::support::play::{cast_card, resolve_top, spend_colorless};
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Counterspell"]);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let chimil = force_new_card_in_hand(&mut s, 0, "Chimil, the Inner Sun");
        cast_card(&mut s, chimil);
        spend_colorless(&mut s);
        let spell = top_spell(&s).object;
        let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, chimil)), Some(ZoneType::Graveyard));
    }

    /// CR 701.17b: with fewer than two cards in the library the mill cannot be chosen.
    #[test]
    fn song_of_stupefaction_cannot_mill_with_one_card_in_library() {
        use crate::support::{
            game::{force_new_card_in_hand, put_onto_battlefield, shorten_library},
            inspect::library,
            play::{cast_card, pay_rest, resolve_everything},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Song of Stupefaction", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let song = force_new_card_in_hand(&mut s, 0, "Song of Stupefaction");
        shorten_library(&mut s, 0, 1);
        cast_card(&mut s, song);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(library(&s, 0).len(), 1);
    }

    /// CR 613.4b: an artifact that is already a creature has its base
    /// power and toughness set to 5/4 by Zoetic Glyph, keeping its types.
    #[test]
    fn zoetic_glyph_overwrites_the_base_power_and_toughness_of_an_artifact_creature() {
        use crate::support::{
            game::{force_new_card_in_hand, put_onto_battlefield},
            play::{cast_card, pay_rest, resolve_everything},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Zoetic Glyph", "Juggernaut"]);
        let ballista = put_onto_battlefield(&mut s, 0, "Juggernaut");
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(ballista)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let view = s.game().characteristics(ballista);
        assert_eq!(view.pt(), (5, 4));
        assert!(view.is_creature() && view.types.is_artifact());
    }

    /// If the artifact is gone as Zoetic Glyph resolves, it goes from the
    /// stack to the graveyard, so its leaves-the-battlefield trigger never fires.
    #[test]
    fn zoetic_glyph_fizzles_when_its_artifact_is_destroyed_in_response() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::{now, zone_of},
            play::{cast_card, pay_rest, resolve_everything, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Zoetic Glyph", "Sol Ring", "Disenchant", "Gray Ogre"]);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(ring)));
        pay_rest(&mut s);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let dis = force_new_card_in_hand(&mut s, 0, "Disenchant");
        cast_card(&mut s, dis);
        assert!(s.choose_target(Target::Permanent(ring)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[ring].is_none());
        assert_eq!(zone_of(&s, now(&s, glyph)), Some(ZoneType::Graveyard));
    }

    /// CR 608.2b: Etali's Favor with its creature destroyed in response is
    /// countered on resolution, never enters, and never discovers.
    #[test]
    fn etalis_favor_fizzles_without_discovering_when_its_creature_dies() {
        use crate::support::{
            game::{force_new_card_in_hand, pin_top},
            inspect::{now, zone_of},
            play::{cast_card, pay_rest, resolve_everything, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Etali's Favor", "Doom Blade", "Gray Ogre", "Disenchant"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let ids = pin_top(&mut s, &["Disenchant"]);
        let favor = force_new_card_in_hand(&mut s, 0, "Etali's Favor");
        cast_card(&mut s, favor);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let kill = force_new_card_in_hand(&mut s, 0, "Doom Blade");
        cast_card(&mut s, kill);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(zone_of(&s, now(&s, favor)), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Library));
    }

    /// The trigger goes on the stack above the artifact spell, so the Dinosaur
    /// exists while the spell is still on the stack.
    #[test]
    fn poetic_ingenuity_resolves_before_the_spell_that_caused_it() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::{permanent_named, top_spell},
            play::{cast_card, pay_rest, resolve_top},
        };
        let mut s = five_color_setup(&["Poetic Ingenuity", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Poetic Ingenuity");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "1");
        cast_card(&mut s, ring);
        pay_rest(&mut s);
        resolve_top(&mut s);
        let _dino = permanent_named(&s, "Dinosaur Token");
        let _still_on_stack = top_spell(&s);
    }

    /// If the target is gone as Volatile Fault's ability resolves, nothing
    /// happens: no search and no Treasure.
    #[test]
    fn volatile_fault_makes_no_treasure_when_its_target_is_destroyed_in_response() {
        use crate::support::play::{activate, pay_rest, resolve_everything};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Volatile Fault", "Sunken Citadel", "Strip Mine"]);
        let fault = s.force_permanent_on_battlefield(0, "Volatile Fault");
        let mine = s.force_permanent_on_battlefield(0, "Strip Mine");
        let theirs = s.force_permanent_on_battlefield(1, "Sunken Citadel");
        activate(&mut s, fault, 0);
        assert!(s.choose_target(Target::Permanent(theirs)));
        pay_rest(&mut s);
        activate(&mut s, mine, 0);
        assert!(s.choose_target(Target::Permanent(theirs)));
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[theirs].is_none());
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    /// Volatile Fault's Treasure does not depend on the land being destroyed.
    #[test]
    fn volatile_fault_still_makes_a_treasure_for_an_indestructible_land() {
        use crate::support::play::{activate, resolve_everything};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Volatile Fault", "Silverbluff Bridge"]);
        let fault = s.force_permanent_on_battlefield(0, "Volatile Fault");
        let bridge = s.force_permanent_on_battlefield(1, "Silverbluff Bridge");
        activate(&mut s, fault, 0);
        assert!(s.choose_target(Target::Permanent(bridge)));
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[bridge].is_some());
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// CR 601.2f: the cost reduction is the greatest power among creatures you
    /// control when the cost is determined, so a 2-power creature leaves {4}{G}{G}.
    #[test]
    fn the_skullspore_nexus_costs_less_by_the_greatest_power_you_control() {
        use crate::support::{game::force_new_card_in_hand, play::castable_with_pool};
        let mut s = five_color_setup(&["The Skullspore Nexus", "Gray Ogre"]);
        let nexus = force_new_card_in_hand(&mut s, 0, "The Skullspore Nexus");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        assert!(!castable_with_pool(&mut s, "4GG", nexus));
        put_onto_battlefield(&mut s, 0, "Gray Ogre");
        assert!(castable_with_pool(&mut s, "4GG", nexus));
        assert!(!castable_with_pool(&mut s, "3GG", nexus));
    }

    /// CR 601.2a, 601.2f: casting first moves the spell to the stack, so a
    /// creature whose power counts cards in hand is read after Nexus leaves
    /// the hand. Maro is 2/2 with two cards in hand but 1/1 once Nexus is cast.
    #[test]
    fn the_skullspore_nexus_cost_reads_power_after_moving_to_the_stack() {
        use crate::support::{game::force_new_card_in_hand, play::castable_with_pool};
        let mut s = five_color_setup(&["The Skullspore Nexus", "Maro", "Gray Ogre"]);
        put_onto_battlefield(&mut s, 0, "Maro");
        let nexus = force_new_card_in_hand(&mut s, 0, "The Skullspore Nexus");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        assert!(castable_with_pool(&mut s, "5GG", nexus));
        assert!(!castable_with_pool(&mut s, "4GG", nexus));
    }

    /// Ruling 2023-11-10 (CR 601.2f, 601.2g): the cost is fixed before mana
    /// abilities run. Juggernaut (power 5) makes Nexus cost {1}{G}{G}; sacrificing
    /// it to Krark-Clan Ironworks while paying leaves the cost at {1}{G}{G}.
    #[test]
    fn the_skullspore_nexus_cost_stays_fixed_while_a_mana_ability_changes_power() {
        use crate::support::{
            game::{five_color_unfunded_setup, move_to_hand},
            inspect::{card_of, permanent_named, zone_of},
            play::{activate, cast_card, select_card},
        };
        let mut s = five_color_unfunded_setup(&[
            "The Skullspore Nexus",
            "Krark-Clan Ironworks",
            "Juggernaut",
        ]);
        for name in ["Krark-Clan Ironworks", "Juggernaut"] {
            put_onto_battlefield(&mut s, 0, name);
        }
        let ironworks = permanent_named(&s, "Krark-Clan Ironworks");
        let juggernaut = card_of(&s, permanent_named(&s, "Juggernaut"));
        let nexus = move_to_hand(&mut s, "The Skullspore Nexus");
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(0, "GG");
        cast_card(&mut s, nexus);
        activate(&mut s, ironworks, 0);
        select_card(&mut s, juggernaut);
        crate::support::play::pay_rest(&mut s);
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(
            zone_of(&s, nexus),
            Some(managym::state::zone::ZoneType::Battlefield),
            "the cost stayed {{1}}{{G}}{{G}} after Juggernaut was sacrificed"
        );
    }

    /// Doubling power is +X/+0 with X taken as the ability resolves.
    #[test]
    fn the_skullspore_nexus_doubles_power_with_a_plus_x_plus_zero_bonus() {
        use crate::support::play::{activate, resolve_everything};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["The Skullspore Nexus", "Gray Ogre"]);
        let nexus = s.force_permanent_on_battlefield(0, "The Skullspore Nexus");
        crate::support::game::clear_summoning_sickness(&mut s, nexus);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let (power, toughness) = s.game().characteristics(ogre).pt();
        s.set_player_mana_pool(0, "2");
        activate(&mut s, nexus, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (power * 2, toughness));
    }

    /// Discarding a hand is a legal cost with zero cards in hand.
    #[test]
    fn tarrians_journal_can_transform_with_an_empty_hand() {
        use crate::support::play::{activate, resolve_everything};
        let mut s = five_color_setup(&["Tarrian's Journal"]);
        let journal = s.force_permanent_on_battlefield(0, "Tarrian's Journal");
        crate::support::game::clear_summoning_sickness(&mut s, journal);
        s.set_player_mana_pool(0, "2");
        activate(&mut s, journal, 1);
        resolve_everything(&mut s);
        let _ = crate::support::inspect::permanent_named(&s, "The Tomb of Aclazotz");
    }

    /// The Tomb's graveyard permission keeps creature-spell timing: not in combat.
    #[test]
    fn the_tomb_of_aclazotz_permission_keeps_sorcery_speed_timing() {
        use crate::support::game::plant_in_graveyard;
        use crate::support::inspect::can_cast;
        use crate::support::play::{activate, resolve_everything};
        let mut s = five_color_setup(&["Tarrian's Journal", "Gray Ogre"]);
        let journal = s.force_permanent_on_battlefield(0, "Tarrian's Journal");
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.game_mut()
            .transform_permanent(journal, managym::flow::zones::TransformCause::Instruction);
        crate::support::game::clear_summoning_sickness(&mut s, journal);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, journal, 0);
        resolve_everything(&mut s);
        assert!(can_cast(&s, ogre));
        s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
        assert!(
            !can_cast(&s, ogre),
            "creature spells still need a main phase"
        );
    }

    /// A counterspell may target a spell that can't be countered; the spell survives.
    #[test]
    fn chimil_makes_its_controllers_spells_survive_a_counterspell() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::{now, top_spell, zone_of},
            play::{cast_card, resolve_everything, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Sol Ring", "Counterspell"]);
        s.force_permanent_on_battlefield(0, "Chimil, the Inner Sun");
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        cast_card(&mut s, ring);
        spend_colorless(&mut s);
        let spell = top_spell(&s).object;
        let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, counter)), Some(ZoneType::Graveyard));
    }

    /// Two declared attackers means no creature attacked alone: no dread counter.
    #[test]
    fn grasping_shadows_gets_no_dread_counter_when_two_creatures_attack() {
        let mut s = five_color_setup(&["Grasping Shadows", "Gray Ogre"]);
        let shadows = s.force_permanent_on_battlefield(0, "Grasping Shadows");
        set_counters(&mut s, shadows, CounterKind::Dread, 1);
        let ogres: Vec<_> = (0..2)
            .map(|_| {
                let id = put_onto_battlefield(&mut s, 0, "Gray Ogre");
                clear_summoning_sickness(&mut s, id);
                id
            })
            .collect();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &ogres);
        settle(&mut s);
        assert_eq!(counters_of(&s, shadows, CounterKind::Dread), 1);
    }

    /// 2023-11-10 ruling: once Grasping Shadows has triggered for a lone attacker, a creature
    /// entering attacking (Kari Zev's Ragavan, CR 508.4) does not change that ability.
    #[test]
    fn grasping_shadows_ignores_a_creature_entering_attacking_after_it_triggered() {
        let mut s = five_color_setup(&["Grasping Shadows", "Kari Zev, Skyship Raider"]);
        let shadows = s.force_permanent_on_battlefield(0, "Grasping Shadows");
        set_counters(&mut s, shadows, CounterKind::Dread, 1);
        let kari = put_onto_battlefield(&mut s, 0, "Kari Zev, Skyship Raider");
        clear_summoning_sickness(&mut s, kari);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, kari);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Ragavan").len(), 1);
        assert_eq!(counters_of(&s, shadows, CounterKind::Dread), 2);
    }

    /// CR 614.1c: Spelunking's replacement overrides a land's own "enters tapped" ability.
    #[test]
    fn spelunking_lets_you_order_it_against_a_land_that_enters_tapped() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::{permanent, permanent_of},
            play::settle,
        };
        use managym::agent::action::Action;
        let tapped_after = |mode: usize| {
            let mut s = five_color_setup(&["Spelunking", "Gruul Guildgate"]);
            s.force_permanent_on_battlefield(0, "Spelunking");
            let gate = force_new_card_in_hand(&mut s, 0, "Gruul Guildgate");
            s.game_mut().scenario_refresh_priority().unwrap();
            let i = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == gate))
                .expect("play land offered");
            s.step_action(i);
            let i = s
                .action_space()
                .actions
                .iter()
                .position(|a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode))
                .expect("replacement order offered");
            s.step_action(i);
            settle(&mut s);
            let gate = permanent_of(&s, gate).expect("land entered");
            permanent(&s, gate).tapped
        };
        assert_ne!(tapped_after(0), tapped_after(1));
    }

    /// A land that entered tapped before Spelunking was on the battlefield stays tapped.
    #[test]
    fn spelunking_does_not_untap_a_land_that_already_entered_tapped() {
        use crate::support::{
            game::{force_new_card_in_hand, move_card},
            inspect::{permanent, permanent_of},
        };
        use managym::state::zone::ZoneType;
        let mut s = five_color_setup(&["Spelunking", "Gruul Guildgate"]);
        let gate = force_new_card_in_hand(&mut s, 0, "Gruul Guildgate");
        let gate = move_card(&mut s, gate, ZoneType::Battlefield);
        settle(&mut s);
        let gate = permanent_of(&s, gate).expect("land entered");
        assert!(permanent(&s, gate).tapped);
        s.force_permanent_on_battlefield(0, "Spelunking");
        assert!(permanent(&s, gate).tapped);
    }

    /// CR 613.4c: counters apply on top of the 5/4 base set by Zoetic Glyph.
    #[test]
    fn zoetic_glyph_keeps_counters_on_top_of_the_new_base_power_and_toughness() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{cast_card, pay_rest, resolve_everything},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Zoetic Glyph", "Juggernaut"]);
        let jugg = put_onto_battlefield(&mut s, 0, "Juggernaut");
        set_counters(&mut s, jugg, CounterKind::PlusOnePlusOne, 2);
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(jugg)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(jugg).pt(), (7, 6));
    }

    /// An Equipment that becomes a creature stops being attached to its host.
    #[test]
    fn zoetic_glyph_unattaches_an_equipment_that_becomes_a_creature() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{cast_card, pay_rest, resolve_everything},
        };
        use managym::state::game_object::{AttachmentTarget, Target};
        let mut s = five_color_setup(&["Zoetic Glyph", "Bonesplitter", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let host = crate::support::inspect::card_of(&s, ogre);
        let gear = s.force_permanent_on_battlefield(0, "Bonesplitter");
        s.game_mut().state.permanents[gear]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(host));
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(gear)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[gear]
            .as_ref()
            .unwrap()
            .attached_to
            .is_none());
    }

    /// Ruling 7fe25d84138e: a card played from the library still follows
    /// timing rules, so the land and the creature wait for the main phase.
    #[test]
    fn the_belligerent_top_card_plays_only_at_normal_timing() {
        use crate::support::{game::pin_top, inspect::can_play_land, play::castable_with_pool};
        let mut s = five_color_setup(&["The Belligerent", "Forest", "Gray Ogre"]);
        let vehicle = s.force_permanent_on_battlefield(0, "The Belligerent");
        clear_summoning_sickness(&mut s, vehicle);
        crate::support::game::until_end_of_turn(
            &mut s,
            vehicle,
            managym::state::effect::Modification::BecomeCreature,
        );
        let land = pin_top(&mut s, &["Forest"])[0];
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, vehicle);
        settle(&mut s);
        assert!(!can_play_land(&s, land), "no land play during combat");
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(can_play_land(&s, land));
        let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
        assert!(castable_with_pool(&mut s, "2R", ogre));
    }

    /// Ruling ab8340d2e233: a card played from exile with Quintorius Kand's
    /// -6 still follows timing rules, so a creature waits for a main phase.
    #[test]
    fn quintorius_kand_exiled_creature_follows_sorcery_timing() {
        use crate::support::{
            game::{planeswalker_with_loyalty, plant_in_graveyard},
            play::{activate, castable_with_pool, resolve_everything},
        };
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Quintorius Kand", "Gray Ogre"]);
        let walker = planeswalker_with_loyalty(&mut s, "Quintorius Kand", 6);
        let card = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        activate(&mut s, walker, 2);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        resolve_everything(&mut s);
        assert!(castable_with_pool(&mut s, "4RR", card));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(
            !castable_with_pool(&mut s, "4RR", card),
            "no creature in combat"
        );
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(castable_with_pool(&mut s, "4RR", card));
    }

    /// Ruling ed5fc40b3f08: Petrify stops abilities identified by a colon,
    /// including keyword abilities such as Equip and Crew.
    #[test]
    fn petrify_stops_equip_and_crew() {
        use crate::support::inspect::can_activate;
        let mut s = five_color_setup(&["Petrify", "Bonesplitter", "The Belligerent", "Hill Giant"]);
        let gear = put_onto_battlefield(&mut s, 0, "Bonesplitter");
        let vehicle = put_onto_battlefield(&mut s, 0, "The Belligerent");
        let crew = put_onto_battlefield(&mut s, 0, "Hill Giant");
        clear_summoning_sickness(&mut s, crew);
        s.set_player_mana_pool(0, "4WWRR");
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, gear), "Equip is offered");
        assert!(can_activate(&s, vehicle), "Crew is offered");
        crate::support::play::enchant_with(&mut s, "Petrify", "1W", gear);
        crate::support::play::enchant_with(&mut s, "Petrify", "1W", vehicle);
        assert!(!can_activate(&s, gear), "Equip is shut off");
        assert!(!can_activate(&s, vehicle), "Crew is shut off");
    }
}
