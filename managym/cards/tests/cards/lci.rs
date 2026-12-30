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

/// Equips `gear` (ability `index`) to `target`, paying `mana` from the pool.
fn equip_with(s: &mut Scenario, gear: PermanentId, index: usize, mana: &str, target: PermanentId) {
    use crate::support::play::{activate, settle};
    s.set_player_mana_pool(0, mana);
    activate(s, gear, index);
    assert!(s.choose_target(Target::Permanent(target)));
    crate::support::play::pay_rest(s);
    settle(s);
}

/// Indestructible, +1/+1, and the equipped creature's attack makes a Treasure.
#[test]
fn diamond_pick_axe_is_indestructible_pumps_and_treasures_on_attack() {
    use crate::support::play::{enter_and_settle, resolve_everything};
    use managym::flow::turn::StepKind;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Diamond Pick-Axe", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let axe = enter_and_settle(&mut s, "Diamond Pick-Axe");
    let axe = crate::support::inspect::permanent_of(&s, axe).unwrap();
    assert!(s
        .game()
        .characteristics(axe)
        .keywords
        .has(Keyword::Indestructible));
    equip_with(&mut s, axe, 0, "2", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, wurm);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

use crate::support::game::five_color_unfunded_setup;
use crate::support::play::attack_with;

/// Flash, 6 damage to an opposing creature on entering, and cycling {2}.
#[test]
fn runaway_boulder_hits_an_opposing_creature_and_cycles() {
    use crate::support::play::{enter_until_target, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&["Runaway Boulder", "Craw Wurm"]);
    let mine = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Runaway Boulder");
    assert!(!s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(s.game().state.permanents[theirs].is_none());
    assert!(s.game().state.permanents[mine].is_some());
}

#[test]
fn runaway_boulder_can_be_cast_on_the_opponents_turn() {
    use crate::support::play::castable_with_pool;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Runaway Boulder", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.pass_priority();
    assert_eq!(s.active_player(), 1);
    let card = force_new_card_in_hand(&mut s, 0, "Runaway Boulder");
    assert!(castable_with_pool(&mut s, "6", card));
}

#[test]
fn runaway_boulder_cycles() {
    use crate::support::play::choose;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Runaway Boulder", "Forest"]);
    let card = force_new_card_in_hand(&mut s, 0, "Runaway Boulder");
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
    );
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, card),
        Some(managym::state::zone::ZoneType::Graveyard)
    );
}

/// Flash; entering attaches it to a creature you control, +2/+2.
#[test]
fn malamet_scythe_attaches_on_entering_and_pumps() {
    use crate::support::play::enter_until_target;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Malamet Scythe", "Craw Wurm"]);
    let mine = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Malamet Scythe");
    assert!(!s.choose_target(Target::Permanent(theirs)));
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(mine).pt(), (8, 6));
}

/// Deathtouch on its controller's turn, reach on the opponent's, for any
/// equipped creature.
#[test]
fn hunters_blowgun_swaps_deathtouch_for_reach_by_turn() {
    use crate::support::play::enter_and_settle;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Hunter's Blowgun", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let gear = enter_and_settle(&mut s, "Hunter's Blowgun");
    let gear = crate::support::inspect::permanent_of(&s, gear).unwrap();
    equip_with(&mut s, gear, 0, "2", wurm);
    let c = s.game().characteristics(wurm);
    assert_eq!(c.pt(), (7, 5));
    assert!(c.keywords.has(Keyword::Deathtouch) && !c.keywords.has(Keyword::Reach));
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Upkeep);
    let c = s.game().characteristics(wurm);
    assert!(c.keywords.has(Keyword::Reach) && !c.keywords.has(Keyword::Deathtouch));
}

/// Equip Pirate {1} only offers Pirates; Equip {2} offers any creature; the
/// equipped creature loots when it attacks.
#[test]
fn pirate_hat_equips_pirates_cheaply_and_loots_on_attack() {
    use crate::support::play::{activate, enter_and_settle, resolve_everything};
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Pirate Hat",
        "Craw Wurm",
        "Keen Buccaneer",
    ]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let pirate = s.force_permanent_on_battlefield(0, "Keen Buccaneer");
    let hat = enter_and_settle(&mut s, "Pirate Hat");
    let hat = crate::support::inspect::permanent_of(&s, hat).unwrap();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, hat, 0);
    assert!(
        !s.choose_target(Target::Permanent(wurm)),
        "Craw Wurm is not a Pirate"
    );
    assert!(s.choose_target(Target::Permanent(pirate)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(pirate).pt(), (3, 4));
    crate::support::game::clear_summoning_sickness(&mut s, pirate);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    let library = s.zone_size(0, ZoneType::Library);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    attack_with(&mut s, pirate);
    resolve_everything(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 1);
}

