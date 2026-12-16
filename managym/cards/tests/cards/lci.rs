//! Tests for cards filed in `src/lci.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::observed,
    play::{cast, settle},
};
use crate::support::{
    game::{force_new_card_in_hand, plant_in_graveyard, Scenario},
    inspect::{counters_of, now, permanent_of, tapped},
    play::choose,
};
use managym::state::{
    card::{CardType, Keyword},
    game_object::Target,
    mana::Color,
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::{
        game_object::{ObjectId, PermanentId},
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
    assert_eq!(view.subtypes, vec!["Skeleton".to_string()]);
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
        play::{activate, choose_mode, offers_ability, pass_until},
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
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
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
        play::{activate, offers_ability, pass_until},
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
    assert_eq!(zone_of(&s, now(&s, plains)), Some(ZoneType::Exile));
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

/// Get Lost destroys the target, and *its* controller (not the caster)
/// creates two Map tokens.
#[test]
fn get_lost_destroys_and_gives_its_controller_two_maps() {
    use crate::support::{
        inspect::zone_of,
        play::{pass_until, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let wurm_object = s.game().state.permanents[wurm].as_ref().unwrap().object;
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_ne!(zone_of(&s, wurm_object), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(1, "Map Token").len(), 2);
    assert!(s.battlefield_permanents_named(0, "Map Token").is_empty());
}

/// An indestructible target survives Get Lost's destroy, yet its controller
/// still creates the two Map tokens (the sentence is not conditional on the
/// destruction).
#[test]
fn get_lost_on_an_indestructible_creature_still_gives_two_maps() {
    use crate::support::play::{pass_until, spend_colorless};

    let mut s = five_color_setup(&["Get Lost", "Predator Ooze"]);
    let ooze = s.force_permanent_on_battlefield(1, "Predator Ooze");
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ooze)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Predator Ooze").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Map Token").len(), 2);
}

/// Get Lost whose target left before resolution fizzles (CR 608.2b): nothing
/// is destroyed and no Map token is created.
#[test]
fn get_lost_fizzles_and_creates_no_maps_when_its_target_is_gone() {
    use crate::support::play::{cast_card, pass_until, spend_colorless};
    use crate::support::game::force_new_card_in_hand;

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Unsummon"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(wurm)));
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

/// A Map token explores its target creature (CR 701.40a): a land goes to
/// hand with no counter; a nonland gives a +1/+1 counter and may be binned;
/// an empty library still gives the counter and offers no bin choice
/// (CR 701.40b); it is sorcery-speed only and sacrifices itself.
#[test]
fn map_token_explores_a_target_creature() {
    use crate::support::{
        game::{pin_library_top, shorten_library},
        inspect::zone_of,
        play::{activate, choose_mode, offers_ability, pass_until, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    for case in ["bin", "keep", "land", "empty"] {
        let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Gray Ogre", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let victim = s.force_permanent_on_battlefield(0, "Craw Wurm");
        cast(&mut s, "Get Lost");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        let maps = s.battlefield_permanents_named(0, "Map Token");
        assert_eq!(maps.len(), 2);
        let top = match case {
            "land" => Some(pin_library_top(&mut s, 0, &["Forest"])[0]),
            "empty" => {
                shorten_library(&mut s, 0, 0);
                None
            }
            _ => Some(pin_library_top(&mut s, 0, &["Craw Wurm"])[0]),
        };
        assert!(offers_ability(&mut s, maps[0], 0));
        activate(&mut s, maps[0], 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        let counters =
            |s: &crate::support::game::Scenario| counters_of(s, ogre, CounterKind::PlusOnePlusOne);
        match case {
            "land" => {
                settle(&mut s);
                assert_eq!(zone_of(&s, top.unwrap()), Some(ZoneType::Hand));
                assert_eq!(counters(&s), 0);
            }
            "empty" => {
                settle(&mut s);
                assert_eq!(counters(&s), 1, "the counter without a bin choice");
            }
            _ => {
                pass_until(&mut s, ActionSpaceKind::Modal);
                choose_mode(&mut s, if case == "bin" { 0 } else { 1 });
                settle(&mut s);
                assert_eq!(counters(&s), 1);
                let expected = if case == "bin" {
                    ZoneType::Graveyard
                } else {
                    ZoneType::Library
                };
                assert_eq!(zone_of(&s, top.unwrap()), Some(expected), "{case}");
            }
        }
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }
}

/// Ruling 2023-11-10: a creature that explores twice in a row, keeping the
/// nonland card on top, reveals that same card again and gets a second counter.
#[test]
fn repeated_map_explores_reveal_the_same_kept_nonland_card() {
    use crate::support::{
        game::pin_library_top,
        inspect::zone_of,
        play::{activate, choose_mode, pass_until, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let victim = s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    let maps = s.battlefield_permanents_named(0, "Map Token");
    assert_eq!(maps.len(), 2);
    let top = pin_library_top(&mut s, 0, &["Craw Wurm"])[0];
    for map in maps {
        activate(&mut s, map, 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
    }
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
}

/// CR 701.44a: exploring with an empty library reveals no card, so the
/// creature gets a +1/+1 counter and nothing else happens.
#[test]
fn map_explore_with_an_empty_library_adds_a_counter() {
    use crate::support::{
        game::shorten_library,
        play::{activate, pass_until, spend_colorless},
    };

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let victim = s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    let map = s.battlefield_permanents_named(0, "Map Token")[0];
    shorten_library(&mut s, 0, 0);
    activate(&mut s, map, 0);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
}

/// The Map token's explore is sorcery-speed: not offered while a spell is on
/// the stack or on the opponent's turn, offered again in an empty main phase.
#[test]
fn map_token_activates_only_at_sorcery_speed() {
    use crate::support::play::{offers_ability, pass_until, spend_colorless};

    let mut s = five_color_setup(&["Get Lost", "Craw Wurm", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let victim = s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast(&mut s, "Get Lost");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    let map = s.battlefield_permanents_named(0, "Map Token")[0];
    assert!(offers_ability(&mut s, map, 0));

    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    assert!(!offers_ability(&mut s, map, 0), "a spell is on the stack");
    settle(&mut s);
    s.set_player_mana_pool(0, "1");
    assert!(offers_ability(&mut s, map, 0));

    s.advance_until(
        |s| s.active_player() == 1 && s.current_step() == managym::flow::turn::StepKind::Main,
        "failed to reach the opponent's main phase".into(),
    );
    assert!(
        !offers_ability(&mut s, map, 0),
        "not on the opponent's turn"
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
