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

/// A Map token explores through its `{1}, {T}, sacrifice` ability at sorcery
/// speed (CR 701.44a, 111.10s): a land on top goes to hand with no counter;
/// a nonland gets a counter, and the player may bin it or leave it on top.
fn map_explore(top: &str, bin: bool) -> (Scenario, PermanentId, ObjectId) {
    use crate::support::game::pin_top;
    use crate::support::inspect::permanent_named;
    use crate::support::play::{activate_first, enter_and_settle};
    let mut s = five_color_setup(&["Spyglass Siren", top]);
    let siren = enter_and_settle(&mut s, "Spyglass Siren");
    let siren = permanent_of(&s, siren).unwrap();
    let pinned = pin_top(&mut s, &[top])[0];
    let map = permanent_named(&s, "Map Token");
    activate_first(&mut s, map);
    assert!(s.choose_target(Target::Permanent(siren)));
    settle_to_choice(&mut s, bin);
    (s, siren, pinned)
}

/// Drive to the next priority window with an empty stack, taking the explored
/// nonland card into the graveyard when `accept` and declining otherwise
/// (CR 701.44a); every other choice takes its first offer.
fn settle_to_choice(s: &mut Scenario, accept: bool) {
    for _ in 0..30 {
        let space = s.action_space();
        if space.kind == ActionSpaceKind::Priority && s.game().state.stack_objects.is_empty() {
            return;
        }
        let decline = space
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }));
        let i = match decline {
            Some(d) if !accept => d,
            _ => 0,
        };
        s.step_action(i);
    }
    panic!("did not settle");
}