/// The Equip {2} ability offers any creature you control.
#[test]
fn pirate_hat_equip_two_attaches_to_any_creature() {
    use crate::support::play::enter_and_settle;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Pirate Hat", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let hat = enter_and_settle(&mut s, "Pirate Hat");
    let hat = crate::support::inspect::permanent_of(&s, hat).unwrap();
    equip_with(&mut s, hat, 1, "2", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// Draws and loses 1 life on entering and when put into a graveyard.
#[test]
fn mephitic_draught_draws_on_entering_and_on_leaving_the_battlefield() {
    use crate::support::play::enter_and_settle;
    use managym::state::zone::ZoneType;
    let mut s =
        crate::support::game::five_color_unfunded_setup(&["Mephitic Draught", "Disenchant"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let draught = enter_and_settle(&mut s, "Mephitic Draught");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    s.assert_life(0, 19);
    let draught = crate::support::inspect::permanent_of(&s, draught).unwrap();
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(draught)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    s.assert_life(0, 18);
}

/// Two Gnome artifact tokens on entering; {W}, sacrifice: gain 3 life.
#[test]
fn tinkers_tote_makes_two_gnomes_and_sacrifices_for_three_life() {
    use crate::support::play::{activate, enter_and_settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&["Tinker's Tote"]);
    let tote = enter_and_settle(&mut s, "Tinker's Tote");
    let tote = crate::support::inspect::permanent_of(&s, tote).unwrap();
    assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 2);
    s.set_player_mana_pool(0, "W");
    activate(&mut s, tote, 0);
    settle(&mut s);
    s.assert_life(0, 23);
    assert!(s.game().state.permanents[tote].is_none());
}

/// {5}, exile from the graveyard: Discover 5 at sorcery speed; the Treasure
/// also taps and sacrifices on the battlefield for one mana.
#[test]
fn buried_treasure_discovers_five_from_the_graveyard() {
    use crate::support::game::{pin_top, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::activate_card;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Buried Treasure", "Disenchant"]);
    let card = plant_in_graveyard(&mut s, 0, "Buried Treasure");
    let top = pin_top(&mut s, &["Disenchant"]);
    s.set_player_mana_pool(0, "5");
    activate_card(&mut s, card, 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    // Disenchant has no target, so discover hands it over.
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
}

#[test]
fn buried_treasure_taps_for_one_mana_of_any_color() {
    use crate::support::play::activate_named;
    let mut s = five_color_unfunded_setup(&["Buried Treasure", "Prophetic Prism"]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(0, "Prophetic Prism");
    let treasure = s.force_permanent_on_battlefield(0, "Buried Treasure");
    s.set_player_mana_pool(0, "0");
    activate_named(&mut s, "Prophetic Prism", 0);
    activate_named(&mut s, "Buried Treasure", 0);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 4, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[treasure].is_none());
}

/// At your end step, descended: a +1/+1 counter on target creature you
/// control; no descent, no trigger; sacrificing makes the 4/3 flyer.
#[test]
fn canonized_in_blood_counters_a_creature_only_after_descent() {
    use crate::support::game::move_from_library;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    for descend in [false, true] {
        let mut s = five_color_setup(&["Canonized in Blood", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Canonized in Blood");
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.advance_to_active_step(0, StepKind::Main);
        if descend {
            move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, wurm, CounterKind::PlusOnePlusOne),
            i32::from(descend)
        );
    }
}

#[test]
fn canonized_in_blood_sacrifices_for_a_vampire_demon() {
    use crate::support::play::activate;
    let mut s = five_color_unfunded_setup(&["Canonized in Blood"]);
    let id = s.force_permanent_on_battlefield(0, "Canonized in Blood");
    s.set_player_mana_pool(0, "5BB");
    activate(&mut s, id, 0);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    let demons = s.battlefield_permanents_named(0, "Vampire Demon Token");
    assert_eq!(demons.len(), 1);
    assert_eq!(s.game().characteristics(demons[0]).pt(), (4, 3));
    assert!(s
        .game()
        .characteristics(demons[0])
        .keywords
        .has(Keyword::Flying));
}

/// Crew 1; attacking makes a Treasure.
#[test]
fn careening_mine_cart_makes_a_treasure_when_it_attacks() {
    use crate::support::play::{activate, resolve_everything};
    let mut s = five_color_unfunded_setup(&["Careening Mine Cart", "Gray Ogre"]);
    let cart = s.force_permanent_on_battlefield(0, "Careening Mine Cart");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    crate::support::game::clear_summoning_sickness(&mut s, cart);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, cart, 0);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, cart);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Combat damage to you hands the Ball to the attacker's controller, untapped.
#[test]
fn contested_game_ball_changes_hands_when_you_are_dealt_combat_damage() {
    use crate::support::game::clear_summoning_sickness;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Contested Game Ball", "Gray Ogre"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    crate::support::play::resolve_everything(&mut s);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    let held = s.game().state.permanents[ball].as_ref().unwrap();
    assert_eq!(held.controller, PlayerId(1));
    assert!(!tapped(&s, ball));
}

/// {2},{T}: draw and a point counter; the fifth sacrifices it for a Treasure.
#[test]
fn contested_game_ball_sacrifices_on_the_fifth_point_counter() {
    use crate::support::game::set_counters;
    use crate::support::play::activate;
    let mut s = five_color_unfunded_setup(&["Contested Game Ball", "Forest"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    set_counters(&mut s, ball, CounterKind::Point, 4);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ball, 0);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ball].is_none());
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn contested_game_ball_keeps_count_below_five() {
    use crate::support::play::activate;
    let mut s = five_color_unfunded_setup(&["Contested Game Ball", "Forest"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ball, 0);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, ball, CounterKind::Point), 1);
}

/// Skeletons get +1/+0 and haste; entering makes a 2/2 Skeleton Pirate; after
/// descent the end step may pay 1 life to bounce it.
#[test]
fn corpses_of_the_lost_makes_a_hasty_skeleton_and_bounces_after_descent() {
    use crate::support::game::move_from_library;
    use crate::support::play::enter_and_settle;
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Corpses of the Lost", "Gray Ogre"]);
    let corpses = enter_and_settle(&mut s, "Corpses of the Lost");
    let skeletons = s.battlefield_permanents_named(0, "Skeleton Pirate Token");
    assert_eq!(skeletons.len(), 1);
    let c = s.game().characteristics(skeletons[0]);
    assert_eq!(c.pt(), (3, 2));
    assert!(c.keywords.has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    s.assert_life(0, 19);
    assert_eq!(
        crate::support::inspect::zone_of(&s, now(&s, corpses)),
        Some(ZoneType::Hand)
    );
}

/// Four artifacts transform it; its entering triggers the pump.
#[test]
fn dowsing_device_transforms_with_four_artifacts() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_unfunded_setup(&["Dowsing Device", "Craw Wurm", "Tinker's Tote"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Tinker's Tote");
    }
    enter_and_settle(&mut s, "Dowsing Device");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Geode Grotto").len(), 1);
    assert_eq!(s.game().characteristics(wurm).pt(), (6, 4));
}

/// Enters with two +1/+1 counters, and moves one onto a creature at sorcery speed.
#[test]
fn explorers_cache_enters_with_counters_and_moves_one() {
    use crate::support::play::{activate, enter_and_settle};
    let mut s = five_color_unfunded_setup(&["Explorer's Cache", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let cache = enter_and_settle(&mut s, "Explorer's Cache");
    let cache = permanent_of(&s, cache).unwrap();
    assert_eq!(counters_of(&s, cache, CounterKind::PlusOnePlusOne), 2);
    activate(&mut s, cache, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(counters_of(&s, cache, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 1);
}

/// A creature with a +1/+1 counter dying grows the Cache; one without does not.
#[test]
fn explorers_cache_grows_when_a_countered_creature_dies() {
    use crate::support::game::set_counters;
    use managym::state::zone::ZoneType;
    for counter in [false, true] {
        let mut s = five_color_unfunded_setup(&["Explorer's Cache", "Craw Wurm"]);
        let cache = s.force_permanent_on_battlefield(0, "Explorer's Cache");
        set_counters(&mut s, cache, CounterKind::PlusOnePlusOne, 2);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        if counter {
            set_counters(&mut s, wurm, CounterKind::PlusOnePlusOne, 1);
        }
        let object = s.game().state.permanents[wurm].as_ref().unwrap().object;
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        crate::support::play::resolve_everything(&mut s);
        assert_eq!(
            counters_of(&s, cache, CounterKind::PlusOnePlusOne),
            2 + i32::from(counter)
        );
    }
}

/// The equipped creature may look at the top of its controller's library and
/// explores when it attacks.
#[test]
fn glowcap_lantern_grants_top_look_and_explore() {
    use crate::support::play::{enter_and_settle, resolve_everything};
    let mut s = five_color_unfunded_setup(&["Glowcap Lantern", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let lantern = enter_and_settle(&mut s, "Glowcap Lantern");
    let lantern = permanent_of(&s, lantern).unwrap();
    equip_with(&mut s, lantern, 0, "2", wurm);
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    crate::support::game::pin_top(&mut s, &["Forest"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    attack_with(&mut s, wurm);
    resolve_everything(&mut s);
    // The revealed Forest is a land, so it goes to hand rather than a counter.
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 1
    );
}

/// Look at the top two: one to hand, the other to the graveyard.
#[test]
fn orazca_puzzle_door_splits_the_top_two() {
    use crate::support::game::pin_top;
    use crate::support::play::activate;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Orazca Puzzle-Door", "Forest", "Craw Wurm"]);
    let door = s.force_permanent_on_battlefield(0, "Orazca Puzzle-Door");
    pin_top(&mut s, &["Forest", "Craw Wurm"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, door, 0);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[door].is_none());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 2); // door + one card
}

/// Attacking: only a creature that crewed this Schooner is explore's target.
#[test]
fn subterranean_schooner_explores_the_creature_that_crewed_it() {
    use crate::support::play::{activate, resolve_everything};
    let mut s =
        five_color_unfunded_setup(&["Subterranean Schooner", "Gray Ogre", "Craw Wurm", "Forest"]);
    let ship = s.force_permanent_on_battlefield(0, "Subterranean Schooner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let _bystander = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    crate::support::game::clear_summoning_sickness(&mut s, ship);
    crate::support::game::pin_top(&mut s, &["Forest"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, ship, 0);
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    attack_with(&mut s, ship);
    resolve_everything(&mut s);
    // The Ogre is the only creature that crewed the Schooner: the revealed
    // Forest is a land, so it goes to hand.
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 1
    );
}

/// Explore's creature is the one that crewed the Schooner, not a bystander:
/// a nonland top card puts the +1/+1 counter on the crew member alone.
#[test]
fn subterranean_schooner_cannot_explore_a_creature_that_did_not_crew() {
    use crate::support::play::{activate, resolve_everything};
    let mut s =
        five_color_unfunded_setup(&["Subterranean Schooner", "Gray Ogre", "Craw Wurm", "Forest"]);
    let ship = s.force_permanent_on_battlefield(0, "Subterranean Schooner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bystander = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    crate::support::game::clear_summoning_sickness(&mut s, ship);
    crate::support::game::pin_top(&mut s, &["Craw Wurm"]);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, ship, 0);
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, ship);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, bystander, CounterKind::PlusOnePlusOne), 0);
}

/// Equipped creature has reach and "{2},{T}: Tap target artifact or creature".
#[test]
fn swashbucklers_whip_grants_reach_and_a_tap_ability() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_unfunded_setup(&["Swashbuckler's Whip", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let whip = enter_and_settle(&mut s, "Swashbuckler's Whip");
    let whip = permanent_of(&s, whip).unwrap();
    let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
    equip_with(&mut s, whip, 0, "1", ogre);
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Reach));
    crate::support::game::clear_summoning_sickness(&mut s, ogre);
    s.set_player_mana_pool(0, "2");
    crate::support::play::activate(&mut s, ogre, 0);
    assert!(s.choose_target(Target::Permanent(victim)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, victim));
}

/// CR 701.21a, 602.2b: the equipped creature taps and the Hammer's
/// controller sacrifices the Hammer to destroy an artifact or enchantment.
#[test]
fn deconstruction_hammer_sacrifices_itself_to_destroy_an_artifact() {
    use crate::support::play::{activate, enter_and_settle, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Deconstruction Hammer",
        "Craw Wurm",
        "Pirate Hat",
    ]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    let hat = s.force_permanent_on_battlefield(1, "Pirate Hat");
    let hammer = enter_and_settle(&mut s, "Deconstruction Hammer");
    let hammer = permanent_of(&s, hammer).unwrap();
    equip_with(&mut s, hammer, 0, "1", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
    s.set_player_mana_pool(0, "3");
    activate(&mut s, wurm, 0);
    assert!(s.choose_target(Target::Permanent(hat)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, wurm));
    assert!(s
        .battlefield_permanents_named(0, "Deconstruction Hammer")
        .is_empty());
    assert!(s.battlefield_permanents_named(1, "Pirate Hat").is_empty());
}

/// Attack trigger: sacrificing the Torch is optional, and the reflexive
/// 2 damage comes from the equipped creature after the sacrifice.
#[test]
fn sunfire_torch_sacrifices_on_attack_for_two_damage_and_may_decline() {
    use crate::support::play::enter_and_settle;
    for accept in [true, false] {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Sunfire Torch", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        crate::support::game::clear_summoning_sickness(&mut s, wurm);
        let torch = enter_and_settle(&mut s, "Sunfire Torch");
        let torch = permanent_of(&s, torch).unwrap();
        equip_with(&mut s, torch, 0, "1", wurm);
        assert_eq!(s.game().characteristics(wurm).pt(), (7, 4));
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, wurm);
        for _ in 0..20 {
            match s.action_space().kind {
                ActionSpaceKind::Modal => {
                    crate::support::play::choose_mode(&mut s, usize::from(!accept))
                }
                ActionSpaceKind::ChooseTarget => crate::support::play::target_opponent(&mut s),
                _ if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
                {
                    break
                }
                _ => s.pass_priority(),
            }
        }
        let torches = s.battlefield_permanents_named(0, "Sunfire Torch").len();
        assert_eq!(torches, usize::from(!accept));
        if accept {
            s.assert_life(1, 18);
        }
    }
}

/// CR 118.3, 702.6a: "Equip—Pay {3} or discard a card": either branch
/// attaches, and the branch not taken costs nothing.
#[test]
fn bloodthorn_flail_equips_by_paying_three_or_discarding() {
    use crate::support::play::{activate, enter_and_settle, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Bloodthorn Flail",
        "Craw Wurm",
        "Pirate Hat",
    ]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
    let flail = permanent_of(&s, flail).unwrap();
    let hat = force_new_card_in_hand(&mut s, 0, "Pirate Hat");
    activate(&mut s, flail, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    crate::support::play::choose_mode(&mut s, 1);
    crate::support::play::select_card(&mut s, hat);
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (8, 5));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 0);
}

/// CR 601.2f, 702.6a: an equip cost reduction lowers the mana branch of
/// "Pay {3} or discard a card" ({3} - {2} = {1}): one of three lands is spent.
#[test]
fn bloodthorn_flail_mana_branch_takes_equip_cost_reductions() {
    use crate::support::play::{activate, enter_and_settle, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Bloodthorn Flail",
        "Dwarven Mauler",
        "Plains",
    ]);
    let mauler = s.force_permanent_on_battlefield(0, "Dwarven Mauler");
    let lands: Vec<_> = (0..3)
        .map(|_| {
            let land = s.force_permanent_on_battlefield(0, "Plains");
            crate::support::game::clear_summoning_sickness(&mut s, land);
            land
        })
        .collect();
    let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
    let flail = permanent_of(&s, flail).unwrap();
    let before = s.game().characteristics(mauler).pt();
    activate(&mut s, flail, 0);
    assert!(s.choose_target(Target::Permanent(mauler)));
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.game().characteristics(mauler).pt().0, before.0 + 2);
    let untapped = lands
        .iter()
        .filter(|land| !s.game().state.permanents[**land].as_ref().unwrap().tapped)
        .count();
    assert_eq!(untapped, 2, "the reduced branch costs {{1}}");
}

/// CR 601.2f, 702.6a: with an empty hand and one land, the reduced {1}
/// branch is the only way to pay, so equip is still offered.
#[test]
fn bloodthorn_flail_is_offered_when_only_a_mana_branch_is_affordable() {
    use crate::support::play::{enter_and_settle, offers_ability};
    use managym::state::zone::ZoneType;
    // {3} unreduced needs three lands; a Mauler's reduction leaves {1}.
    for (mauler, lands, offered) in [
        (false, 3, true),
        (false, 2, false),
        (true, 1, true),
        (true, 0, false),
    ] {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Bloodthorn Flail",
            "Dwarven Mauler",
            "Plains",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(
            0,
            if mauler {
                "Dwarven Mauler"
            } else {
                "Craw Wurm"
            },
        );
        for _ in 0..lands {
            let land = s.force_permanent_on_battlefield(0, "Plains");
            crate::support::game::clear_summoning_sickness(&mut s, land);
        }
        let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
        let flail = permanent_of(&s, flail).unwrap();
        for card in crate::support::inspect::hand(&s, 0) {
            crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        }
        assert_eq!(
            offers_ability(&mut s, flail, 0),
            offered,
            "mauler {mauler}, lands {lands}"
        );
    }
}

/// CR 601.2f, 702.6a: an untargeted reduction (Zirda's {2} less, at least one
/// mana) lowers the mana branch of "Pay {3} or discard a card" to {1}.
#[test]
fn bloodthorn_flail_mana_branch_takes_untargeted_cost_reductions() {
    use crate::support::play::{enter_and_settle, offers_ability};
    for (zirda, offered) in [(false, false), (true, true)] {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Bloodthorn Flail",
            "Zirda, the Dawnwaker",
            "Plains",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        if zirda {
            s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
        }
        let land = s.force_permanent_on_battlefield(0, "Plains");
        crate::support::game::clear_summoning_sickness(&mut s, land);
        let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
        let flail = permanent_of(&s, flail).unwrap();
        for card in crate::support::inspect::hand(&s, 0) {
            crate::support::game::move_card(
                &mut s,
                card,
                managym::state::zone::ZoneType::Graveyard,
            );
        }
        assert_eq!(offers_ability(&mut s, flail, 0), offered, "zirda {zirda}");
    }
}

/// CR 601.2h, 106.3: Bat Colony makes a Bat for each mana a Cave produced to
/// cast it, however the rest of the cost was paid.
#[test]
fn bat_colony_makes_a_bat_for_each_mana_from_a_cave_spent_to_cast_it() {
    use crate::support::play::{cast, pay_rest, settle, tap_for_mana};
    for (caves, expected) in [(0usize, 0usize), (1, 1), (2, 2)] {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Bat Colony",
            "Pit of Offerings",
            "Plains",
        ]);
        let plains = s.force_permanent_on_battlefield(0, "Plains");
        let mut lands = vec![plains];
        for _ in 0..caves {
            lands.push(s.force_permanent_on_battlefield(0, "Pit of Offerings"));
        }
        while lands.len() < 3 {
            lands.push(s.force_permanent_on_battlefield(0, "Plains"));
        }
        for land in &lands {
            crate::support::game::clear_summoning_sickness(&mut s, *land);
        }
        cast(&mut s, "Bat Colony");
        for land in &lands {
            if s.game().pending_choice.is_none() && s.game().state.suspended_decision.is_none() {
                break;
            }
            tap_for_mana(&mut s, *land);
        }
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Bat Colony").len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Bat Token").len(),
            expected,
            "{caves} Caves"
        );
    }
}

/// CR 400.7d: a Bat Colony that was never cast spent no mana.
#[test]
fn bat_colony_put_onto_the_battlefield_makes_no_bats() {
    let mut s = crate::support::game::five_color_unfunded_setup(&["Bat Colony"]);
    s.force_permanent_on_battlefield(0, "Bat Colony");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Bat Token").is_empty());
}

/// Whenever a Cave you control enters, a +1/+1 counter on a creature you control.
#[test]
fn bat_colony_puts_a_counter_when_a_cave_enters() {
    use crate::support::play::{play_land, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Bat Colony",
        "Pit of Offerings",
        "Craw Wurm",
    ]);
    s.force_permanent_on_battlefield(0, "Bat Colony");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    play_land(&mut s, "Pit of Offerings");
    for _ in 0..8 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                s.choose_target(Target::Permanent(wurm));
            }
            _ if s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            _ => s.pass_priority(),
        }
    }
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// CR 120.4a, 603.2c: excess noncombat damage to creatures your opponents
/// control makes one Treasure per damage batch.
#[test]
fn magmatic_galleon_makes_one_treasure_for_excess_damage_in_a_batch() {
    use crate::support::play::{cast, pay_rest, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Magmatic Galleon",
        "Pyroclasm",
        "Lightning Strike",
        "Llanowar Elves",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Magmatic Galleon");
    let treasures = |s: &Scenario| s.battlefield_permanents_named(0, "Treasure Token").len();

    // Exactly lethal (3 damage to a 3/3) is no excess.
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Lightning Strike");
    assert!(s.choose_target(Target::Permanent(giant)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert_eq!(treasures(&s), 0);

    // Two simultaneously dealt excess (2 damage to 1/1s) is one Treasure.
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Pyroclasm");
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
    assert_eq!(treasures(&s), 1);
}

/// Excess damage to your own creature, or entering with a lethal hit, counts
/// only for opposing creatures: the ETB hit on a 6/4 Wurm exceeds lethal by 1.
#[test]
fn magmatic_galleon_entering_excess_damage_triggers_itself_but_own_creatures_do_not() {
    use crate::support::play::{enter_until_target, settle};
    let mut s = crate::support::game::five_color_unfunded_setup(&["Magmatic Galleon", "Craw Wurm"]);
    let mine = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Magmatic Galleon");
    assert!(!s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(s.game().state.permanents[theirs].is_none());
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Excess combat damage to an opposing creature, and excess noncombat damage
/// to your own creature, make no Treasure (CR 120.4a).
#[test]
fn magmatic_galleon_ignores_combat_excess_and_own_creature_excess() {
    use crate::support::play::{attack_with, cast, pay_rest, settle};
    use managym::flow::turn::StepKind;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Magmatic Galleon",
        "Pyroclasm",
        "Craw Wurm",
        "Llanowar Elves",
    ]);
    s.force_permanent_on_battlefield(0, "Magmatic Galleon");
    let treasures = |s: &Scenario| s.battlefield_permanents_named(0, "Treasure Token").len();
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    s.force_permanent_on_battlefield(1, "Llanowar Elves");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, wurm);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(s
        .battlefield_permanents_named(1, "Llanowar Elves")
        .is_empty());
    assert_eq!(treasures(&s), 0, "combat damage is not noncombat");

    let mine = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Pyroclasm");
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[mine].is_none());
    assert_eq!(treasures(&s), 0, "your own creature does not count");
}

const FOUNDRY_DECK: [&str; 6] = [
    "Fabrication Foundry",
    "Myr Retriever",
    "Tinker's Tote",
    "Sol Ring",
    "Scrap Trawler",
    "Chromatic Sphere",
];

fn offered_modes(s: &mut Scenario) -> Vec<usize> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(usize::from(*mode)),
            _ => None,
        })
        .collect()
}

/// X is a sum some nonempty set of other artifacts makes: MV 2 and MV 3
/// give 2, 3 and 5 (CR 107.1c, 602.2b), never 0, 1 or 4.
#[test]
fn fabrication_foundry_offers_only_subset_sums_as_x() {
    use crate::support::play::activate;
    let mut s = crate::support::game::five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    s.force_permanent_on_battlefield(0, "Myr Retriever");
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&mut s), vec![2, 3, 5]);
}

fn select_object(s: &mut Scenario, object: ObjectId) {
    choose(
        s,
        |a| matches!(a, Action::SelectCard { object: o, .. } if *o == object),
    );
}

fn selectable(s: &mut Scenario) -> Vec<ObjectId> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::SelectCard { object, .. } => Some(*object),
            _ => None,
        })
        .collect()
}

/// Exiling both artifacts for X = 5 returns an artifact card with mana value
/// 5 or less; the payer finishes only at the exact total, and the first pick
/// leaves only the artifacts that can still complete it.
#[test]
fn fabrication_foundry_exiles_artifacts_totalling_x_and_returns_a_card() {
    use crate::support::inspect::zone_of;
    use crate::support::play::activate;
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let myr = s.force_permanent_on_battlefield(0, "Myr Retriever");
    let tote = s.force_permanent_on_battlefield(0, "Tinker's Tote");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let [myr, tote] = [myr, tote].map(|id| s.game().state.permanents[id].as_ref().unwrap().object);
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 5, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    assert_eq!(selectable(&mut s).len(), 2);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    select_object(&mut s, myr);
    assert_eq!(selectable(&mut s), vec![tote]);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    select_object(&mut s, tote);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, myr)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, tote)), Some(ZoneType::Exile));
    assert!(tapped(&s, foundry));
}