#[test]
fn spyglass_siren_creates_a_map_and_a_land_explored_goes_to_hand() {
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;
    let (s, siren, land) = map_explore("Forest", false);
    assert_eq!(counters_of(&s, siren, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(zone_of(&s, land), Some(ZoneType::Hand));
}

#[test]
fn explore_nonland_adds_a_counter_and_may_leave_the_card_on_top() {
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;
    let (s, siren, card) = map_explore("Gray Ogre", false);
    assert_eq!(counters_of(&s, siren, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Library));
}

#[test]
fn explore_nonland_may_put_the_card_into_the_graveyard() {
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;
    let (s, siren, card) = map_explore("Gray Ogre", true);
    assert_eq!(counters_of(&s, siren, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Amalia explores when her controller gains life and, at exactly 20 power
/// (here reached by the explore counter itself), destroys every other creature
/// while surviving herself.
#[test]
fn amalia_explores_on_lifegain_and_wipes_others_at_exactly_twenty_power() {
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
    set_counters(&mut s, amalia, CounterKind::PlusOnePlusOne, 17);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    pin_top(&mut s, &["Gray Ogre"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    enter_and_settle(&mut s, "Gray Ogre");
    settle_to_choice(&mut s, false);
    assert_eq!(counters_of(&s, amalia, CounterKind::PlusOnePlusOne), 18);
    assert!(s.game().state.permanents[amalia].is_some());
    assert!(s.game().state.permanents[ogre].is_none());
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
    s.pass_priority();
    s.pass_priority();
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
    s.step_action(0);
    settle(&mut s);
    assert_eq!(counters_of(&s, amalia, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, bystander, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(zone_of(&s, pinned), Some(ZoneType::Graveyard));
}

/// Past 20 power nothing is destroyed.
#[test]
fn amalia_does_not_wipe_above_twenty_power() {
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
    set_counters(&mut s, amalia, CounterKind::PlusOnePlusOne, 18);
    enter_and_settle(&mut s, "Prosperous Innkeeper");
    pin_top(&mut s, &["Gray Ogre"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    enter_and_settle(&mut s, "Gray Ogre");
    settle_to_choice(&mut s, false);
    assert!(s.game().state.permanents[ogre].is_some());
}

/// Sentinel creates a Map when it enters.
#[test]
fn sentinel_of_the_nameless_city_creates_a_map_on_entering() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_setup(&["Sentinel of the Nameless City"]);
    enter_and_settle(&mut s, "Sentinel of the Nameless City");
    assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
}

/// Sentinel also creates a Map whenever it attacks.
#[test]
fn sentinel_of_the_nameless_city_creates_a_map_when_it_attacks() {
    use crate::support::game::clear_summoning_sickness;
    use crate::support::play::{attack_with, enter_and_settle};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Sentinel of the Nameless City"]);
    let sentinel = enter_and_settle(&mut s, "Sentinel of the Nameless City");
    let sentinel = permanent_of(&s, sentinel).unwrap();
    assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    clear_summoning_sickness(&mut s, sentinel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, sentinel);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 2);
}

/// CR 111.10s: the Map's ability is sorcery-speed, so it is not offered on
/// the opponent's turn.
#[test]
fn a_map_token_explores_only_at_sorcery_speed() {
    use crate::support::inspect::permanent_named;
    use crate::support::play::{enter_and_settle, offers_ability};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Spyglass Siren"]);
    enter_and_settle(&mut s, "Spyglass Siren");
    let map = permanent_named(&s, "Map Token");
    assert!(
        offers_ability(&mut s, map, 0),
        "own main phase, empty stack"
    );
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!offers_ability(&mut s, map, 0), "opponent's turn");
}

/// The Map is sacrificed as a cost: if its target creature is gone by
/// resolution nothing is revealed and nothing explores.
#[test]
fn a_map_whose_target_left_the_battlefield_does_not_explore() {
    use crate::support::game::{move_card, pin_top};
    use crate::support::inspect::{permanent_named, zone_of};
    use crate::support::play::{activate_first, enter_and_settle};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Spyglass Siren", "Forest"]);
    let siren = enter_and_settle(&mut s, "Spyglass Siren");
    let siren_permanent = permanent_of(&s, siren).unwrap();
    let pinned = pin_top(&mut s, &["Forest"])[0];
    let map = permanent_named(&s, "Map Token");
    activate_first(&mut s, map);
    assert!(s.choose_target(Target::Permanent(siren_permanent)));
    move_card(&mut s, siren, ZoneType::Graveyard);
    settle_to_choice(&mut s, false);
    assert_eq!(zone_of(&s, pinned), Some(ZoneType::Library));
    assert!(s.battlefield_permanents_named(0, "Map Token").is_empty());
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
        let mut scries = 0;
        for _ in 0..30 {
            match s.action_space().kind {
                ActionSpaceKind::Scry => {
                    scries += 1;
                    choose(
                        &mut s,
                        |a| matches!(a, Action::ScryCard { to_bottom, .. } if *to_bottom == bottom),
                    );
                }
                _ if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        assert_eq!(scries, 1);
        assert_eq!(library_top(&s, 0), cards[if bottom { 1 } else { 0 }]);
        let treasures = s.battlefield_permanents_named(0, "Treasure Token");
        assert_eq!(treasures.len(), 1);
        assert!(!tapped(&s, treasures[0]));
        assert!(s
            .battlefield_permanents_named(0, "Greedy Freebooter")
            .is_empty());
    }
}

/// An explore that leaves a nonland card on top reveals the same card when
/// the creature explores again immediately.
#[test]
fn exploring_twice_reveals_the_card_left_on_top_again() {
    use crate::support::game::pin_top;
    use crate::support::inspect::library_top;
    use crate::support::play::{activate_first, enter_and_settle};
    let mut s = five_color_setup(&[
        "Spyglass Siren",
        "Sentinel of the Nameless City",
        "Gray Ogre",
    ]);
    let siren = enter_and_settle(&mut s, "Spyglass Siren");
    let siren = permanent_of(&s, siren).unwrap();
    enter_and_settle(&mut s, "Sentinel of the Nameless City");
    let pinned = pin_top(&mut s, &["Gray Ogre"])[0];
    s.set_player_mana_pool(0, "2");
    let maps = s.battlefield_permanents_named(0, "Map Token");
    assert_eq!(maps.len(), 2);
    for map in maps {
        activate_first(&mut s, map);
        assert!(s.choose_target(Target::Permanent(siren)));
        settle_to_choice(&mut s, false);
        assert_eq!(library_top(&s, 0), now(&s, pinned), "left on top");
    }
    assert_eq!(counters_of(&s, siren, CounterKind::PlusOnePlusOne), 2);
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
    settle_to_choice(&mut s, false);
    assert_eq!(zone_of(&s, amalia), Some(ZoneType::Graveyard));
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "power 20 as last known"
    );
}