/// The Foundry cannot exile itself, and with no other artifact it is not
/// offered; X may not exceed the target's reach (the card must cost X or less).
#[test]
fn fabrication_foundry_needs_another_artifact_and_a_sorcery_window() {
    use crate::support::play::offers_ability;
    let mut s = crate::support::game::five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "2W");
    assert!(!offers_ability(&mut s, foundry, 1));
    s.force_permanent_on_battlefield(0, "Myr Retriever");
    assert!(offers_ability(&mut s, foundry, 1));
    s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "2W");
    assert!(!offers_ability(&mut s, foundry, 1), "sorcery timing");
}

/// The Foundry's {W} may be spent only on artifact spells and abilities of
/// artifact sources (CR 106.6): it pays for an artifact spell, not a white one.
#[test]
fn fabrication_foundry_mana_is_restricted_to_artifacts() {
    use crate::support::play::castable;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Fabrication Foundry",
        "Chromatic Sphere",
        "Savannah Lions",
    ]);
    s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let sphere = force_new_card_in_hand(&mut s, 0, "Chromatic Sphere");
    let lions = force_new_card_in_hand(&mut s, 0, "Savannah Lions");
    assert!(castable(&mut s, sphere), "an artifact spell takes it");
    assert!(!castable(&mut s, lions), "a nonartifact spell does not");
}

/// X = 0 is a real total when a mana value 0 artifact exists (CR 107.1c).
#[test]
fn fabrication_foundry_exiles_a_mana_value_zero_artifact_for_x_zero() {
    use crate::support::inspect::zone_of;
    use crate::support::play::activate;
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Fabrication Foundry",
        "Mox Jet",
        "Sol Ring",
    ]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let mox = s.force_permanent_on_battlefield(0, "Mox Jet");
    let mox = s.game().state.permanents[mox].as_ref().unwrap().object;
    let ring = plant_in_graveyard(&mut s, 0, "Mox Jet");
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&mut s), vec![0]);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_object(&mut s, mox);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Exile));
}

/// CR 601.2g-h: mana abilities are activated before costs are paid, so the
/// only white source can be tapped for the Foundry's own {W} and then exiled
/// as the cost.
#[test]
fn fabrication_foundry_exiles_the_artifact_that_just_paid_its_mana() {
    use crate::support::inspect::zone_of;
    use crate::support::play::activate;
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Fabrication Foundry",
        "Mox Pearl",
        "Mox Jet",
    ]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let pearl = s.force_permanent_on_battlefield(0, "Mox Pearl");
    let pearl = s.game().state.permanents[pearl].as_ref().unwrap().object;
    let jet = plant_in_graveyard(&mut s, 0, "Mox Jet");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, foundry, 1);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_object(&mut s, pearl);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, pearl)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, jet)), Some(ZoneType::Battlefield));
}

/// CR 601.2g-h: a Treasure sacrificed for the Foundry's {W} cannot also be
/// exiled for its X, so with only the Treasure to exile the ability is not
/// offered, and with a Mox beside it only the Mox may be picked.
#[test]
fn fabrication_foundry_reserves_a_treasure_needed_for_its_mana() {
    use crate::support::play::{activate, offers_ability};
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Fabrication Foundry",
        "Mox Jet",
        "Sol Ring",
    ]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", managym::state::game_object::PlayerId(0))
        .unwrap();
    let treasure = s.game().state.permanents[treasure].as_ref().unwrap().object;
    s.set_player_mana_pool(0, "2");
    assert!(!offers_ability(&mut s, foundry, 1));
    let jet = s.force_permanent_on_battlefield(0, "Mox Jet");
    let jet = s.game().state.permanents[jet].as_ref().unwrap().object;
    plant_in_graveyard(&mut s, 0, "Mox Jet");
    assert!(offers_ability(&mut s, foundry, 1), "{:?}", s.action_space());
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&mut s), vec![0]);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    let picks = selectable(&mut s);
    assert!(
        picks.contains(&jet) && !picks.contains(&treasure),
        "{picks:?}"
    );
}

/// Stress shape: a board past any subset-search bound still checks the mana
/// first (CR 601.2g-h).
#[test]
fn fabrication_foundry_with_many_artifacts_and_no_mana_is_not_offered() {
    use crate::support::play::offers_ability;
    let mut s = crate::support::game::five_color_unfunded_setup(&["Fabrication Foundry"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    for _ in 0..17 {
        s.game_mut()
            .create_token("token.clue", managym::state::game_object::PlayerId(0))
            .unwrap();
    }
    assert!(!offers_ability(&mut s, foundry, 1));
}

/// The lone Treasure paying for the mana stays reserved on a big board.
#[test]
fn fabrication_foundry_reserves_a_treasure_among_many_artifacts() {
    use crate::support::play::{activate, offers_ability};
    let mut s =
        crate::support::game::five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    for _ in 0..16 {
        s.game_mut()
            .create_token("token.clue", managym::state::game_object::PlayerId(0))
            .unwrap();
    }
    let treasure = s
        .game_mut()
        .create_token("token.treasure", managym::state::game_object::PlayerId(0))
        .unwrap();
    let treasure = s.game().state.permanents[treasure].as_ref().unwrap().object;
    s.set_player_mana_pool(0, "2");
    plant_in_graveyard(&mut s, 0, "Mox Jet");
    assert!(offers_ability(&mut s, foundry, 1), "{:?}", s.action_space());
    activate(&mut s, foundry, 1);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    assert!(!selectable(&mut s).contains(&treasure));
}

/// With no source of {W} besides the Mox that is exiled for it and no pool,
/// the Foundry is not offered.
#[test]
fn fabrication_foundry_is_not_offered_without_white_mana() {
    use crate::support::play::offers_ability;
    let mut s =
        crate::support::game::five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    s.force_permanent_on_battlefield(0, "Mox Jet");
    plant_in_graveyard(&mut s, 0, "Mox Jet");
    s.set_player_mana_pool(0, "2");
    assert!(!offers_ability(&mut s, foundry, 1));
}

/// Both seats can observe and encode a decision mid-way through the exile
/// payment, with the chosen artifacts shown as paid.
#[test]
fn fabrication_foundry_payment_projects_to_observation_and_policy_input() {
    use crate::support::play::activate;
    use managym::agent::observation::Observation;
    let mut s = crate::support::game::five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let myr = s.force_permanent_on_battlefield(0, "Myr Retriever");
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    let myr = s.game().state.permanents[myr].as_ref().unwrap().object;
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 5, .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_object(&mut s, myr);
    s.game().capture_decision(PlayerId(0), 0).unwrap();
    for viewer in [PlayerId(0), PlayerId(1)] {
        let json = Observation::for_player(s.game(), viewer).to_json();
        assert!(
            json.contains("exile") || json.contains("Exile"),
            "{viewer:?}"
        );
    }
}

/// Craft (CR 702.167a): exile the source and one material, then return the
/// source transformed. Idol of the Deep King's Craft is ability 0.
mod craft {
    use super::*;
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate, enter_and_settle, offers_ability};
    use managym::state::zone::ZoneType;

    const DECK: [&str; 7] = [
        "Idol of the Deep King",
        "Sol Ring",
        "Mox Jet",
        "Myr Retriever",
        "Craw Wurm",
        "Island",
        "Mountain",
    ];

    fn object(s: &Scenario, id: PermanentId) -> ObjectId {
        s.game().state.permanents[id].as_ref().unwrap().object
    }

    /// Craft `source`'s ability `index` paying `pool`, exiling `material`.
    fn craft(s: &mut Scenario, source: PermanentId, index: usize, pool: &str, material: ObjectId) {
        s.set_player_mana_pool(0, pool);
        activate(s, source, index);
        select_object(s, material);
        settle(s);
    }

    /// The Idol and its material both leave for exile; the Idol returns as
    /// Sovereign's Macuahuitl under its owner's control, untapped and new.
    #[test]
    fn graveyard_material_returns_the_card_transformed() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let idol_card = object(&s, idol);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let mox = plant_in_graveyard(&mut s, 0, "Mox Jet");
        s.set_player_mana_pool(0, "2R");
        activate(&mut s, idol, 0);
        let offered = selectable(&mut s);
        assert_eq!(offered.len(), 2, "the Idol is not its own material");
        assert!(!offered.contains(&idol_card));
        select_object(&mut s, mox);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Exile));
        assert!(s.game().state.permanents[ring].is_some());
        assert!(s.game().state.permanents[idol].is_none());
        let macuahuitl = s.battlefield_permanents_named(0, "Sovereign's Macuahuitl");
        assert_eq!(macuahuitl.len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Idol of the Deep King")
                .len(),
            0
        );
    }

    #[test]
    fn battlefield_material_is_exiled() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = object(&s, ring);
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        craft(&mut s, idol, 0, "2R", ring_card);
        assert!(s.game().state.permanents[ring].is_none());
        assert_eq!(zone_of(&s, now(&s, ring_card)), Some(ZoneType::Exile));
        assert_eq!(
            s.battlefield_permanents_named(0, "Sovereign's Macuahuitl")
                .len(),
            1
        );
    }

    /// CR 111.7: an exiled token ceases to exist, so no card sits in exile.
    #[test]
    fn a_token_material_ceases_to_exist() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let treasure = s
            .game_mut()
            .create_token("token.treasure", managym::state::game_object::PlayerId(0))
            .unwrap();
        let treasure_object = object(&s, treasure);
        craft(&mut s, idol, 0, "2R", treasure_object);
        assert!(s.game().state.permanents[treasure].is_none());
        assert_eq!(
            s.zone_size(0, ZoneType::Exile),
            0,
            "the token left nothing in exile"
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Sovereign's Macuahuitl")
                .len(),
            1
        );
    }

    /// Without another artifact the Craft is not offered; the Idol alone
    /// cannot be its own material (CR 702.167a "another").
    #[test]
    fn craft_needs_a_material_and_a_sorcery_window() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        s.set_player_mana_pool(0, "2R");
        assert!(!offers_ability(&mut s, idol, 0));
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        assert!(offers_ability(&mut s, idol, 0));
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        s.set_player_mana_pool(0, "2R");
        assert!(!offers_ability(&mut s, idol, 0));
    }

    /// Material alone is not payment: with no mana, Craft is never offered.
    #[test]
    fn craft_is_not_offered_without_mana() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        s.force_permanent_on_battlefield(0, "Mox Jet");
        assert!(!offers_ability(&mut s, idol, 0));
        plant_in_graveyard(&mut s, 0, "Myr Retriever");
        assert!(!offers_ability(&mut s, idol, 0));
    }

    /// CR 601.2g-h: the only Treasure cannot be sacrificed for the Craft's
    /// {R} and also be its material, so the ability is not offered.
    #[test]
    fn craft_does_not_offer_a_treasure_needed_for_its_mana() {
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        s.game_mut()
            .create_token("token.treasure", managym::state::game_object::PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, "2");
        assert!(!offers_ability(&mut s, idol, 0));
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        assert!(offers_ability(&mut s, idol, 0));
    }

    /// Craft with Island: an Island card from the graveyard or an Island you
    /// control, never another land.
    #[test]
    fn waterlogged_hulk_crafts_with_an_island() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Waterlogged Hulk",
            "Island",
            "Mountain",
        ]);
        let hulk = s.force_permanent_on_battlefield(0, "Waterlogged Hulk");
        s.force_permanent_on_battlefield(0, "Mountain");
        s.set_player_mana_pool(0, "3U");
        assert!(!offers_ability(&mut s, hulk, 1));
        let island = plant_in_graveyard(&mut s, 0, "Island");
        craft(&mut s, hulk, 1, "3U", island);
        assert_eq!(
            s.battlefield_permanents_named(0, "Watertight Gondola")
                .len(),
            1
        );
    }

    /// CR 712.14: a copy of a Craft artifact is not a transforming
    /// double-faced card, so exiled as its own cost it stays in exile.
    #[test]
    fn a_non_dfc_copy_stays_in_exile() {
        use crate::support::play::{cast, pay_rest, resolve_top, spend_colorless};
        use managym::state::game_object::Target;
        let mut deck = DECK.to_vec();
        deck.push("Phyrexian Metamorph");
        let mut s = crate::support::game::five_color_unfunded_setup(&deck);
        let idol = s.force_permanent_on_battlefield(1, "Idol of the Deep King");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = object(&s, ring);
        s.set_player_mana_pool(0, "3U");
        cast(&mut s, "Phyrexian Metamorph");
        spend_colorless(&mut s);
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(idol)));
        settle(&mut s);
        let copy = s.battlefield_permanents_named(0, "Idol of the Deep King")[0];
        craft(&mut s, copy, 0, "2R", ring_card);
        assert!(s.game().state.permanents[copy].is_none());
        assert!(s
            .battlefield_permanents_named(0, "Sovereign's Macuahuitl")
            .is_empty());
        assert!(
            s.zone_size(0, ZoneType::Exile) >= 2,
            "copy card and material stay exiled"
        );
    }

    /// The Blade makes each opponent sacrifice; crafting it with a creature
    /// returns Consuming Sepulcher, which drains at the upkeep.
    #[test]
    fn tithing_blade_crafts_with_a_creature_and_drains() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Tithing Blade", "Craw Wurm"]);
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_and_settle(&mut s, "Tithing Blade");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 0);
        let blade = s.battlefield_permanents_named(0, "Tithing Blade")[0];
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let wurm_object = object(&s, wurm);
        craft(&mut s, blade, 0, "4B", wurm_object);
        assert_eq!(
            s.battlefield_permanents_named(0, "Consuming Sepulcher")
                .len(),
            1
        );
    }

    /// Craft the front of `name` using a Sol Ring as the material and
    /// return the back face's permanent.
    fn crafted(
        name: &str,
        index: usize,
        pool: &str,
        back: &str,
        extra: &[&str],
    ) -> (Scenario, PermanentId) {
        let mut deck = vec![name, "Sol Ring", "Craw Wurm"];
        deck.extend_from_slice(extra);
        let mut s = crate::support::game::five_color_unfunded_setup(&deck);
        let front = s.force_permanent_on_battlefield(0, name);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring = object(&s, ring);
        craft(&mut s, front, index, pool, ring);
        let back = s.battlefield_permanents_named(0, back)[0];
        (s, back)
    }

    /// Four net counters would not fit: it enters with three, spends one
    /// to tap another nonland permanent, which then cannot activate while
    /// it stays tapped (CR 611.2b).
    #[test]
    fn braided_net_locks_the_permanent_it_taps() {
        use crate::support::play::enter_and_settle;
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Braided Net",
            "Sunfire Torch",
            "Craw Wurm",
        ]);
        let torch = s.force_permanent_on_battlefield(0, "Sunfire Torch");
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        let net = enter_and_settle(&mut s, "Braided Net");
        let net = permanent_of(&s, net).unwrap();
        assert_eq!(counters_of(&s, net, CounterKind::Net), 3);
        s.set_player_mana_pool(0, "1");
        assert!(offers_ability(&mut s, torch, 0));
        activate(&mut s, net, 0);
        assert!(s.choose_target(Target::Permanent(torch)));
        settle(&mut s);
        assert_eq!(counters_of(&s, net, CounterKind::Net), 2);
        assert!(tapped(&s, torch));
        assert!(
            !offers_ability(&mut s, torch, 0),
            "its abilities are locked while tapped"
        );
    }

    #[test]
    fn braided_net_crafts_into_a_quipu_that_draws_per_artifact() {
        let (mut s, quipu) = crafted("Braided Net", 1, "1U", "Braided Quipu", &["Island"]);
        s.set_player_mana_pool(0, "3U");
        let hand = s.zone_size(0, ZoneType::Hand);
        let quipu_card = object(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + 1,
            "one artifact: the Quipu"
        );
        assert_eq!(zone_of(&s, now(&s, quipu_card)), Some(ZoneType::Library));
    }

    #[test]
    fn clay_fired_bricks_fetch_a_plains_and_craft_into_kiln() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Clay-Fired Bricks",
            "Plains",
            "Sol Ring",
        ]);
        let life = s.life(0);
        let bricks = enter_and_settle(&mut s, "Clay-Fired Bricks");
        settle(&mut s);
        assert_eq!(s.life(0), life + 2);
        let bricks = permanent_of(&s, bricks).unwrap();
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring = object(&s, ring);
        craft(&mut s, bricks, 0, "5WW", ring);
        let _ = s.battlefield_permanents_named(0, "Cosmium Kiln")[0];
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 2);
        let gnome = s.battlefield_permanents_named(0, "Gnome Token")[0];
        assert_eq!(s.game().characteristics(gnome).pt(), (2, 2));
    }

    #[test]
    fn dire_flail_becomes_a_blunderbuss_that_sacrifices_for_damage() {
        let (mut s, gun) = crafted(
            "Dire Flail",
            1,
            "3RR",
            "Dire Blunderbuss",
            &["Tinker's Tote"],
        );
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, gun, 0);
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(wurm).pt(), (9, 4));
        let _ = theirs;
    }

    #[test]
    fn idol_ping_and_macuahuitl_attach() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Idol of the Deep King",
            "Craw Wurm",
        ]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        crate::support::play::enter_until_target(&mut s, "Idol of the Deep King");
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 2);
        let (mut s, macuahuitl) = crafted(
            "Idol of the Deep King",
            0,
            "2R",
            "Sovereign's Macuahuitl",
            &[],
        );
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let _ = wurm;
        assert!(s.game().state.permanents[macuahuitl].is_some());
    }

    #[test]
    fn lodestone_needle_stuns_and_compass_explores() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Lodestone Needle", "Craw Wurm"]);
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        crate::support::play::enter_until_target(&mut s, "Lodestone Needle");
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert!(tapped(&s, theirs));
        assert_eq!(counters_of(&s, theirs, CounterKind::Stun), 2);
        let (mut s, compass) = crafted("Lodestone Needle", 0, "2U", "Guidestone Compass", &[]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, compass, 0);
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert!(tapped(&s, compass));
    }

    #[test]
    fn master_guide_mural_makes_a_golem_and_manufactory_needs_an_artifact_entering() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Master's Guide-Mural", "Sol Ring"]);
        enter_and_settle(&mut s, "Master's Guide-Mural");
        settle(&mut s);
        let golems = s.battlefield_permanents_named(0, "Golem Token");
        assert_eq!(golems.len(), 1);
        assert_eq!(s.game().characteristics(golems[0]).pt(), (4, 4));
        let (mut s, factory) = crafted(
            "Master's Guide-Mural",
            0,
            "4WWU",
            "Master's Manufactory",
            &[],
        );
        assert!(
            offers_ability(&mut s, factory, 0),
            "the Manufactory itself entered this turn"
        );
    }

    #[test]
    fn sawblades_hit_a_tapped_creature_and_chariot_crews() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Spring-Loaded Sawblades",
            "Craw Wurm",
        ]);
        let untapped = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let _ = untapped;
        let (mut s, chariot) = crafted(
            "Spring-Loaded Sawblades",
            0,
            "3W",
            "Bladewheel Chariot",
            &["Mox Jet"],
        );
        assert_eq!(s.game().characteristics(chariot).pt(), (5, 5));
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        crate::support::game::clear_summoning_sickness(&mut s, wurm);
        assert!(
            offers_ability(&mut s, chariot, 1),
            "crew 1 with an untapped creature"
        );
        assert!(
            !offers_ability(&mut s, chariot, 0),
            "only one other untapped artifact"
        );
        activate(&mut s, chariot, 1);
        settle(&mut s);
        assert!(tapped(&s, wurm), "the crew creature is tapped");
        assert!(
            s.game()
                .characteristics(chariot)
                .types
                .types
                .contains(&CardType::Creature),
            "crewed Vehicle is an artifact creature"
        );
    }

    #[test]
    fn waterlogged_gondola_is_a_vigilant_four_four_vehicle() {
        let mut s =
            crate::support::game::five_color_unfunded_setup(&["Waterlogged Hulk", "Island"]);
        let hulk = s.force_permanent_on_battlefield(0, "Waterlogged Hulk");
        let island = plant_in_graveyard(&mut s, 0, "Island");
        craft(&mut s, hulk, 1, "3U", island);
        let gondola = s.battlefield_permanents_named(0, "Watertight Gondola")[0];
        assert!(s
            .game()
            .characteristics(gondola)
            .keywords
            .has(Keyword::Vigilance));
        assert_eq!(s.game().characteristics(gondola).pt(), (4, 4));
    }

    /// The draw counts every artifact you control as the ability resolves,
    /// and the Quipu lands third from the top of its owner's library.
    #[test]
    fn braided_quipu_draws_per_artifact_and_returns_third_from_top() {
        let (mut s, quipu) = crafted(
            "Braided Net",
            1,
            "1U",
            "Braided Quipu",
            &["Island", "Mox Jet"],
        );
        s.force_permanent_on_battlefield(0, "Sol Ring");
        s.force_permanent_on_battlefield(0, "Mox Jet");
        s.set_player_mana_pool(0, "3U");
        let hand = s.zone_size(0, ZoneType::Hand);
        let quipu_card = object(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 3);
        let library = crate::support::inspect::library(&s, 0);
        let at = library.iter().position(|o| *o == now(&s, quipu_card));
        assert_eq!(
            at,
            Some(library.len() - 3),
            "the library lists its bottom first"
        );
    }

    /// Guidestone Compass explores a creature you control: a nonland puts a
    /// +1/+1 counter on it; it is sorcery-speed and cannot target an
    /// opponent's creature.
    #[test]
    fn guidestone_compass_explores_only_your_creature_at_sorcery_speed() {
        let (mut s, compass) = crafted("Lodestone Needle", 0, "2U", "Guidestone Compass", &[]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        crate::support::game::pin_library_top(&mut s, 0, &["Craw Wurm"]);
        s.set_player_mana_pool(0, "1");
        activate(&mut s, compass, 0);
        assert!(!s.choose_target(Target::Permanent(theirs)));
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, theirs, CounterKind::PlusOnePlusOne), 0);
        s.advance_to_step(managym::flow::turn::StepKind::BeginningOfCombat);
        s.set_player_mana_pool(0, "1");
        assert!(!offers_ability(&mut s, compass, 0));
    }

    #[test]
    fn guidestone_compass_explore_puts_a_land_in_hand() {
        let (mut s, compass) = crafted("Lodestone Needle", 0, "2U", "Guidestone Compass", &[]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let top = crate::support::game::pin_library_top(&mut s, 0, &["Island"])[0];
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "1");
        activate(&mut s, compass, 0);
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Hand));
    }

    /// Equip the Blunderbuss to your Craw Wurm (9/4) and attack with a spare
    /// Sol Ring; `accept` answers the "you may sacrifice" prompt.
    fn blunderbuss_attack(accept: bool) -> (Scenario, PermanentId, PermanentId) {
        use managym::agent::action::ActionSpaceKind;
        let (mut s, gun) = crafted("Dire Flail", 1, "3RR", "Dire Blunderbuss", &[]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let spare = s.force_permanent_on_battlefield(0, "Sol Ring");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        equip_with(&mut s, gun, 0, "1", wurm);
        crate::support::game::clear_summoning_sickness(&mut s, wurm);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, wurm);
        let spare_card = object(&s, spare);
        for _ in 0..30 {
            match s.action_space().kind {
                ActionSpaceKind::LookAndSelect if accept => select_object(&mut s, spare_card),
                ActionSpaceKind::LookAndSelect => {
                    crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }))
                }
                ActionSpaceKind::Modal => {
                    crate::support::play::choose_mode(&mut s, usize::from(!accept))
                }
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(theirs)))
                }
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        (s, spare, theirs)
    }

    /// Sacrificing another artifact deals damage equal to the attacker's
    /// power (9) to target creature; the Blunderbuss is never the sacrifice.
    #[test]
    fn dire_blunderbuss_attack_sacrifices_an_artifact_to_deal_power_damage() {
        let (s, spare, theirs) = blunderbuss_attack(true);
        assert!(
            s.game().state.permanents[spare].is_none(),
            "Sol Ring sacrificed"
        );
        assert!(!s
            .battlefield_permanents_named(0, "Dire Blunderbuss")
            .is_empty());
        assert!(
            s.game().state.permanents[theirs].is_none(),
            "9 damage kills a 6/4"
        );
    }

    #[test]
    fn dire_blunderbuss_attack_declined_sacrifices_and_damages_nothing() {
        let (s, spare, theirs) = blunderbuss_attack(false);
        assert!(s.game().state.permanents[spare].is_some());
        assert_eq!(
            s.game().state.permanents[theirs].as_ref().unwrap().damage,
            0
        );
    }

    /// A tapped nonland permanent is still a legal target; its abilities
    /// stay locked and the Net spends its counter.
    #[test]
    fn braided_net_may_target_a_permanent_that_is_already_tapped() {
        use crate::support::play::enter_and_settle;
        let mut s = crate::support::game::five_color_unfunded_setup(&["Braided Net", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.game_mut().state.permanents[wurm].as_mut().unwrap().tapped = true;
        let net = enter_and_settle(&mut s, "Braided Net");
        let net = permanent_of(&s, net).unwrap();
        activate(&mut s, net, 0);
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(counters_of(&s, net, CounterKind::Net), 2);
        assert!(tapped(&s, wurm));
    }

    /// CR 712.8a: back in the library the card is its front face again.
    #[test]
    fn braided_quipu_returns_to_the_library_as_braided_net() {
        let (mut s, quipu) = crafted("Braided Net", 1, "1U", "Braided Quipu", &["Island"]);
        s.set_player_mana_pool(0, "3U");
        let card = object(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        let back = now(&s, card);
        assert_eq!(zone_of(&s, back), Some(ZoneType::Library));
        crate::support::game::move_card(&mut s, back, ZoneType::Battlefield);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Braided Net").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Braided Quipu")
            .is_empty());
    }

    /// With two or fewer cards left after drawing, the Quipu goes to the
    /// bottom instead of third from the top.
    #[test]
    fn braided_quipu_goes_to_the_bottom_of_a_short_library() {
        let (mut s, quipu) = crafted("Braided Net", 1, "1U", "Braided Quipu", &["Island"]);
        while crate::support::inspect::library(&s, 0).len() > 3 {
            let bottom = crate::support::inspect::library(&s, 0)[0];
            crate::support::game::move_card(&mut s, bottom, ZoneType::Graveyard);
        }
        s.set_player_mana_pool(0, "3U");
        let card = object(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        let library = crate::support::inspect::library(&s, 0);
        assert_eq!(library.len(), 3, "one draw from three, then the Quipu");
        assert_eq!(library[0], now(&s, card), "the bottom is listed first");
    }

    /// The Manufactory ignores what became of the artifact that entered.
    #[test]
    fn masters_manufactory_works_after_the_entered_artifact_left() {
        use crate::support::play::enter_and_settle;
        use managym::flow::turn::StepKind;
        let (mut s, factory) = crafted(
            "Master's Guide-Mural",
            0,
            "4WWU",
            "Master's Manufactory",
            &["Tinker's Tote"],
        );
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!offers_ability(&mut s, factory, 0), "nothing entered yet");
        let tote = enter_and_settle(&mut s, "Tinker's Tote");
        crate::support::game::move_card(&mut s, tote, ZoneType::Graveyard);
        settle(&mut s);
        let golems = s.battlefield_permanents_named(0, "Golem Token").len();
        activate(&mut s, factory, 0);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Golem Token").len(),
            golems + 1
        );
    }

    /// Attack with the Blunderbuss's wielder, sacrifice Sol Ring, choose the
    /// target, then stop with the reflexive trigger on the stack.
    fn blunderbuss_reflexive(creature: &str) -> (Scenario, PermanentId, PermanentId) {
        let mut deck = vec!["Dire Flail", "Sol Ring", "Craw Wurm"];
        deck.push(creature);
        let mut s = crate::support::game::five_color_unfunded_setup(&deck);
        let front = s.force_permanent_on_battlefield(0, "Dire Flail");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring = object(&s, ring);
        craft(&mut s, front, 1, "3RR", ring);
        let gun = s.battlefield_permanents_named(0, "Dire Blunderbuss")[0];
        let holder = s.force_permanent_on_battlefield(0, creature);
        let spare = s.force_permanent_on_battlefield(0, "Sol Ring");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        equip_with(&mut s, gun, 0, "1", holder);
        crate::support::game::clear_summoning_sickness(&mut s, holder);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, holder);
        let spare_card = object(&s, spare);
        for _ in 0..30 {
            match s.action_space().kind {
                ActionSpaceKind::LookAndSelect => select_object(&mut s, spare_card),
                ActionSpaceKind::Modal => crate::support::play::choose_mode(&mut s, 0),
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Permanent(theirs)));
                    break;
                }
                _ => s.pass_priority(),
            }
        }
        (s, holder, theirs)
    }

    /// CR 608.2h: the reflexive ability uses the wielder's last-known power.
    #[test]
    fn dire_blunderbuss_damage_uses_the_wielders_last_known_power() {
        let (mut s, holder, theirs) = blunderbuss_reflexive("Craw Wurm");
        let card = object(&s, holder);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        crate::support::play::resolve_everything(&mut s);
        assert!(
            s.game().state.permanents[theirs].is_none(),
            "9 damage from the departed wielder kills a 6/4"
        );
    }

    /// CR 702.15a: a lifelink wielder that left still gains its controller life.
    #[test]
    fn dire_blunderbuss_damage_from_a_departed_lifelinker_gains_life() {
        let (mut s, holder, theirs) = blunderbuss_reflexive("Vampire Nighthawk");
        let power = s.game().characteristics(holder).pt().0;
        let life = s.life(0);
        let card = object(&s, holder);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        crate::support::play::resolve_everything(&mut s);
        assert!(s.game().state.permanents[theirs].is_none());
        assert_eq!(s.life(0), life + power);
    }

    const DECK_GONDOLA: [&str; 6] = [
        "Waterlogged Hulk",
        "Island",
        "Mountain",
        "Sol Ring",
        "Mox Jet",
        "Craw Wurm",
    ];

    /// Descend 8: with the Gondola crewed and attacking, an opponent's
    /// creature may block it until eight permanent cards are in your graveyard.
    fn gondola_blockable(graveyard: usize) -> bool {
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = crate::support::game::five_color_unfunded_setup(&DECK_GONDOLA);
        let hulk = s.force_permanent_on_battlefield(0, "Waterlogged Hulk");
        let island = plant_in_graveyard(&mut s, 0, "Island");
        craft(&mut s, hulk, 1, "3U", island);
        let gondola = s.battlefield_permanents_named(0, "Watertight Gondola")[0];
        for i in 0..graveyard {
            plant_in_graveyard(
                &mut s,
                0,
                ["Sol Ring", "Mox Jet", "Mountain", "Island"][i % 4],
            );
        }
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        crate::support::game::clear_summoning_sickness(&mut s, wurm);
        crate::support::game::clear_summoning_sickness(&mut s, gondola);
        activate(&mut s, gondola, 0);
        settle(&mut s);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, gondola);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                break;
            }
            s.pass_priority();
        }
        s.action_space().kind == ActionSpaceKind::DeclareBlocker
            && s.action_space().actions.iter().any(|a| {
                matches!(a, Action::DeclareBlocker { attacker: Some(attacker), .. } if *attacker == gondola)
            })
    }

    #[test]
    fn gondola_is_unblockable_only_from_eight_permanent_cards_in_the_graveyard() {
        assert!(gondola_blockable(7), "seven: blockable");
        assert!(!gondola_blockable(8), "eight: can't be blocked");
    }
}

/// CR 603.2c: one batch of combat damage triggers the Ball once.
#[test]
fn contested_game_ball_triggers_once_per_damage_batch() {
    use crate::support::game::clear_summoning_sickness;
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Contested Game Ball", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Contested Game Ball");
    let ogres = [(); 2].map(|_| {
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        ogre
    });
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    crate::support::play::attack_with_group(&mut s, &ogres);
    for _ in 0..12 {
        if !s.game().state.stack_objects.is_empty() || !s.game().state.pending_triggers.is_empty() {
            break;
        }
        s.pass_priority();
    }
    let waiting = s.game().state.stack_objects.len() + s.game().state.pending_triggers.len();
    assert_eq!(waiting, 1);
}

/// The five-counter check happens only as the activated ability resolves.
#[test]
fn contested_game_ball_ignores_point_counters_put_on_it_elsewhere() {
    use crate::support::game::set_counters;
    let mut s = five_color_unfunded_setup(&["Contested Game Ball", "Forest"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    set_counters(&mut s, ball, CounterKind::Point, 5);
    settle(&mut s);
    assert!(s.game().state.permanents[ball].is_some());
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// CR 101.2, 701.21a: a Hammer that can't be sacrificed can't pay its own
/// sacrifice cost, so the granted ability is not offered.
#[test]
fn deconstruction_hammer_that_cant_be_sacrificed_grants_nothing_usable() {
    use crate::support::game::until_end_of_turn;
    use crate::support::play::offers_ability;
    use managym::state::{
        card::{Restriction, StaticAbility, StaticScope},
        effect::Modification,
        game_object::AttachmentTarget,
    };
    let mut s = five_color_unfunded_setup(&["Deconstruction Hammer", "Craw Wurm", "Pirate Hat"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    crate::support::game::clear_summoning_sickness(&mut s, wurm);
    s.force_permanent_on_battlefield(1, "Pirate Hat");
    let hammer = s.force_permanent_on_battlefield(0, "Deconstruction Hammer");
    let creature = crate::support::inspect::card_of(&s, wurm);
    s.game_mut().state.permanents[hammer]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(creature));
    s.set_player_mana_pool(0, "3");
    assert!(offers_ability(&mut s, wurm, 0));
    until_end_of_turn(
        &mut s,
        hammer,
        Modification::GrantStatic(Box::new(StaticAbility::restriction(
            StaticScope::This,
            Restriction::CantBeSacrificed,
        ))),
    );
    assert!(!offers_ability(&mut s, wurm, 0));
}

/// Opponents never see the top card the Lantern shows its controller.
#[test]
fn glowcap_lantern_top_card_stays_hidden_from_the_opponent() {
    use managym::agent::observation::Observation;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Glowcap Lantern", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let lantern = s.force_permanent_on_battlefield(0, "Glowcap Lantern");
    s.game_mut().scenario_refresh_priority().unwrap();
    equip_with(&mut s, lantern, 0, "2", wurm);
    let sees = |s: &Scenario, seat: usize| {
        Observation::for_player(s.game(), PlayerId(seat))
            .agent_cards
            .iter()
            .chain(
                Observation::for_player(s.game(), PlayerId(seat))
                    .opponent_cards
                    .iter(),
            )
            .any(|c| c.zone == ZoneType::Library)
    };
    assert!(sees(&s, 0));
    assert!(!sees(&s, 1));
}

/// CR 602.2: a creature's other controller cannot pay the Hammer's
/// sacrifice cost, so the granted ability is not offered to them.
#[test]
fn deconstruction_hammer_grants_nothing_usable_to_another_controller() {
    use crate::support::play::offers_ability;
    use managym::state::game_object::AttachmentTarget;
    for hammer_controller in [0, 1] {
        let mut s =
            five_color_unfunded_setup(&["Deconstruction Hammer", "Craw Wurm", "Pirate Hat"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        crate::support::game::clear_summoning_sickness(&mut s, wurm);
        s.force_permanent_on_battlefield(1, "Pirate Hat");
        let hammer = s.force_permanent_on_battlefield(hammer_controller, "Deconstruction Hammer");
        let creature = crate::support::inspect::card_of(&s, wurm);
        s.game_mut().state.permanents[hammer]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(creature));
        s.set_player_mana_pool(0, "3");
        assert_eq!(offers_ability(&mut s, wurm, 0), hammer_controller == 0);
    }
}

/// CR 400.2, 401.5: the Lantern lets its controller see the top card with
/// no stack involvement, and only while it is attached to their creature.
#[test]
fn glowcap_lantern_shows_the_top_card_only_while_attached() {
    use managym::agent::observation::Observation;
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;
    fn sees_library(s: &Scenario) -> bool {
        Observation::for_player(s.game(), PlayerId(0))
            .agent_cards
            .iter()
            .any(|c| c.zone == ZoneType::Library)
    }
    let mut s = five_color_unfunded_setup(&["Glowcap Lantern", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let lantern = s.force_permanent_on_battlefield(0, "Glowcap Lantern");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !sees_library(&s),
        "unattached: the lantern isn't that bright"
    );
    equip_with(&mut s, lantern, 0, "2", wurm);
    assert!(sees_library(&s), "attached: visible at once, no stack use");
    assert!(s.game().state.stack_objects.is_empty());
}

/// An already-tapped artifact or creature still takes the two stun counters.
#[test]
fn lodestone_needle_stuns_a_target_that_is_already_tapped() {
    let mut s = five_color_unfunded_setup(&["Lodestone Needle", "Craw Wurm"]);
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.game_mut().state.permanents[theirs]
        .as_mut()
        .unwrap()
        .tapped = true;
    crate::support::play::enter_until_target(&mut s, "Lodestone Needle");
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(tapped(&s, theirs));
    assert_eq!(counters_of(&s, theirs, CounterKind::Stun), 2);
}

/// CR 608.2b: if the Cache is gone as its ability resolves, no counter moves.
#[test]
fn explorers_cache_moves_nothing_when_it_left_before_resolution() {
    use crate::support::play::activate;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Explorer's Cache", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let cache = s.force_permanent_on_battlefield(0, "Explorer's Cache");
    crate::support::game::set_counters(&mut s, cache, CounterKind::PlusOnePlusOne, 2);
    let card = s.game().state.permanents[cache].as_ref().unwrap().object;
    activate(&mut s, cache, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 0);
}

/// CR 608.2h: Geode Grotto's X is fixed as it resolves, then stays fixed.
#[test]
fn geode_grotto_fixes_x_as_its_ability_resolves() {
    use crate::support::play::{activate, enter_and_settle};
    let mut s = five_color_unfunded_setup(&["Dowsing Device", "Craw Wurm", "Tinker's Tote"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Tinker's Tote");
    }
    enter_and_settle(&mut s, "Dowsing Device");
    settle(&mut s);
    let grotto = s.battlefield_permanents_named(0, "Geode Grotto")[0];
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let base = s.game().characteristics(wurm).pt().0;
    s.set_player_mana_pool(0, "2R");
    activate(&mut s, grotto, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    crate::support::play::pay_rest(&mut s);
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt().0, base + 4);
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    assert_eq!(s.game().characteristics(wurm).pt().0, base + 4);
}

/// CR 603.12: the reflexive ability's target is chosen only when it goes on
/// the stack, after the Torch is already sacrificed; its source is the
/// equipped creature, so lifelink applies.
#[test]
fn sunfire_torch_reflexive_damage_comes_from_the_equipped_creature_after_the_sacrifice() {
    use crate::support::play::enter_and_settle;
    let mut s = five_color_unfunded_setup(&["Sunfire Torch", "Vampire Nighthawk"]);
    let nighthawk = s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
    crate::support::game::clear_summoning_sickness(&mut s, nighthawk);
    let torch = enter_and_settle(&mut s, "Sunfire Torch");
    let torch = permanent_of(&s, torch).unwrap();
    equip_with(&mut s, torch, 0, "1", nighthawk);
    let life = s.life(0);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, nighthawk);
    let mut chose_after_sacrifice = false;
    for _ in 0..20 {
        match s.action_space().kind {
            ActionSpaceKind::Modal => crate::support::play::choose_mode(&mut s, 0),
            ActionSpaceKind::ChooseTarget => {
                chose_after_sacrifice = s
                    .battlefield_permanents_named(0, "Sunfire Torch")
                    .is_empty();
                crate::support::play::target_opponent(&mut s);
            }
            _ if s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            _ => s.pass_priority(),
        }
    }
    assert!(chose_after_sacrifice);
    s.assert_life(1, 18);
    assert_eq!(s.life(0), life + 2, "the Nighthawk dealt it: lifelink");
}
