//! Tests for cards filed in `src/lci.rs`, in card order.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup, move_card, pin_top,
        set_counters,
    },
    inspect::{card_of, observed, offered_cards, zone_of},
    play::{
        activate, attack_with, cast, choose_mode, enter_and_settle, enter_until_target,
        offers_ability, pass_until, pay_rest, resolve_everything, select_card, settle,
        spend_colorless,
    },
};
use crate::support::{
    game::{enter_battlefield, force_new_card_in_hand, plant_in_graveyard, Scenario},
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
    flow::turn::StepKind,
    state::zone::ZoneType,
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

/// XMage `CuratorOfSunsCreationTest`: discover 5 from Carnosaur triggers Curator
/// once, whose own discover does not trigger it again this turn (CR 701.57b).
#[test]
fn curator_of_suns_creation_discovers_again_once_each_turn() {
    use crate::support::{
        game::{enter_battlefield, pin_top},
        inspect::{offered_cards, zone_of},
        play::{select_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Trumpeting Carnosaur",
        "Curator of Sun's Creation",
        "Gray Ogre",
    ]);
    enter_battlefield(&mut s, "Curator of Sun's Creation");
    let top = pin_top(&mut s, &["Gray Ogre", "Gray Ogre", "Gray Ogre"]);
    enter_battlefield(&mut s, "Trumpeting Carnosaur");
    for hit in &top[..2] {
        s.advance_until(
            |s| s.action_space().kind != ActionSpaceKind::Priority,
            "offer discover cast".into(),
        );
        assert_eq!(offered_cards(&s), [now(&s, *hit)]);
        select_card(&mut s, *hit);
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(zone_of(&s, now(&s, top[2])), Some(ZoneType::Library));
}

#[test]
fn caparocti_sunborn_discovers_three_only_if_two_permanents_are_tapped() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_top},
        inspect::zone_of,
        play::{attack_with, choose, pass_until, resolve_top, settle},
    };
    use managym::state::zone::ZoneType;

    for pay in [true, false] {
        let mut s = five_color_setup(&["Caparocti Sunborn", "Gray Ogre", "Disenchant"]);
        let caparocti = s.force_permanent_on_battlefield(0, "Caparocti Sunborn");
        clear_summoning_sickness(&mut s, caparocti);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Disenchant"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, caparocti);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let expected = if pay {
            for _ in 0..2 {
                choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            }
            ZoneType::Hand
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            ZoneType::Library
        };
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(expected));
        assert_eq!(
            s.game().state.permanents[ogre].as_ref().unwrap().tapped,
            pay
        );
    }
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
    s.set_player_mana_pool(0, mana);
    activate(s, gear, index);
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(s);
    settle(s);
}

/// Indestructible, +1/+1, and the equipped creature's attack makes a Treasure.
#[test]
fn diamond_pick_axe_is_indestructible_pumps_and_treasures_on_attack() {
    let mut s = five_color_unfunded_setup(&["Diamond Pick-Axe", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let axe = enter_and_settle(&mut s, "Diamond Pick-Axe");
    let axe = permanent_of(&s, axe).unwrap();
    assert!(s
        .game()
        .characteristics(axe)
        .keywords
        .has(Keyword::Indestructible));
    equip_with(&mut s, axe, 0, "2", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
    clear_summoning_sickness(&mut s, wurm);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, wurm);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Flash, 6 damage to an opposing creature on entering, and cycling {2}.
#[test]
fn runaway_boulder_hits_an_opposing_creature_and_cycles() {
    let mut s = five_color_unfunded_setup(&["Runaway Boulder", "Craw Wurm"]);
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
    let mut s = five_color_unfunded_setup(&["Runaway Boulder", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    assert_eq!(s.active_player(), 1);
    let card = force_new_card_in_hand(&mut s, 0, "Runaway Boulder");
    assert!(castable_with_pool(&mut s, "6", card));
}

#[test]
fn runaway_boulder_cycles() {
    let mut s = five_color_unfunded_setup(&["Runaway Boulder", "Forest"]);
    let card = force_new_card_in_hand(&mut s, 0, "Runaway Boulder");
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Flash; entering attaches it to a creature you control, +2/+2.
#[test]
fn malamet_scythe_attaches_on_entering_and_pumps() {
    let mut s = five_color_unfunded_setup(&["Malamet Scythe", "Craw Wurm"]);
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
    let mut s = five_color_unfunded_setup(&["Hunter's Blowgun", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let gear = enter_and_settle(&mut s, "Hunter's Blowgun");
    let gear = permanent_of(&s, gear).unwrap();
    equip_with(&mut s, gear, 0, "2", wurm);
    let c = s.game().characteristics(wurm);
    assert_eq!(c.pt(), (7, 5));
    assert!(c.keywords.has(Keyword::Deathtouch) && !c.keywords.has(Keyword::Reach));
    s.advance_to_active_step(1, StepKind::Upkeep);
    let c = s.game().characteristics(wurm);
    assert!(c.keywords.has(Keyword::Reach) && !c.keywords.has(Keyword::Deathtouch));
}

/// Equip Pirate {1} only offers Pirates; Equip {2} offers any creature; the
/// equipped creature loots when it attacks.
#[test]
fn pirate_hat_equips_pirates_cheaply_and_loots_on_attack() {
    let mut s = five_color_unfunded_setup(&["Pirate Hat", "Craw Wurm", "Keen Buccaneer"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let pirate = s.force_permanent_on_battlefield(0, "Keen Buccaneer");
    let hat = enter_and_settle(&mut s, "Pirate Hat");
    let hat = permanent_of(&s, hat).unwrap();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, hat, 0);
    assert!(
        !s.choose_target(Target::Permanent(wurm)),
        "Craw Wurm is not a Pirate"
    );
    assert!(s.choose_target(Target::Permanent(pirate)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(pirate).pt(), (3, 4));
    clear_summoning_sickness(&mut s, pirate);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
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
    let mut s = five_color_unfunded_setup(&["Pirate Hat", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let hat = enter_and_settle(&mut s, "Pirate Hat");
    let hat = permanent_of(&s, hat).unwrap();
    equip_with(&mut s, hat, 1, "2", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// Draws and loses 1 life on entering and when put into a graveyard.
#[test]
fn mephitic_draught_draws_on_entering_and_on_leaving_the_battlefield() {
    let mut s = five_color_unfunded_setup(&["Mephitic Draught", "Disenchant"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let draught = enter_and_settle(&mut s, "Mephitic Draught");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    s.assert_life(0, 19);
    let draught = permanent_of(&s, draught).unwrap();
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(draught)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
    s.assert_life(0, 18);
}

/// Two Gnome artifact tokens on entering; {W}, sacrifice: gain 3 life.
#[test]
fn tinkers_tote_makes_two_gnomes_and_sacrifices_for_three_life() {
    let mut s = five_color_unfunded_setup(&["Tinker's Tote"]);
    let tote = enter_and_settle(&mut s, "Tinker's Tote");
    let tote = permanent_of(&s, tote).unwrap();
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
    use crate::support::play::activate_card;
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
    choose_mode(&mut s, 4);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert!(s.game().state.permanents[treasure].is_none());
}

/// At your end step, descended: a +1/+1 counter on target creature you
/// control; no descent, no trigger; sacrificing makes the 4/3 flyer.
#[test]
fn canonized_in_blood_counters_a_creature_only_after_descent() {
    use crate::support::game::move_from_library;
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
    let mut s = five_color_unfunded_setup(&["Canonized in Blood"]);
    let id = s.force_permanent_on_battlefield(0, "Canonized in Blood");
    s.set_player_mana_pool(0, "5BB");
    activate(&mut s, id, 0);
    pay_rest(&mut s);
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
    let mut s = five_color_unfunded_setup(&["Careening Mine Cart", "Gray Ogre"]);
    let cart = s.force_permanent_on_battlefield(0, "Careening Mine Cart");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    clear_summoning_sickness(&mut s, cart);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, cart, 0);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, cart);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Combat damage to you hands the Ball to the attacker's controller, untapped.
#[test]
fn contested_game_ball_changes_hands_when_you_are_dealt_combat_damage() {
    let mut s = five_color_setup(&["Contested Game Ball", "Gray Ogre"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    resolve_everything(&mut s);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    let held = s.game().state.permanents[ball].as_ref().unwrap();
    assert_eq!(held.controller, PlayerId(1));
    assert!(!tapped(&s, ball));
}

/// {2},{T}: draw and a point counter; the fifth sacrifices it for a Treasure.
#[test]
fn contested_game_ball_sacrifices_on_the_fifth_point_counter() {
    let mut s = five_color_unfunded_setup(&["Contested Game Ball", "Forest"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    set_counters(&mut s, ball, CounterKind::Point, 4);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ball, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ball].is_none());
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn contested_game_ball_keeps_count_below_five() {
    let mut s = five_color_unfunded_setup(&["Contested Game Ball", "Forest"]);
    let ball = s.force_permanent_on_battlefield(0, "Contested Game Ball");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ball, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, ball, CounterKind::Point), 1);
}

/// Skeletons get +1/+0 and haste; entering makes a 2/2 Skeleton Pirate; after
/// descent the end step may pay 1 life to bounce it.
#[test]
fn corpses_of_the_lost_makes_a_hasty_skeleton_and_bounces_after_descent() {
    use crate::support::game::move_from_library;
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
    assert_eq!(zone_of(&s, now(&s, corpses)), Some(ZoneType::Hand));
}

/// Four artifacts transform it; its entering triggers the pump.
#[test]
fn dowsing_device_transforms_with_four_artifacts() {
    let mut s = five_color_unfunded_setup(&["Dowsing Device", "Craw Wurm", "Tinker's Tote"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Tinker's Tote");
    }
    enter_and_settle(&mut s, "Dowsing Device");
    assert_eq!(s.battlefield_permanents_named(0, "Geode Grotto").len(), 1);
    assert_eq!(s.game().characteristics(wurm).pt(), (6, 4));
}

/// Enters with two +1/+1 counters, and moves one onto a creature at sorcery speed.
#[test]
fn explorers_cache_enters_with_counters_and_moves_one() {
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
    for counter in [false, true] {
        let mut s = five_color_unfunded_setup(&["Explorer's Cache", "Craw Wurm"]);
        let cache = s.force_permanent_on_battlefield(0, "Explorer's Cache");
        set_counters(&mut s, cache, CounterKind::PlusOnePlusOne, 2);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        if counter {
            set_counters(&mut s, wurm, CounterKind::PlusOnePlusOne, 1);
        }
        let object = card_of(&s, wurm);
        move_card(&mut s, object, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        if !s.game().state.pending_triggers.is_empty() {
            s.pass_priority();
        }
        resolve_everything(&mut s);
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
    let mut s = five_color_unfunded_setup(&["Glowcap Lantern", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let lantern = enter_and_settle(&mut s, "Glowcap Lantern");
    let lantern = permanent_of(&s, lantern).unwrap();
    equip_with(&mut s, lantern, 0, "2", wurm);
    clear_summoning_sickness(&mut s, wurm);
    pin_top(&mut s, &["Forest"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let hand = s.zone_size(0, ZoneType::Hand);
    attack_with(&mut s, wurm);
    resolve_everything(&mut s);
    // The revealed Forest is a land, so it goes to hand rather than a counter.
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Look at the top two: one to hand, the other to the graveyard.
#[test]
fn orazca_puzzle_door_splits_the_top_two() {
    let mut s = five_color_unfunded_setup(&["Orazca Puzzle-Door", "Forest", "Craw Wurm"]);
    let door = s.force_permanent_on_battlefield(0, "Orazca Puzzle-Door");
    pin_top(&mut s, &["Forest", "Craw Wurm"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, door, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[door].is_none());
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 2); // door + one card
}

/// Attacking: only a creature that crewed this Schooner is explore's target.
#[test]
fn subterranean_schooner_explores_the_creature_that_crewed_it() {
    let mut s =
        five_color_unfunded_setup(&["Subterranean Schooner", "Gray Ogre", "Craw Wurm", "Forest"]);
    let ship = s.force_permanent_on_battlefield(0, "Subterranean Schooner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let _bystander = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, ogre);
    clear_summoning_sickness(&mut s, ship);
    pin_top(&mut s, &["Forest"]);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, ship, 0);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let hand = s.zone_size(0, ZoneType::Hand);
    attack_with(&mut s, ship);
    resolve_everything(&mut s);
    // The Ogre is the only creature that crewed the Schooner: the revealed
    // Forest is a land, so it goes to hand.
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Explore's creature is the one that crewed the Schooner, not a bystander:
/// a nonland top card puts the +1/+1 counter on the crew member alone.
#[test]
fn subterranean_schooner_cannot_explore_a_creature_that_did_not_crew() {
    let mut s =
        five_color_unfunded_setup(&["Subterranean Schooner", "Gray Ogre", "Craw Wurm", "Forest"]);
    let ship = s.force_permanent_on_battlefield(0, "Subterranean Schooner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bystander = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, ogre);
    clear_summoning_sickness(&mut s, ship);
    pin_top(&mut s, &["Craw Wurm"]);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, ship, 0);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ship);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(counters_of(&s, bystander, CounterKind::PlusOnePlusOne), 0);
}

/// Equipped creature has reach and "{2},{T}: Tap target artifact or creature".
#[test]
fn swashbucklers_whip_grants_reach_and_a_tap_ability() {
    let mut s = five_color_unfunded_setup(&["Swashbuckler's Whip", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let whip = enter_and_settle(&mut s, "Swashbuckler's Whip");
    let whip = permanent_of(&s, whip).unwrap();
    let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
    equip_with(&mut s, whip, 0, "1", ogre);
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Reach));
    clear_summoning_sickness(&mut s, ogre);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, ogre, 0);
    assert!(s.choose_target(Target::Permanent(victim)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, victim));
}

/// CR 701.21a, 602.2b: the equipped creature taps and the Hammer's
/// controller sacrifices the Hammer to destroy an artifact or enchantment.
#[test]
fn deconstruction_hammer_sacrifices_itself_to_destroy_an_artifact() {
    let mut s = five_color_unfunded_setup(&["Deconstruction Hammer", "Craw Wurm", "Pirate Hat"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, wurm);
    let hat = s.force_permanent_on_battlefield(1, "Pirate Hat");
    let hammer = enter_and_settle(&mut s, "Deconstruction Hammer");
    let hammer = permanent_of(&s, hammer).unwrap();
    equip_with(&mut s, hammer, 0, "1", wurm);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
    s.set_player_mana_pool(0, "3");
    activate(&mut s, wurm, 0);
    assert!(s.choose_target(Target::Permanent(hat)));
    pay_rest(&mut s);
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
    for accept in [true, false] {
        let mut s = five_color_unfunded_setup(&["Sunfire Torch", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        clear_summoning_sickness(&mut s, wurm);
        let torch = enter_and_settle(&mut s, "Sunfire Torch");
        let torch = permanent_of(&s, torch).unwrap();
        equip_with(&mut s, torch, 0, "1", wurm);
        assert_eq!(s.game().characteristics(wurm).pt(), (7, 4));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, wurm);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, usize::from(!accept));
        crate::support::play::settle_targeting_opponent(&mut s);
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
    let mut s = five_color_unfunded_setup(&["Bloodthorn Flail", "Craw Wurm", "Pirate Hat"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
    let flail = permanent_of(&s, flail).unwrap();
    let hat = force_new_card_in_hand(&mut s, 0, "Pirate Hat");
    activate(&mut s, flail, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    choose_mode(&mut s, 1);
    select_card(&mut s, hat);
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (8, 5));
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 0);
}

/// CR 601.2f, 702.6a: an equip cost reduction lowers the mana branch of
/// "Pay {3} or discard a card" ({3} - {2} = {1}): one of three lands is spent.
#[test]
fn bloodthorn_flail_mana_branch_takes_equip_cost_reductions() {
    let mut s = five_color_unfunded_setup(&["Bloodthorn Flail", "Dwarven Mauler", "Plains"]);
    let mauler = s.force_permanent_on_battlefield(0, "Dwarven Mauler");
    let lands: Vec<_> = (0..3)
        .map(|_| {
            let land = s.force_permanent_on_battlefield(0, "Plains");
            clear_summoning_sickness(&mut s, land);
            land
        })
        .collect();
    let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
    let flail = permanent_of(&s, flail).unwrap();
    let before = s.game().characteristics(mauler).pt();
    activate(&mut s, flail, 0);
    assert!(s.choose_target(Target::Permanent(mauler)));
    choose_mode(&mut s, 0);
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
    // {3} unreduced needs three lands; a Mauler's reduction leaves {1}.
    for (mauler, lands, offered) in [
        (false, 3, true),
        (false, 2, false),
        (true, 1, true),
        (true, 0, false),
    ] {
        let mut s = five_color_unfunded_setup(&[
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
            clear_summoning_sickness(&mut s, land);
        }
        let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
        let flail = permanent_of(&s, flail).unwrap();
        for card in crate::support::inspect::hand(&s, 0) {
            move_card(&mut s, card, ZoneType::Graveyard);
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
    for (zirda, offered) in [(false, false), (true, true)] {
        let mut s = five_color_unfunded_setup(&[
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
        clear_summoning_sickness(&mut s, land);
        let flail = enter_and_settle(&mut s, "Bloodthorn Flail");
        let flail = permanent_of(&s, flail).unwrap();
        for card in crate::support::inspect::hand(&s, 0) {
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        assert_eq!(offers_ability(&mut s, flail, 0), offered, "zirda {zirda}");
    }
}

/// CR 601.2h, 106.3: Bat Colony makes a Bat for each mana a Cave produced to
/// cast it, however the rest of the cost was paid.
#[test]
fn bat_colony_makes_a_bat_for_each_mana_from_a_cave_spent_to_cast_it() {
    use crate::support::play::tap_for_mana;
    for caves in 0..=2 {
        let mut s = five_color_unfunded_setup(&["Bat Colony", "Pit of Offerings", "Plains"]);
        let plains = s.force_permanent_on_battlefield(0, "Plains");
        let mut lands = vec![plains];
        for _ in 0..caves {
            lands.push(s.force_permanent_on_battlefield(0, "Pit of Offerings"));
        }
        while lands.len() < 3 {
            lands.push(s.force_permanent_on_battlefield(0, "Plains"));
        }
        for land in &lands {
            clear_summoning_sickness(&mut s, *land);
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
            caves,
            "{caves} Caves"
        );
    }
}

/// CR 400.7d: a Bat Colony that was never cast spent no mana.
#[test]
fn bat_colony_put_onto_the_battlefield_makes_no_bats() {
    let mut s = five_color_unfunded_setup(&["Bat Colony"]);
    enter_and_settle(&mut s, "Bat Colony");
    assert!(s.battlefield_permanents_named(0, "Bat Token").is_empty());
}

/// Whenever a Cave you control enters, a +1/+1 counter on a creature you control.
#[test]
fn bat_colony_puts_a_counter_when_a_cave_enters() {
    use crate::support::play::play_land;
    let mut s = five_color_unfunded_setup(&["Bat Colony", "Pit of Offerings", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Bat Colony");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    play_land(&mut s, "Pit of Offerings");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// CR 120.4a, 603.2c: excess noncombat damage to creatures your opponents
/// control makes one Treasure per damage batch.
#[test]
fn magmatic_galleon_makes_one_treasure_for_excess_damage_in_a_batch() {
    let mut s = five_color_unfunded_setup(&[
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
    let mut s = five_color_unfunded_setup(&["Magmatic Galleon", "Craw Wurm"]);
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
    let mut s = five_color_unfunded_setup(&[
        "Magmatic Galleon",
        "Pyroclasm",
        "Craw Wurm",
        "Llanowar Elves",
    ]);
    s.force_permanent_on_battlefield(0, "Magmatic Galleon");
    let treasures = |s: &Scenario| s.battlefield_permanents_named(0, "Treasure Token").len();
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, wurm);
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

const FOUNDRY_DECK: [&str; 5] = [
    "Fabrication Foundry",
    "Myr Retriever",
    "Tinker's Tote",
    "Sol Ring",
    "Chromatic Sphere",
];

fn offered_modes(s: &Scenario) -> Vec<usize> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect()
}

/// X is a sum some nonempty set of other artifacts makes: MV 2 and MV 3
/// give 2, 3 and 5 (CR 107.1c, 602.2b), never 0, 1 or 4.
#[test]
fn fabrication_foundry_offers_only_subset_sums_as_x() {
    let mut s = five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    s.force_permanent_on_battlefield(0, "Myr Retriever");
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&s), vec![2, 3, 5]);
}

/// Exiling both artifacts for X = 5 returns an artifact card with mana value
/// 5 or less; the payer finishes only at the exact total, and the first pick
/// leaves only the artifacts that can still complete it.
#[test]
fn fabrication_foundry_exiles_artifacts_totalling_x_and_returns_a_card() {
    let mut s = five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let myr = s.force_permanent_on_battlefield(0, "Myr Retriever");
    let tote = s.force_permanent_on_battlefield(0, "Tinker's Tote");
    // A value-one pick would leave four, which neither remaining subset can pay.
    s.force_permanent_on_battlefield(0, "Chromatic Sphere");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let [myr, tote] = [myr, tote].map(|id| card_of(&s, id));
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    choose_mode(&mut s, 5);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    assert_eq!(offered_cards(&s).len(), 2);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    select_card(&mut s, myr);
    assert_eq!(offered_cards(&s), vec![tote]);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
    select_card(&mut s, tote);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, myr)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, tote)), Some(ZoneType::Exile));
    assert!(tapped(&s, foundry));
}

/// The Foundry requires another artifact and sorcery timing.
#[test]
fn fabrication_foundry_needs_another_artifact_and_a_sorcery_window() {
    let mut s = five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "2W");
    assert!(!offers_ability(&mut s, foundry, 1));
    s.force_permanent_on_battlefield(0, "Myr Retriever");
    assert!(offers_ability(&mut s, foundry, 1));
    s.advance_to_step(StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "2W");
    assert!(!offers_ability(&mut s, foundry, 1), "sorcery timing");
}

/// The Foundry's {W} may be spent only on artifact spells and abilities of
/// artifact sources (CR 106.6).
#[test]
fn fabrication_foundry_mana_is_restricted_to_artifacts() {
    use crate::support::play::castable;
    let mut s = five_color_unfunded_setup(&[
        "Fabrication Foundry",
        "Chromatic Sphere",
        "Savannah Lions",
        "Tinker's Tote",
        "Canonized in Blood",
    ]);
    s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let sphere = force_new_card_in_hand(&mut s, 0, "Chromatic Sphere");
    let lions = force_new_card_in_hand(&mut s, 0, "Savannah Lions");
    assert!(castable(&mut s, sphere), "an artifact spell takes it");
    assert!(!castable(&mut s, lions), "a nonartifact spell does not");

    let tote = s.force_permanent_on_battlefield(0, "Tinker's Tote");
    assert!(offers_ability(&mut s, tote, 0), "the Tote needs one white");
    let blood = s.force_permanent_on_battlefield(0, "Canonized in Blood");
    s.set_player_mana_pool(0, "4BB");
    assert!(
        !offers_ability(&mut s, blood, 0),
        "the enchantment needs one more generic mana"
    );
    s.set_player_mana_pool(0, "5BB");
    assert!(offers_ability(&mut s, blood, 0));
}

/// X = 0 is a real total when a mana value 0 artifact exists (CR 107.1c).
#[test]
fn fabrication_foundry_exiles_a_mana_value_zero_artifact_for_x_zero() {
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let mox = s.force_permanent_on_battlefield(0, "Mox Jet");
    let mox = card_of(&s, mox);
    let target = plant_in_graveyard(&mut s, 0, "Mox Jet");
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&s), vec![0]);
    choose_mode(&mut s, 0);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_card(&mut s, mox);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, target)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, mox)), Some(ZoneType::Exile));
}

/// CR 601.2g-h: mana abilities are activated before costs are paid, so the
/// only white source can be tapped for the Foundry's own {W} and then exiled
/// as the cost.
#[test]
fn fabrication_foundry_exiles_the_artifact_that_just_paid_its_mana() {
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Pearl", "Mox Jet"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let pearl = s.force_permanent_on_battlefield(0, "Mox Pearl");
    let pearl = card_of(&s, pearl);
    let jet = plant_in_graveyard(&mut s, 0, "Mox Jet");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, foundry, 1);
    choose_mode(&mut s, 0);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_card(&mut s, pearl);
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
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet", "Mox Ruby"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let treasure = card_of(&s, treasure);
    plant_in_graveyard(&mut s, 0, "Mox Ruby");
    s.set_player_mana_pool(0, "2");
    assert!(!offers_ability(&mut s, foundry, 1));
    let jet = s.force_permanent_on_battlefield(0, "Mox Jet");
    let jet = card_of(&s, jet);
    assert!(offers_ability(&mut s, foundry, 1), "{:?}", s.action_space());
    activate(&mut s, foundry, 1);
    assert_eq!(offered_modes(&s), vec![0]);
    choose_mode(&mut s, 0);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    let picks = offered_cards(&s);
    assert!(
        picks.contains(&jet) && !picks.contains(&treasure),
        "{picks:?}"
    );
}

/// With one mana in the pool, two Treasures must pay for the activation.
/// Either kind can be the third artifact, including the token alone at X=0.
#[test]
fn fabrication_foundry_can_exile_only_the_spare_treasure() {
    for x in [0, 2] {
        let mut s =
            five_color_unfunded_setup(&["Fabrication Foundry", "Buried Treasure", "Mox Jet"]);
        let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
        let buried = [(); 2].map(|_| {
            let id = s.force_permanent_on_battlefield(0, "Buried Treasure");
            card_of(&s, id)
        });
        let token = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let token = card_of(&s, token);
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, foundry, 1);
        assert_eq!(offered_modes(&s), [0, 2]);
        choose_mode(&mut s, x);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        if x == 0 {
            assert_eq!(offered_cards(&s), [token]);
        } else {
            assert_eq!(
                crate::support::inspect::offered_cards_with_aliases(&s),
                buried
            );
        }
    }
}

/// Buried Treasure must supply {W}. Bloodthorn Flail could reach five only with
/// both two-drops, so even picking the Flail first would strand the payment.
#[test]
fn fabrication_foundry_keeps_its_white_source_in_either_exile_order() {
    for reverse in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Fabrication Foundry",
            "Myr Retriever",
            "Bloodthorn Flail",
            "Buried Treasure",
            "Tinker's Tote",
            "Chromatic Sphere",
        ]);
        let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
        let treasure = s.force_permanent_on_battlefield(0, "Buried Treasure");
        s.force_permanent_on_battlefield(0, "Bloodthorn Flail");
        let myr = s.force_permanent_on_battlefield(0, "Myr Retriever");
        let tote = s.force_permanent_on_battlefield(0, "Tinker's Tote");
        let [myr, treasure, tote] = [myr, treasure, tote].map(|id| card_of(&s, id));
        let target = plant_in_graveyard(&mut s, 0, "Chromatic Sphere");
        s.set_player_mana_pool(0, "2");
        activate(&mut s, foundry, 1);
        choose_mode(&mut s, 5);
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        assert_eq!(offered_cards(&s), [myr, tote]);
        let [first, second] = if reverse { [tote, myr] } else { [myr, tote] };
        select_card(&mut s, first);
        assert_eq!(offered_cards(&s), [second]);
        select_card(&mut s, second);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, treasure)), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, now(&s, target)), Some(ZoneType::Battlefield));
    }
}

/// Stress shape: a board past any subset-search bound still checks the mana
/// first (CR 601.2g-h).
#[test]
fn fabrication_foundry_with_many_artifacts_and_no_mana_is_not_offered() {
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
    plant_in_graveyard(&mut s, 0, "Mox Jet");
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    for _ in 0..17 {
        s.game_mut()
            .create_token("token.clue", PlayerId(0))
            .unwrap();
    }
    assert!(!offers_ability(&mut s, foundry, 1));
}

/// The lone Treasure paying for the mana stays reserved on a big board.
#[test]
fn fabrication_foundry_reserves_a_treasure_among_many_artifacts() {
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    for _ in 0..16 {
        s.game_mut()
            .create_token("token.clue", PlayerId(0))
            .unwrap();
    }
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let treasure = card_of(&s, treasure);
    s.set_player_mana_pool(0, "2");
    plant_in_graveyard(&mut s, 0, "Mox Jet");
    assert!(offers_ability(&mut s, foundry, 1), "{:?}", s.action_space());
    activate(&mut s, foundry, 1);
    choose_mode(&mut s, 0);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    assert!(!offered_cards(&s).contains(&treasure));
}

/// A Mox Jet can pay generic mana but cannot supply the required white.
#[test]
fn fabrication_foundry_is_not_offered_without_white_mana() {
    let mut s = five_color_unfunded_setup(&["Fabrication Foundry", "Mox Jet"]);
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
    use managym::agent::observation::Observation;
    let mut s = five_color_unfunded_setup(&FOUNDRY_DECK);
    let foundry = s.force_permanent_on_battlefield(0, "Fabrication Foundry");
    let myr = s.force_permanent_on_battlefield(0, "Myr Retriever");
    s.force_permanent_on_battlefield(0, "Tinker's Tote");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    let myr = card_of(&s, myr);
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, foundry, 1);
    choose_mode(&mut s, 5);
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    select_card(&mut s, myr);
    let context = s.game().decision_context(PlayerId(0)).unwrap();
    assert_eq!(context.paid.len(), 1);
    assert_eq!(context.paid[0].phrase, "Myr Retriever, chosen for exile");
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
    use crate::support::play::move_and_settle;

    const DECK: [&str; 7] = [
        "Idol of the Deep King",
        "Sol Ring",
        "Mox Jet",
        "Myr Retriever",
        "Craw Wurm",
        "Island",
        "Mountain",
    ];

    /// Craft `source`'s ability `index` paying `pool`, exiling `material`.
    fn craft(s: &mut Scenario, source: PermanentId, index: usize, pool: &str, material: ObjectId) {
        s.set_player_mana_pool(0, pool);
        activate(s, source, index);
        select_card(s, material);
        settle(s);
    }

    /// The Idol and its material both leave for exile; the Idol returns as
    /// Sovereign's Macuahuitl under its owner's control, untapped and new.
    #[test]
    fn graveyard_material_returns_the_card_transformed() {
        let mut s = five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let idol_card = card_of(&s, idol);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let mox = plant_in_graveyard(&mut s, 0, "Mox Jet");
        s.set_player_mana_pool(0, "2R");
        activate(&mut s, idol, 0);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), 2, "the Idol is not its own material");
        assert!(!offered.contains(&idol_card));
        select_card(&mut s, mox);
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
        let mut s = five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = card_of(&s, ring);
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
        let mut s = five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let treasure = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let treasure_object = card_of(&s, treasure);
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
        let mut s = five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        s.set_player_mana_pool(0, "2R");
        assert!(!offers_ability(&mut s, idol, 0));
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        assert!(offers_ability(&mut s, idol, 0));
        s.advance_to_step(StepKind::BeginningOfCombat);
        s.set_player_mana_pool(0, "2R");
        assert!(!offers_ability(&mut s, idol, 0));
    }

    /// Material alone is not payment: with no mana, Craft is never offered.
    #[test]
    fn craft_is_not_offered_without_mana() {
        let mut s = five_color_unfunded_setup(&DECK);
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
        let mut s = five_color_unfunded_setup(&DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, "2");
        assert!(!offers_ability(&mut s, idol, 0));
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        assert!(offers_ability(&mut s, idol, 0));
    }

    /// CR 601.2g-h. The Needle needs blue even with two generic mana
    /// floating. Only a spare untapped Treasure can join the materials.
    #[test]
    fn craft_offers_tapped_and_spare_treasures_in_order() {
        for (pool, second, spare) in [("2", false, false), ("1", true, false), ("2", true, true)] {
            let mut s = five_color_unfunded_setup(&["Lodestone Needle", "Mox Jet"]);
            let needle = s.force_permanent_on_battlefield(0, "Lodestone Needle");
            let treasure = |s: &mut Scenario| {
                s.game_mut()
                    .create_token("token.treasure", PlayerId(0))
                    .unwrap()
            };
            let first = treasure(&mut s);
            let tapped = treasure(&mut s);
            crate::support::play::tap(&mut s, tapped);
            if second {
                treasure(&mut s);
            }
            let mox = plant_in_graveyard(&mut s, 0, "Mox Jet");
            s.set_player_mana_pool(0, pool);
            activate(&mut s, needle, 0);
            let mut expected = vec![card_of(&s, tapped), mox];
            if spare {
                expected.insert(0, card_of(&s, first));
            }
            assert_eq!(offered_cards(&s), expected);
        }
    }

    /// Craft with Island: an Island card from the graveyard or an Island you
    /// control, never another land.
    #[test]
    fn waterlogged_hulk_crafts_with_an_island() {
        let mut s = five_color_unfunded_setup(&["Waterlogged Hulk", "Island", "Mountain"]);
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
        use crate::support::play::resolve_top;
        let mut deck = DECK.to_vec();
        deck.push("Phyrexian Metamorph");
        let mut s = five_color_unfunded_setup(&deck);
        let idol = s.force_permanent_on_battlefield(1, "Idol of the Deep King");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = card_of(&s, ring);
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
        let mut s = five_color_unfunded_setup(&["Tithing Blade", "Craw Wurm"]);
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_and_settle(&mut s, "Tithing Blade");
        assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 0);
        let blade = s.battlefield_permanents_named(0, "Tithing Blade")[0];
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let wurm_object = card_of(&s, wurm);
        craft(&mut s, blade, 0, "4B", wurm_object);
        assert_eq!(
            s.battlefield_permanents_named(0, "Consuming Sepulcher")
                .len(),
            1
        );
    }

    const GNOME_DECK: [&str; 4] = ["Idol of the Deep King", "Market Gnome", "Mox Jet", "Island"];

    /// Ruling 2023-11-10: a Gnome exiled by a mana ability while its controller
    /// pays for a craft ability triggers the same way. Rest in Peace turns
    /// Krark-Clan Ironworks's sacrifice into exile mid-payment.
    #[test]
    fn market_gnome_exiled_by_a_mana_ability_during_craft_payment_draws() {
        let mut s = five_color_unfunded_setup(&[
            "Idol of the Deep King",
            "Market Gnome",
            "Mox Jet",
            "Krark-Clan Ironworks",
            "Rest in Peace",
        ]);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let gnome = s.force_permanent_on_battlefield(0, "Market Gnome");
        let ironworks = s.force_permanent_on_battlefield(0, "Krark-Clan Ironworks");
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let gnome_card = card_of(&s, gnome);
        let mox = plant_in_graveyard(&mut s, 0, "Mox Jet");
        let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
        s.set_player_mana_pool(0, "R");
        activate(&mut s, idol, 0);
        select_card(&mut s, mox);
        activate(&mut s, ironworks, 0);
        select_card(&mut s, gnome_card);
        choose_mode(&mut s, 0);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, gnome_card)), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Dying is not exile: a Gnome that dies uses the other ability once.
    #[test]
    fn market_gnome_dying_gains_life_and_draws_once() {
        let mut s = five_color_unfunded_setup(&GNOME_DECK);
        let gnome = s.force_permanent_on_battlefield(0, "Market Gnome");
        let card = card_of(&s, gnome);
        let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        assert_eq!(s.life(0), life + 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    /// Exile outside craft payment (a plain move from the battlefield) and
    /// exile of a graveyard Gnome as a material do not trigger it.
    #[test]
    fn market_gnome_ignores_exile_outside_craft_payment() {
        let mut s = five_color_unfunded_setup(&GNOME_DECK);
        let gnome = s.force_permanent_on_battlefield(0, "Market Gnome");
        let card = card_of(&s, gnome);
        let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
        move_and_settle(&mut s, card, ZoneType::Exile);
        assert_eq!((s.life(0), s.zone_size(0, ZoneType::Hand)), (life, hand));

        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let in_graveyard = plant_in_graveyard(&mut s, 0, "Market Gnome");
        craft(&mut s, idol, 0, "2R", in_graveyard);
        assert_eq!(zone_of(&s, now(&s, in_graveyard)), Some(ZoneType::Exile));
        assert_eq!((s.life(0), s.zone_size(0, ZoneType::Hand)), (life, hand));
    }

    /// The Gnome's trigger goes above the craft ability: life and card
    /// come before the transformed Idol returns.
    #[test]
    fn market_gnome_resolves_before_the_crafted_permanent_returns() {
        let mut s = five_color_unfunded_setup(&GNOME_DECK);
        let idol = s.force_permanent_on_battlefield(0, "Idol of the Deep King");
        let gnome = s.force_permanent_on_battlefield(0, "Market Gnome");
        let gnome_card = card_of(&s, gnome);
        let (life, hand) = (s.life(0), s.zone_size(0, ZoneType::Hand));
        s.set_player_mana_pool(0, "2R");
        activate(&mut s, idol, 0);
        select_card(&mut s, gnome_card);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, gnome_card)), Some(ZoneType::Exile));
        assert_eq!(s.life(0), life + 1);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert!(s
            .battlefield_permanents_named(0, "Sovereign's Macuahuitl")
            .is_empty());
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Sovereign's Macuahuitl")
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
        let mut s = five_color_unfunded_setup(&deck);
        let front = s.force_permanent_on_battlefield(0, name);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring = card_of(&s, ring);
        craft(&mut s, front, index, pool, ring);
        let back = s.battlefield_permanents_named(0, back)[0];
        (s, back)
    }

    /// Braided Net enters with three counters and spends one
    /// to tap another nonland permanent, which then cannot activate while
    /// it stays tapped (CR 611.2b).
    #[test]
    fn braided_net_locks_the_permanent_it_taps() {
        let mut s = five_color_unfunded_setup(&["Braided Net", "Sunfire Torch", "Craw Wurm"]);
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
    fn clay_fired_bricks_fetch_a_plains_and_craft_into_kiln() {
        let mut s = five_color_unfunded_setup(&["Clay-Fired Bricks", "Plains", "Sol Ring"]);
        let life = s.life(0);
        let bricks = enter_and_settle(&mut s, "Clay-Fired Bricks");
        assert_eq!(s.life(0), life + 2);
        let bricks = permanent_of(&s, bricks).unwrap();
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring = card_of(&s, ring);
        craft(&mut s, bricks, 0, "5WW", ring);
        assert_eq!(s.battlefield_permanents_named(0, "Cosmium Kiln").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 2);
        let gnome = s.battlefield_permanents_named(0, "Gnome Token")[0];
        assert_eq!(s.game().characteristics(gnome).pt(), (2, 2));
    }

    #[test]
    fn idol_ping_and_macuahuitl_attach() {
        let mut s = five_color_unfunded_setup(&["Idol of the Deep King", "Craw Wurm", "Sol Ring"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        enter_until_target(&mut s, "Idol of the Deep King");
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 2);
        let idol = s.battlefield_permanents_named(0, "Idol of the Deep King")[0];
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        craft(&mut s, idol, 0, "2R", ring);
        assert_eq!(
            s.battlefield_permanents_named(0, "Sovereign's Macuahuitl")
                .len(),
            1
        );
        assert_eq!(s.game().characteristics(wurm).pt(), (8, 4));
    }

    #[test]
    fn lodestone_needle_stuns_and_compass_explores() {
        let mut s = five_color_unfunded_setup(&["Lodestone Needle", "Craw Wurm"]);
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_until_target(&mut s, "Lodestone Needle");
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
        let mut s = five_color_unfunded_setup(&["Master's Guide-Mural", "Sol Ring"]);
        enter_and_settle(&mut s, "Master's Guide-Mural");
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
        let mut s = five_color_unfunded_setup(&["Spring-Loaded Sawblades", "Craw Wurm"]);
        let untapped = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let victim = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.game_mut().state.permanents[victim]
            .as_mut()
            .unwrap()
            .tapped = true;
        enter_until_target(&mut s, "Spring-Loaded Sawblades");
        assert!(!s.choose_target(Target::Permanent(untapped)));
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert!(s.game().state.permanents[victim].is_none());
        let (mut s, chariot) = crafted(
            "Spring-Loaded Sawblades",
            0,
            "3W",
            "Bladewheel Chariot",
            &["Mox Jet"],
        );
        assert_eq!(s.game().characteristics(chariot).pt(), (5, 5));
        s.force_permanent_on_battlefield(0, "Mox Jet");
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        clear_summoning_sickness(&mut s, wurm);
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
        let mut s = five_color_unfunded_setup(&["Waterlogged Hulk", "Island"]);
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
        let quipu_card = card_of(&s, quipu);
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
        s.advance_to_step(StepKind::BeginningOfCombat);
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

    /// Stop after the sacrifice decision, before the reflexive damage resolves.
    fn blunderbuss_attack(creature: &str, accept: bool) -> (Scenario, PermanentId, PermanentId) {
        let (mut s, gun) = crafted("Dire Flail", 1, "3RR", "Dire Blunderbuss", &[creature]);
        let holder = s.force_permanent_on_battlefield(0, creature);
        let spare = s.force_permanent_on_battlefield(0, "Sol Ring");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        equip_with(&mut s, gun, 0, "1", holder);
        clear_summoning_sickness(&mut s, holder);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, holder);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, usize::from(!accept));
        if accept {
            let ring = card_of(&s, spare);
            assert_eq!(offered_cards(&s), [ring]);
            select_card(&mut s, ring);
            pass_until(&mut s, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(theirs)));
        }
        assert_eq!(s.game().state.permanents[spare].is_none(), accept);
        (s, holder, theirs)
    }

    /// Sacrificing another artifact deals damage equal to the attacker's
    /// power (9) to target creature; the Blunderbuss is never the sacrifice.
    #[test]
    fn dire_blunderbuss_attack_sacrifices_an_artifact_to_deal_power_damage() {
        let (mut s, holder, theirs) = blunderbuss_attack("Craw Wurm", true);
        assert_eq!(s.game().characteristics(holder).pt(), (9, 4));
        settle(&mut s);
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
        let (mut s, _, theirs) = blunderbuss_attack("Craw Wurm", false);
        settle(&mut s);
        assert_eq!(
            s.game().state.permanents[theirs].as_ref().unwrap().damage,
            0
        );
    }

    /// A tapped nonland permanent is still a legal target; its abilities
    /// stay locked and the Net spends its counter.
    #[test]
    fn braided_net_may_target_a_permanent_that_is_already_tapped() {
        let mut s = five_color_unfunded_setup(&["Braided Net", "Craw Wurm"]);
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
        let card = card_of(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        let back = now(&s, card);
        assert_eq!(zone_of(&s, back), Some(ZoneType::Library));
        move_card(&mut s, back, ZoneType::Battlefield);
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
            move_card(&mut s, bottom, ZoneType::Graveyard);
        }
        s.set_player_mana_pool(0, "3U");
        let card = card_of(&s, quipu);
        activate(&mut s, quipu, 0);
        settle(&mut s);
        let library = crate::support::inspect::library(&s, 0);
        assert_eq!(library.len(), 3, "one draw from three, then the Quipu");
        assert_eq!(library[0], now(&s, card), "the bottom is listed first");
    }

    /// The Manufactory ignores what became of the artifact that entered.
    #[test]
    fn masters_manufactory_works_after_the_entered_artifact_left() {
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
        move_card(&mut s, tote, ZoneType::Graveyard);
        settle(&mut s);
        let golems = s.battlefield_permanents_named(0, "Golem Token").len();
        activate(&mut s, factory, 0);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Golem Token").len(),
            golems + 1
        );
    }

    /// CR 608.2h: the reflexive ability uses the wielder's last-known power.
    #[test]
    fn dire_blunderbuss_damage_uses_the_wielders_last_known_power() {
        let (mut s, holder, theirs) = blunderbuss_attack("Craw Wurm", true);
        let card = card_of(&s, holder);
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert!(
            s.game().state.permanents[theirs].is_none(),
            "9 damage from the departed wielder kills a 6/4"
        );
    }

    /// CR 702.15a: a lifelink wielder that left still gains its controller life.
    #[test]
    fn dire_blunderbuss_damage_from_a_departed_lifelinker_gains_life() {
        let (mut s, holder, theirs) = blunderbuss_attack("Vampire Nighthawk", true);
        let power = s.game().characteristics(holder).pt().0;
        let life = s.life(0);
        let card = card_of(&s, holder);
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_everything(&mut s);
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
        let mut s = five_color_unfunded_setup(&DECK_GONDOLA);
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
        clear_summoning_sickness(&mut s, wurm);
        clear_summoning_sickness(&mut s, gondola);
        activate(&mut s, gondola, 0);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, gondola);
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
    use managym::state::{
        card::{Restriction, StaticAbility, StaticScope},
        effect::Modification,
        game_object::AttachmentTarget,
    };
    let mut s = five_color_unfunded_setup(&["Deconstruction Hammer", "Craw Wurm", "Pirate Hat"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    clear_summoning_sickness(&mut s, wurm);
    s.force_permanent_on_battlefield(1, "Pirate Hat");
    let hammer = s.force_permanent_on_battlefield(0, "Deconstruction Hammer");
    let creature = card_of(&s, wurm);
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

/// CR 602.2: a creature's other controller cannot pay the Hammer's
/// sacrifice cost, so the granted ability is not offered to them.
#[test]
fn deconstruction_hammer_grants_nothing_usable_to_another_controller() {
    use managym::state::game_object::AttachmentTarget;
    for hammer_controller in [0, 1] {
        let mut s =
            five_color_unfunded_setup(&["Deconstruction Hammer", "Craw Wurm", "Pirate Hat"]);
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        clear_summoning_sickness(&mut s, wurm);
        s.force_permanent_on_battlefield(1, "Pirate Hat");
        let hammer = s.force_permanent_on_battlefield(hammer_controller, "Deconstruction Hammer");
        let creature = card_of(&s, wurm);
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
    let sees_library = |s: &Scenario, viewer| {
        let view = Observation::for_player(s.game(), PlayerId(viewer));
        view.agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .any(|card| card.zone == ZoneType::Library)
    };
    let mut s = five_color_unfunded_setup(&["Glowcap Lantern", "Craw Wurm", "Forest"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let lantern = s.force_permanent_on_battlefield(0, "Glowcap Lantern");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !sees_library(&s, 0),
        "unattached: the lantern isn't that bright"
    );
    equip_with(&mut s, lantern, 0, "2", wurm);
    assert!(
        sees_library(&s, 0),
        "attached: visible at once, no stack use"
    );
    assert!(!sees_library(&s, 1), "the opponent cannot see the top card");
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
    enter_until_target(&mut s, "Lodestone Needle");
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert!(tapped(&s, theirs));
    assert_eq!(counters_of(&s, theirs, CounterKind::Stun), 2);
}

/// CR 608.2b: if the Cache is gone as its ability resolves, no counter moves.
#[test]
fn explorers_cache_moves_nothing_when_it_left_before_resolution() {
    let mut s = five_color_unfunded_setup(&["Explorer's Cache", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let cache = s.force_permanent_on_battlefield(0, "Explorer's Cache");
    set_counters(&mut s, cache, CounterKind::PlusOnePlusOne, 2);
    let card = card_of(&s, cache);
    activate(&mut s, cache, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(counters_of(&s, wurm, CounterKind::PlusOnePlusOne), 0);
}

/// CR 608.2h: Geode Grotto's X is fixed as it resolves, then stays fixed.
#[test]
fn geode_grotto_fixes_x_as_its_ability_resolves() {
    let mut s = five_color_unfunded_setup(&["Dowsing Device", "Craw Wurm", "Tinker's Tote"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Tinker's Tote");
    }
    enter_and_settle(&mut s, "Dowsing Device");
    let grotto = s.battlefield_permanents_named(0, "Geode Grotto")[0];
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let base = s.game().characteristics(wurm).pt().0;
    s.set_player_mana_pool(0, "2R");
    activate(&mut s, grotto, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    pay_rest(&mut s);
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
    let mut s = five_color_unfunded_setup(&["Sunfire Torch", "Vampire Nighthawk"]);
    let nighthawk = s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
    clear_summoning_sickness(&mut s, nighthawk);
    let torch = enter_and_settle(&mut s, "Sunfire Torch");
    let torch = permanent_of(&s, torch).unwrap();
    equip_with(&mut s, torch, 0, "1", nighthawk);
    let life = s.life(0);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, nighthawk);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s
        .battlefield_permanents_named(0, "Sunfire Torch")
        .is_empty());
    crate::support::play::target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 18);
    assert_eq!(s.life(0), life + 2, "the Nighthawk dealt it: lifelink");
}

mod caves_and_discover {
    use crate::support::{
        game::{
            enter_battlefield, five_color_setup, five_color_unfunded_setup, force_new_card_in_hand,
            pin_top, planeswalker_with_loyalty, plant_in_graveyard, put_onto_battlefield,
        },
        inspect::{counters_of, now, permanent_named, zone_of},
        play::{
            activate, animate_land, cast_card, enchant_with, pay_rest, resolve_everything, settle,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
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
            assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard), "{name}");
            // Disenchant has no legal target, so discover puts it into hand.
            assert_eq!(zone_of(&s, ids[1]), Some(ZoneType::Hand), "{name}");
            assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Library), "{name}");
        }
    }

    #[test]
    fn captivating_cave_sacrifices_for_two_counters() {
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
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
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
        permanent_named(&s, "Treasure Token");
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
        assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Hand));
    }

    #[test]
    fn chimil_discovers_five_at_your_end_step() {
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Disenchant"]);
        let ids = pin_top(&mut s, &["Disenchant"]);
        enter_battlefield(&mut s, "Chimil, the Inner Sun");
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Hand));
    }

    #[test]
    fn zoetic_glyph_animates_an_artifact() {
        let mut s = five_color_setup(&["Zoetic Glyph", "Sol Ring"]);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        enchant_with(&mut s, "Zoetic Glyph", "2U", ring);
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
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].mana_pool.mana[3], 2);
        for card in [ogre, giant] {
            let card = now(&s, card);
            assert!(crate::support::play::castable_with_pool(
                &mut s, "4RR", card
            ));
        }
    }
}

mod enchantments_and_flips {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
            force_new_card_in_hand, pin_top, plant_in_graveyard, put_onto_battlefield,
            set_counters, Scenario,
        },
        inspect::{counters_of, permanent_named, permanent_of, zone_of},
        play::{
            activate, attack_with, bolt, cast, cast_card, choose_mode, enchant_with, offers_attack,
            pay_rest, resolve_top, select_card, settle, tap_for_mana,
        },
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{ObjectId, PermanentId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    fn transform_and_tap(s: &mut Scenario, source: PermanentId) {
        s.game_mut()
            .transform_permanent(source, managym::flow::zones::TransformCause::Instruction);
        clear_summoning_sickness(s, source);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(s, source);
    }

    #[test]
    fn brass_tunnel_grinder_draws_one_then_flips_after_three_descents() {
        let mut s = five_color_setup(&["Brass's Tunnel-Grinder", "Forest"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        let grinder_card = crate::support::play::enter_and_settle(&mut s, "Brass's Tunnel-Grinder");
        let grinder = permanent_of(&s, grinder_card).unwrap();
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        set_counters(&mut s, grinder, CounterKind::Bore, 2);
        crate::support::game::move_from_library(&mut s, 0, "Forest", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(grinder).name,
            "Tecutlan, the Searing Rift"
        );
    }

    fn cast_serpent_with_tecutlan() -> (Scenario, ObjectId) {
        let mut s = five_color_unfunded_setup(&[
            "Brass's Tunnel-Grinder",
            "Stonecoil Serpent",
            "Lightning Bolt",
        ]);
        let grinder = s.force_permanent_on_battlefield(0, "Brass's Tunnel-Grinder");
        let bolt = pin_top(&mut s, &["Lightning Bolt"])[0];
        transform_and_tap(&mut s, grinder);
        cast(&mut s, "Stonecoil Serpent");
        choose_mode(&mut s, 1);
        (s, bolt)
    }

    #[test]
    fn tecutlan_trigger_reads_the_chosen_x_of_the_permanent_spell() {
        let (mut s, bolt) = cast_serpent_with_tecutlan();
        settle(&mut s);
        // With X = 1 the Bolt is within discover range (CR 202.3e).
        assert!(matches!(
            zone_of(&s, bolt),
            Some(ZoneType::Hand | ZoneType::Graveyard)
        ));
    }

    #[test]
    fn tecutlan_trigger_resolves_before_the_spell_that_caused_it() {
        let (mut s, _) = cast_serpent_with_tecutlan();
        resolve_top(&mut s);
        crate::support::inspect::stack_spell_card(&s, "Stonecoil Serpent");
    }

    #[test]
    fn deeproot_pilgrimage_makes_a_hexproof_merfolk_for_tapped_nontoken_merfolk() {
        let mut s = five_color_setup(&["Deeproot Pilgrimage", "Hullbreacher"]);
        s.force_permanent_on_battlefield(0, "Deeproot Pilgrimage");
        let merfolk = put_onto_battlefield(&mut s, 0, "Hullbreacher");
        clear_summoning_sickness(&mut s, merfolk);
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
        let back = permanent_of(&s, object).expect("returned");
        assert!(crate::support::inspect::tapped(&s, back));
        assert_eq!(s.game().characteristics(back).pt(), (2, 2));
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
        clear_summoning_sickness(&mut s, ogre);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        enchant_with(&mut s, "Petrify", "1W", ogre);
        enchant_with(&mut s, "Petrify", "1W", ring);
        assert!(!crate::support::inspect::can_activate(&s, ring));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!offers_attack(&mut s, ogre));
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
        crate::support::play::pass_until(
            &mut s,
            managym::agent::action::ActionSpaceKind::LookAndSelect,
        );
        select_card(&mut s, cave);
        settle(&mut s);
        let land = permanent_of(&s, cave).expect("cave in play");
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

    /// The until-end-of-turn grant belongs to the player (CR 611.2a): it
    /// outlasts the Vehicle, and only its controller sees the top card.
    #[test]
    fn the_belligerent_grant_outlasts_the_vehicle_and_stays_private() {
        use managym::state::game_object::PlayerId;
        use managym::{agent::observation::Observation, state::zone::ZoneType};
        let mut s = five_color_setup(&["The Belligerent", "Forest"]);
        let vehicle = s.force_permanent_on_battlefield(0, "The Belligerent");
        clear_summoning_sickness(&mut s, vehicle);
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
        let object = crate::support::inspect::card_of(&s, vehicle);
        crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        assert!(
            Observation::for_player(s.game(), PlayerId(0))
                .agent_cards
                .iter()
                .any(|card| card.zone == ZoneType::Library),
            "the controller looks at the top card"
        );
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
        let well = crate::support::play::enter_and_settle(&mut s, "The Everflowing Well");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
        for _ in 0..8 {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        let pools = permanent_of(&s, well).unwrap();
        assert_eq!(s.game().characteristics(pools).name, "The Myriad Pools");
    }

    fn cast_with_pools(spell: &str, counters: i32) -> (Scenario, PermanentId) {
        let mut s = five_color_unfunded_setup(&["The Everflowing Well", spell, "Gray Ogre"]);
        let pools = s.force_permanent_on_battlefield(0, "The Everflowing Well");
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, counters);
        transform_and_tap(&mut s, pools);
        cast(&mut s, spell);
        if spell == "Stonecoil Serpent" {
            choose_mode(&mut s, 1);
        }
        assert!(s.choose_target(Target::Permanent(ogre)));
        (s, ogre)
    }

    #[test]
    fn the_myriad_pools_copies_a_permanent_spell_onto_another_permanent() {
        let (mut s, ogre) = cast_with_pools("Sol Ring", 0);
        settle(&mut s);
        assert!(s.game().characteristics(ogre).types.is_artifact());
    }

    /// Ruling 1359eb8c1b83: the target is not entering, so the copied
    /// spell's enters trigger does not apply to it.
    #[test]
    fn the_myriad_pools_copy_does_not_gain_the_spells_enters_trigger() {
        let (mut s, ogre) = cast_with_pools("Spyglass Siren", 0);
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).name, "Spyglass Siren");
        // Only the resolved Siren's own enters trigger makes a Map.
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }

    /// Ruling 4238ff384c21: the Pools trigger resolves before the spell that
    /// caused it, so the target is already a copy while the spell is on the stack.
    #[test]
    fn the_myriad_pools_trigger_resolves_before_the_spell() {
        let (mut s, ogre) = cast_with_pools("Spyglass Siren", 0);
        assert_eq!(s.game().state.stack_objects.len(), 2);
        resolve_top(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(s.game().characteristics(ogre).name, "Spyglass Siren");
    }

    /// Ruling d04e239c0cd2: the target copies the printed card (the real
    /// Siren's characteristics), not the Ogre's own.
    #[test]
    fn the_myriad_pools_copy_takes_the_printed_card() {
        let (mut s, ogre) = cast_with_pools("Spyglass Siren", 0);
        settle(&mut s);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (1, 1));
    }

    /// Ruling ffcfa791c0fd: an X spell copied onto a permanent has X = 0 there.
    #[test]
    fn the_myriad_pools_copy_of_an_x_spell_has_x_zero_on_the_battlefield() {
        // A counter keeps the 0/0 Serpent copy alive.
        let (mut s, ogre) = cast_with_pools("Stonecoil Serpent", 1);
        resolve_top(&mut s);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.name, "Stonecoil Serpent");
        assert_eq!(crate::support::inspect::observed(&s, ogre).mana_value(), 0);
    }

    /// Ruling 1ec85c117707: existing non-copy effects (counters) keep applying.
    #[test]
    fn the_myriad_pools_copy_keeps_existing_counters() {
        let (mut s, ogre) = cast_with_pools("Spyglass Siren", 1);
        settle(&mut s);
        let c = s.game().characteristics(ogre);
        assert_eq!((c.power, c.toughness), (2, 2));
    }
}

/// Matzalantli, Tarrian's Journal and The Skullspore Nexus.
mod graveyard_doors_and_nexus {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, put_onto_battlefield, set_counters},
        inspect::{can_cast, permanent_of, tapped},
        play::{activate, cast, cast_card, offers_ability, resolve_everything, settle},
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind};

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
        assert!(!offers_ability(&mut s, door, 1), "two permanent types");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        assert!(!offers_ability(&mut s, door, 1), "three permanent types");
        plant_in_graveyard(&mut s, 0, "Eaten by Piranhas");
        assert!(offers_ability(&mut s, door, 1), "four permanent types");
        activate(&mut s, door, 1);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(door).name, "The Core");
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
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
        crate::support::play::tap_for_mana(&mut s, door);
        assert!(s.game().state.stack_objects.is_empty(), "no stack object");
        assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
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
        let ogre = permanent_of(&s, ogre).expect("the Ogre resolved");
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
        activate(&mut s, journal, 0);
        resolve_everything(&mut s);
        assert!(can_cast(&s, giant), "the second permission is its own slot");
        cast_card(&mut s, giant);
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        assert!(permanent_of(&s, giant).is_some());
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

    /// CR 614.1a: the replaced explore never happens, so it emits no
    /// Explored; Merfolk Cave-Diver sees only the replacement's explore.
    #[test]
    fn a_replaced_explore_emits_no_explored_event() {
        let mut s = five_color_setup(&[
            "Twists and Turns",
            "Merfolk Cave-Diver",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        let diver = s.force_permanent_on_battlefield(0, "Merfolk Cave-Diver");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        let base = s.game().characteristics(diver).power;
        explore_with_map(&mut s, ogre);
        answer_scry(&mut s, false);
        answer_explore(&mut s, false);
        settle(&mut s);
        assert_eq!(s.game().characteristics(diver).power, base + 1);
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
            "Merfolk Cave-Diver",
            "Nicanzil, Current Conductor",
            "High Fae Trickster",
            "Imprisoned in the Moon",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Twists and Turns");
        s.force_permanent_on_battlefield(0, "Captain Kathryn Janeway");
        s.force_permanent_on_battlefield(1, "High Fae Trickster");
        let diver = s.force_permanent_on_battlefield(0, "Merfolk Cave-Diver");
        let nicanzil = s.force_permanent_on_battlefield(0, "Nicanzil, Current Conductor");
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
        assert_eq!(s.game().characteristics(diver).power, 2);
        assert_eq!(counters(&s, nicanzil), 0);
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
        crate::support::inspect::counters_of(s, calendar, CounterKind::Time)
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
        let (mut s, calendar, _) = tapped_board(3);
        s.advance_to_active_step(0, StepKind::Upkeep);
        assert_eq!(time(&s, calendar), 0, "counters wait for resolution");
        assert_eq!(s.game().state.stack_objects.len(), 1);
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
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands},
        inspect::{card_of, permanent_named, top_activation, zone_of},
        play::{activate, activate_first, offers_ability, pay_rest, resolve_top, select_card},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    const LOCUS: &str = "Locus of Enlightenment";

    fn jewel_with_elves(elves: usize) -> (Scenario, PermanentId, Vec<ObjectId>) {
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
                card_of(&s, id)
            })
            .collect();
        force_lands(&mut s, 0, "Island", 9);
        s.advance_to_active_step(0, StepKind::Main);
        (s, jewel, elves)
    }

    fn craft(s: &mut Scenario, jewel: PermanentId) -> PermanentId {
        activate(s, jewel, 1);
        pay_rest(s);
        settle(s);
        permanent_named(s, LOCUS)
    }

    #[test]
    fn four_battlefield_materials_return_it_transformed() {
        let (mut s, jewel, elves) = jewel_with_elves(4);
        craft(&mut s, jewel);
        for object in elves {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a, 111.7: tokens you control may be exiled as materials;
    /// they cease to exist rather than stay in exile.
    #[test]
    fn tokens_may_be_exiled_as_materials() {
        use managym::state::game_object::PlayerId;
        let (mut s, jewel, elves) = jewel_with_elves(2);
        for _ in 0..2 {
            s.game_mut()
                .create_token("token.treasure", PlayerId(0))
                .unwrap();
        }
        craft(&mut s, jewel);
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
        for object in elves {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a: fewer than four materials cannot pay.
    #[test]
    fn three_materials_cannot_craft() {
        let (mut s, jewel, _) = jewel_with_elves(3);
        assert!(!offers_ability(&mut s, jewel, 1));
    }

    /// Lands and permanents without activated abilities are not materials.
    #[test]
    fn lands_and_vanilla_permanents_are_not_materials() {
        let (mut s, jewel, _) = jewel_with_elves(3);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert!(!offers_ability(&mut s, jewel, 1));
    }

    /// CR 702.167a: materials may come from both zones in the same payment.
    #[test]
    fn graveyard_cards_are_materials() {
        let (mut s, jewel, elves) = jewel_with_elves(2);
        let graveyard = [
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
        ];
        craft(&mut s, jewel);
        for object in elves.into_iter().chain(graveyard) {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        }
    }

    /// CR 702.167a: "four or more" lets a fifth material be chosen; all
    /// five are exiled.
    #[test]
    fn five_materials_may_be_exiled() {
        let (mut s, jewel, elves) = jewel_with_elves(3);
        let graveyard = [
            plant_in_graveyard(&mut s, 0, "Llanowar Elves"),
            plant_in_graveyard(&mut s, 0, "Aether Syphon"),
        ];
        s.set_player_mana_pool(0, "8U");
        activate(&mut s, jewel, 1);
        spend_colorless(&mut s);
        for &material in elves.iter().chain(&graveyard) {
            select_card(&mut s, material);
        }
        pay_rest(&mut s);
        settle(&mut s);
        permanent_named(&s, LOCUS);
        for object in elves.into_iter().chain(graveyard) {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        }
    }

    /// Fill the remaining material slots with Elves.
    fn locus_from(materials: &[&str], extra: &[&str]) -> (Scenario, PermanentId) {
        let mut names = vec!["The Enigma Jewel", "Llanowar Elves", "Gray Ogre"];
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
        let locus = craft(&mut s, jewel);
        (s, locus)
    }

    /// CR 702.167b, 613.1f: the Syphon donates its draw ability.
    #[test]
    fn locus_inherits_the_materials_activated_abilities() {
        let (mut s, locus) = locus_from(&["Aether Syphon"], &[]);
        assert!(offers_ability(&mut s, locus, 0));
    }

    #[test]
    fn activating_a_nonmana_ability_is_copied() {
        let (mut s, locus) = locus_from(&["Aether Syphon"], &[]);
        let before = s.zone_size(0, ZoneType::Hand);
        activate_first(&mut s, locus);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            before + 2,
            "the draw and its copy"
        );
    }

    /// Ruling 2023-11-10: a copy of a modal ability has the same mode; the
    /// copy's controller makes no new choice (CR 707.10, 700.2). Breya's
    /// Apprentice mode 1 gives +2/+0, so the Ogre ends at 2 + 2 + 2.
    #[test]
    fn a_copy_of_a_modal_ability_keeps_its_mode() {
        use crate::support::play::choose_mode;
        let (mut s, locus) = locus_from(&["Breya's Apprentice"], &[]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let treasure = s
            .game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let treasure = card_of(&s, treasure);
        activate(&mut s, locus, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        select_card(&mut s, treasure);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().kind,
            ActionSpaceKind::Priority,
            "no second mode choice"
        );
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, 6);
    }

    /// Ruling 2023-11-10: a card that is not a transforming double-faced card
    /// and copies the Jewel stays in exile after crafting (CR 702.167a, 707.2).
    #[test]
    fn a_copy_of_the_jewel_that_crafts_stays_in_exile() {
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
        select_card(&mut s, metamorph);
        settle(&mut s);
        let copy = crate::support::inspect::permanent_of(&s, metamorph)
            .expect("Metamorph on the battlefield");
        activate(&mut s, copy, 1);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(0, "Llanowar Elves")
                .is_empty(),
            "the craft cost was paid"
        );
        assert!(
            s.battlefield_permanents_named(0, LOCUS).is_empty(),
            "no Locus of Enlightenment returns"
        );
        assert_eq!(zone_of(&s, metamorph), Some(ZoneType::Exile));
    }

    /// Ruling 21e14e6da2fb (CR 707.10): choices made as the ability resolves
    /// are made separately by the original and by the copy. Strix Lookout
    /// loots, so each of the two resolutions asks its own discard.
    #[test]
    fn the_copy_makes_its_own_resolution_choices() {
        let (mut s, locus) = locus_from(&["Strix Lookout"], &[]);
        s.set_player_mana_pool(0, "1U");
        activate(&mut s, locus, 0);
        pay_rest(&mut s);
        for _ in 0..2 {
            pass_until(&mut s, ActionSpaceKind::Discard);
            s.step_action(0);
        }
        assert!(s.game().state.stack_objects.is_empty());
    }

    /// Ruling eb8289fc26c3: a copy of an ability with X has the same X. Berta
    /// makes a Fractal with X counters; the copy makes a second one with X.
    #[test]
    fn a_copy_of_an_x_ability_has_the_same_x() {
        use crate::support::play::choose_mode;
        let (mut s, locus) = locus_from(&["Berta, Wise Extrapolator"], &[]);
        activate(&mut s, locus, 0);
        choose_mode(&mut s, 2);
        pay_rest(&mut s);
        settle(&mut s);
        let fractals = s.battlefield_permanents_named(0, "Fractal Token");
        assert_eq!(fractals.len(), 2, "the ability and its copy each make one");
        for f in fractals {
            assert_eq!(s.game().characteristics(f).power, 2, "same X for the copy");
        }
    }

    /// CR 602.2, 707.10: Locus copies an ability activated from a hand too
    /// (`ActivatesAbility.any_zone`): cycling Pest Control draws twice.
    #[test]
    fn cycling_from_hand_is_copied() {
        let (mut s, _) = locus_from(&[], &["Pest Control"]);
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

    fn bombardment_locus() -> (Scenario, PermanentId) {
        let (mut s, locus) = locus_from(&["Goblin Bombardment"; 2], &[]);
        // Leave a third sacrifice available so the once-per-turn limit is observable.
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        (s, locus)
    }

    fn bombard_opponent(s: &mut Scenario, locus: PermanentId, index: usize) {
        activate(s, locus, index);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let fodder = card_of(s, permanent_named(s, "Gray Ogre"));
        select_card(s, fodder);
    }

    #[test]
    fn the_copy_has_the_same_targets_as_the_original() {
        let (mut s, locus) = bombardment_locus();
        bombard_opponent(&mut s, locus, 0);
        settle(&mut s);
        assert_eq!(s.life(1), 18, "the ability and its copy");
    }

    /// Ruling 29fd34317fdf: keyword-granted activated abilities (equip) count
    /// as activated abilities for Craft, and Locus gains them.
    #[test]
    fn keyword_activated_abilities_count_as_craft_materials() {
        let (s, locus) = locus_from(&["Bonesplitter"; 4], &[]);
        assert_eq!(s.game().characteristics(locus).activated_abilities.len(), 4);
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
        let (mut s, locus) = locus_from(&["Goblin Bombardment"], &[]);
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
        let (mut s, locus) = locus_from(&[], &[]);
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
        let (mut s, locus) = bombardment_locus();
        bombard_opponent(&mut s, locus, 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(s.life(1), 19, "original hit the opponent");
        assert_eq!(s.life(0), 19, "copy hit its controller");
    }

    /// CR 602.5b: each instance of an inherited ability is limited
    /// separately, so two Bombardments give two activations per turn.
    #[test]
    fn duplicate_materials_each_get_their_own_once_per_turn_limit() {
        let (mut s, locus) = bombardment_locus();
        assert!(offers_ability(&mut s, locus, 1));
        for index in 0..2 {
            assert!(offers_ability(&mut s, locus, index));
            bombard_opponent(&mut s, locus, index);
            settle(&mut s);
            assert!(!offers_ability(&mut s, locus, index));
        }
        assert!(!crate::support::inspect::can_activate(&s, locus));
    }

    /// Ruling 2023-11-10: the copy made by Locus's trigger resolves before the
    /// original ability (CR 603.3b puts the trigger above it; the copy it
    /// creates is the newest, topmost object).
    #[test]
    fn the_copy_resolves_before_the_original() {
        let (mut s, locus) = bombardment_locus();
        bombard_opponent(&mut s, locus, 0);
        let original = top_activation(&s).id;
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert_eq!(s.game().state.stack_objects.len(), 2);
        assert_ne!(top_activation(&s).id, original);

        resolve_top(&mut s);
        assert_eq!(s.life(1), 19, "one resolved");
        assert_eq!(top_activation(&s).id, original, "the original is left");
    }

    /// Ruling 2023-11-10: an inherited ability that names its source card
    /// refers to Locus of Enlightenment instead. The Calendar's "double the
    /// number of time counters on it" doubles Locus's counters, once for the
    /// ability and once for its copy.
    #[test]
    fn an_inherited_ability_that_names_its_card_refers_to_locus() {
        let (mut s, locus) = locus_from(&["The Millennium Calendar"], &[]);
        crate::support::game::set_counters(&mut s, locus, CounterKind::Time, 1);
        activate_first(&mut s, locus);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, locus, CounterKind::Time), 4);
    }

    /// Ruling 2023-11-10: Craft is an activated ability, so mana from the
    /// Jewel's own "spend only to activate abilities" ability may pay for it.
    #[test]
    fn the_jewels_own_mana_pays_for_its_craft() {
        let mut s = five_color_unfunded_setup(&["The Enigma Jewel", "Bonesplitter"]);
        let jewel = s.force_permanent_on_battlefield(0, "The Enigma Jewel");
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Bonesplitter");
        }
        // With seven lands only the Jewel can supply the last {C}{C}.
        force_lands(&mut s, 0, "Island", 7);
        craft(&mut s, jewel);
    }
}

mod ruling_witnesses {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, put_onto_battlefield, set_counters},
        inspect::counters_of,
        play::{attack_with, enchant_with, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind},
    };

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
        assert_eq!(s.game().characteristics(shadows).name, "Shadows' Lair");
        assert_eq!(counters_of(&s, shadows, CounterKind::Dread), 3);
        let view = s.game().characteristics(a);
        assert!(view.keywords.has(Keyword::Deathtouch) && view.keywords.has(Keyword::Lifelink));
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
        use crate::support::inspect::{top_spell, zone_of};
        use crate::support::play::{cast_card, resolve_top, spend_colorless};
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Counterspell"]);
        let chimil = force_new_card_in_hand(&mut s, 0, "Chimil, the Inner Sun");
        cast_card(&mut s, chimil);
        spend_colorless(&mut s);
        let spell = top_spell(&s).object;
        let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, chimil), Some(ZoneType::Graveyard));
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
        let mut s = five_color_setup(&["Zoetic Glyph", "Juggernaut"]);
        let juggernaut = put_onto_battlefield(&mut s, 0, "Juggernaut");
        enchant_with(&mut s, "Zoetic Glyph", "2U", juggernaut);
        let view = s.game().characteristics(juggernaut);
        assert_eq!(view.pt(), (5, 4));
        assert!(view.is_creature() && view.types.is_artifact());
    }

    /// If the artifact is gone as Zoetic Glyph resolves, it goes from the
    /// stack to the graveyard, so its leaves-the-battlefield trigger never fires.
    #[test]
    fn zoetic_glyph_fizzles_when_its_artifact_is_destroyed_in_response() {
        use crate::support::{
            game::force_new_card_in_hand,
            inspect::zone_of,
            play::{cast_card, pay_rest, resolve_everything, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Zoetic Glyph", "Sol Ring", "Disenchant", "Gray Ogre"]);
        let ring = put_onto_battlefield(&mut s, 0, "Sol Ring");
        let glyph = force_new_card_in_hand(&mut s, 0, "Zoetic Glyph");
        cast_card(&mut s, glyph);
        assert!(s.choose_target(Target::Permanent(ring)));
        pay_rest(&mut s);
        let dis = force_new_card_in_hand(&mut s, 0, "Disenchant");
        cast_card(&mut s, dis);
        assert!(s.choose_target(Target::Permanent(ring)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[ring].is_none());
        assert_eq!(zone_of(&s, glyph), Some(ZoneType::Graveyard));
    }

    /// CR 608.2b: Etali's Favor with its creature destroyed in response is
    /// countered on resolution, never enters, and never discovers.
    #[test]
    fn etalis_favor_fizzles_without_discovering_when_its_creature_dies() {
        use crate::support::{
            game::{force_new_card_in_hand, pin_top},
            inspect::zone_of,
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
        let kill = force_new_card_in_hand(&mut s, 0, "Doom Blade");
        cast_card(&mut s, kill);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(zone_of(&s, favor), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Library));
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
        let dino = permanent_named(&s, "Dinosaur Token");
        assert_eq!(s.game().characteristics(dino).pt(), (3, 1));
        assert_eq!(top_spell(&s).object, crate::support::inspect::now(&s, ring));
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
        crate::support::inspect::permanent_named(&s, "The Tomb of Aclazotz");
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
            inspect::{top_spell, zone_of},
            play::{cast_card, resolve_everything, spend_colorless},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Chimil, the Inner Sun", "Sol Ring", "Counterspell"]);
        s.force_permanent_on_battlefield(0, "Chimil, the Inner Sun");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        cast_card(&mut s, ring);
        spend_colorless(&mut s);
        let spell = top_spell(&s).object;
        let counter = force_new_card_in_hand(&mut s, 0, "Counterspell");
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(spell)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, ring), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, counter), Some(ZoneType::Graveyard));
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

    /// CR 616.1: the player orders the two entry replacements.
    #[test]
    fn spelunking_lets_you_order_it_against_a_land_that_enters_tapped() {
        use crate::support::{
            game::move_to_hand,
            inspect::{permanent_of, tapped},
            play::{choose, choose_replacement},
        };
        use managym::agent::action::Action;
        let tapped_after = |mode| {
            let mut s = five_color_setup(&["Spelunking", "Gruul Guildgate"]);
            s.force_permanent_on_battlefield(0, "Spelunking");
            let gate = move_to_hand(&mut s, "Gruul Guildgate");
            choose(
                &mut s,
                |a| matches!(a, Action::PlayLand { object, .. } if *object == gate),
            );
            choose_replacement(&mut s, mode);
            settle(&mut s);
            tapped(&s, permanent_of(&s, gate).expect("land entered"))
        };
        assert_ne!(tapped_after(0), tapped_after(1));
    }

    /// A land that entered tapped before Spelunking was on the battlefield stays tapped.
    #[test]
    fn spelunking_does_not_untap_a_land_that_already_entered_tapped() {
        use crate::support::{inspect::tapped, play::play_land};
        let mut s = five_color_setup(&["Spelunking", "Gruul Guildgate"]);
        let gate = play_land(&mut s, "Gruul Guildgate");
        assert!(tapped(&s, gate));
        s.force_permanent_on_battlefield(0, "Spelunking");
        assert!(tapped(&s, gate));
    }

    /// CR 613.4c: counters apply on top of the 5/4 base set by Zoetic Glyph.
    #[test]
    fn zoetic_glyph_keeps_counters_on_top_of_the_new_base_power_and_toughness() {
        let mut s = five_color_setup(&["Zoetic Glyph", "Juggernaut"]);
        let jugg = put_onto_battlefield(&mut s, 0, "Juggernaut");
        set_counters(&mut s, jugg, CounterKind::PlusOnePlusOne, 2);
        enchant_with(&mut s, "Zoetic Glyph", "2U", jugg);
        assert_eq!(s.game().characteristics(jugg).pt(), (7, 6));
    }

    /// An Equipment that becomes a creature stops being attached to its host.
    #[test]
    fn zoetic_glyph_unattaches_an_equipment_that_becomes_a_creature() {
        use crate::support::{inspect::permanent, play::activate};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Zoetic Glyph", "Bonesplitter", "Gray Ogre"]);
        let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
        let gear = s.force_permanent_on_battlefield(0, "Bonesplitter");
        s.set_player_mana_pool(0, "1");
        activate(&mut s, gear, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(permanent(&s, gear).attached_to.is_some());
        enchant_with(&mut s, "Zoetic Glyph", "2U", gear);
        assert!(permanent(&s, gear).attached_to.is_none());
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
        enchant_with(&mut s, "Petrify", "1W", gear);
        enchant_with(&mut s, "Petrify", "1W", vehicle);
        assert!(!can_activate(&s, gear), "Equip is shut off");
        assert!(!can_activate(&s, vehicle), "Crew is shut off");
    }
}

mod creatures {
    use super::*;
    use crate::support::{
        cards::blocks_against,
        game::{enter_battlefield, shorten_library},
        inspect::{hand, keywords, library, library_card},
        play::{
            activate_card, attack_with_group, bolt, cast_card, castable_with_pool, search_select,
            settle_answering_may,
        },
    };

    #[test]
    fn malamet_brawler_gives_an_attacker_trample() {
        let mut s = five_color_setup(&["Malamet Brawler", "Gray Ogre"]);
        let brawler = s.force_permanent_on_battlefield(0, "Malamet Brawler");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, brawler);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[brawler, ogre]);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Trample));
        assert!(!keywords(&s, brawler).has(Keyword::Trample));
    }

    #[test]
    fn malamet_veteran_needs_four_permanent_cards_in_the_graveyard() {
        for (graveyard, counters) in [(3, 0), (4, 1)] {
            let mut s = five_color_setup(&["Malamet Veteran", "Forest", "Lightning Bolt"]);
            let vet = s.force_permanent_on_battlefield(0, "Malamet Veteran");
            clear_summoning_sickness(&mut s, vet);
            for _ in 0..graveyard {
                plant_in_graveyard(&mut s, 0, "Forest");
            }
            // Instants do not count.
            plant_in_graveyard(&mut s, 0, "Lightning Bolt");
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, vet);
            if counters == 1 {
                pass_until(&mut s, ActionSpaceKind::ChooseTarget);
                assert!(s.choose_target(Target::Permanent(vet)));
            }
            settle(&mut s);
            assert_eq!(counters_of(&s, vet, CounterKind::PlusOnePlusOne), counters);
        }
    }

    #[test]
    fn malamet_war_scribe_pumps_only_current_creatures_you_control() {
        let mut s = five_color_setup(&["Malamet War Scribe", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let scribe = enter_and_settle(&mut s, "Malamet War Scribe");
        let scribe = permanent_of(&s, scribe).unwrap();
        assert_eq!(s.game().characteristics(mine).power, 4);
        assert_eq!(s.game().characteristics(scribe).power, 6);
        assert_eq!(s.game().characteristics(theirs).power, 2);
    }

    fn cycles_for_a_land(name: &str, land: &str) {
        let mut s = five_color_setup(&[name]);
        let cycler = force_new_card_in_hand(&mut s, 0, name);
        s.set_player_mana_pool(0, "2");
        activate_card(&mut s, cycler, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(zone_of(&s, cycler), Some(ZoneType::Graveyard));
        assert!(hand(&s, 0).iter().any(|c| s.game().state[*c].name == land));
    }

    #[test]
    fn marauding_brinefang_islandcycles() {
        cycles_for_a_land("Marauding Brinefang", "Island");
    }

    #[test]
    fn marauding_brinefang_has_ward_three() {
        let mut s = five_color_unfunded_setup(&["Marauding Brinefang", "Lightning Bolt"]);
        let fang = s.force_permanent_on_battlefield(1, "Marauding Brinefang");
        let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(fang)));
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
        assert!(s.game().state.permanents[fang].is_some());
        assert_eq!(s.life(1), 20);
    }

    #[test]
    fn mineshaft_spider_may_mill_two() {
        for accept in [true, false] {
            let mut s = five_color_setup(&["Mineshaft Spider"]);
            let before = library(&s, 0).len();
            enter_battlefield(&mut s, "Mineshaft Spider");
            s.pass_priority();
            settle_answering_may(&mut s, accept);
            let after = library(&s, 0).len();
            assert_eq!(after, before - 1 - if accept { 2 } else { 0 });
        }
    }

    /// Mineshaft Spider with fewer than two cards in the library cannot
    /// choose to mill two: no may-prompt, nothing milled.
    #[test]
    fn mineshaft_spider_with_one_library_card_cannot_mill() {
        let mut s = five_color_setup(&["Mineshaft Spider", "Forest"]);
        enter_battlefield(&mut s, "Mineshaft Spider");
        shorten_library(&mut s, 0, 1);
        s.pass_priority();
        settle_answering_may(&mut s, true);
        assert_eq!(library(&s, 0).len(), 1);
    }

    #[test]
    fn nurturing_bristleback_makes_a_dinosaur_and_forestcycles() {
        let mut s = five_color_setup(&["Nurturing Bristleback"]);
        enter_and_settle(&mut s, "Nurturing Bristleback");
        assert_eq!(s.battlefield_permanents_named(0, "Dinosaur Token").len(), 1);
        cycles_for_a_land("Nurturing Bristleback", "Forest");
    }

    #[test]
    fn oaken_siren_mana_is_for_artifacts_only() {
        let mut s = five_color_unfunded_setup(&["Oaken Siren", "Buried Treasure", "Gray Ogre"]);
        let siren = s.force_permanent_on_battlefield(0, "Oaken Siren");
        clear_summoning_sickness(&mut s, siren);
        assert!(keywords(&s, siren).has(Keyword::Flying));
        assert!(keywords(&s, siren).has(Keyword::Vigilance));
        let treasure = force_new_card_in_hand(&mut s, 0, "Buried Treasure");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        assert!(castable_with_pool(&mut s, "R", treasure));
        assert!(!castable_with_pool(&mut s, "RR", ogre));
    }

    #[test]
    fn oltec_archaeologists_returns_an_artifact() {
        let mut s = five_color_setup(&["Oltec Archaeologists", "Buried Treasure"]);
        let relic = plant_in_graveyard(&mut s, 0, "Buried Treasure");
        enter_battlefield(&mut s, "Oltec Archaeologists");
        s.pass_priority();
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(relic)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, relic)), Some(ZoneType::Hand));
    }

    #[test]
    fn oltec_cloud_guard_makes_a_gnome() {
        let mut s = five_color_setup(&["Oltec Cloud Guard"]);
        enter_and_settle(&mut s, "Oltec Cloud Guard");
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
    }

    #[test]
    fn palanis_hatcher_hatches_a_hasty_dinosaur_each_combat() {
        let mut s = five_color_setup(&["Palani's Hatcher"]);
        let hatcher = enter_and_settle(&mut s, "Palani's Hatcher");
        let hatcher = permanent_of(&s, hatcher).unwrap();
        assert_eq!(
            s.battlefield_permanents_named(0, "Dinosaur Egg Token")
                .len(),
            2
        );
        assert!(observed(&s, hatcher).is_summoning_sick, "not itself");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Dinosaur Egg Token")
                .len(),
            1
        );
        let dinos = s.battlefield_permanents_named(0, "Dinosaur Token");
        assert_eq!(dinos.len(), 1);
        assert!(
            !observed(&s, dinos[0]).is_summoning_sick,
            "other Dinosaurs have haste"
        );
    }

    /// Palani's Hatcher counts any Egg you control, not only its own tokens.
    #[test]
    fn palanis_hatcher_hatches_from_a_nontoken_egg() {
        let mut s = five_color_setup(&["Palani's Hatcher", "Biolume Egg"]);
        s.force_permanent_on_battlefield(0, "Palani's Hatcher");
        s.force_permanent_on_battlefield(0, "Biolume Egg");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Dinosaur Token").len(), 1);
    }

    #[test]
    fn panicked_altisaur_pings_each_opponent() {
        let mut s = five_color_setup(&["Panicked Altisaur"]);
        let dino = s.force_permanent_on_battlefield(0, "Panicked Altisaur");
        clear_summoning_sickness(&mut s, dino);
        activate(&mut s, dino, 0);
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 18);
        assert_eq!(s.life(0), 20);
    }

    #[test]
    fn plundering_pirate_makes_a_treasure() {
        let mut s = five_color_setup(&["Plundering Pirate"]);
        enter_and_settle(&mut s, "Plundering Pirate");
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    #[test]
    fn poison_dart_frog_has_reach_and_gains_deathtouch() {
        let mut s = five_color_setup(&["Poison Dart Frog"]);
        let frog = s.force_permanent_on_battlefield(0, "Poison Dart Frog");
        clear_summoning_sickness(&mut s, frog);
        assert!(keywords(&s, frog).has(Keyword::Reach));
        assert!(!keywords(&s, frog).has(Keyword::Deathtouch));
        activate(&mut s, frog, 1);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(keywords(&s, frog).has(Keyword::Deathtouch));
    }

    #[test]
    fn primordial_gnawer_discovers_three_when_it_dies() {
        let mut s =
            five_color_setup(&["Primordial Gnawer", "Lightning Bolt", "Forest", "Gray Ogre"]);
        let gnawer = s.force_permanent_on_battlefield(0, "Primordial Gnawer");
        let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
        bolt(&mut s, gnawer);
        s.advance_until(
            |s| s.action_space().kind != ActionSpaceKind::Priority || now(s, top[1]) != top[1],
            "resolve discover".into(),
        );
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Hand));
    }

    #[test]
    fn rampaging_ceratops_needs_three_blockers() {
        for blockers in 1..=3 {
            let mut s = five_color_setup(&["Rampaging Ceratops", "Gray Ogre"]);
            let ceratops = s.force_permanent_on_battlefield(0, "Rampaging Ceratops");
            for _ in 0..blockers {
                s.force_permanent_on_battlefield(1, "Gray Ogre");
            }
            let offers = blocks_against(&mut s, ceratops);
            assert_eq!(
                offers
                    .iter()
                    .any(|(_, targets)| targets.contains(&ceratops)),
                blockers == 3,
                "{blockers} blockers"
            );
        }
    }

    #[test]
    fn rampaging_spiketail_pumps_a_creature_and_swampcycles() {
        let mut s = five_color_setup(&["Rampaging Spiketail", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Rampaging Spiketail");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).power, 4);
        assert!(keywords(&s, ogre).has(Keyword::Indestructible));
        cycles_for_a_land("Rampaging Spiketail", "Swamp");
    }

    /// Returning a Vampire costs life equal to its mana value; with no
    /// Vampire in the graveyard nothing is returned or lost.
    #[test]
    fn queens_bay_paladin_returns_a_vampire_with_a_finality_counter() {
        let mut s = five_color_setup(&["Queen's Bay Paladin", "Amalia Benavides Aguirre"]);
        let vampire = plant_in_graveyard(&mut s, 0, "Amalia Benavides Aguirre");
        enter_until_target(&mut s, "Queen's Bay Paladin");
        assert!(s.choose_target(Target::GraveyardCard(vampire)));
        settle(&mut s);
        let back = permanent_of(&s, now(&s, vampire)).expect("returned");
        assert_eq!(counters_of(&s, back, CounterKind::Finality), 1);
        s.assert_life(0, 18);

        let mut s = five_color_setup(&["Queen's Bay Paladin"]);
        enter_battlefield(&mut s, "Queen's Bay Paladin");
        settle_answering_may(&mut s, true);
        s.assert_life(0, 20);
    }

    #[test]
    fn queens_bay_paladin_returns_a_vampire_when_it_attacks() {
        let mut s = five_color_setup(&["Queen's Bay Paladin", "Amalia Benavides Aguirre"]);
        let paladin = s.force_permanent_on_battlefield(0, "Queen's Bay Paladin");
        clear_summoning_sickness(&mut s, paladin);
        let vampire = plant_in_graveyard(&mut s, 0, "Amalia Benavides Aguirre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, paladin);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(vampire)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, vampire)), Some(ZoneType::Battlefield));
        s.assert_life(0, 18);
    }

    /// Finality counters work on any permanent and only redirect the
    /// battlefield-to-graveyard move; a bounce is untouched.
    #[test]
    fn finality_counter_exiles_any_permanent_and_ignores_other_zones() {
        for (target, destination, expected) in [
            ("Mox Jet", ZoneType::Graveyard, ZoneType::Exile),
            ("Gray Ogre", ZoneType::Graveyard, ZoneType::Exile),
            ("Mox Jet", ZoneType::Hand, ZoneType::Hand),
        ] {
            let mut s = five_color_unfunded_setup(&[target]);
            let perm = s.force_permanent_on_battlefield(0, target);
            set_counters(&mut s, perm, CounterKind::Finality, 2);
            let card = card_of(&s, perm);
            move_card(&mut s, card, destination);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, card)), Some(expected), "{target}");
        }
    }

    /// Descended (CR 700.11): a permanent card put into the graveyard
    /// this turn lets the Bat scry at the beginning of its controller's end step.
    #[test]
    fn ruin_lurker_bat_scries_only_after_a_descent() {
        for descended in [false, true] {
            let mut s = five_color_setup(&["Ruin-Lurker Bat", "Forest"]);
            let bat = s.force_permanent_on_battlefield(0, "Ruin-Lurker Bat");
            assert!(keywords(&s, bat).has(Keyword::Lifelink));
            if descended {
                let forest = library_card(&s, 0, "Forest");
                move_card(&mut s, forest, ZoneType::Graveyard);
            }
            s.advance_to_active_step(0, StepKind::End);
            let scried = (0..6).any(|_| {
                if s.action_space().kind == ActionSpaceKind::Scry {
                    return true;
                }
                s.pass_priority();
                false
            });
            assert_eq!(scried, descended);
        }
    }

    /// Keep one of the top three on top, or none; the rest go to the graveyard.
    #[test]
    fn sage_of_days_keeps_at_most_one_of_the_top_three() {
        for keep in [true, false] {
            let mut s = five_color_setup(&["Sage of Days", "Forest", "Island", "Swamp"]);
            let top = pin_top(&mut s, &["Forest", "Island", "Swamp"]);
            enter_battlefield(&mut s, "Sage of Days");
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            if keep {
                select_card(&mut s, top[0]);
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut s);
            let kept = zone_of(&s, now(&s, top[0])) == Some(ZoneType::Library);
            assert_eq!(kept, keep);
            let binned = top
                .iter()
                .filter(|c| zone_of(&s, now(&s, **c)) == Some(ZoneType::Graveyard))
                .count();
            assert_eq!(binned, if keep { 2 } else { 3 });
        }
    }

    /// Basic land or Cave enters tapped; other lands cannot be found.
    #[test]
    fn scampering_surveyor_fetches_a_basic_land_or_a_cave() {
        let mut s = five_color_setup(&[
            "Scampering Surveyor",
            "Forest",
            "Hidden Nursery",
            "Evolving Wilds",
        ]);
        enter_battlefield(&mut s, "Scampering Surveyor");
        let names = search_select(&mut s, |name| name == "Hidden Nursery");
        assert!(names.iter().any(|n| n == "Forest"), "{names:?}");
        assert!(names.iter().any(|n| n == "Hidden Nursery"), "{names:?}");
        assert!(!names.iter().any(|n| n == "Evolving Wilds"), "{names:?}");
        let nursery = s.battlefield_permanents_named(0, "Hidden Nursery");
        assert_eq!(nursery.len(), 1);
        assert!(tapped(&s, nursery[0]));
    }
}

mod explore {
    use super::*;
    use crate::support::{
        cards::answer_explore,
        game::{enter_battlefield, pin_library_top, shorten_library},
        inspect::{keywords, library_card, offered_targets},
        play::{bolt, cast_card, resolve_top},
    };

    /// Put `name` from the library onto the battlefield and settle its
    /// enters trigger, answering an explore's keep-or-bin choice.
    fn enter_exploring(top: &str, name: &str) -> (i32, ZoneType) {
        let mut s = five_color_setup(&[name, top]);
        let revealed = pin_top(&mut s, &[top])[0];
        let explorer = enter_battlefield(&mut s, name);
        if top == "Forest" {
            s.pass_priority();
            settle(&mut s);
        } else {
            answer_explore(&mut s, false);
            settle(&mut s);
        }
        (
            counters_of(&s, explorer, CounterKind::PlusOnePlusOne),
            zone_of(&s, now(&s, revealed)).unwrap(),
        )
    }

    /// CR 701.44a: a land goes to hand with no counter; a nonland gives a
    /// +1/+1 counter and may stay on top.
    #[test]
    fn explore_on_enter_creatures_take_a_land_or_a_counter() {
        for name in [
            "Pathfinding Axejaw",
            "River Herald Guide",
            "River Herald Scout",
        ] {
            let (counters, zone) = enter_exploring("Forest", name);
            assert_eq!((counters, zone), (0, ZoneType::Hand), "{name} land");
            let (counters, zone) = enter_exploring("Craw Wurm", name);
            assert_eq!((counters, zone), (1, ZoneType::Library), "{name} nonland");
        }
    }

    #[test]
    fn river_herald_guide_has_vigilance_and_miners_guidewing_flies() {
        let mut s = five_color_setup(&["River Herald Guide", "Miner's Guidewing"]);
        let guide = s.force_permanent_on_battlefield(0, "River Herald Guide");
        let wing = s.force_permanent_on_battlefield(0, "Miner's Guidewing");
        assert!(keywords(&s, guide).has(Keyword::Vigilance));
        assert!(keywords(&s, wing).has(Keyword::Flying));
        assert!(keywords(&s, wing).has(Keyword::Vigilance));
    }

    /// When the Guidewing dies, another creature you control explores; the
    /// dead Guidewing is not a legal target.
    #[test]
    fn miners_guidewing_dying_explores_a_creature_you_control() {
        let mut s =
            five_color_setup(&["Miner's Guidewing", "Gray Ogre", "Forest", "Lightning Bolt"]);
        let wing = s.force_permanent_on_battlefield(0, "Miner's Guidewing");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Forest"])[0];
        bolt(&mut s, wing);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert_eq!(offered_targets(&s), vec![Target::Permanent(ogre)]);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Hand));
    }

    fn watchers() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&[
            "Pathfinding Axejaw",
            "Merfolk Cave-Diver",
            "Nicanzil, Current Conductor",
            "Gray Ogre",
        ]);
        let diver = s.force_permanent_on_battlefield(0, "Merfolk Cave-Diver");
        let nicanzil = s.force_permanent_on_battlefield(0, "Nicanzil, Current Conductor");
        (s, diver, nicanzil)
    }

    /// A land explore: Cave-Diver pumps; Nicanzil may put a land from hand
    /// onto the battlefield tapped, including the one just explored.
    #[test]
    fn land_explore_pumps_the_diver_and_lets_nicanzil_play_the_land() {
        let (mut s, diver, nicanzil) = watchers();
        let revealed = pin_top(&mut s, &["Forest"])[0];
        let axejaw = enter_battlefield(&mut s, "Pathfinding Axejaw");
        assert_eq!(s.game().characteristics(diver).power, 2);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, revealed);
        settle(&mut s);
        assert_eq!(s.game().characteristics(diver).power, 3);
        let land = permanent_of(&s, now(&s, revealed)).expect("land entered");
        assert!(tapped(&s, land));
        assert_eq!(counters_of(&s, nicanzil, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, axejaw, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn nicanzils_land_pick_is_private_and_optional() {
        use managym::agent::observation::Observation;
        let mut s = five_color_setup(&[
            "Nicanzil, Current Conductor",
            "Wastes",
            "Pathfinding Axejaw",
        ]);
        s.force_permanent_on_battlefield(0, "Nicanzil, Current Conductor");
        let revealed = pin_top(&mut s, &["Wastes"])[0];
        enter_battlefield(&mut s, "Pathfinding Axejaw");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        s.game().capture_decision(PlayerId(0), 0).unwrap();
        // The land now sits in the chooser's hand: only the chooser's view
        // lists it, and the waiting seat never gets the chooser's decision.
        let chooser = Observation::for_player(s.game(), PlayerId(0)).to_json();
        let waiting = Observation::for_player(s.game(), PlayerId(1)).to_json();
        assert!(chooser.contains("Wastes"));
        assert!(!waiting.contains("Wastes"));
        assert!(s.game().capture_decision(PlayerId(1), 0).is_err());
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, revealed)), Some(ZoneType::Hand));
    }

    /// A nonland explore: Nicanzil takes a counter and offers no land.
    #[test]
    fn nonland_explore_gives_nicanzil_a_counter_and_pumps_the_diver() {
        let (mut s, diver, nicanzil) = watchers();
        let revealed = pin_top(&mut s, &["Gray Ogre"])[0];
        let axejaw = enter_battlefield(&mut s, "Pathfinding Axejaw");
        answer_explore(&mut s, true);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, revealed)), Some(ZoneType::Graveyard));
        assert_eq!(s.game().characteristics(diver).power, 3);
        assert_eq!(counters_of(&s, nicanzil, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, axejaw, CounterKind::PlusOnePlusOne), 1);
    }

    /// CR 701.44b: with no card to reveal the creature still explores, so
    /// Cave-Diver triggers; Nicanzil needs a revealed card and stays quiet.
    #[test]
    fn an_empty_library_explore_triggers_the_diver_but_not_nicanzil() {
        let (mut s, diver, nicanzil) = watchers();
        let axejaw = enter_battlefield(&mut s, "Pathfinding Axejaw");
        shorten_library(&mut s, 0, 0);
        resolve_everything(&mut s);
        assert_eq!(s.game().characteristics(diver).power, 3);
        assert_eq!(counters_of(&s, axejaw, CounterKind::PlusOnePlusOne), 1);
        assert_eq!(counters_of(&s, nicanzil, CounterKind::PlusOnePlusOne), 0);
    }

    /// Cave-Diver and Nicanzil watch creatures their controller controls: an
    /// opponent's creature exploring triggers neither.
    #[test]
    fn an_opponents_explore_triggers_neither_watcher() {
        let (mut s, diver, nicanzil) = watchers();
        pin_library_top(&mut s, 1, &["Gray Ogre"]);
        let card = library_card(&s, 1, "Pathfinding Axejaw");
        move_card(&mut s, card, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        answer_explore(&mut s, true);
        settle(&mut s);
        assert_eq!(s.game().characteristics(diver).power, 2);
        assert_eq!(counters_of(&s, nicanzil, CounterKind::PlusOnePlusOne), 0);
    }

    /// CR 701.44a: a creature that left the battlefield before its explore
    /// still explores, and Cave-Diver and Nicanzil still trigger.
    #[test]
    fn a_departed_creature_still_explores_for_the_watchers() {
        let mut s = five_color_setup(&[
            "Captain Kathryn Janeway",
            "Merfolk Cave-Diver",
            "Nicanzil, Current Conductor",
            "Gray Ogre",
            "Lightning Bolt",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Captain Kathryn Janeway");
        let diver = s.force_permanent_on_battlefield(0, "Merfolk Cave-Diver");
        let nicanzil = s.force_permanent_on_battlefield(0, "Nicanzil, Current Conductor");
        pin_library_top(&mut s, 0, &["Craw Wurm"]);
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        let ogre = enter_battlefield(&mut s, "Gray Ogre");
        let explorer = card_of(&s, ogre);
        s.pass_priority();
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, explorer), Some(ZoneType::Graveyard));
        answer_explore(&mut s, true);
        settle(&mut s);
        assert_eq!(s.game().characteristics(diver).power, 3);
        assert_eq!(counters_of(&s, nicanzil, CounterKind::PlusOnePlusOne), 1);
    }
}

mod craft_and_copies {
    use super::*;
    use crate::support::{
        inspect::{keywords, offered_targets},
        play::{attack_with_group, cast_clone_as, tap},
    };

    /// Craft with artifact: the Landmark returns as Oteclan Levitator, whose
    /// attack trigger may target only an attacker without flying.
    #[test]
    fn oteclan_landmark_crafts_into_a_levitator_that_grants_flying() {
        let mut s = five_color_unfunded_setup(&["Oteclan Landmark", "Sol Ring", "Gray Ogre"]);
        let landmark = s.force_permanent_on_battlefield(0, "Oteclan Landmark");
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "2W");
        activate(&mut s, landmark, 0);
        select_card(&mut s, ring);
        settle(&mut s);
        let levitator = s.battlefield_permanents_named(0, "Oteclan Levitator")[0];
        assert_eq!(s.game().characteristics(levitator).pt(), (1, 4));
        assert!(keywords(&s, levitator).has(Keyword::Flying));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, levitator);
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[levitator, ogre]);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert_eq!(offered_targets(&s), vec![Target::Permanent(ogre)]);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(keywords(&s, ogre).has(Keyword::Flying));
    }

    /// Craft with one or more Dinosaurs: Mastercraft Raptor's power is the
    /// total power of the exiled cards.
    #[test]
    fn saheelis_lattice_crafts_a_raptor_with_the_exiled_dinosaurs_power() {
        let mut s = five_color_unfunded_setup(&[
            "Saheeli's Lattice",
            "Pathfinding Axejaw",
            "Rampaging Spiketail",
        ]);
        let lattice = s.force_permanent_on_battlefield(0, "Saheeli's Lattice");
        let axejaw = plant_in_graveyard(&mut s, 0, "Pathfinding Axejaw");
        let spiketail = plant_in_graveyard(&mut s, 0, "Rampaging Spiketail");
        s.set_player_mana_pool(0, "4R");
        activate(&mut s, lattice, 0);
        select_card(&mut s, axejaw);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, spiketail);
        settle(&mut s);
        let raptor = s.battlefield_permanents_named(0, "Mastercraft Raptor");
        assert_eq!(raptor.len(), 1);
        assert_eq!(s.game().characteristics(raptor[0]).pt(), (9, 4));
    }

    /// Ruling 2023-11-10: an exiled material's characteristic-defining power
    /// applies while it is in exile, so Mastercraft Raptor follows it. Leyline
    /// of Transformation makes Souls of the Lost a Dinosaur to craft with.
    #[test]
    fn mastercraft_raptor_counts_an_exiled_materials_characteristic_defining_power() {
        use managym::state::permanent::ValueChoice;
        let mut s = five_color_unfunded_setup(&[
            "Saheeli's Lattice",
            "Souls of the Lost",
            "Leyline of Transformation",
            "Mox Jet",
            "Island",
        ]);
        let leyline = s.force_permanent_on_battlefield(0, "Leyline of Transformation");
        s.game_mut().state.permanents[leyline]
            .as_mut()
            .unwrap()
            .chosen = Some(ValueChoice::CreatureType("Dinosaur".into()).into());
        let lattice = s.force_permanent_on_battlefield(0, "Saheeli's Lattice");
        let souls = plant_in_graveyard(&mut s, 0, "Souls of the Lost");
        plant_in_graveyard(&mut s, 0, "Mox Jet");
        plant_in_graveyard(&mut s, 0, "Island");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "4R");
        activate(&mut s, lattice, 0);
        select_card(&mut s, souls);
        settle(&mut s);
        let raptor = s.battlefield_permanents_named(0, "Mastercraft Raptor");
        assert_eq!(raptor.len(), 1);
        assert_eq!(s.game().characteristics(raptor[0]).power, 2);
        plant_in_graveyard(&mut s, 0, "Island");
        assert_eq!(s.game().characteristics(raptor[0]).power, 3);
    }

    fn activate_saheeli(s: &mut Scenario) {
        let saheeli = s.force_permanent_on_battlefield(0, "Saheeli, the Sun's Brilliance");
        clear_summoning_sickness(s, saheeli);
        s.set_player_mana_pool(0, "UR");
        activate(s, saheeli, 0);
    }

    /// Copy another creature or artifact: the token is an artifact with haste
    /// and is sacrificed at the next end step.
    #[test]
    fn saheeli_the_suns_brilliance_makes_a_temporary_hasty_artifact_copy() {
        let mut s = five_color_unfunded_setup(&["Saheeli, the Sun's Brilliance", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate_saheeli(&mut s);
        assert_eq!(
            offered_targets(&s),
            vec![Target::Permanent(ogre)],
            "not itself"
        );
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|c| **c != ogre).unwrap();
        assert!(keywords(&s, copy).has(Keyword::Haste));
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Saheeli's token copy takes no counters or tapped status from the
    /// original and replays its enters-the-battlefield abilities.
    #[test]
    fn saheeli_copy_leaves_battlefield_state_behind_and_replays_enter_abilities() {
        let mut s =
            five_color_unfunded_setup(&["Saheeli, the Sun's Brilliance", "Oltec Cloud Guard"]);
        let guard = s.force_permanent_on_battlefield(0, "Oltec Cloud Guard");
        set_counters(&mut s, guard, CounterKind::PlusOnePlusOne, 2);
        tap(&mut s, guard);
        activate_saheeli(&mut s);
        assert!(s.choose_target(Target::Permanent(guard)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Oltec Cloud Guard");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|c| **c != guard).unwrap();
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        assert!(!tapped(&s, copy));
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
    }

    /// Copying a token copies the token's characteristics; copying a Clone
    /// yields what the Clone copied.
    #[test]
    fn saheeli_copies_a_token_and_what_a_clone_copied() {
        let mut s = five_color_setup(&["Saheeli, the Sun's Brilliance", "Oltec Cloud Guard"]);
        enter_and_settle(&mut s, "Oltec Cloud Guard");
        let gnome = s.battlefield_permanents_named(0, "Gnome Token")[0];
        activate_saheeli(&mut s);
        assert!(s.choose_target(Target::Permanent(gnome)));
        settle(&mut s);
        let gnomes = s.battlefield_permanents_named(0, "Gnome Token");
        assert_eq!(gnomes.len(), 2);
        let copy = *gnomes.iter().find(|g| **g != gnome).unwrap();
        assert_eq!(s.game().characteristics(copy).pt(), (1, 1));

        let mut s = five_color_setup(&["Saheeli, the Sun's Brilliance", "Gray Ogre", "Clone"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_clone_as(&mut s, ogre);
        let clone = s.battlefield_permanents_named(0, "Gray Ogre")[1];
        activate_saheeli(&mut s);
        assert!(s.choose_target(Target::Permanent(clone)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
    }
}

mod ojers {
    use super::*;
    use crate::support::{
        game::force_lands,
        inspect::permanent,
        play::{
            attack_with_group, bolt, cast_card, cast_clone_as, move_and_settle, tap_for_mana,
            target_opponent,
        },
    };
    use managym::flow::zones::TransformCause;

    const KASLEM: &str = "Ojer Kaslem, Deepest Growth";
    const TAQ: &str = "Ojer Taq, Deepest Foundation";
    const PAKPATIQ: &str = "Ojer Pakpatiq, Deepest Epoch";

    /// Kaslem may take a creature, a land, both or neither from the six cards revealed.
    #[test]
    fn ojer_kaslem_may_put_a_creature_and_or_a_land_onto_the_battlefield() {
        let mut s = five_color_setup(&[KASLEM, "Gray Ogre", "Craw Wurm"]);
        let kaslem = s.force_permanent_on_battlefield(0, KASLEM);
        clear_summoning_sickness(&mut s, kaslem);
        let top = pin_top(
            &mut s,
            &[
                "Gray Ogre",
                "Craw Wurm",
                "Forest",
                "Island",
                "Mountain",
                "Swamp",
            ],
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, kaslem);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        for picks in [&[][..], &[0], &[2], &[0, 2]] {
            let mut branch = s.clone();
            for &index in picks {
                select_card(&mut branch, top[index]);
            }
            if picks.len() < 2 {
                choose(&mut branch, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut branch);
            for (index, &card) in top.iter().enumerate() {
                let expected = if picks.contains(&index) {
                    ZoneType::Battlefield
                } else {
                    ZoneType::Library
                };
                assert_eq!(
                    zone_of(&branch, now(&branch, card)),
                    Some(expected),
                    "picks {picks:?}, card {index}"
                );
            }
        }
    }

    /// Dying, Kaslem returns tapped and transformed as Temple of Cultivation.
    #[test]
    fn ojer_kaslem_returns_as_a_temple_when_it_dies() {
        let mut s = five_color_setup(&[KASLEM, "Lightning Bolt"]);
        let kaslem = s.force_permanent_on_battlefield(0, KASLEM);
        bolt(&mut s, kaslem);
        bolt(&mut s, kaslem);
        settle(&mut s);
        let temple = s.battlefield_permanents_named(0, "Temple of Cultivation");
        assert_eq!(temple.len(), 1);
        assert!(tapped(&s, temple[0]));
    }

    /// CR 614.1a: three times as many creature tokens are created.
    #[test]
    fn ojer_taq_triples_creature_tokens() {
        let mut s = five_color_setup(&[TAQ, "Oltec Cloud Guard", "Palani's Hatcher"]);
        s.force_permanent_on_battlefield(0, TAQ);
        enter_and_settle(&mut s, "Oltec Cloud Guard");
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 3);
        enter_and_settle(&mut s, "Palani's Hatcher");
        assert_eq!(
            s.battlefield_permanents_named(0, "Dinosaur Egg Token")
                .len(),
            6
        );
    }

    /// CR 616.1: Taq triples the Gnome and Chatterfang adds a Squirrel per token
    /// in the event, whichever replacement the controller applies first; both
    /// orders end at three Gnomes and three Squirrels.
    #[test]
    fn ojer_taq_and_chatterfang_share_one_token_event() {
        let mut s = five_color_setup(&[TAQ, "Chatterfang, Squirrel General", "Oltec Cloud Guard"]);
        s.force_permanent_on_battlefield(0, TAQ);
        s.force_permanent_on_battlefield(0, "Chatterfang, Squirrel General");
        enter_and_settle(&mut s, "Oltec Cloud Guard");
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 3);
        assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 3);
    }

    /// Taq multiplies only creature tokens: Pirate's Treasure stays single
    /// while Chatterfang's Squirrels (creature tokens) are tripled.
    #[test]
    fn ojer_taq_and_chatterfang_leave_a_pirate_treasure_single() {
        let mut s = five_color_setup(&[TAQ, "Chatterfang, Squirrel General", "Plundering Pirate"]);
        s.force_permanent_on_battlefield(0, TAQ);
        s.force_permanent_on_battlefield(0, "Chatterfang, Squirrel General");
        enter_and_settle(&mut s, "Plundering Pirate");
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 3);
    }

    #[test]
    fn ojer_taq_leaves_treasures_alone() {
        let mut s = five_color_setup(&[TAQ, "Plundering Pirate"]);
        s.force_permanent_on_battlefield(0, TAQ);
        enter_and_settle(&mut s, "Plundering Pirate");
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// "Under your control": an opponent's tokens are not tripled.
    #[test]
    fn ojer_taq_ignores_the_opponents_tokens() {
        let mut s = five_color_setup(&[TAQ, "Oltec Cloud Guard"]);
        s.force_permanent_on_battlefield(1, TAQ);
        enter_and_settle(&mut s, "Oltec Cloud Guard");
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
    }

    /// Dying, Taq returns tapped and transformed as Temple of Civilization.
    #[test]
    fn ojer_taq_returns_as_a_temple_when_it_dies() {
        let mut s = five_color_setup(&[TAQ, "Lightning Bolt"]);
        let taq = s.force_permanent_on_battlefield(0, TAQ);
        bolt(&mut s, taq);
        bolt(&mut s, taq);
        settle(&mut s);
        let temple = s.battlefield_permanents_named(0, "Temple of Civilization");
        assert_eq!(temple.len(), 1);
        assert!(tapped(&s, temple[0]));
    }

    /// Ojer Taq's extra tokens share the original's "tapped and attacking"
    /// (Anim Pakal's Gnomes).
    #[test]
    fn ojer_taq_triples_tapped_and_attacking_tokens() {
        let pakal = "Anim Pakal, Thousandth Moon";
        let mut s = five_color_setup(&[TAQ, pakal, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, TAQ);
        s.force_permanent_on_battlefield(0, pakal);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        settle(&mut s);
        let gnomes = s.battlefield_permanents_named(0, "Gnome Token");
        assert_eq!(gnomes.len(), 3);
        assert!(gnomes
            .iter()
            .all(|&g| tapped(&s, g) && permanent(&s, g).attacking));
    }

    /// Dying, Pakpatiq returns with three time counters; each tap for {U}
    /// removes one off the stack, and an empty Temple still adds mana (CR 609.3).
    #[test]
    fn ojer_pakpatiq_returns_as_a_temple_that_burns_time_counters() {
        let mut s = five_color_unfunded_setup(&[PAKPATIQ, "Lightning Bolt", "Opt"]);
        let pak = s.force_permanent_on_battlefield(0, PAKPATIQ);
        bolt(&mut s, pak);
        settle(&mut s);
        let temple = s.battlefield_permanents_named(0, "Temple of Cyclical Time");
        assert_eq!(temple.len(), 1);
        let temple = temple[0];
        assert!(tapped(&s, temple));
        assert_eq!(counters_of(&s, temple, CounterKind::Time), 3);
        // Each Opt is paid by tapping the Temple, which removes a counter
        // inline (CR 605.3b); at zero the Temple still makes {U} (CR 609.3).
        for (stacked, remaining) in [(1, 2), (2, 1), (3, 0), (4, 0)] {
            s.game_mut().state.permanents[temple]
                .as_mut()
                .unwrap()
                .untap();
            s.game_mut().scenario_refresh_priority().unwrap();
            let opt = force_new_card_in_hand(&mut s, 0, "Opt");
            cast_card(&mut s, opt);
            tap_for_mana(&mut s, temple);
            assert_eq!(counters_of(&s, temple, CounterKind::Time), remaining);
            assert_eq!(s.game().state.stack_objects.len(), stacked);
        }
    }

    /// CR 603.4 / 608.2: the cast trigger is independent of its source, so
    /// Pakpatiq leaving before the instant resolves still leaves it with rebound.
    #[test]
    fn ojer_pakpatiq_gone_before_resolution_still_grants_rebound() {
        let mut s = five_color_setup(&[PAKPATIQ, "Lightning Bolt"]);
        let pak = s.force_permanent_on_battlefield(0, PAKPATIQ);
        let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, card);
        target_opponent(&mut s);
        let object = card_of(&s, pak);
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        s.assert_life(1, 17);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    }

    /// CR 702.88a: a rebounded instant is cast from exile at the next upkeep
    /// and then goes to the graveyard without rebounding again.
    #[test]
    fn ojer_pakpatiq_rebound_casts_at_upkeep_then_graveyard() {
        let mut s = five_color_setup(&[PAKPATIQ, "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, PAKPATIQ);
        let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, card);
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 17);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 14);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
    }

    /// Only instants gain rebound: a sorcery goes to the graveyard.
    #[test]
    fn ojer_pakpatiq_does_not_give_sorceries_rebound() {
        let mut s = five_color_setup(&[PAKPATIQ, "Divination"]);
        s.force_permanent_on_battlefield(0, PAKPATIQ);
        let card = force_new_card_in_hand(&mut s, 0, "Divination");
        cast_card(&mut s, card);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
    }

    /// A non-transforming card copying an Ojer dies as an ordinary card: no
    /// Temple returns (CR 712.4, CR 707.2).
    #[test]
    fn a_clone_of_an_ojer_does_not_return_when_it_dies() {
        for name in [TAQ, PAKPATIQ, KASLEM] {
            let mut s = five_color_setup(&[name, "Clone"]);
            let ojer = s.force_permanent_on_battlefield(1, name);
            let clone = cast_clone_as(&mut s, ojer);
            assert_eq!(s.battlefield_permanents_named(0, name).len(), 1, "{name}");
            move_card(&mut s, clone, ZoneType::Graveyard);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, clone)), Some(ZoneType::Graveyard));
            assert!(s.battlefield_permanents_named(0, name).is_empty(), "{name}");
            assert!(
                s.battlefield_permanents_named(0, "Temple of Civilization")
                    .is_empty()
                    && s.battlefield_permanents_named(0, "Temple of Cyclical Time")
                        .is_empty()
                    && s.battlefield_permanents_named(0, "Temple of Cultivation")
                        .is_empty(),
                "{name}"
            );
        }
    }

    fn flipped(s: &mut Scenario, front: &str) -> PermanentId {
        let id = s.force_permanent_on_battlefield(0, front);
        s.game_mut()
            .transform_permanent(id, TransformCause::Instruction);
        id
    }

    /// Temple of Cultivation: ten or more permanents you control.
    #[test]
    fn temple_of_cultivation_needs_ten_permanents() {
        let mut s = five_color_setup(&[KASLEM]);
        let temple = flipped(&mut s, KASLEM);
        force_lands(&mut s, 0, "Forest", 8);
        s.set_player_mana_pool(0, "2G");
        assert!(!offers_ability(&mut s, temple, 0), "nine permanents");
        s.force_permanent_on_battlefield(0, "Plains");
        s.set_player_mana_pool(0, "2G");
        assert!(offers_ability(&mut s, temple, 0), "ten permanents");
    }

    /// Temple of Cyclical Time: no time counters.
    #[test]
    fn temple_of_cyclical_time_needs_zero_time_counters() {
        let mut s = five_color_setup(&[PAKPATIQ]);
        let temple = flipped(&mut s, PAKPATIQ);
        set_counters(&mut s, temple, CounterKind::Time, 1);
        s.set_player_mana_pool(0, "2U");
        assert!(!offers_ability(&mut s, temple, 1), "one time counter");
        set_counters(&mut s, temple, CounterKind::Time, 0);
        s.set_player_mana_pool(0, "2U");
        assert!(offers_ability(&mut s, temple, 1), "no time counters");
    }

    /// CR 508.4: Gnomes put onto the battlefield attacking never "attacked",
    /// so two declared attackers plus Anim Pakal's tokens do not enable the
    /// Temple of Civilization.
    #[test]
    fn temple_of_civilization_ignores_tokens_put_onto_the_battlefield_attacking() {
        let mut s = five_color_setup(&[TAQ, "Anim Pakal, Thousandth Moon", "Gray Ogre"]);
        let temple = flipped(&mut s, TAQ);
        let pakal = s.force_permanent_on_battlefield(0, "Anim Pakal, Thousandth Moon");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for id in [pakal, ogre] {
            clear_summoning_sickness(&mut s, id);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[pakal, ogre]);
        settle(&mut s);
        assert!(
            !s.battlefield_permanents_named(0, "Gnome Token").is_empty(),
            "Pakal's trigger made attacking Gnomes"
        );
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "2W");
        assert!(!offers_ability(&mut s, temple, 0), "two attackers declared");
    }

    /// Temple of Civilization: attacked with three or more creatures this turn.
    #[test]
    fn temple_of_civilization_needs_three_attackers() {
        for (attackers, offered) in [(2, false), (3, true)] {
            let mut s = five_color_setup(&[TAQ, "Gray Ogre"]);
            let temple = flipped(&mut s, TAQ);
            let ogres: Vec<_> = (0..attackers)
                .map(|_| {
                    let id = s.force_permanent_on_battlefield(0, "Gray Ogre");
                    clear_summoning_sickness(&mut s, id);
                    id
                })
                .collect();
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with_group(&mut s, &ogres);
            settle(&mut s);
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            s.set_player_mana_pool(0, "2W");
            assert_eq!(
                offers_ability(&mut s, temple, 0),
                offered,
                "{attackers} attackers"
            );
        }
    }
}

mod intrepid_paleontologist {
    use super::*;
    use crate::support::inspect::can_cast;
    use crate::support::play::{cast_card, castable_with_pool};

    const DECK: [&str; 2] = ["Intrepid Paleontologist", "Giant Cindermaw"];

    /// Exile `card` from a graveyard with the Paleontologist's second ability.
    fn exile_with(s: &mut Scenario, paleontologist: PermanentId, card: ObjectId) -> ObjectId {
        s.set_player_mana_pool(0, "2");
        activate(s, paleontologist, 1);
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(card)));
        resolve_everything(s);
        now(s, card)
    }

    fn exiled_dinosaur() -> (Scenario, PermanentId, ObjectId) {
        let mut s = five_color_unfunded_setup(&DECK);
        let source = s.force_permanent_on_battlefield(0, "Intrepid Paleontologist");
        let dinosaur = plant_in_graveyard(&mut s, 0, "Giant Cindermaw");
        let exiled = exile_with(&mut s, source, dinosaur);
        (s, source, exiled)
    }

    #[test]
    fn casts_only_your_own_exiled_dinosaurs() {
        let mut s = five_color_unfunded_setup(&DECK);
        let paleontologist = s.force_permanent_on_battlefield(0, "Intrepid Paleontologist");
        let mine = plant_in_graveyard(&mut s, 0, "Giant Cindermaw");
        let theirs = plant_in_graveyard(&mut s, 1, "Giant Cindermaw");
        let mine = exile_with(&mut s, paleontologist, mine);
        let theirs = exile_with(&mut s, paleontologist, theirs);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
        assert!(castable_with_pool(&mut s, "RRR", mine));
        assert!(!can_cast(&s, theirs));
    }

    #[test]
    fn paleontologist_exiled_dinosaurs_still_cast_only_at_sorcery_speed() {
        let (mut s, _, dinosaur) = exiled_dinosaur();
        assert!(!castable_with_pool(&mut s, "RR", dinosaur));
        assert!(castable_with_pool(&mut s, "RRR", dinosaur));
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(!castable_with_pool(&mut s, "RRR", dinosaur));
    }

    /// CR 601.2a, 601.2g: the permission is checked at announcement, so
    /// sacrificing the Paleontologist to Phyrexian Tower while paying leaves
    /// the finality counter (ruling db58dc3f9ee6).
    #[test]
    fn the_finality_counter_survives_the_source_leaving_during_payment() {
        use managym::state::player::ManaPayment;
        let mut s = five_color_unfunded_setup(&[
            "Intrepid Paleontologist",
            "Giant Cindermaw",
            "Phyrexian Tower",
        ]);
        let paleontologist = s.force_permanent_on_battlefield(0, "Intrepid Paleontologist");
        let dinosaur = plant_in_graveyard(&mut s, 0, "Giant Cindermaw");
        let dinosaur = exile_with(&mut s, paleontologist, dinosaur);
        let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
        s.game_mut().mana_payment[0] = ManaPayment::Manual;
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, dinosaur);
        let source = card_of(&s, paleontologist);
        activate(&mut s, tower, 0);
        select_card(&mut s, source);
        assert_eq!(zone_of(&s, now(&s, source)), Some(ZoneType::Graveyard));
        s.assert_exact_restore(|s| {
            pay_rest(s);
            resolve_everything(s);
            let cast = s.battlefield_permanents_named(0, "Giant Cindermaw")[0];
            assert_eq!(counters_of(s, cast, CounterKind::Finality), 1);
        });
    }

    /// CR 400.7: a Dinosaur bounced to hand and cast from there is a new
    /// object with no permission, so it enters without a finality counter.
    #[test]
    fn a_bounced_and_recast_dinosaur_enters_without_a_finality_counter() {
        let (mut s, _, dinosaur) = exiled_dinosaur();
        s.set_player_mana_pool(0, "RRR");
        cast_card(&mut s, dinosaur);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let cast = s.battlefield_permanents_named(0, "Giant Cindermaw")[0];
        assert_eq!(counters_of(&s, cast, CounterKind::Finality), 1);
        let object = s.game().permanent_object(cast).unwrap();
        let hand = s.game_mut().move_object(object, ZoneType::Hand);
        s.set_player_mana_pool(0, "RRR");
        cast_card(&mut s, hand);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let recast = s.battlefield_permanents_named(0, "Giant Cindermaw")[0];
        assert_eq!(counters_of(&s, recast, CounterKind::Finality), 0);
    }

    /// CR 400.7: a flickered Paleontologist is a new object, so it no longer
    /// governs the card the old one exiled.
    #[test]
    fn a_flickered_paleontologist_loses_its_exiled_card() {
        let (mut s, paleontologist, dinosaur) = exiled_dinosaur();
        assert!(castable_with_pool(&mut s, "RRR", dinosaur));
        let card = card_of(&s, paleontologist);
        let exiled = move_card(&mut s, card, ZoneType::Exile);
        s.game_mut().move_object(exiled, ZoneType::Battlefield);
        assert!(
            !castable_with_pool(&mut s, "RRR", dinosaur),
            "the link is broken"
        );
    }

    #[test]
    fn the_finality_counter_survives_the_source_leaving_after_the_cast() {
        let (mut s, paleontologist, dinosaur) = exiled_dinosaur();
        s.set_player_mana_pool(0, "RRR");
        cast_card(&mut s, dinosaur);
        spend_colorless(&mut s);
        let card = card_of(&s, paleontologist);
        move_card(&mut s, card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        let cast = s.battlefield_permanents_named(0, "Giant Cindermaw")[0];
        assert_eq!(counters_of(&s, cast, CounterKind::Finality), 1);
    }
}

mod graveyard_and_discover {
    use super::*;
    use crate::support::{
        inspect::{library, offered_targets},
        play::{cast_card, castable_with_pool, pay_or_decline, target_opponent},
    };

    /// CR 601.2f: the reduction counts Caves you control and Cave cards in
    /// your graveyard, never an opponent's.
    #[test]
    fn gargantuan_leech_costs_one_less_per_cave_you_control_or_have_in_your_graveyard() {
        // (your graveyard, your battlefield, their graveyard) -> mana owed
        for (yours, controlled, theirs, owed) in [
            (0, 0, 1, 8),
            (1, 0, 0, 7),
            (0, 1, 0, 7),
            (2, 0, 0, 6),
            (0, 2, 0, 6),
            (1, 1, 0, 6),
            (1, 1, 1, 6),
        ] {
            let mut s = five_color_unfunded_setup(&["Gargantuan Leech", "Hidden Volcano"]);
            let leech = force_new_card_in_hand(&mut s, 0, "Gargantuan Leech");
            for _ in 0..controlled {
                let volcano = s.force_permanent_on_battlefield(0, "Hidden Volcano");
                crate::support::play::tap(&mut s, volcano);
            }
            for _ in 0..yours {
                plant_in_graveyard(&mut s, 0, "Hidden Volcano");
            }
            for _ in 0..theirs {
                plant_in_graveyard(&mut s, 1, "Hidden Volcano");
            }
            let pool = |n: usize| "B".repeat(n);
            assert!(
                !castable_with_pool(&mut s, &pool(owed - 1), leech),
                "{owed} {yours}{controlled}{theirs}"
            );
            assert!(
                castable_with_pool(&mut s, &pool(owed), leech),
                "{owed} {yours}{controlled}{theirs}"
            );
        }
    }

    /// Only an opponent's graveyard card may be exiled.
    #[test]
    fn disruptor_wanderglyph_exiles_a_card_from_an_opponents_graveyard() {
        let mut s = five_color_setup(&["Disruptor Wanderglyph", "Gray Ogre", "Hill Giant"]);
        let glyph = s.force_permanent_on_battlefield(0, "Disruptor Wanderglyph");
        clear_summoning_sickness(&mut s, glyph);
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let giant = plant_in_graveyard(&mut s, 1, "Hill Giant");
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, glyph);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(ogre)));
        assert!(offered.contains(&Target::GraveyardCard(giant)));
        assert!(!offered.contains(&Target::GraveyardCard(mine)));
        assert!(s.choose_target(Target::GraveyardCard(giant)));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, giant)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Graveyard));
    }

    /// CR 400.3: a card goes to its owner's library, from any graveyard.
    #[test]
    fn hoverstone_pilgrim_puts_a_card_on_the_bottom_of_its_owners_library() {
        let mut s = five_color_setup(&["Hoverstone Pilgrim", "Gray Ogre", "Hill Giant"]);
        let pilgrim = s.force_permanent_on_battlefield(0, "Hoverstone Pilgrim");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        activate(&mut s, pilgrim, 0);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(theirs)));
        pay_rest(&mut s);
        resolve_everything(&mut s);
        let theirs = now(&s, theirs);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
        assert_eq!(library(&s, 1).first(), Some(&theirs));
    }

    /// "If you cast it": a creature put onto the battlefield does not discover.
    #[test]
    fn geological_appraiser_discovers_three_only_when_cast() {
        let mut s = five_color_setup(&["Geological Appraiser", "Disenchant"]);
        let ids = pin_top(&mut s, &["Disenchant"]);
        enter_and_settle(&mut s, "Geological Appraiser");
        assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Library));
        let appraiser = force_new_card_in_hand(&mut s, 0, "Geological Appraiser");
        s.set_player_mana_pool(0, "RRRR");
        cast_card(&mut s, appraiser);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        // Disenchant has no legal target, so discover puts it into hand.
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Hand));
    }

    /// The dies trigger fires even when the Conservator did not sacrifice itself.
    #[test]
    fn digsite_conservator_discovers_four_when_it_dies_and_you_pay() {
        for (pay, destination) in [(true, ZoneType::Hand), (false, ZoneType::Library)] {
            let mut s = five_color_setup(&["Digsite Conservator", "Disenchant"]);
            let ids = pin_top(&mut s, &["Disenchant"]);
            let conservator = s.force_permanent_on_battlefield(0, "Digsite Conservator");
            let card = card_of(&s, conservator);
            move_card(&mut s, card, ZoneType::Graveyard);
            s.game_mut().scenario_refresh_priority().unwrap();
            pass_until(&mut s, ActionSpaceKind::PayOrNot);
            pay_or_decline(&mut s, pay);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, ids[0])), Some(destination));
        }
    }

    /// Sacrificing exiles up to four cards from a single graveyard.
    #[test]
    fn digsite_conservator_sacrifices_to_exile_cards_from_one_graveyard() {
        let mut s = five_color_setup(&["Digsite Conservator", "Gray Ogre", "Hill Giant"]);
        let conservator = s.force_permanent_on_battlefield(0, "Digsite Conservator");
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let also_mine = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        activate(&mut s, conservator, 0);
        assert!(s.choose_target(Target::GraveyardCard(mine)));
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::GraveyardCard(also_mine)));
        assert!(
            !offered.contains(&Target::GraveyardCard(theirs)),
            "one graveyard"
        );
        assert!(s.choose_target(Target::GraveyardCard(also_mine)));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, mine)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, also_mine)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, theirs)), Some(ZoneType::Graveyard));
    }

    fn flanker_mode(s: &mut Scenario, mode: usize) {
        enter_battlefield(s, "Kutzil's Flanker");
        pass_until(s, ActionSpaceKind::Modal);
        choose_mode(s, mode);
    }

    /// Only creatures that left under your control this turn count.
    #[test]
    fn kutzils_flanker_counts_creatures_that_left_under_your_control() {
        let mut s = five_color_setup(&["Kutzil's Flanker", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        for permanent in [mine, theirs] {
            let card = card_of(&s, permanent);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        flanker_mode(&mut s, 0);
        resolve_everything(&mut s);
        let flanker = s.battlefield_permanents_named(0, "Kutzil's Flanker")[0];
        assert_eq!(counters_of(&s, flanker, CounterKind::PlusOnePlusOne), 1);
    }

    #[test]
    fn kutzils_flanker_gains_two_and_scries_two() {
        let mut s = five_color_setup(&["Kutzil's Flanker"]);
        let before = s.game().state.players[0].life;
        flanker_mode(&mut s, 1);
        resolve_everything(&mut s);
        assert_eq!(s.game().state.players[0].life, before + 2);
    }

    #[test]
    fn kutzils_flanker_exiles_a_players_whole_graveyard() {
        let mut s = five_color_setup(&["Kutzil's Flanker", "Gray Ogre", "Hill Giant"]);
        let a = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let b = plant_in_graveyard(&mut s, 1, "Hill Giant");
        let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        flanker_mode(&mut s, 2);
        target_opponent(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, a)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, b)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, now(&s, mine)), Some(ZoneType::Graveyard));
    }
}

mod craft_artifacts_and_adventure {
    use super::*;
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::counters,
        play::{cast_profile, cast_profiles},
    };
    use managym::state::card::SpellProfile;

    fn craft_with(s: &mut Scenario, source: PermanentId, pool: &str, material: ObjectId) {
        s.set_player_mana_pool(0, pool);
        activate(s, source, 0);
        select_card(s, material);
        settle(s);
    }

    /// ETB: mill a card, then draw a card.
    #[test]
    fn inverted_iceberg_mills_then_draws() {
        let mut s = five_color_setup(&["Inverted Iceberg", "Gray Ogre", "Hill Giant"]);
        let ids = pin_top(&mut s, &["Gray Ogre", "Hill Giant"]);
        enter_and_settle(&mut s, "Inverted Iceberg");
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, now(&s, ids[1])), Some(ZoneType::Hand));
    }

    /// CR 702.167a: it cannot be its own material, and an artifact card in
    /// the graveyard is enough; Iceberg Titan returns as a 6/6.
    #[test]
    fn inverted_iceberg_crafts_with_a_graveyard_artifact() {
        let mut s = five_color_unfunded_setup(&["Inverted Iceberg", "Sol Ring"]);
        let iceberg = s.force_permanent_on_battlefield(0, "Inverted Iceberg");
        assert!(!offers_ability(&mut s, iceberg, 0), "no other artifact");
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        craft_with(&mut s, iceberg, "4UU", ring);
        assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Exile));
        let titan = s.battlefield_permanents_named(0, "Iceberg Titan");
        assert_eq!(titan.len(), 1);
        assert_eq!(s.game().characteristics(titan[0]).power, 6);
    }

    /// Iceberg Titan: whenever it attacks, tap or untap target artifact or
    /// creature (the "may" is the first choice; mode 0 taps).
    #[test]
    fn iceberg_titan_taps_a_target_when_it_attacks() {
        let mut s = five_color_unfunded_setup(&["Iceberg Titan", "Gray Ogre"]);
        let titan = s.force_permanent_on_battlefield(0, "Iceberg Titan");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, titan);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, titan);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert!(tapped(&s, ogre));
    }

    /// ETB: a creature you control gets all three counters when it is the
    /// only target (CR 601.2d: at least one counter per target).
    #[test]
    fn jade_seedstones_puts_three_counters_on_a_lone_target() {
        let mut s = five_color_setup(&["Jade Seedstones", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Jade Seedstones");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 3);
    }

    /// CR 601.2d. Each target gets at least one counter. The division
    /// survives even if a target becomes illegal before resolution.
    #[test]
    fn jade_seedstones_divides_counters_over_two_or_three_targets() {
        let mut s = five_color_setup(&["Jade Seedstones", "Gray Ogre"]);
        let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Jade Seedstones");
        assert!(s.choose_target(Target::Permanent(first)));
        assert!(s.choose_target(Target::Permanent(second)));
        assert_eq!(s.action_space().actions.len(), 2, "1 or 2 for the first");
        choose_mode(&mut s, 1);

        let mut removed = s.clone();
        let card = card_of(&removed, first);
        move_card(&mut removed, card, ZoneType::Graveyard);
        settle(&mut removed);
        assert_eq!(
            counters(&removed, second),
            2,
            "the first target's share is lost"
        );
        settle(&mut s);
        assert_eq!((counters(&s, first), counters(&s, second)), (1, 2));

        let mut s = five_color_setup(&["Jade Seedstones", "Gray Ogre"]);
        let ogres = [(); 3].map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"));
        enter_until_target(&mut s, "Jade Seedstones");
        for ogre in ogres {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        settle(&mut s);
        assert_eq!(ogres.map(|id| counters(&s, id)), [1, 1, 1]);
    }

    #[test]
    fn jade_seedstones_crafts_into_an_attendant_that_gains_life() {
        let mut s = five_color_unfunded_setup(&["Jade Seedstones", "Hill Giant"]);
        let stones = s.force_permanent_on_battlefield(0, "Jade Seedstones");
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        let before = s.game().state.players[0].life;
        craft_with(&mut s, stones, "5GG", giant);
        assert_eq!(
            s.battlefield_permanents_named(0, "Jadeheart Attendant")
                .len(),
            1
        );
        assert_eq!(s.game().state.players[0].life, before + 4);
    }

    /// Ruling 8652a90047e7: Mirrorform makes Jade Seedstones a copy of the
    /// opponent's The Enigma Jewel, whose craft takes four materials. The
    /// copy effect ends as it leaves; Jadeheart Attendant returns and gains
    /// life equal to all four materials' total mana value.
    #[test]
    fn jade_seedstones_copying_a_four_material_craft_counts_every_exiled_card() {
        use crate::support::play::cast_card;
        let mut s = five_color_unfunded_setup(&[
            "Jade Seedstones",
            "The Enigma Jewel",
            "Mirrorform",
            "Llanowar Elves",
        ]);
        let stones = s.force_permanent_on_battlefield(0, "Jade Seedstones");
        let jewel = s.force_permanent_on_battlefield(1, "The Enigma Jewel");
        let mirror = move_to_hand(&mut s, "Mirrorform");
        let materials: Vec<_> = (0..4)
            .map(|_| plant_in_graveyard(&mut s, 0, "Llanowar Elves"))
            .collect();
        s.set_player_mana_pool(0, "4UU");
        cast_card(&mut s, mirror);
        assert!(s.choose_target(Target::Permanent(jewel)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(stones).name, "The Enigma Jewel");
        let before = s.game().state.players[0].life;
        s.set_player_mana_pool(0, "8U");
        activate(&mut s, stones, 1);
        for &material in &materials {
            select_card(&mut s, material);
        }
        pay_rest(&mut s);
        settle(&mut s);
        for material in materials {
            assert_eq!(zone_of(&s, now(&s, material)), Some(ZoneType::Exile));
        }
        let attendant = s.battlefield_permanents_named(0, "Jadeheart Attendant");
        assert_eq!(attendant.len(), 1, "the copy effect ended with the craft");
        assert_eq!(s.game().state.players[0].life, before + 4);
    }

    /// ETB: you may put a land from the top six onto the battlefield tapped;
    /// the rest go to the bottom.
    #[test]
    fn kaslems_stonetree_puts_a_land_from_the_top_six_onto_the_battlefield_tapped() {
        let mut s = five_color_setup(&["Kaslem's Stonetree", "Gray Ogre", "Island"]);
        let ids = pin_top(&mut s, &["Gray Ogre", "Island"]);
        enter_battlefield(&mut s, "Kaslem's Stonetree");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, ids[1]);
        settle(&mut s);
        let island = permanent_of(&s, now(&s, ids[1])).expect("Island entered");
        assert!(tapped(&s, island));
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Library));
    }

    /// CR 702.167a: a Cave card in the graveyard crafts it into the Strider.
    #[test]
    fn kaslems_stonetree_crafts_with_a_cave_into_a_5_5() {
        let mut s =
            five_color_unfunded_setup(&["Kaslem's Stonetree", "Hidden Volcano", "Gray Ogre"]);
        let tree = s.force_permanent_on_battlefield(0, "Kaslem's Stonetree");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let cave = plant_in_graveyard(&mut s, 0, "Hidden Volcano");
        s.set_player_mana_pool(0, "5G");
        activate(&mut s, tree, 0);
        let offered = offered_cards(&s);
        assert_eq!(offered, vec![cave], "only the Cave is a material");
        select_card(&mut s, cave);
        settle(&mut s);
        let strider = s.battlefield_permanents_named(0, "Kaslem's Strider");
        assert_eq!(strider.len(), 1);
        assert_eq!(s.game().characteristics(strider[0]).toughness, 5);
    }

    fn attack_with_kellan(s: &mut Scenario) {
        let kellan = s.force_permanent_on_battlefield(0, "Kellan, Daring Traveler");
        clear_summoning_sickness(s, kellan);
        pass_until(s, ActionSpaceKind::DeclareAttacker);
        attack_with(s, kellan);
    }

    /// A creature card with mana value 3 or less goes to hand, no choice.
    #[test]
    fn kellan_puts_a_cheap_creature_into_your_hand() {
        let mut s = five_color_setup(&["Kellan, Daring Traveler", "Gray Ogre"]);
        let ids = pin_top(&mut s, &["Gray Ogre"]);
        attack_with_kellan(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Hand));
    }

    /// A costlier creature may go to the graveyard or stay on top.
    #[test]
    fn kellan_may_bin_an_expensive_creature_or_leave_it_on_top() {
        for bin in [true, false] {
            let mut s = five_color_setup(&["Kellan, Daring Traveler", "Craw Wurm"]);
            let ids = pin_top(&mut s, &["Craw Wurm"]);
            attack_with_kellan(&mut s);
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, if bin { 0 } else { 1 });
            settle(&mut s);
            let expected = if bin {
                ZoneType::Graveyard
            } else {
                ZoneType::Library
            };
            assert_eq!(zone_of(&s, now(&s, ids[0])), Some(expected), "bin={bin}");
        }
    }

    /// With no card to reveal, nothing is "put into the graveyard this way",
    /// so there is no optional choice to make.
    #[test]
    fn kellan_attacking_with_an_empty_library_offers_no_choice() {
        let mut s = five_color_setup(&["Kellan, Daring Traveler"]);
        crate::support::game::shorten_library(&mut s, 0, 0);
        attack_with_kellan(&mut s);
        resolve_everything(&mut s);
        assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);
    }

    /// An adventurer card in the graveyard is a permanent card, so it counts
    /// toward descend.
    #[test]
    fn an_adventurer_card_in_the_graveyard_counts_as_a_permanent_card_for_descend() {
        let mut s =
            five_color_setup(&["Frilled Cave-Wurm", "Kellan, Daring Traveler", "Gray Ogre"]);
        let wurm = s.force_permanent_on_battlefield(0, "Frilled Cave-Wurm");
        plant_in_graveyard(&mut s, 0, "Kellan, Daring Traveler");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.game().characteristics(wurm).power, 4);
    }

    /// Edgewall Innkeeper draws when Kellan is cast as a creature, because
    /// Kellan has an Adventure, even though Journey On was never cast
    /// (ruling 130e7324a97d).
    #[test]
    fn edgewall_innkeeper_draws_for_kellan_cast_as_a_creature() {
        use crate::support::game::response_priority_setup;
        let mut s = response_priority_setup(&["Edgewall Innkeeper", "Kellan, Daring Traveler"]);
        s.force_permanent_on_battlefield(0, "Edgewall Innkeeper");
        s.set_player_mana_pool(0, "1W");
        let kellan = move_to_hand(&mut s, "Kellan, Daring Traveler");
        let before = s.zone_size(0, ZoneType::Hand);
        cast_profile(&mut s, kellan, SpellProfile::Front);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            before,
            "Kellan left, one card drawn"
        );
    }

    /// Johann lets you cast an instant or sorcery from the library's top: the
    /// adventurer card qualifies only as its Adventure sorcery, never as the
    /// creature.
    #[test]
    fn johann_casts_an_adventurer_from_the_library_only_as_its_adventure() {
        let mut s =
            five_color_unfunded_setup(&["Johann, Apprentice Sorcerer", "Kellan, Daring Traveler"]);
        s.force_permanent_on_battlefield(0, "Johann, Apprentice Sorcerer");
        let top = pin_top(&mut s, &["Kellan, Daring Traveler"]);
        let kellan = now(&s, top[0]);
        s.set_player_mana_pool(0, "G");
        assert_eq!(cast_profiles(&mut s, kellan), [SpellProfile::Adventure]);
        cast_profile(&mut s, kellan, SpellProfile::Adventure);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
        assert_eq!(zone_of(&s, now(&s, kellan)), Some(ZoneType::Exile));
    }

    /// Journey On makes one Map, or two if an opponent controls an artifact.
    #[test]
    fn journey_on_counts_opponents_who_control_an_artifact() {
        for (artifacts, maps) in [(0, 1), (1, 2), (3, 2)] {
            let mut s = five_color_unfunded_setup(&["Kellan, Daring Traveler", "Sol Ring"]);
            for _ in 0..artifacts {
                s.force_permanent_on_battlefield(1, "Sol Ring");
            }
            let kellan = move_to_hand(&mut s, "Kellan, Daring Traveler");
            s.set_player_mana_pool(0, "G");
            cast_profile(&mut s, kellan, SpellProfile::Adventure);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), maps);
            assert_eq!(zone_of(&s, now(&s, kellan)), Some(ZoneType::Exile));
        }
    }
}

mod explore_and_dinosaurs {
    use super::*;
    use crate::support::{
        cards::answer_explore, game::move_to_hand, inspect::counters, play::cast_card,
    };

    /// ETB: explores once. A land goes to hand with no counter; a nonland
    /// gives a counter and may be binned (CR 701.44a).
    #[test]
    fn kinjallis_dawnrunner_explores_on_entering() {
        let mut s = five_color_setup(&["Kinjalli's Dawnrunner", "Forest", "Craw Wurm"]);
        let ids = pin_top(&mut s, &["Forest"]);
        let runner = enter_and_settle(&mut s, "Kinjalli's Dawnrunner");
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Hand));
        assert_eq!(counters(&s, permanent_of(&s, runner).unwrap()), 0);

        let mut s = five_color_setup(&["Kinjalli's Dawnrunner", "Forest", "Craw Wurm"]);
        let ids = pin_top(&mut s, &["Craw Wurm"]);
        let runner = enter_battlefield(&mut s, "Kinjalli's Dawnrunner");
        answer_explore(&mut s, true);
        settle(&mut s);
        assert_eq!(counters(&s, runner), 1);
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Graveyard));
    }

    /// X = 3 explores three times in sequence; a kept nonland is revealed
    /// again, so the same card gives a counter each time.
    #[test]
    fn jadelight_spelunker_explores_x_times() {
        let mut s = five_color_unfunded_setup(&["Jadelight Spelunker", "Craw Wurm", "Forest"]);
        let ids = pin_top(&mut s, &["Craw Wurm", "Forest"]);
        let card = move_to_hand(&mut s, "Jadelight Spelunker");
        s.set_player_mana_pool(0, "3G");
        cast_card(&mut s, card);
        choose_mode(&mut s, 3);
        pay_rest(&mut s);
        answer_explore(&mut s, false);
        answer_explore(&mut s, true);
        settle(&mut s);
        let spelunker = s.battlefield_permanents_named(0, "Jadelight Spelunker")[0];
        assert_eq!(counters(&s, spelunker), 2);
        assert_eq!(zone_of(&s, now(&s, ids[1])), Some(ZoneType::Hand));
    }

    /// CR 107.3m + CR 608.2h: the X of the cast spell still counts when the
    /// Spelunker leaves before its enters trigger resolves; the explores use
    /// last-known information, so each land still reaches the hand.
    #[test]
    fn jadelight_spelunker_removed_before_its_trigger_resolves_still_explores_x_times() {
        let mut s = five_color_unfunded_setup(&["Jadelight Spelunker", "Forest"]);
        let ids = pin_top(&mut s, &["Forest", "Forest"]);
        let card = move_to_hand(&mut s, "Jadelight Spelunker");
        s.set_player_mana_pool(0, "2G");
        cast_card(&mut s, card);
        choose_mode(&mut s, 2);
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Jadelight Spelunker")
                .len(),
            1
        );
        assert_eq!(
            s.game().state.stack_objects.len(),
            1,
            "enters trigger waits"
        );
        let id = now(&s, card);
        s.game_mut().move_object(id, ZoneType::Graveyard);
        settle(&mut s);
        for id in ids {
            assert_eq!(zone_of(&s, now(&s, id)), Some(ZoneType::Hand));
        }
    }

    /// X = 0 (put onto the battlefield, not cast) explores zero times.
    #[test]
    fn jadelight_spelunker_put_onto_the_battlefield_explores_zero_times() {
        let mut s = five_color_setup(&["Jadelight Spelunker", "Forest"]);
        let ids = pin_top(&mut s, &["Forest"]);
        enter_and_settle(&mut s, "Jadelight Spelunker");
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Library));
    }

    /// Draws for each *other* Dinosaur you control, not opponents' and not
    /// itself.
    #[test]
    fn earthshaker_dreadmaw_draws_for_each_other_dinosaur_you_control() {
        let mut s = five_color_setup(&["Earthshaker Dreadmaw", "Hulking Raptor", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Hulking Raptor");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Hulking Raptor");
        let before = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Earthshaker Dreadmaw");
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// The mana comes in the first main phase, never the second.
    #[test]
    fn hulking_raptor_adds_gg_only_in_the_first_main_phase() {
        let mut s = five_color_unfunded_setup(&["Hulking Raptor"]);
        s.force_permanent_on_battlefield(0, "Hulking Raptor");
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }

    /// The Lorekeeper's mana pays only for Dinosaur spells: with it and two
    /// Forests a 4-mana Dinosaur is out of reach (3 lands needed) while
    /// three Forests and it cast Hulking Raptor, and the same mana never
    /// helps a non-Dinosaur spell.
    #[test]
    fn ixallis_lorekeeper_mana_pays_only_for_dinosaur_spells() {
        use crate::support::play::castable;
        for (forests, spell, expected) in [
            (3, "Hulking Raptor", true),
            (2, "Hulking Raptor", false),
            (1, "Runeclaw Bear", false),
            (2, "Runeclaw Bear", true),
        ] {
            let mut s = five_color_unfunded_setup(&["Ixalli's Lorekeeper", spell, "Forest"]);
            let keeper = s.force_permanent_on_battlefield(0, "Ixalli's Lorekeeper");
            clear_summoning_sickness(&mut s, keeper);
            for _ in 0..forests {
                s.force_permanent_on_battlefield(0, "Forest");
            }
            let card = move_to_hand(&mut s, spell);
            assert_eq!(
                castable(&mut s, card),
                expected,
                "{forests} Forests, {spell}"
            );
        }
    }

    /// Ruling ae459ef21da6: a Dinosaur source is a Dinosaur in any zone, so
    /// the Lorekeeper's mana pays for Trumpeting Carnosaur's hand ability
    /// ({2}{R}, discard); two Forests alone cannot.
    #[test]
    fn ixallis_lorekeeper_mana_pays_for_a_dinosaur_cards_ability_in_hand() {
        for keeper in [true, false] {
            let mut s = five_color_unfunded_setup(&[
                "Ixalli's Lorekeeper",
                "Trumpeting Carnosaur",
                "Forest",
                "Gray Ogre",
            ]);
            if keeper {
                let k = s.force_permanent_on_battlefield(0, "Ixalli's Lorekeeper");
                clear_summoning_sickness(&mut s, k);
            }
            s.force_permanent_on_battlefield(0, "Forest");
            s.force_permanent_on_battlefield(0, "Forest");
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            let carnosaur = move_to_hand(&mut s, "Trumpeting Carnosaur");
            s.game_mut().scenario_refresh_priority().unwrap();
            let offered = s.action_space().actions.iter().any(
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == carnosaur),
            );
            assert_eq!(offered, keeper);
        }
    }

    /// Rulings e94551fe4e5e, d94fd71b7451: as a copy it has only the donor's
    /// abilities, so Echo's own explore trigger is gone; the donor's tapped
    /// status and +1/+1 counters are not copied.
    #[test]
    fn deepfathom_echo_as_a_copy_loses_its_trigger_and_ignores_the_donors_state() {
        let mut s = five_color_setup(&["Deepfathom Echo", "Gray Ogre", "Craw Wurm"]);
        let echo = s.force_permanent_on_battlefield(0, "Deepfathom Echo");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
        assert!(!s
            .game()
            .characteristics(echo)
            .triggered_abilities
            .is_empty());
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pin_top(&mut s, &["Craw Wurm"]);
        answer_explore(&mut s, false);
        crate::support::play::tap(&mut s, ogre);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        let copy = s.game().characteristics(echo);
        assert_eq!(copy.name, "Gray Ogre");
        assert!(copy.triggered_abilities.is_empty(), "own trigger is gone");
        assert!(!tapped(&s, echo), "the donor's tapped status isn't copied");
        assert_eq!(counters(&s, echo), 1, "only its own explore counter");
        assert_eq!((copy.power, copy.toughness), (3, 3));
        assert_eq!(counters(&s, ogre), 2);
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(s.game().characteristics(echo).name, "Deepfathom Echo");
    }

    /// Ruling 38d33becdc74: copying a creature that is itself a copy yields
    /// what that creature copied. Two Echoes trigger together; the second
    /// copies the first after it became a Gray Ogre.
    #[test]
    fn deepfathom_echo_copying_a_copy_yields_what_the_donor_copied() {
        let mut s = five_color_setup(&["Deepfathom Echo", "Gray Ogre", "Craw Wurm"]);
        let first = s.force_permanent_on_battlefield(0, "Deepfathom Echo");
        let second = s.force_permanent_on_battlefield(0, "Deepfathom Echo");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pin_top(&mut s, &["Craw Wurm"]);
        answer_explore(&mut s, false);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        answer_explore(&mut s, false);
        let copied_echo = [first, second]
            .into_iter()
            .find(|id| s.game().characteristics(*id).name == "Gray Ogre")
            .expect("one Echo copied the Ogre");
        let other = if copied_echo == first { second } else { first };
        let donor_card = card_of(&s, copied_echo);
        select_card(&mut s, donor_card);
        settle(&mut s);
        let copy = s.game().characteristics(other);
        assert_eq!(copy.name, "Gray Ogre", "copies what the donor copied");
        let own = counters(&s, other);
        assert_eq!(
            (copy.power, copy.toughness),
            (2 + own as i32, 2 + own as i32),
            "{own} counters"
        );
        assert_eq!(counters(&s, copied_echo), 1);
    }

    /// Ruling a865db4d9af5: copying a creature token copies its original
    /// characteristics but the Echo does not become a token.
    #[test]
    fn deepfathom_echo_copying_a_token_does_not_become_a_token() {
        let mut s = five_color_setup(&["Deepfathom Echo", "Craw Wurm"]);
        let echo = s.force_permanent_on_battlefield(0, "Deepfathom Echo");
        s.advance_to_active_step(1, StepKind::Main);
        let token = s
            .game_mut()
            .create_token("token.ally", PlayerId(0))
            .unwrap();
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        pin_top(&mut s, &["Craw Wurm"]);
        answer_explore(&mut s, false);
        let token_card = card_of(&s, token);
        select_card(&mut s, token_card);
        settle(&mut s);
        let copy = s.game().characteristics(echo);
        assert_eq!(copy.name, "Ally Token");
        assert_eq!((copy.power, copy.toughness), (2, 2));
        let echo_card = card_of(&s, echo);
        move_card(&mut s, echo_card, ZoneType::Graveyard);
        assert_eq!(
            zone_of(&s, now(&s, echo_card)),
            Some(ZoneType::Graveyard),
            "still a card, not a token that ceases to exist"
        );
    }

    /// With no other creature there is nothing to copy and no prompt.
    #[test]
    fn deepfathom_echo_alone_offers_no_copy() {
        let mut s = five_color_setup(&["Deepfathom Echo", "Forest"]);
        let echo = s.force_permanent_on_battlefield(0, "Deepfathom Echo");
        pin_top(&mut s, &["Forest"]);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        settle(&mut s);
        assert_eq!(s.game().characteristics(echo).name, "Deepfathom Echo");
    }

    /// Any number of creature cards enter together; noncreature cards are
    /// never offered and unchosen cards stay in hand.
    #[test]
    fn ghalta_puts_chosen_creature_cards_from_hand_onto_the_battlefield() {
        let mut s = five_color_unfunded_setup(&[
            "Ghalta, Stampede Tyrant",
            "Hulking Raptor",
            "Gray Ogre",
            "Lightning Bolt",
        ]);
        crate::support::game::clear_hand(&mut s, 0);
        let raptor = force_new_card_in_hand(&mut s, 0, "Hulking Raptor");
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        enter_battlefield(&mut s, "Ghalta, Stampede Tyrant");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let mut offered = offered_cards(&s);
        offered.sort();
        let mut creatures = vec![raptor, ogre];
        creatures.sort();
        assert_eq!(offered, creatures, "Bolt is not offered");
        select_card(&mut s, raptor);
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, raptor)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, bolt)), Some(ZoneType::Hand));
    }

    /// CR 603.6a: cards put onto the battlefield together see each other, so
    /// Earthshaker Dreadmaw counts the Raptor entering beside it (plus Ghalta).
    #[test]
    fn ghalta_simultaneous_entry_lets_dreadmaw_count_the_other_dinosaur() {
        let mut s = five_color_unfunded_setup(&[
            "Ghalta, Stampede Tyrant",
            "Earthshaker Dreadmaw",
            "Hulking Raptor",
            "Forest",
        ]);
        crate::support::game::clear_hand(&mut s, 0);
        let dreadmaw = force_new_card_in_hand(&mut s, 0, "Earthshaker Dreadmaw");
        let raptor = force_new_card_in_hand(&mut s, 0, "Hulking Raptor");
        enter_battlefield(&mut s, "Ghalta, Stampede Tyrant");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, dreadmaw);
        select_card(&mut s, raptor);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, dreadmaw)), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, now(&s, raptor)), Some(ZoneType::Battlefield));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2, "Ghalta + Raptor");
    }
}

mod reflexive_and_tap_costs {
    use super::*;
    use crate::support::{
        game::{force_lands, move_to_hand},
        inspect::{counters, offered_targets},
        play::{castable, pay_or_decline, settle_answering_may},
    };

    /// CR 603.12. Only the reflexive trigger has targets.
    #[test]
    fn itzquinth_chooses_distinct_targets_as_the_reflexive_trigger_goes_on_the_stack() {
        let mut s = five_color_setup(&["Itzquinth, Firstborn of Gishath", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "2");
        let itzquinth = enter_battlefield(&mut s, "Itzquinth, Firstborn of Gishath");
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        pay_or_decline(&mut s, true);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert_eq!(offered_targets(&s), vec![Target::Permanent(itzquinth)]);
        assert!(s.choose_target(Target::Permanent(itzquinth)));
        assert_eq!(offered_targets(&s), [Target::Permanent(ogre)]);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(
            !s.game().state.stack_objects.is_empty(),
            "the reflexive trigger waits on the stack"
        );
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(0, "Itzquinth, Firstborn of Gishath"),
            [itzquinth]
        );
    }

    #[test]
    fn itzquinth_declining_the_payment_deals_no_damage() {
        let mut s = five_color_setup(&["Itzquinth, Firstborn of Gishath", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "2");
        enter_battlefield(&mut s, "Itzquinth, Firstborn of Gishath");
        settle_answering_may(&mut s, false);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    /// CR 603.12. The sacrificed creature is gone before targets are chosen.
    #[test]
    fn glorifier_of_suffering_excludes_itself_and_targets_after_the_sacrifice() {
        let mut s = five_color_setup(&["Glorifier of Suffering", "Gray Ogre", "Runeclaw Bear"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bear = s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let glorifier = enter_battlefield(&mut s, "Glorifier of Suffering");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let sacrifice = card_of(&s, ogre);
        assert!(!offered_cards(&s).contains(&card_of(&s, glorifier)));
        select_card(&mut s, sacrifice);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert_eq!(zone_of(&s, now(&s, sacrifice)), Some(ZoneType::Graveyard));
        assert_eq!(offered_targets(&s).len(), 2);
        assert!(s.choose_target(Target::Permanent(bear)));
        assert!(s.choose_target(Target::Permanent(glorifier)));
        settle(&mut s);
        assert_eq!(counters(&s, bear), 1);
        assert_eq!(counters(&s, glorifier), 1);
    }

    /// Guardian of the Great Door's additional cost taps summoning-sick
    /// creatures too.
    #[test]
    fn guardian_of_the_great_door_taps_summoning_sick_creatures() {
        let mut s = five_color_unfunded_setup(&["Guardian of the Great Door", "Gray Ogre"]);
        for _ in 0..4 {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        s.set_player_mana_pool(0, "WW");
        let card = move_to_hand(&mut s, "Guardian of the Great Door");
        assert!(castable(&mut s, card));
    }

    /// The four tapped permanents must be distinct from any mana sources used.
    #[test]
    fn guardian_of_the_great_door_cost_and_mana_need_distinct_lands() {
        for (plains, pool) in [(0, "WW"), (2, "")] {
            let mut s =
                five_color_unfunded_setup(&["Guardian of the Great Door", "Plains", "Forest"]);
            force_lands(&mut s, 0, "Plains", plains);
            force_lands(&mut s, 0, "Forest", 3);
            s.set_player_mana_pool(0, pool);
            let card = move_to_hand(&mut s, "Guardian of the Great Door");
            assert!(!castable(&mut s, card));
            s.force_permanent_on_battlefield(0, "Forest");
            assert!(castable(&mut s, card));
        }
    }

    /// CR 302.6. The tap cost can use both the Strider itself and another
    /// creature even if both just entered.
    #[test]
    fn goldfury_strider_taps_summoning_sick_creatures_for_its_cost() {
        let mut s = five_color_setup(&["Goldfury Strider", "Gray Ogre"]);
        let strider = s.force_permanent_on_battlefield(0, "Goldfury Strider");
        assert!(!offers_ability(&mut s, strider, 0));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, strider, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(tapped(&s, strider) && tapped(&s, ogre));
        assert_eq!(s.game().characteristics(ogre).power, 4);
    }
}

mod descend_and_stat_basics {
    use super::*;
    use crate::support::{game::move_from_library, inspect::counters};

    /// ETB: Didact Echo draws a card.
    #[test]
    fn didact_echo_draws_a_card_on_entering() {
        let mut s = five_color_setup(&["Didact Echo", "Forest"]);
        let before = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Didact Echo");
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// CR 700.11 / Descend 4: the bonus applies exactly while four or more
    /// permanent cards are in your graveyard.
    #[test]
    fn descend_four_statics_turn_on_at_four_permanent_cards() {
        for (cards, on) in [(3, false), (4, true)] {
            let mut s = five_color_setup(&[
                "Frilled Cave-Wurm",
                "Echo of Dusk",
                "Didact Echo",
                "Gray Ogre",
            ]);
            let wurm = s.force_permanent_on_battlefield(0, "Frilled Cave-Wurm");
            let dusk = s.force_permanent_on_battlefield(0, "Echo of Dusk");
            let didact = s.force_permanent_on_battlefield(0, "Didact Echo");
            for _ in 0..cards {
                plant_in_graveyard(&mut s, 0, "Gray Ogre");
            }
            s.game_mut().scenario_refresh_priority().unwrap();
            let wurm = s.game().characteristics(wurm);
            assert_eq!(wurm.power, if on { 4 } else { 2 }, "{cards} cards");
            let dusk = s.game().characteristics(dusk);
            assert_eq!(
                (dusk.power, dusk.toughness),
                if on { (3, 3) } else { (2, 2) }
            );
            assert_eq!(dusk.keywords.has(Keyword::Lifelink), on);
            assert_eq!(
                s.game()
                    .characteristics(didact)
                    .keywords
                    .has(Keyword::Flying),
                on
            );
        }
    }

    /// Only permanent cards count: an instant in the graveyard is not enough.
    #[test]
    fn descend_four_ignores_nonpermanent_cards() {
        let mut s = five_color_setup(&["Frilled Cave-Wurm", "Gray Ogre", "Lightning Bolt"]);
        let wurm = s.force_permanent_on_battlefield(0, "Frilled Cave-Wurm");
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(s.game().characteristics(wurm).power, 2);
    }

    fn end_step(name: &str, milled: &str) -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&[name, milled]);
        let creature = s.force_permanent_on_battlefield(0, name);
        s.advance_to_active_step(0, StepKind::Main);
        move_from_library(&mut s, 0, milled, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        (s, creature)
    }

    #[test]
    fn deep_goblin_skulltaker_grows_only_after_a_descent() {
        let (s, g) = end_step("Deep Goblin Skulltaker", "Gray Ogre");
        assert_eq!(counters_of(&s, g, CounterKind::PlusOnePlusOne), 1);
        let (s, g) = end_step("Deep Goblin Skulltaker", "Lightning Bolt");
        assert_eq!(counters_of(&s, g, CounterKind::PlusOnePlusOne), 0);
    }

    #[test]
    fn enterprising_scallywag_makes_a_treasure_only_after_a_descent() {
        let (s, _) = end_step("Enterprising Scallywag", "Gray Ogre");
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        let (s, _) = end_step("Enterprising Scallywag", "Lightning Bolt");
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    #[test]
    fn a_permanent_dying_from_the_battlefield_is_a_descent() {
        let mut s = five_color_setup(&[
            "Deep Goblin Skulltaker",
            "Enterprising Scallywag",
            "Gray Ogre",
        ]);
        let goblin = s.force_permanent_on_battlefield(0, "Deep Goblin Skulltaker");
        s.force_permanent_on_battlefield(0, "Enterprising Scallywag");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, ogre);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(counters(&s, goblin), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    #[test]
    fn goblin_tomb_raider_needs_an_artifact_you_control() {
        for (owner, on) in [(Some(0), true), (Some(1), false), (None, false)] {
            let mut s = five_color_setup(&["Goblin Tomb Raider", "Hoverstone Pilgrim"]);
            let raider = s.force_permanent_on_battlefield(0, "Goblin Tomb Raider");
            if let Some(owner) = owner {
                s.force_permanent_on_battlefield(owner, "Hoverstone Pilgrim");
            }
            s.game_mut().scenario_refresh_priority().unwrap();
            let view = s.game().characteristics(raider);
            assert_eq!(view.power, if on { 2 } else { 1 });
            assert_eq!(view.keywords.has(Keyword::Haste), on);
        }
    }

    /// Ruling 39631336709b: once declared as an attacker, losing haste (its
    /// controller's last artifact leaving) doesn't remove it from combat.
    #[test]
    fn goblin_tomb_raider_keeps_attacking_after_losing_haste() {
        let mut s = five_color_setup(&["Goblin Tomb Raider", "Hoverstone Pilgrim"]);
        let pilgrim = enter_and_settle(&mut s, "Hoverstone Pilgrim");
        let object = enter_and_settle(&mut s, "Goblin Tomb Raider");
        let raider = permanent_of(&s, object).unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, raider);
        resolve_everything(&mut s);
        move_card(&mut s, pilgrim, ZoneType::Graveyard);
        assert!(!s
            .game()
            .characteristics(raider)
            .keywords
            .has(Keyword::Haste));
        assert!(crate::support::inspect::permanent(&s, raider).attacking);
    }

    #[test]
    fn ironpaw_aspirant_puts_a_counter_on_any_creature() {
        let mut s = five_color_setup(&["Ironpaw Aspirant", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_until_target(&mut s, "Ironpaw Aspirant");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 1);
    }

    #[test]
    fn dinotomaton_grants_menace_until_end_of_turn() {
        let mut s = five_color_setup(&["Dinotomaton", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_until_target(&mut s, "Dinotomaton");
        assert!(!s.game().characteristics(ogre).keywords.has(Keyword::Menace));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().characteristics(ogre).keywords.has(Keyword::Menace));
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!s.game().characteristics(ogre).keywords.has(Keyword::Menace));
    }

    #[test]
    fn envoy_of_okinec_ahau_makes_a_gnome_for_five() {
        let mut s = five_color_setup(&["Envoy of Okinec Ahau"]);
        let envoy = s.force_permanent_on_battlefield(0, "Envoy of Okinec Ahau");
        s.set_player_mana_pool(0, "WWWWW");
        activate(&mut s, envoy, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
    }

    #[test]
    fn hermitic_nautilus_pumps_power_and_shrinks_toughness() {
        let mut s = five_color_setup(&["Hermitic Nautilus"]);
        let n = s.force_permanent_on_battlefield(0, "Hermitic Nautilus");
        s.set_player_mana_pool(0, "UU");
        activate(&mut s, n, 0);
        settle(&mut s);
        let view = s.game().characteristics(n);
        assert_eq!((view.power, view.toughness), (4, 1));
    }

    /// Hotfoot Gnome's target must be another creature, never itself.
    #[test]
    fn hotfoot_gnome_gives_another_creature_haste() {
        let mut s = five_color_setup(&["Hotfoot Gnome", "Gray Ogre"]);
        let gnome = s.force_permanent_on_battlefield(0, "Hotfoot Gnome");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        activate(&mut s, gnome, 0);
        assert_eq!(
            crate::support::inspect::offered_targets(&s),
            vec![Target::Permanent(ogre)]
        );
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert!(s.game().characteristics(ogre).keywords.has(Keyword::Haste));
    }
}

/// Lost Caverns instants and sorceries, part one.
mod instants_part_one {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, force_new_card_in_hand, move_card,
            pin_library_top, pin_top, plant_in_graveyard, Scenario,
        },
        inspect::{card_of, hand, library, now, tapped, zone_of},
        play::{
            attack_with, cast_card, castable_with_pool, choose, choose_mode, pass_until, pay_rest,
            resolve_everything, resolve_top, select_card, settle, spend_colorless,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::Keyword,
            game_object::{ObjectId, PermanentId, PlayerId, Target},
            zone::ZoneType,
        },
    };

    fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
        s.game().characteristics(id).pt()
    }

    fn has(s: &Scenario, id: PermanentId, keyword: Keyword) -> bool {
        s.game().characteristics(id).keywords.has(keyword)
    }

    fn count(s: &Scenario, player: usize, name: &str) -> usize {
        s.battlefield_permanents_named(player, name).len()
    }

    /// Cast `name` from hand at `target` and pay with the funded lands.
    fn cast_at(s: &mut Scenario, name: &str, target: PermanentId) {
        let spell = force_new_card_in_hand(s, 0, name);
        cast_card(s, spell);
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(s);
    }

    fn resolve_at(s: &mut Scenario, name: &str, target: PermanentId) {
        cast_at(s, name, target);
        resolve_everything(s);
    }

    #[test]
    fn acrobatic_leap_pumps_grants_flying_and_untaps() {
        let mut s = five_color_setup(&["Acrobatic Leap", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        resolve_at(&mut s, "Acrobatic Leap", ogre);
        assert_eq!(pt(&s, ogre), (3, 5));
        assert!(has(&s, ogre, Keyword::Flying));
        assert!(!tapped(&s, ogre));
        // Already untapped: still pumps.
        let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
        resolve_at(&mut s, "Acrobatic Leap", other);
        assert_eq!(pt(&s, other), (3, 5));
    }

    #[test]
    fn ancestors_aid_pumps_and_makes_a_treasure() {
        let mut s = five_color_setup(&["Ancestors' Aid", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        resolve_at(&mut s, "Ancestors' Aid", ogre);
        assert_eq!(pt(&s, ogre), (4, 2));
        assert!(has(&s, ogre, Keyword::FirstStrike));
        assert_eq!(count(&s, 0, "Treasure Token"), 1);
    }

    /// Ruling d2f3f0bac75a: with no legal target the spell does nothing, so
    /// no Treasure is created (CR 608.2b).
    #[test]
    fn ancestors_aid_fizzles_without_creating_treasure() {
        let mut s = five_color_setup(&["Ancestors' Aid", "Gray Ogre", "Unsummon"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_at(&mut s, "Ancestors' Aid", ogre);
        spend_colorless(&mut s);
        let unsummon = force_new_card_in_hand(&mut s, 0, "Unsummon");
        s.set_player_mana_pool(0, "U");
        cast_card(&mut s, unsummon);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(count(&s, 0, "Treasure Token"), 0);
    }

    #[test]
    fn ancestral_reminiscence_draws_three_then_discards_one() {
        let mut s = five_color_setup(&["Ancestral Reminiscence"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Ancestral Reminiscence");
        let before = hand(&s, 0).len();
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        while s.action_space().kind == ActionSpaceKind::Discard {
            choose(&mut s, |_| true);
        }
        // The spell left the hand, three drawn, one discarded.
        assert_eq!(hand(&s, 0).len(), before + 1);
    }

    #[test]
    fn another_chance_returns_milled_and_old_creatures() {
        let mut s = five_color_setup(&["Another Chance", "Gray Ogre"]);
        let old = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let top = pin_top(&mut s, &["Gray Ogre", "Forest"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Another Chance");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, old);
        select_card(&mut s, top[0]);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, old)), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Graveyard));
    }

    /// Ruling c508e38864d7: a library of fewer than two cards cannot be milled,
    /// so the optional mill is not offered (CR 701.17b).
    #[test]
    fn another_chance_cannot_mill_with_fewer_than_two_cards() {
        let mut s = five_color_setup(&["Another Chance", "Gray Ogre"]);
        let old = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Another Chance");
        crate::support::game::shorten_library(&mut s, 0, 1);
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, old);
        resolve_everything(&mut s);
        assert_eq!(library(&s, 0).len(), 1);
        assert_eq!(zone_of(&s, now(&s, old)), Some(ZoneType::Hand));
    }

    #[test]
    fn brackish_blunder_maps_only_a_tapped_creature() {
        let mut s = five_color_setup(&["Brackish Blunder", "Gray Ogre"]);
        let tapped_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.game_mut().state.permanents[tapped_ogre]
            .as_mut()
            .unwrap()
            .tapped = true;
        resolve_at(&mut s, "Brackish Blunder", tapped_ogre);
        assert_eq!(count(&s, 0, "Map Token"), 1);
        let untapped = s.force_permanent_on_battlefield(1, "Gray Ogre");
        resolve_at(&mut s, "Brackish Blunder", untapped);
        assert_eq!(count(&s, 0, "Map Token"), 1);
    }

    #[test]
    fn cosmium_blast_targets_only_combatants() {
        let mut s = five_color_setup(&["Cosmium Blast", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let bystander = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        let spell = force_new_card_in_hand(&mut s, 0, "Cosmium Blast");
        s.set_player_mana_pool(0, "1W");
        s.allow_priority_floats();
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, spell);
        assert!(!s.choose_target(Target::Permanent(bystander)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(count(&s, 0, "Gray Ogre"), 0);
        assert_eq!(count(&s, 1, "Gray Ogre"), 1);
    }

    #[test]
    fn staggering_size_pumps_and_grants_trample() {
        let mut s = five_color_setup(&["Staggering Size", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        resolve_at(&mut s, "Staggering Size", ogre);
        assert_eq!(pt(&s, ogre), (5, 5));
        assert!(has(&s, ogre, Keyword::Trample));
    }

    #[test]
    fn quicksand_whirlpool_is_cheaper_against_a_tapped_creature() {
        let mut s = five_color_setup(&["Quicksand Whirlpool", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Quicksand Whirlpool");
        assert!(
            !castable_with_pool(&mut s, "2W", spell),
            "untapped target costs six"
        );
        s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
        assert!(castable_with_pool(&mut s, "2W", spell));
        s.set_player_mana_pool(0, "2W");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert_eq!(count(&s, 1, "Gray Ogre"), 0);
    }

    #[test]
    fn out_of_air_is_cheaper_against_a_creature_spell() {
        let mut s = five_color_setup(&["Out of Air", "Gray Ogre", "Shock"]);
        let counter = force_new_card_in_hand(&mut s, 0, "Out of Air");
        let shock = force_new_card_in_hand(&mut s, 0, "Shock");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, shock);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        assert!(
            !castable_with_pool(&mut s, "UU", counter),
            "instant costs 2UU"
        );
        assert!(castable_with_pool(&mut s, "2UU", counter));
        resolve_everything(&mut s);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, ogre);
        assert!(
            castable_with_pool(&mut s, "UU", counter),
            "creature spell costs UU"
        );
    }

    #[test]
    fn unlucky_drop_lets_the_owner_choose_top_or_bottom() {
        let mut s = five_color_setup(&["Unlucky Drop", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        cast_at(&mut s, "Unlucky Drop", ogre);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |_| true);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Library));
    }

    #[test]
    fn disturbed_slumber_animates_only_your_land() {
        use crate::support::inspect::offered_targets;
        let mut s = five_color_setup(&["Disturbed Slumber"]);
        let mine = s.force_permanent_on_battlefield(0, "Forest");
        let theirs = s.force_permanent_on_battlefield(1, "Forest");
        let spell = force_new_card_in_hand(&mut s, 0, "Disturbed Slumber");
        cast_card(&mut s, spell);
        let offers = offered_targets(&s);
        assert!(offers.contains(&Target::Permanent(mine)));
        assert!(!offers.contains(&Target::Permanent(theirs)));
        assert!(s.choose_target(Target::Permanent(mine)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(pt(&s, mine), (4, 4));
        assert!(has(&s, mine, Keyword::Reach));
        assert!(has(&s, mine, Keyword::Haste));
        let c = s.game().characteristics(mine);
        assert!(c.is_land() && c.is_creature());
    }

    /// CR 509.1c: the animated land is a Dinosaur that must be blocked if able,
    /// and it stops being a creature at cleanup.
    #[test]
    fn disturbed_slumber_land_must_be_blocked_and_reverts_at_cleanup() {
        let mut s = five_color_setup(&["Disturbed Slumber", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Forest");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Disturbed Slumber");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(mine)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(s
            .game()
            .characteristics(mine)
            .subtypes
            .iter()
            .any(|subtype| subtype == "Dinosaur"));
        clear_summoning_sickness(&mut s, mine);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, mine);
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::DeclareBlocker
                    || s.current_step() == StepKind::EndOfCombat
            },
            "blocks".to_string(),
        );
        assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareBlocker);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::DeclareBlocker { attacker: None, .. })));
        choose(&mut s, |a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        s.advance_until(
            |s| s.current_step() == StepKind::End && !s.game().characteristics(mine).is_creature(),
            "cleanup".to_string(),
        );
        assert!(!s.game().characteristics(mine).is_creature());
    }

    /// CR 608.2b: with one target gone the spell still does what it can.
    #[test]
    fn huatlis_final_strike_partial_fizzle_follows_each_target() {
        for lose_mine in [true, false] {
            let mut s = five_color_setup(&["Huatli's Final Strike", "Gray Ogre", "Craw Wurm"]);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
            let spell = force_new_card_in_hand(&mut s, 0, "Huatli's Final Strike");
            cast_card(&mut s, spell);
            assert!(s.choose_target(Target::Permanent(mine)));
            assert!(s.choose_target(Target::Permanent(theirs)));
            spend_colorless(&mut s);
            let gone = if lose_mine { mine } else { theirs };
            let card = card_of(&s, gone);
            s.game_mut().move_object(card, ZoneType::Graveyard);
            resolve_everything(&mut s);
            if lose_mine {
                assert_eq!(
                    s.game().state.permanents[theirs].as_ref().unwrap().damage,
                    0
                );
            } else {
                assert_eq!(pt(&s, mine), (3, 2));
            }
        }
    }

    #[test]
    fn family_reunion_modes_pump_or_protect_only_your_creatures() {
        for (mode, pumped) in [(0, true), (1, false)] {
            let mut s = five_color_setup(&["Family Reunion", "Gray Ogre"]);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let spell = force_new_card_in_hand(&mut s, 0, "Family Reunion");
            cast_card(&mut s, spell);
            choose_mode(&mut s, mode);
            spend_colorless(&mut s);
            resolve_everything(&mut s);
            assert_eq!(pt(&s, mine), if pumped { (3, 3) } else { (2, 2) });
            assert_eq!(has(&s, mine, Keyword::Hexproof), !pumped);
            assert_eq!(pt(&s, theirs), (2, 2));
            assert!(!has(&s, theirs, Keyword::Hexproof));
        }
    }

    #[test]
    fn fanatical_offering_sacrifices_draws_two_and_makes_a_map() {
        use crate::support::play::castable;
        let mut s = five_color_setup(&["Fanatical Offering", "Gray Ogre"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Fanatical Offering");
        assert!(!castable(&mut s, spell), "nothing to sacrifice");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let before = hand(&s, 0).len();
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        crate::support::play::select_cost_cards(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Graveyard));
        assert_eq!(hand(&s, 0).len(), before + 1);
        assert_eq!(count(&s, 0, "Map Token"), 1);
    }

    #[test]
    fn huatlis_final_strike_pumps_then_bites() {
        let mut s = five_color_setup(&["Huatli's Final Strike", "Gray Ogre", "Craw Wurm"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let spell = force_new_card_in_hand(&mut s, 0, "Huatli's Final Strike");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(pt(&s, mine), (3, 2));
        // Three damage on a 6/4 Craw Wurm.
        assert_eq!(
            s.game().state.permanents[theirs].as_ref().unwrap().damage,
            3
        );
    }

    /// CR 120.3, 702.2: the pumped creature is the damage source, so its
    /// deathtouch kills a larger creature with only 2 damage.
    #[test]
    fn huatlis_final_strike_damage_comes_from_the_pumped_creature() {
        let mut s = five_color_setup(&["Huatli's Final Strike", "Typhoid Rats", "Craw Wurm"]);
        let mine = s.force_permanent_on_battlefield(0, "Typhoid Rats");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let spell = force_new_card_in_hand(&mut s, 0, "Huatli's Final Strike");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(pt(&s, mine), (2, 1));
        assert!(s.game().state.permanents[theirs].is_none());
        assert_eq!(count(&s, 1, "Craw Wurm"), 0);
    }

    /// Ruling c143ae6ebdcc: take a creature, a land, both, or neither; the
    /// rest go to the graveyard.
    #[test]
    fn in_the_presence_of_ages_takes_zero_one_or_both_types() {
        for (take_creature, take_land) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut s = five_color_setup(&["In the Presence of Ages", "Gray Ogre", "Forest"]);
            let top = pin_top(&mut s, &["Gray Ogre", "Forest", "Forest", "Gray Ogre"]);
            let spell = force_new_card_in_hand(&mut s, 0, "In the Presence of Ages");
            cast_card(&mut s, spell);
            pay_rest(&mut s);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            if take_creature {
                select_card(&mut s, top[0]);
            }
            if take_land {
                select_card(&mut s, top[1]);
            }
            if !(take_creature || take_land) {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            resolve_everything(&mut s);
            let in_hand = top
                .iter()
                .filter(|&&c| zone_of(&s, now(&s, c)) == Some(ZoneType::Hand))
                .count();
            let in_yard = top
                .iter()
                .filter(|&&c| zone_of(&s, now(&s, c)) == Some(ZoneType::Graveyard))
                .count();
            assert_eq!(in_hand, take_creature as usize + take_land as usize);
            assert_eq!(in_yard, 4 - in_hand);
        }
    }

    /// Ruling a8b9e0362995: only permanent cards count toward Descend 4, and
    /// the bigger penalty replaces rather than adds.
    #[test]
    fn join_the_dead_shrinks_five_or_ten_with_descend_four() {
        for (permanents, survives) in [(3, true), (4, false)] {
            let mut s = five_color_setup(&["Join the Dead", "Gigantosaurus", "Shock"]);
            let ogre = s.force_permanent_on_battlefield(1, "Gigantosaurus");
            for _ in 0..permanents {
                plant_in_graveyard(&mut s, 0, "Forest");
            }
            plant_in_graveyard(&mut s, 0, "Shock");
            plant_in_graveyard(&mut s, 0, "Shock");
            cast_at(&mut s, "Join the Dead", ogre);
            resolve_everything(&mut s);
            assert_eq!(s.game().state.permanents[ogre].is_some(), survives);
            if survives {
                assert_eq!(pt(&s, ogre), (5, 5));
            }
        }
    }

    #[test]
    fn relics_roar_animates_an_artifact_into_a_dinosaur() {
        let mut s = five_color_setup(&["Relic's Roar", "Bonesplitter"]);
        let gear = s.force_permanent_on_battlefield(0, "Bonesplitter");
        resolve_at(&mut s, "Relic's Roar", gear);
        assert_eq!(pt(&s, gear), (4, 3));
        let c = s.game().characteristics(gear);
        assert!(c.is_creature() && c.types.is_artifact());
    }

    /// Ruling 5a4b909a5782: the later timestamp wins among base-P/T effects
    /// (CR 613.4b, 613.7).
    #[test]
    fn relics_roar_base_pt_follows_layer_7b_timestamps() {
        let mut s = five_color_setup(&["Relic's Roar", "Disturbed Slumber"]);
        let land = s.force_permanent_on_battlefield(0, "Forest");
        cast_aimed(&mut s, "Disturbed Slumber", "9UG", Target::Permanent(land));
        resolve_everything(&mut s);
        assert_eq!(pt(&s, land), (4, 4));
        cast_aimed(&mut s, "Relic's Roar", "9UG", Target::Permanent(land));
        resolve_everything(&mut s);
        assert_eq!(pt(&s, land), (4, 3));
    }

    /// Ruling 4c2fec7c3f22: the target keeps its other types and abilities.
    #[test]
    fn relics_roar_keeps_colors_abilities_and_other_types() {
        let mut s = five_color_setup(&["Relic's Roar", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let before = s.game().characteristics(ogre).colors.clone();
        resolve_at(&mut s, "Relic's Roar", ogre);
        let c = s.game().characteristics(ogre);
        assert_eq!(c.colors, before);
        assert!(c.is_creature() && c.types.is_artifact());
        assert_eq!(pt(&s, ogre), (4, 3));
        let mut s = five_color_setup(&["Relic's Roar", "Disturbed Slumber"]);
        let land = s.force_permanent_on_battlefield(0, "Forest");
        for name in ["Disturbed Slumber", "Relic's Roar"] {
            cast_aimed(&mut s, name, "9UG", Target::Permanent(land));
            resolve_everything(&mut s);
        }
        assert!(has(&s, land, Keyword::Reach));
        let c = s.game().characteristics(land);
        assert!(c.is_land() && c.is_creature() && c.types.is_artifact());
    }

    /// Ruling 52a16179c743: the owner of a melded permanent picks top or
    /// bottom and orders both component cards at that end (CR 713.8).
    #[test]
    fn unlucky_drop_owner_orders_melded_cards_on_top_or_bottom() {
        use crate::support::cards::meld_chittering_host;
        for (mode, top) in [(0, true), (1, false)] {
            let mut s = five_color_setup(&["Unlucky Drop", "Graf Rats", "Midnight Scavengers"]);
            let (host, cards) = meld_chittering_host(&mut s, 1);
            let spell = force_new_card_in_hand(&mut s, 0, "Unlucky Drop");
            s.set_player_mana_pool(0, "3U");
            if s.action_space().player != Some(PlayerId(0)) {
                s.pass_priority();
            }
            cast_card(&mut s, spell);
            assert!(s.choose_target(Target::Permanent(host)));
            spend_colorless(&mut s);
            resolve_top(&mut s);
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            choose_mode(&mut s, mode);
            choose_mode(&mut s, 0);
            settle(&mut s);
            let lib = library(&s, 1);
            let end = if top {
                &lib[lib.len() - 2..]
            } else {
                &lib[..2]
            };
            for card in cards {
                assert!(end.contains(&now(&s, card)));
            }
        }
    }

    /// Cast `name` from player 0's hand with exactly `pool`, aiming at `target`.
    fn cast_aimed(s: &mut Scenario, name: &str, pool: &str, target: Target) {
        let spell = force_new_card_in_hand(s, 0, name);
        cast_held(s, spell, pool, target)
    }

    fn cast_held(s: &mut Scenario, spell: ObjectId, pool: &str, target: Target) {
        s.set_player_mana_pool(0, pool);
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, spell);
        assert!(s.choose_target(target));
    }

    /// Player 0 holds priority with a Gray Ogre spell (mana value 3) on the stack.
    fn ogre_on_the_stack(s: &mut Scenario) -> ObjectId {
        let ogre = force_new_card_in_hand(s, 0, "Gray Ogre");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "2R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, ogre);
        now(s, ogre)
    }

    #[test]
    fn hurl_into_history_counters_a_creature_spell_and_discovers_its_mana_value() {
        for take in [true, false] {
            let mut s = five_color_setup(&["Hurl into History", "Gray Ogre", "Shock"]);
            let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
            let ogre = ogre_on_the_stack(&mut s);
            cast_aimed(&mut s, "Hurl into History", "3UU", Target::StackSpell(ogre));
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
            if take {
                select_card(&mut s, top[1]);
            } else {
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            }
            settle(&mut s);
            let expected = if take {
                ZoneType::Battlefield
            } else {
                ZoneType::Hand
            };
            assert_eq!(zone_of(&s, now(&s, top[1])), Some(expected));
            assert!(library(&s, 0)[..1].contains(&now(&s, top[0])));
        }
    }

    /// Ruling dbc68f2ca54b: X in the countered spell's cost counts (CR 202.3e).
    #[test]
    fn hurl_into_history_uses_announced_x_for_discover() {
        let mut s = five_color_setup(&[
            "Hurl into History",
            "Stonecoil Serpent",
            "Gray Ogre",
            "Lightning Bolt",
        ]);
        let top = pin_top(&mut s, &["Gray Ogre", "Lightning Bolt"]);
        let serpent = force_new_card_in_hand(&mut s, 0, "Stonecoil Serpent");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, serpent);
        choose_mode(&mut s, 1);
        let serpent = now(&s, serpent);
        cast_aimed(
            &mut s,
            "Hurl into History",
            "3UU",
            Target::StackSpell(serpent),
        );
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        // X = 1: the Ogre (mana value 3) is bottomed and the Bolt is the hit.
        assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Hand));
        assert!(library(&s, 0)[..1].contains(&now(&s, top[0])));
    }

    #[test]
    fn hurl_into_history_targets_only_artifact_and_creature_spells() {
        let mut s = five_color_setup(&["Hurl into History", "Shock"]);
        let shock = force_new_card_in_hand(&mut s, 0, "Shock");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, shock);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let hurl = force_new_card_in_hand(&mut s, 0, "Hurl into History");
        assert!(!castable_with_pool(&mut s, "3UU", hurl));
    }

    /// Ruling bc3fa4f7ab17: with its target gone Hurl into History does
    /// nothing, so nothing is discovered (CR 608.2b).
    #[test]
    fn hurl_into_history_fizzles_without_discovering() {
        let mut s = five_color_setup(&["Hurl into History", "Counterspell", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        let ogre = ogre_on_the_stack(&mut s);
        cast_aimed(&mut s, "Hurl into History", "3UU", Target::StackSpell(ogre));
        cast_aimed(&mut s, "Counterspell", "UU", Target::StackSpell(ogre));
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
        assert_eq!(library(&s, 0).last(), Some(&top[0]));
    }

    /// The spell stays on the stack when it can't be countered, but its mana
    /// value still feeds the discover.
    #[test]
    fn hurl_into_history_still_discovers_for_an_uncounterable_spell() {
        let mut s = five_color_setup(&["Hurl into History", "Gigantic Big Bear", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        let bear = force_new_card_in_hand(&mut s, 0, "Gigantic Big Bear");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "5GG");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, bear);
        let bear = now(&s, bear);
        cast_aimed(&mut s, "Hurl into History", "3UU", Target::StackSpell(bear));
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
        assert_eq!(count(&s, 0, "Gigantic Big Bear"), 1);
    }

    // Leave a single possible discover hit after the shuffle.
    fn keep_for_discover(s: &mut Scenario, player: usize, hit: Option<ObjectId>, mut lands: usize) {
        for object in library(s, player) {
            if Some(object) == hit {
                continue;
            }
            if lands > 0 && s.game().state[object].types.is_land() {
                lands -= 1;
            } else {
                move_card(s, object, ZoneType::Exile);
            }
        }
        s.game_mut().scenario_refresh_priority().unwrap();
    }

    /// The owner of the target, not its controller, shuffles it and discovers.
    #[test]
    fn zoyowas_justice_has_the_owner_shuffle_and_discover() {
        let mut s = five_color_setup(&["Zoyowa's Justice", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = card_of(&s, ogre);
        keep_for_discover(&mut s, 1, None, 4);
        cast_aimed(&mut s, "Zoyowa's Justice", "1R", Target::Permanent(ogre));
        resolve_top(&mut s);
        // Library: only lands and the shuffled Ogre, which is the lone hit.
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        select_card(&mut s, card);
        settle(&mut s);
        assert_eq!(count(&s, 1, "Gray Ogre"), 1);
        assert_eq!(count(&s, 0, "Gray Ogre"), 0);
    }

    #[test]
    fn zoyowas_justice_needs_mana_value_one_or_more() {
        let mut s = five_color_setup(&["Zoyowa's Justice", "Walking Ballista"]);
        s.force_permanent_on_battlefield(1, "Walking Ballista");
        let spell = force_new_card_in_hand(&mut s, 0, "Zoyowa's Justice");
        assert!(!castable_with_pool(&mut s, "1R", spell));
    }

    /// Ruling 8a5bb9c105eb: X is 0 on the battlefield (CR 202.3e), so
    /// Mockingbird (`{X}{U}`) discovers 1 and the Ogre is not a hit.
    #[test]
    fn zoyowas_justice_treats_battlefield_x_as_zero() {
        let mut s = five_color_setup(&["Zoyowa's Justice", "Mockingbird", "Gray Ogre"]);
        let ogre = pin_library_top(&mut s, 1, &["Gray Ogre"])[0];
        let bird = s.force_permanent_on_battlefield(1, "Mockingbird");
        keep_for_discover(&mut s, 1, Some(ogre), 4);
        let card = card_of(&s, bird);
        cast_aimed(&mut s, "Zoyowa's Justice", "1R", Target::Permanent(bird));
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Library));
    }

    /// Ruling bc3fa4f7ab17: nothing is shuffled or discovered without a target.
    #[test]
    fn zoyowas_justice_fizzles_without_discovering() {
        let mut s = five_color_setup(&["Zoyowa's Justice", "Doom Blade", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_aimed(&mut s, "Zoyowa's Justice", "1R", Target::Permanent(ogre));
        cast_aimed(&mut s, "Doom Blade", "1B", Target::Permanent(ogre));
        resolve_everything(&mut s);
        assert_eq!(library(&s, 0).last(), Some(&top[0]));
    }

    /// CR 111.6, 111.8, 701.57a: a token shuffled into the library is not a
    /// card, so the discover passes over it and still finds the hit, and every
    /// consumer reading the pending cast ignores it.
    #[test]
    fn zoyowas_justice_discovers_past_a_token_shuffled_into_the_library() {
        for lands in [0, 1, 2, 40] {
            let mut s = five_color_setup(&["Zoyowa's Justice", "Rite of Replication", "Gray Ogre"]);
            let hit = pin_top(&mut s, &["Gray Ogre"])[0];
            let justice = force_new_card_in_hand(&mut s, 0, "Zoyowa's Justice");
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            s.set_player_mana_pool(0, "9UUR");
            crate::support::play::cast(&mut s, "Rite of Replication");
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            assert!(s.choose_target(Target::Permanent(ogre)));
            crate::support::play::settle_answering_may(&mut s, false);
            let token = s
                .battlefield_permanents_named(0, "Gray Ogre")
                .into_iter()
                .find(|id| *id != ogre)
                .expect("token copy");
            keep_for_discover(&mut s, 0, Some(hit), lands);
            cast_held(&mut s, justice, "1R", Target::Permanent(token));
            resolve_top(&mut s);
            assert_eq!(s.action_space().player, Some(PlayerId(0)), "{lands}");
            assert!(s.game().state.permanents[token].is_none());
            let lingering: Vec<_> = library(&s, 0)
                .into_iter()
                .filter(|&object| !s.game().state[object].is_card())
                .collect();
            assert_eq!(lingering.len(), 1, "{lands}: token shuffled into library");
            s.game().capture_decision(PlayerId(0), 0).unwrap();
            for seed in 0..8 {
                for viewer in [PlayerId(0), PlayerId(1)] {
                    let mut world = s.game().clone();
                    world.determinize(viewer, seed).unwrap();
                    for owner in [PlayerId(0), PlayerId(1)] {
                        assert!(
                            world
                                .state
                                .zones
                                .zone_objects(ZoneType::Hand, owner)
                                .iter()
                                .all(|&object| world.state[object].is_card()),
                            "a token was dealt into a hand"
                        );
                    }
                    assert!(world.state.zones.contains(
                        lingering[0],
                        ZoneType::Library,
                        PlayerId(0)
                    ));
                }
            }
            let mut fork = s.snapshot().restore(Default::default()).unwrap();
            assert_eq!(
                fork.fixture_game_mut().action_space().unwrap().player,
                Some(PlayerId(0))
            );
            select_card(&mut s, hit);
            settle(&mut s);
            assert!(s.game().state.permanents[token].is_none());
            assert_eq!(count(&s, 0, "Gray Ogre"), 2);
        }
    }

    /// CR 108.3: the owner, not the controller, shuffles the stolen creature
    /// into their library and makes the discover choice.
    #[test]
    fn zoyowas_justice_on_a_stolen_permanent_makes_its_owner_discover() {
        let mut s = five_color_setup(&["Zoyowa's Justice", "Gray Ogre", "Control Magic"]);
        let stolen = s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::play::enchant_with(&mut s, "Control Magic", "2UU", stolen);
        assert_eq!(count(&s, 0, "Gray Ogre"), 1);
        cast_aimed(&mut s, "Zoyowa's Justice", "1R", Target::Permanent(stolen));
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(count(&s, 1, "Gray Ogre"), 1);
    }
}

mod instants_and_sorceries_two {
    use super::*;
    use crate::support::{
        cards::{answer_explore, blocks_against},
        game::{
            enter_battlefield, five_color_setup_counts, force_lands, move_from_library,
            planeswalker_with_loyalty,
        },
        inspect::{counters, library_card, offered_targets, permanent, pt_modifications},
        play::bolt,
    };
    use managym::agent::observation::Observation;

    fn cast_at(s: &mut Scenario, name: &str, targets: &[Target]) {
        cast(s, name);
        for target in targets {
            assert!(s.choose_target(target.clone()), "{name} offers {target:?}");
        }
        spend_colorless(s);
        resolve_everything(s);
    }

    fn gone(s: &Scenario, id: PermanentId) -> bool {
        s.game().state.permanents[id].is_none()
    }

    fn hand_has(s: &Scenario, card: ObjectId) -> bool {
        zone_of(s, card) == Some(ZoneType::Hand)
    }

    /// X counts Caves you control plus Cave cards in your graveyard, and the
    /// damage goes to every creature and planeswalker, yours and theirs.
    #[test]
    fn calamitous_cave_in_counts_caves_on_the_battlefield_and_in_the_graveyard() {
        let mut s = five_color_setup(&[
            "Calamitous Cave-In",
            "Hidden Volcano",
            "Craw Wurm",
            "Jace, the Mind Sculptor",
        ]);
        s.force_permanent_on_battlefield(0, "Hidden Volcano");
        plant_in_graveyard(&mut s, 0, "Hidden Volcano");
        s.force_permanent_on_battlefield(1, "Hidden Volcano");
        let mine = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let walker = planeswalker_with_loyalty(&mut s, "Jace, the Mind Sculptor", 5);
        cast_at(&mut s, "Calamitous Cave-In", &[]);
        assert_eq!(permanent(&s, mine).damage, 2, "their Cave is not counted");
        assert_eq!(permanent(&s, theirs).damage, 2);
        assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 3);
    }

    #[test]
    fn calamitous_cave_in_deals_nothing_without_caves() {
        let mut s = five_color_setup(&["Calamitous Cave-In", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        cast_at(&mut s, "Calamitous Cave-In", &[]);
        assert_eq!(permanent(&s, wurm).damage, 0);
    }

    /// CR 701.44a: Defossilize returns the creature, which explores twice;
    /// a nonland left on top is revealed again, so it earns two counters.
    #[test]
    fn defossilize_returns_the_creature_and_explores_twice() {
        let mut s = five_color_setup(&["Defossilize", "Gray Ogre", "Craw Wurm", "Forest"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let top = pin_top(&mut s, &["Craw Wurm"])[0];
        cast(&mut s, "Defossilize");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        spend_colorless(&mut s);
        answer_explore(&mut s, false);
        answer_explore(&mut s, false);
        settle(&mut s);
        let ogre = permanent_of(&s, ogre).expect("returned to the battlefield");
        assert_eq!(counters(&s, ogre), 2);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
    }

    /// A land revealed by each explore goes to hand and no counter is added.
    #[test]
    fn defossilize_explores_lands_into_hand() {
        let mut s = five_color_setup(&["Defossilize", "Gray Ogre", "Forest"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let top = pin_top(&mut s, &["Forest", "Forest"]);
        cast_at(&mut s, "Defossilize", &[Target::GraveyardCard(ogre)]);
        let ogre = permanent_of(&s, ogre).expect("returned to the battlefield");
        assert_eq!(counters(&s, ogre), 0);
        assert!(top.iter().all(|&card| hand_has(&s, card)));
    }

    #[test]
    fn glimpse_the_core_fetches_a_basic_forest_tapped() {
        let mut s = five_color_setup(&["Glimpse the Core", "Forest"]);
        cast(&mut s, "Glimpse the Core");
        choose_mode(&mut s, 0);
        spend_colorless(&mut s);
        let forest = library_card(&s, 0, "Forest");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, forest);
        settle(&mut s);
        let land = permanent_of(&s, forest).expect("onto the battlefield");
        assert!(tapped(&s, land));
    }

    #[test]
    fn glimpse_the_core_returns_a_cave_from_the_graveyard_tapped() {
        let mut s = five_color_setup(&["Glimpse the Core", "Hidden Volcano", "Forest"]);
        let cave = plant_in_graveyard(&mut s, 0, "Hidden Volcano");
        plant_in_graveyard(&mut s, 0, "Forest");
        cast(&mut s, "Glimpse the Core");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::GraveyardCard(cave)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        let land = permanent_of(&s, cave).expect("returned");
        assert!(tapped(&s, land));
    }

    /// Ruling 2023-11-10: the counter goes on a creature that entered this
    /// turn before the fight; if the other creature is gone, the counter is
    /// still placed and nobody fights.
    #[test]
    fn malamet_battle_glyph_counters_a_new_creature_then_fights() {
        let mut s = five_color_setup(&["Malamet Battle Glyph", "Gray Ogre"]);
        let mine = enter_battlefield(&mut s, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(
            &mut s,
            "Malamet Battle Glyph",
            &[Target::Permanent(mine), Target::Permanent(theirs)],
        );
        assert!(!gone(&s, mine), "mine is 3/3 and survives");
        assert_eq!(counters(&s, mine), 1);
        assert!(gone(&s, theirs), "3 damage kills the 2/2");
        assert_eq!(permanent(&s, mine).damage, 2, "their power 2 hits my 3/3");
    }

    /// A creature that did not enter this turn gets no counter.
    #[test]
    fn malamet_battle_glyph_gives_no_counter_to_an_older_creature() {
        let mut s = five_color_setup(&["Malamet Battle Glyph", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(
            &mut s,
            "Malamet Battle Glyph",
            &[Target::Permanent(mine), Target::Permanent(theirs)],
        );
        assert!(gone(&s, mine) && gone(&s, theirs), "2/2s trade");
    }

    #[test]
    fn malamet_battle_glyph_still_counters_when_the_other_target_is_gone() {
        let mut s = five_color_setup(&["Malamet Battle Glyph", "Gray Ogre", "Lightning Bolt"]);
        let mine = enter_battlefield(&mut s, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Malamet Battle Glyph");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        spend_colorless(&mut s);
        bolt(&mut s, theirs);
        assert!(gone(&s, theirs));
        resolve_everything(&mut s);
        assert_eq!(counters(&s, mine), 1);
        assert_eq!(permanent(&s, mine).damage, 0, "no fight happened");
    }

    #[test]
    fn over_the_edge_destroys_an_artifact_or_enchantment() {
        let mut s = five_color_setup(&["Over the Edge", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        cast(&mut s, "Over the Edge");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ring)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(gone(&s, ring));
    }

    /// Ruling 2023-11-10: a nonland card left on top is revealed again by the
    /// second explore, so the creature gets two counters.
    #[test]
    fn over_the_edge_explores_twice_and_keeps_the_nonland_on_top() {
        let mut s = five_color_setup(&["Over the Edge", "Gray Ogre", "Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Craw Wurm"])[0];
        cast(&mut s, "Over the Edge");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        answer_explore(&mut s, false);
        answer_explore(&mut s, false);
        settle(&mut s);
        assert_eq!(counters(&s, ogre), 2);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
    }

    /// Creatures, Vehicles and nonbasic lands are legal; basic lands are not.
    #[test]
    fn ray_of_ruin_exiles_a_nonbasic_land_and_scries() {
        let mut s = five_color_setup(&["Ray of Ruin", "Hidden Volcano", "Forest"]);
        let cave = s.force_permanent_on_battlefield(1, "Hidden Volcano");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        cast(&mut s, "Ray of Ruin");
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(cave)));
        assert!(!offered.contains(&Target::Permanent(forest)));
        let object = card_of(&s, cave);
        assert!(s.choose_target(Target::Permanent(cave)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    }

    #[test]
    fn ray_of_ruin_exiles_a_creature() {
        let mut s = five_color_setup(&["Ray of Ruin", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, ogre);
        cast_at(&mut s, "Ray of Ruin", &[Target::Permanent(ogre)]);
        settle(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
    }

    /// Damage equals the lands you control as it resolves.
    #[test]
    fn rumbling_rockslide_deals_damage_equal_to_your_lands() {
        for (lands, dies) in [(3, false), (4, true)] {
            let mut s = five_color_setup(&["Rumbling Rockslide", "Craw Wurm"]);
            force_lands(&mut s, 0, "Forest", lands);
            let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
            cast_at(&mut s, "Rumbling Rockslide", &[Target::Permanent(wurm)]);
            if dies {
                assert!(gone(&s, wurm));
            } else {
                assert_eq!(permanent(&s, wurm).damage, lands as i32);
            }
        }
    }

    #[test]
    fn tectonic_hazard_hits_each_opponent_and_their_creatures_only() {
        let mut s = five_color_setup(&["Tectonic Hazard", "Craw Wurm"]);
        let mine = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
        cast_at(&mut s, "Tectonic Hazard", &[]);
        assert_eq!(permanent(&s, theirs).damage, 1);
        assert_eq!(permanent(&s, mine).damage, 0);
        s.assert_life(1, 19);
        s.assert_life(0, 20);
    }

    /// X counts only permanent cards, and is fixed as the spell resolves
    /// (ruling 2023-11-10): later graveyard changes do not move it.
    #[test]
    fn terror_tide_counts_permanent_cards_and_locks_x_at_resolution() {
        let mut s = five_color_setup(&[
            "Terror Tide",
            "Craw Wurm",
            "Gray Ogre",
            "Forest",
            "Lightning Bolt",
        ]);
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Forest");
        plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        cast_at(&mut s, "Terror Tide", &[]);
        assert_eq!(pt_modifications(&s, wurm), (-2, -2));
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        assert_eq!(pt_modifications(&s, wurm), (-2, -2));
    }

    #[test]
    fn terror_tide_kills_creatures_with_toughness_at_most_x() {
        let mut s = five_color_setup(&["Terror Tide", "Gray Ogre", "Forest"]);
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Forest");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast_at(&mut s, "Terror Tide", &[]);
        assert!(gone(&s, ogre));
    }

    /// 2 or the greatest Dinosaur power, whichever is greater.
    #[test]
    fn triumphant_chomp_deals_two_without_a_dinosaur() {
        let mut s = five_color_setup(&["Triumphant Chomp", "Craw Wurm", "Trumpeting Carnosaur"]);
        let dino = s.force_permanent_on_battlefield(0, "Trumpeting Carnosaur");
        let card = card_of(&s, dino);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        cast(&mut s, "Triumphant Chomp");
        assert!(s.choose_target(Target::Permanent(wurm)));
        spend_colorless(&mut s);
        move_card(&mut s, card, ZoneType::Exile);
        resolve_everything(&mut s);
        assert_eq!(permanent(&s, wurm).damage, 2);
    }

    #[test]
    fn triumphant_chomp_uses_the_greatest_dinosaur_power() {
        let mut s = five_color_setup(&["Triumphant Chomp", "Craw Wurm", "Trumpeting Carnosaur"]);
        s.force_permanent_on_battlefield(0, "Trumpeting Carnosaur");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        cast_at(&mut s, "Triumphant Chomp", &[Target::Permanent(wurm)]);
        assert!(gone(&s, wurm), "7 damage");
    }

    /// Rulings 2023-11-10: the shrink hits only creatures present on
    /// resolution, but the exile applies to any opponent creature that
    /// would die this turn, including ones that arrive later.
    #[test]
    fn malicious_eclipse_exiles_opponent_creatures_that_die_this_turn() {
        let mut s = five_color_setup(&[
            "Malicious Eclipse",
            "Gray Ogre",
            "Craw Wurm",
            "Lightning Bolt",
        ]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let my_card = card_of(&s, mine);
        let their_card = card_of(&s, theirs);
        let wurm_card = card_of(&s, wurm);
        cast_at(&mut s, "Malicious Eclipse", &[]);
        assert_eq!(zone_of(&s, my_card), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, their_card), Some(ZoneType::Exile));
        assert!(!gone(&s, wurm), "a 6/4 shrinks to 4/2 and survives");
        let late = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let late_card = card_of(&s, late);
        bolt(&mut s, late);
        assert_eq!(zone_of(&s, late_card), Some(ZoneType::Exile));
        bolt(&mut s, wurm);
        assert!(gone(&s, wurm));
        assert_eq!(zone_of(&s, wurm_card), Some(ZoneType::Exile));
    }

    /// Ruling 2023-11-10: a creature that enters after resolution is not
    /// shrunk, and a creature this player steals afterwards is no longer an
    /// opponent's, so it dies to the graveyard.
    #[test]
    fn malicious_eclipse_skips_late_arrivals_and_stolen_creatures() {
        let mut s = five_color_setup(&[
            "Malicious Eclipse",
            "Gray Ogre",
            "Craw Wurm",
            "Act of Treason",
            "Lightning Bolt",
        ]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let wurm_card = card_of(&s, wurm);
        cast_at(&mut s, "Malicious Eclipse", &[]);
        let late = s.force_permanent_on_battlefield(1, "Gray Ogre");
        assert!(!gone(&s, late), "a late 2/2 is not shrunk to 0/0");
        assert_eq!(s.game().characteristics(late).power, 2);
        s.set_player_mana_pool(0, "2R");
        cast_at(&mut s, "Act of Treason", &[Target::Permanent(wurm)]);
        bolt(&mut s, wurm);
        assert!(gone(&s, wurm));
        assert_eq!(zone_of(&s, wurm_card), Some(ZoneType::Graveyard));
    }

    /// Both viewers read the live replacement as rules text, never as an
    /// enum name, and it clears with the turn.
    #[test]
    fn malicious_eclipse_replacement_reads_as_rules_text_for_both_viewers() {
        let mut s = five_color_setup(&["Malicious Eclipse", "Gray Ogre"]);
        cast_at(&mut s, "Malicious Eclipse", &[]);
        for active in [true, false] {
            if !active {
                s.advance_to_active_step(1, StepKind::Main);
            }
            for viewer in 0..2 {
                let view = Observation::for_player(s.game(), PlayerId(viewer));
                let caster = if viewer == 0 {
                    &view.agent
                } else {
                    &view.opponent
                };
                let eclipse = caster
                    .effects
                    .iter()
                    .chain(view.shared_effects.iter().flatten().map(|e| &e.effect))
                    .find(|e| e.modification == "GraveyardInstead");
                assert_eq!(eclipse.is_some(), active, "viewer {viewer}");
                if let Some(effect) = eclipse {
                    let text = effect.description.as_deref().unwrap();
                    assert!(text.contains("an opponent controls"), "{text}");
                    assert!(text.contains("exile it instead"), "{text}");
                    assert!(!text.contains("ExileIfWouldDie"), "{text}");
                }
            }
        }
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, theirs);
        move_card(&mut s, object, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    }

    /// Ruling 2023-11-10: the target counts itself toward X; lands in the
    /// graveyard count toward X but are not legal targets.
    #[test]
    fn squirming_emergence_counts_itself_and_skips_lands() {
        let mut s = five_color_setup(&["Squirming Emergence", "Gray Ogre", "Craw Wurm", "Forest"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        cast(&mut s, "Squirming Emergence");
        let offered = offered_targets(&s);
        assert!(
            offered.contains(&Target::GraveyardCard(ogre)),
            "MV 3 <= 3 cards"
        );
        assert!(!offered.contains(&Target::GraveyardCard(forest)));
        assert!(
            !offered.contains(&Target::GraveyardCard(wurm)),
            "MV 6 > 3 cards"
        );
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(permanent_of(&s, ogre).is_some());
    }

    /// Ruling 2023-11-10: exiling graveyard cards in response lowers X, and
    /// the spell fizzles if the target's mana value now exceeds it.
    #[test]
    fn squirming_emergence_fizzles_when_x_drops_below_the_targets_value() {
        let mut s = five_color_setup(&["Squirming Emergence", "Gray Ogre", "Forest"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        plant_in_graveyard(&mut s, 0, "Forest");
        cast(&mut s, "Squirming Emergence");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        spend_colorless(&mut s);
        move_card(&mut s, forest, ZoneType::Exile);
        resolve_everything(&mut s);
        assert!(
            permanent_of(&s, ogre).is_none(),
            "X is 2 but the Ogre is MV 3"
        );
    }

    /// Dryad Arbor counts toward X but is itself a land.
    #[test]
    fn squirming_emergence_never_targets_a_multi_type_land_card() {
        let mut s = five_color_setup(&["Squirming Emergence", "Dryad Arbor", "Bear Cub"]);
        let arbor = plant_in_graveyard(&mut s, 0, "Dryad Arbor");
        let cub = plant_in_graveyard(&mut s, 0, "Bear Cub");
        cast(&mut s, "Squirming Emergence");
        let offered = offered_targets(&s);
        assert!(!offered.contains(&Target::GraveyardCard(arbor)));
        assert!(
            offered.contains(&Target::GraveyardCard(cub)),
            "Arbor raises X to 2"
        );
    }

    /// Only one mode without descending; both after a permanent card hit
    /// the graveyard this turn.
    #[test]
    fn molten_collapse_offers_both_modes_only_after_descending() {
        for descend in [false, true] {
            let mut s = five_color_setup(&["Molten Collapse", "Gray Ogre", "Sol Ring"]);
            if descend {
                move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
            }
            s.force_permanent_on_battlefield(1, "Gray Ogre");
            s.force_permanent_on_battlefield(1, "Sol Ring");
            cast(&mut s, "Molten Collapse");
            choose_mode(&mut s, 0);
            assert_eq!(
                offered_modes(&s).contains(&1),
                descend,
                "descended: {descend}"
            );
        }
    }

    #[test]
    fn molten_collapse_destroys_a_creature_and_a_cheap_noncreature() {
        let mut s = five_color_setup(&["Molten Collapse", "Gray Ogre", "Sol Ring"]);
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        cast(&mut s, "Molten Collapse");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(ring)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert!(gone(&s, ogre) && gone(&s, ring));
    }

    #[test]
    fn molten_collapse_second_mode_rejects_creatures_and_lands() {
        let mut s = five_color_setup(&["Molten Collapse", "Gray Ogre", "Forest", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        cast(&mut s, "Molten Collapse");
        choose_mode(&mut s, 1);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Permanent(ring)));
        assert!(!offered.contains(&Target::Permanent(ogre)));
        assert!(!offered.contains(&Target::Permanent(forest)));
    }

    /// Descend 8 is read as the spell is cast.
    #[test]
    fn wail_of_the_forgotten_offers_more_modes_with_eight_permanent_cards() {
        for (cards, extra) in [(7, false), (8, true)] {
            let mut s = five_color_setup_counts(&[("Wail of the Forgotten", 1), ("Gray Ogre", 8)]);
            for _ in 0..cards {
                plant_in_graveyard(&mut s, 0, "Gray Ogre");
            }
            cast(&mut s, "Wail of the Forgotten");
            choose_mode(&mut s, 1);
            assert_eq!(
                offered_modes(&s).contains(&2),
                extra,
                "{cards} permanent cards"
            );
        }
    }

    /// Mode 3 looks at the top three, keeps the picked card and sends the
    /// other two to the graveyard.
    #[test]
    fn wail_of_the_forgotten_looks_at_three_and_graveyards_the_rest() {
        let mut s = five_color_setup_counts(&[
            ("Wail of the Forgotten", 1),
            ("Gray Ogre", 9),
            ("Bear Cub", 1),
            ("Craw Wurm", 1),
        ]);
        for _ in 0..8 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        let top = pin_top(&mut s, &["Bear Cub", "Craw Wurm", "Gray Ogre"]);
        cast(&mut s, "Wail of the Forgotten");
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Graveyard));
        let view = Observation::for_player(s.game(), PlayerId(1));
        assert!(
            view.opponent_cards.iter().all(|c| c.zone != ZoneType::Hand),
            "the opponent never sees the card kept in hand"
        );
        let graveyard_count = view
            .opponent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Graveyard)
            .count();
        assert!(graveyard_count >= 10, "8 planted + 2 milled");
    }

    /// Ruling d3abc91de618 (CR 608.2b): when the only target is illegal the
    /// whole spell fizzles, so the untargeted look-at-three mode never runs.
    #[test]
    fn wail_of_the_forgotten_fizzles_when_every_target_is_illegal() {
        let mut s = five_color_setup_counts(&[("Wail of the Forgotten", 1), ("Gray Ogre", 10)]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, ogre);
        for _ in 0..8 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Wail of the Forgotten");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        move_card(&mut s, object, ZoneType::Exile);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }

    #[test]
    fn wail_of_the_forgotten_makes_the_opponent_discard() {
        let mut s = five_color_setup(&["Wail of the Forgotten", "Gray Ogre"]);
        force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let before = s.zone_size(1, ZoneType::Hand);
        cast(&mut s, "Wail of the Forgotten");
        choose_mode(&mut s, 1);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, before - 1);
    }

    #[test]
    fn wail_of_the_forgotten_bounces_a_nonland_permanent() {
        let mut s = five_color_setup(&["Wail of the Forgotten", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let object = card_of(&s, ogre);
        cast(&mut s, "Wail of the Forgotten");
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Hand));
    }

    fn cast_confluence(s: &mut Scenario, modes: [usize; 3]) {
        cast(s, "Cosmium Confluence");
        for mode in modes {
            choose_mode(s, mode);
        }
    }

    /// Repeating the animation stacks counters and preserves the land type
    /// and Cave subtype (CR 205.1b, CR 613.1d).
    #[test]
    fn cosmium_confluence_animates_a_cave_into_a_land_creature() {
        let mut s = five_color_setup(&["Cosmium Confluence", "Hidden Volcano"]);
        let cave = s.force_permanent_on_battlefield(0, "Hidden Volcano");
        cast_confluence(&mut s, [1; 3]);
        spend_colorless(&mut s);
        for _ in 0..3 {
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let object = card_of(&s, cave);
            select_card(&mut s, object);
        }
        settle(&mut s);
        let view = s.game().characteristics(cave);
        assert!(view.types.types.contains(&CardType::Land));
        assert!(view.types.types.contains(&CardType::Creature));
        assert!(view.subtypes.iter().any(|t| t == "Cave"));
        assert!(view.subtypes.iter().any(|t| t == "Elemental"));
        assert_eq!(counters(&s, cave), 9);
        assert!(view.keywords.has(Keyword::Haste));
        assert_eq!(view.pt(), (9, 9), "0/0 base plus nine counters");
    }

    /// With no Cave to animate, mode 2 does nothing and the spell finishes.
    #[test]
    fn cosmium_confluence_animation_with_no_cave_does_nothing() {
        let mut s = five_color_setup(&["Cosmium Confluence", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast_confluence(&mut s, [1; 3]);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(counters(&s, ogre), 0);
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }

    /// Ruling 2023-11-10: the animate mode picks its Cave on resolution, so
    /// it may pick the Cave the search mode just put onto the battlefield.
    #[test]
    fn cosmium_confluence_animates_the_cave_its_search_just_fetched() {
        let mut s = five_color_setup(&["Cosmium Confluence", "Hidden Volcano"]);
        pin_top(&mut s, &["Hidden Volcano"]);
        cast_confluence(&mut s, [0, 1, 1]);
        spend_colorless(&mut s);
        for _ in 0..3 {
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        let fetched = s.battlefield_permanents_named(0, "Hidden Volcano");
        assert_eq!(fetched.len(), 1);
        assert_eq!(counters(&s, fetched[0]), 6);
    }

    /// Each instance of the destroy mode can target a different enchantment.
    #[test]
    fn cosmium_confluence_destroys_a_target_enchantment() {
        let mut s = five_color_setup(&["Cosmium Confluence", "Anointed Procession"]);
        let enchantments =
            [(); 3].map(|_| s.force_permanent_on_battlefield(1, "Anointed Procession"));
        let objects = enchantments.map(|e| card_of(&s, e));
        cast_confluence(&mut s, [2; 3]);
        for ench in enchantments {
            assert!(s.choose_target(Target::Permanent(ench)));
        }
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        for object in objects {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
        }
    }

    /// CR 608.2b: losing both targets also skips the untargeted animation.
    #[test]
    fn cosmium_confluence_destroy_fizzles_when_the_enchantment_is_gone() {
        let mut s = five_color_setup(&[
            "Cosmium Confluence",
            "Anointed Procession",
            "Hidden Volcano",
        ]);
        let cave = s.force_permanent_on_battlefield(0, "Hidden Volcano");
        let ench = s.force_permanent_on_battlefield(1, "Anointed Procession");
        let object = card_of(&s, ench);
        cast_confluence(&mut s, [1, 2, 2]);
        for _ in 0..2 {
            assert!(s.choose_target(Target::Permanent(ench)));
        }
        spend_colorless(&mut s);
        move_card(&mut s, object, ZoneType::Exile);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
        assert_eq!(counters(&s, cave), 0);
    }

    fn treasures(s: &Scenario) -> Vec<PermanentId> {
        s.battlefield_permanents_named(0, "Treasure Token")
    }

    fn decline_discovered_spell(s: &mut Scenario) {
        pass_until(s, ActionSpaceKind::LookAndSelect);
        choose(s, |a| matches!(a, Action::Decline { .. }));
        settle(s);
    }

    /// CR 701.57a, CR 608.2h: the Treasures count the discovered card's mana
    /// value, read after the card has left exile for the stack.
    #[test]
    fn hit_the_mother_lode_makes_the_difference_in_tapped_treasures_after_casting() {
        for cast_it in [false, true] {
            let mut s = five_color_setup(&["Hit the Mother Lode", "Gray Ogre", "Forest"]);
            let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
            cast(&mut s, "Hit the Mother Lode");
            spend_colorless(&mut s);
            let expected = if cast_it {
                pass_until(&mut s, ActionSpaceKind::LookAndSelect);
                select_card(&mut s, top[1]);
                settle(&mut s);
                ZoneType::Battlefield
            } else {
                decline_discovered_spell(&mut s);
                ZoneType::Hand
            };
            assert_eq!(zone_of(&s, top[1]), Some(expected));
            let made = treasures(&s);
            assert_eq!(made.len(), 7, "10 - mana value 3");
            assert!(made.iter().all(|&t| tapped(&s, t)));
        }
    }

    /// CR 701.57a: a mana value 10 card leaves a difference of 0, so no
    /// Treasures; the discovered card still goes to hand.
    #[test]
    fn hit_the_mother_lode_discovering_mana_value_ten_makes_no_treasures() {
        let mut s = five_color_setup(&["Hit the Mother Lode", "Ulamog, the Ceaseless Hunger"]);
        let top = pin_top(&mut s, &["Ulamog, the Ceaseless Hunger"]);
        cast(&mut s, "Hit the Mother Lode");
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
        assert!(treasures(&s).is_empty());
    }

    /// CR 701.57c: no discovered card means no difference to pay out.
    #[test]
    fn hit_the_mother_lode_with_nothing_to_discover_makes_no_treasures() {
        // The rest of the deck consists entirely of basic lands.
        let mut s = five_color_setup_counts(&[("Hit the Mother Lode", 1)]);
        cast_at(&mut s, "Hit the Mother Lode", &[]);
        assert!(treasures(&s).is_empty());
    }

    /// Ruling 2023-11-10: no Treasure exists while the discover is still
    /// being answered.
    #[test]
    fn hit_the_mother_lode_makes_no_treasures_until_the_discover_finishes() {
        let mut s = five_color_setup(&["Hit the Mother Lode", "Gray Ogre"]);
        pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Hit the Mother Lode");
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert!(treasures(&s).is_empty());
    }

    /// CR 701.57a: an instant-or-sorcery discover is still "you discover", so
    /// Curator of Sun's Creation repeats it (Hit the Mother Lode reads the card
    /// from the first discover only).
    #[test]
    fn curator_repeats_a_discover_from_a_spell() {
        use crate::support::game::enter_battlefield;
        let mut s = five_color_setup(&[
            "Hit the Mother Lode",
            "Curator of Sun's Creation",
            "Gray Ogre",
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
        cast(&mut s, "Hit the Mother Lode");
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        // Both pinned cards reached the hand: the spell's discover, then Curator's.
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
        assert_eq!(treasures(&s).len(), 7, "10 - mana value 3, once");
    }

    /// Ruling 2023-11-10: "up to three target creatures" with none chosen
    /// still discovers.
    #[test]
    fn daring_discovery_with_no_targets_still_discovers() {
        let mut s = five_color_setup(&["Daring Discovery", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Daring Discovery");
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    }

    /// Targeted creatures can't block, and the discover still happens.
    #[test]
    fn daring_discovery_stops_targets_blocking_then_discovers() {
        let mut s = five_color_setup(&["Daring Discovery", "Gray Ogre", "Bear Cub", "Craw Wurm"]);
        let attacker = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Daring Discovery");
        assert!(s.choose_target(Target::Permanent(ogre)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
        assert_eq!(blocks_against(&mut s, attacker), [(cub, vec![attacker])]);
    }

    /// CR 608.2b: with its only target gone, Daring Discovery fizzles and
    /// does not discover.
    #[test]
    fn daring_discovery_fizzles_without_discovering_when_every_target_is_illegal() {
        let mut s = five_color_setup(&["Daring Discovery", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Daring Discovery");
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        move_card(&mut s, ogre_card, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }

    /// Ruling 2023-11-10: Daring Discovery with one of two targets gone
    /// still discovers; the remaining target still can't block.
    #[test]
    fn daring_discovery_with_one_target_gone_still_discovers() {
        let mut s = five_color_setup(&["Daring Discovery", "Gray Ogre", "Bear Cub", "Craw Wurm"]);
        let attacker = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        let cub_card = card_of(&s, cub);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Daring Discovery");
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(cub)));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        spend_colorless(&mut s);
        move_card(&mut s, cub_card, ZoneType::Graveyard);
        decline_discovered_spell(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
        assert!(blocks_against(&mut s, attacker).is_empty());
    }

    /// Returns the chosen permanent card, then discovers.
    #[test]
    fn walk_with_the_ancestors_returns_a_permanent_card_then_discovers() {
        let mut s = five_color_setup(&["Walk with the Ancestors", "Gray Ogre", "Bear Cub"]);
        let dead = plant_in_graveyard(&mut s, 0, "Bear Cub");
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Walk with the Ancestors");
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        assert!(hand_has(&s, dead));
        assert!(hand_has(&s, top[0]));
    }

    /// Ruling 2023-11-10: with no target chosen, Walk with the Ancestors
    /// still discovers.
    #[test]
    fn walk_with_the_ancestors_with_no_target_still_discovers() {
        let mut s = five_color_setup(&["Walk with the Ancestors", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Walk with the Ancestors");
        spend_colorless(&mut s);
        decline_discovered_spell(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
    }

    /// CR 608.2b: its one target gone, Walk with the Ancestors fizzles.
    #[test]
    fn walk_with_the_ancestors_fizzles_when_its_target_is_exiled() {
        let mut s = five_color_setup(&["Walk with the Ancestors", "Gray Ogre", "Bear Cub"]);
        let dead = plant_in_graveyard(&mut s, 0, "Bear Cub");
        let top = pin_top(&mut s, &["Gray Ogre"]);
        cast(&mut s, "Walk with the Ancestors");
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        spend_colorless(&mut s);
        move_card(&mut s, dead, ZoneType::Exile);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }
}

/// LCI creatures part 4 (slice 1): single-card behavior.
mod creatures_part_four_a {
    use super::*;
    use crate::support::play::{cast_card, offers_attack, settle_targeting_opponent};

    fn graveyard(s: &Scenario) -> usize {
        s.zone_size(0, ZoneType::Graveyard)
    }

    /// Attacking mills one card from the top of your library.
    #[test]
    fn screaming_phantom_mills_a_card_when_it_attacks() {
        let mut s = five_color_setup(&["Screaming Phantom"]);
        let phantom = s.force_permanent_on_battlefield(0, "Screaming Phantom");
        clear_summoning_sickness(&mut s, phantom);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let before = graveyard(&s);
        attack_with(&mut s, phantom);
        resolve_everything(&mut s);
        assert_eq!(graveyard(&s), before + 1);
    }

    /// Soaring Sandwing gains 3 life when it enters.
    #[test]
    fn soaring_sandwing_gains_three_life() {
        let mut s = five_color_setup(&["Soaring Sandwing"]);
        let life = s.life(0);
        enter_and_settle(&mut s, "Soaring Sandwing");
        assert_eq!(s.life(0), life + 3);
    }

    /// Scytheclaw Raptor punishes only a spell cast on someone else's turn;
    /// casting on your own turn is free.
    #[test]
    fn scytheclaw_raptor_ignores_a_spell_cast_on_its_controllers_turn() {
        let mut s = five_color_setup(&["Scytheclaw Raptor", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Scytheclaw Raptor");
        let life = s.life(0);
        cast(&mut s, "Gray Ogre");
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(s.life(0), life);
    }

    /// An opponent's instant cast on the Raptor controller's turn costs that
    /// opponent 4 life.
    #[test]
    fn scytheclaw_raptor_hits_an_opponent_casting_on_its_controllers_turn() {
        let mut s = five_color_unfunded_setup(&["Scytheclaw Raptor", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Scytheclaw Raptor");
        s.advance_to_active_step(0, StepKind::Main);
        s.pass_priority();
        s.set_player_mana_pool(1, "R");
        let life = s.life(1);
        let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        crate::support::play::cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(s.life(1), life - 4);
    }

    /// The controller casting on an opponent's turn takes 4 too.
    #[test]
    fn scytheclaw_raptor_hits_its_controller_casting_on_an_opponents_turn() {
        let mut s = five_color_unfunded_setup(&["Scytheclaw Raptor", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Scytheclaw Raptor");
        s.advance_to_active_step(1, StepKind::Main);
        s.pass_priority();
        s.set_player_mana_pool(0, "R");
        let life = s.life(0);
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        crate::support::play::cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(s.life(0), life - 4);
    }

    /// Sorcery-speed explore: a land goes to hand with no counter.
    #[test]
    fn seeker_of_sunlight_explores_a_land_into_hand_at_sorcery_speed() {
        let mut s = five_color_setup(&["Seeker of Sunlight", "Forest"]);
        let seeker = s.force_permanent_on_battlefield(0, "Seeker of Sunlight");
        let top = pin_top(&mut s, &["Forest"])[0];
        s.set_player_mana_pool(0, "2G");
        activate(&mut s, seeker, 0);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
        assert_eq!(counters_of(&s, seeker, CounterKind::PlusOnePlusOne), 0);
    }

    /// CR 701.44a: an empty library still earns the +1/+1 counter.
    #[test]
    fn seeker_of_sunlight_with_an_empty_library_gets_a_counter() {
        let mut s = five_color_setup(&["Seeker of Sunlight"]);
        let seeker = s.force_permanent_on_battlefield(0, "Seeker of Sunlight");
        crate::support::game::shorten_library(&mut s, 0, 0);
        s.set_player_mana_pool(0, "2G");
        activate(&mut s, seeker, 0);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, seeker, CounterKind::PlusOnePlusOne), 1);
    }

    /// Sacrificing a land pays for a card.
    #[test]
    fn seismic_monstrosaur_sacrifices_a_land_to_draw() {
        let mut s = five_color_unfunded_setup(&["Seismic Monstrosaur", "Forest"]);
        let beast = s.force_permanent_on_battlefield(0, "Seismic Monstrosaur");
        s.force_permanent_on_battlefield(0, "Forest");
        let lands = s.battlefield_permanents_named(0, "Forest").len();
        let hand = s.zone_size(0, ZoneType::Hand);
        s.set_player_mana_pool(0, "2R");
        activate(&mut s, beast, 0);
        crate::support::play::select_cost_cards(&mut s);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
        assert!(s.battlefield_permanents_named(0, "Forest").len() < lands);
    }

    /// Mountaincycling fetches a Mountain (and not a Forest).
    #[test]
    fn seismic_monstrosaur_mountaincycles_for_a_mountain() {
        let mut s = five_color_setup(&["Seismic Monstrosaur"]);
        let card = force_new_card_in_hand(&mut s, 0, "Seismic Monstrosaur");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "2");
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
        );
        pay_rest(&mut s);
        let names = crate::support::play::search_select(&mut s, |n| n == "Mountain");
        settle(&mut s);
        assert!(names.iter().any(|n| n == "Mountain"));
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// Without an artifact entering this turn the Sentry stays a defender.
    #[test]
    fn shipwreck_sentry_attacks_only_after_an_artifact_entered() {
        let mut s = five_color_setup(&["Shipwreck Sentry", "Dowsing Device"]);
        let sentry = s.force_permanent_on_battlefield(0, "Shipwreck Sentry");
        clear_summoning_sickness(&mut s, sentry);
        s.advance_to_active_step(0, StepKind::Main);
        enter_and_settle(&mut s, "Dowsing Device");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(offers_attack(&mut s, sentry));
    }

    /// Ruling 118dfe5a50bf: the artifact need only have entered this turn;
    /// removing it before combat does not restore the defender restriction.
    #[test]
    fn shipwreck_sentry_still_attacks_after_the_entered_artifact_leaves() {
        use crate::support::{
            game::move_card,
            inspect::{card_of, permanent_named},
        };
        let mut s = five_color_setup(&["Shipwreck Sentry", "Dowsing Device"]);
        let sentry = s.force_permanent_on_battlefield(0, "Shipwreck Sentry");
        clear_summoning_sickness(&mut s, sentry);
        s.advance_to_active_step(0, StepKind::Main);
        enter_and_settle(&mut s, "Dowsing Device");
        let device = card_of(&s, permanent_named(&s, "Dowsing Device"));
        move_card(&mut s, device, ZoneType::Graveyard);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(offers_attack(&mut s, sentry));
    }

    #[test]
    fn shipwreck_sentry_cannot_attack_without_an_artifact() {
        let mut s = five_color_setup(&["Shipwreck Sentry"]);
        let sentry = s.force_permanent_on_battlefield(0, "Shipwreck Sentry");
        clear_summoning_sickness(&mut s, sentry);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert!(!offers_attack(&mut s, sentry));
    }

    /// With no Caves, X is 0 and nothing is looked at.
    #[test]
    fn sinuous_benthisaur_with_no_caves_takes_nothing() {
        let mut s = five_color_setup(&["Sinuous Benthisaur"]);
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_and_settle(&mut s, "Sinuous Benthisaur");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// One Cave: look at one card and put it into hand.
    #[test]
    fn sinuous_benthisaur_with_one_cave_takes_that_card() {
        let mut s = five_color_setup(&["Sinuous Benthisaur", "Hidden Volcano", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Hidden Volcano");
        let top = pin_top(&mut s, &["Gray Ogre"])[0];
        enter_and_settle(&mut s, "Sinuous Benthisaur");
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
    }

    /// Two Caves (one on the battlefield, one in the graveyard) look at two
    /// cards, and both go to hand.
    #[test]
    fn sinuous_benthisaur_counts_a_cave_card_in_the_graveyard() {
        let mut s = five_color_setup(&["Sinuous Benthisaur", "Hidden Volcano", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Hidden Volcano");
        plant_in_graveyard(&mut s, 0, "Hidden Volcano");
        let top = pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
        enter_and_settle(&mut s, "Sinuous Benthisaur");
        settle(&mut s);
        assert!(top.iter().all(|c| zone_of(&s, *c) == Some(ZoneType::Hand)));
    }

    /// The opponent chooses which card to exile from their hand.
    #[test]
    fn skullcap_snail_makes_the_opponent_exile_a_card_from_hand() {
        let mut s = five_color_setup(&["Skullcap Snail", "Gray Ogre"]);
        let theirs = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        enter_until_target(&mut s, "Skullcap Snail");
        target_opponent_then_settle(&mut s);
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
    }

    fn target_opponent_then_settle(s: &mut Scenario) {
        crate::support::play::target_opponent(s);
        settle(s);
        resolve_everything(s);
    }

    /// Returns the creature with a finality counter; the Viper is sacrificed.
    #[test]
    fn soulcoil_viper_reanimates_with_a_finality_counter() {
        let mut s = five_color_setup(&["Soulcoil Viper", "Gray Ogre"]);
        let viper = s.force_permanent_on_battlefield(0, "Soulcoil Viper");
        clear_summoning_sickness(&mut s, viper);
        let dead = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "B");
        activate(&mut s, viper, 0);
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        pay_rest(&mut s);
        settle(&mut s);
        let back = permanent_of(&s, now(&s, dead)).expect("returned");
        assert_eq!(counters_of(&s, back, CounterKind::Finality), 1);
        assert!(s
            .battlefield_permanents_named(0, "Soulcoil Viper")
            .is_empty());
    }

    /// An artifact or Pirate card among the top four may be taken.
    #[test]
    fn staunch_crewmate_takes_an_artifact_from_the_top_four() {
        let mut s = five_color_setup(&["Staunch Crewmate", "Dowsing Device", "Gray Ogre"]);
        let top = pin_top(&mut s, &["Gray Ogre", "Dowsing Device"]);
        enter_until_select(&mut s);
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }

    fn enter_until_select(s: &mut Scenario) {
        let card = force_new_card_in_hand(s, 0, "Staunch Crewmate");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.set_player_mana_pool(0, "1U");
        cast_card(s, card);
        pay_rest(s);
        pass_until(s, ActionSpaceKind::LookAndSelect);
    }

    /// Descend 4 on attack: draw and lose 1 only with four permanent cards.
    #[test]
    fn stinging_cave_crawler_draws_only_with_four_permanent_cards() {
        for (cards, draws) in [(3, false), (4, true)] {
            let mut s = five_color_setup(&["Stinging Cave Crawler", "Gray Ogre"]);
            let crawler = s.force_permanent_on_battlefield(0, "Stinging Cave Crawler");
            clear_summoning_sickness(&mut s, crawler);
            for _ in 0..cards {
                plant_in_graveyard(&mut s, 0, "Gray Ogre");
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            let (hand, life) = (s.zone_size(0, ZoneType::Hand), s.life(0));
            attack_with(&mut s, crawler);
            resolve_everything(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), hand + usize::from(draws));
            assert_eq!(s.life(0), life - i32::from(draws));
        }
    }

    /// Tapping summoning-sick artifacts/creatures (even itself) pings each
    /// opponent; only at sorcery speed.
    #[test]
    fn sunshot_militia_taps_two_to_ping_each_opponent() {
        let mut s = five_color_setup(&["Sunshot Militia", "Gray Ogre"]);
        let militia = s.force_permanent_on_battlefield(0, "Sunshot Militia");
        assert!(!offers_ability(&mut s, militia, 0));
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let life = s.life(1);
        activate(&mut s, militia, 0);
        pay_rest(&mut s);
        settle(&mut s);
        assert!(tapped(&s, militia) && tapped(&s, ogre));
        assert_eq!(s.life(1), life - 1);
    }

    /// The land becomes a 0/0 Fungus creature with haste and seven counters
    /// that stays a land; creature lands are not legal targets.
    #[test]
    fn tendril_of_the_mycotyrant_animates_a_noncreature_land() {
        let mut s = five_color_setup(&["Tendril of the Mycotyrant"]);
        let tendril = s.force_permanent_on_battlefield(0, "Tendril of the Mycotyrant");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        s.set_player_mana_pool(0, "5GG");
        activate(&mut s, tendril, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        pay_rest(&mut s);
        settle(&mut s);
        let c = s.game().characteristics(forest);
        assert_eq!((c.power, c.toughness), (7, 7));
        assert!(c.keywords.has(Keyword::Haste));
        assert!(c.is_land() && c.is_creature());
        s.advance_to_active_step(0, StepKind::Main);
    }

    /// Descend 8 gates attacking.
    #[test]
    fn the_ancient_one_attacks_only_with_eight_permanent_cards() {
        for (cards, can) in [(7, false), (8, true)] {
            let mut s = five_color_setup(&["The Ancient One", "Gray Ogre", "Craw Wurm"]);
            let one = s.force_permanent_on_battlefield(0, "The Ancient One");
            clear_summoning_sickness(&mut s, one);
            for i in 0..cards {
                plant_in_graveyard(
                    &mut s,
                    0,
                    if i % 2 == 0 { "Gray Ogre" } else { "Craw Wurm" },
                );
            }
            s.game_mut().scenario_refresh_priority().unwrap();
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            assert_eq!(offers_attack(&mut s, one), can, "{cards} cards");
        }
    }

    /// Loot, then the discarded card's mana value mills the chosen player.
    #[test]
    fn the_ancient_one_loot_mills_by_the_discarded_mana_value() {
        let mut s = five_color_setup(&["The Ancient One", "Craw Wurm", "Gray Ogre"]);
        let one = s.force_permanent_on_battlefield(0, "The Ancient One");
        crate::support::game::clear_hand(&mut s, 0);
        let wurm = force_new_card_in_hand(&mut s, 0, "Craw Wurm");
        s.game_mut().scenario_refresh_priority().unwrap();
        pin_top(&mut s, &["Gray Ogre"]);
        let before = s.zone_size(1, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "2UB");
        activate(&mut s, one, 0);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::Discard);
        select_card(&mut s, wurm);
        settle_targeting_opponent(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), before + 6);
    }

    /// Paying {2}{W} after attacking taps the chosen creature.
    #[test]
    fn thousand_moons_crackshot_taps_a_creature_when_paid() {
        let mut s = five_color_setup(&["Thousand Moons Crackshot", "Gray Ogre"]);
        let shot = s.force_permanent_on_battlefield(0, "Thousand Moons Crackshot");
        clear_summoning_sickness(&mut s, shot);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        s.set_player_mana_pool(0, "2W");
        attack_with(&mut s, shot);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        crate::support::play::pay_or_decline(&mut s, true);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert!(tapped(&s, ogre));
    }
}

mod creatures_part_four_b {
    use super::*;
    use crate::support::inspect::keywords;
    use crate::support::play::tap;

    fn power(s: &Scenario, id: PermanentId) -> i32 {
        s.game().characteristics(id).power
    }

    fn fungus_tokens(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Fungus Token").len()
    }

    /// Dying leaves two Fungus tokens.
    #[test]
    fn synapse_necromage_leaves_two_fungus_tokens() {
        let mut s = five_color_setup(&["Synapse Necromage", "Lightning Bolt"]);
        let mage = s.force_permanent_on_battlefield(0, "Synapse Necromage");
        crate::support::play::bolt(&mut s, mage);
        resolve_everything(&mut s);
        assert_eq!(fungus_tokens(&s), 2);
    }

    /// The Mycotyrant counts itself and other Fungi, and each creature once:
    /// a Changeling is both a Fungus and a Saproling and adds one, not two
    /// (rulings 5b188992e56c, 6a27d3d898c8).
    #[test]
    fn the_mycotyrant_counts_fungi_and_saprolings_once_each() {
        let mut s = five_color_setup(&[
            "The Mycotyrant",
            "Synapse Necromage",
            "Gray Ogre",
            "Three Tree Mascot",
        ]);
        let tyrant = s.force_permanent_on_battlefield(0, "The Mycotyrant");
        assert_eq!(power(&s, tyrant), 1, "counts itself");
        s.force_permanent_on_battlefield(0, "Synapse Necromage");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        assert_eq!(power(&s, tyrant), 2, "Fungus only");
        s.force_permanent_on_battlefield(0, "Three Tree Mascot");
        assert_eq!(power(&s, tyrant), 3, "a Fungus-and-Saproling counts once");
    }

    /// CR 604.3: its `*/*` is defined off the battlefield too, counting the
    /// Fungi and Saprolings you control on the battlefield.
    #[test]
    fn the_mycotyrants_size_is_defined_in_hand_and_graveyard() {
        use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
        let mut s = five_color_setup(&["The Mycotyrant", "Synapse Necromage"]);
        let in_hand = force_new_card_in_hand(&mut s, 0, "The Mycotyrant");
        let in_graveyard = plant_in_graveyard(&mut s, 0, "The Mycotyrant");
        assert_eq!(s.game().object_pt(in_hand), (0, 0));
        s.force_permanent_on_battlefield(0, "Synapse Necromage");
        assert_eq!(s.game().object_pt(in_hand), (1, 1));
        assert_eq!(s.game().object_pt(in_graveyard), (1, 1));
    }

    /// Each descent this turn makes a token at the end step.
    #[test]
    fn the_mycotyrant_makes_a_fungus_per_descent_at_end_step() {
        use crate::support::game::move_from_library;
        let mut s = five_color_setup(&["The Mycotyrant", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "The Mycotyrant");
        s.advance_to_active_step(0, StepKind::Main);
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(fungus_tokens(&s), 2);
    }

    /// The Fungus token "can't block": an attacker facing only the token and
    /// the Mycotyrant's other Fungi gets no blocker offered for the token.
    #[test]
    fn the_mycotyrants_fungus_token_cannot_block() {
        let mut s = five_color_setup(&["The Mycotyrant", "Gray Ogre"]);
        let tyrant = s.force_permanent_on_battlefield(0, "The Mycotyrant");
        s.advance_to_active_step(0, StepKind::Main);
        crate::support::game::move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let token = s.battlefield_permanents_named(0, "Fungus Token")[0];
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        for _ in 0..4 {
            if s.action_space().kind == ActionSpaceKind::DeclareBlocker {
                break;
            }
            s.pass_priority();
        }
        let offered = |s: &Scenario, who| {
            s.action_space().kind == ActionSpaceKind::DeclareBlocker
                && s.action_space().actions.iter().any(|a| {
                    matches!(a, Action::DeclareBlocker { blocker, attacker: Some(_), .. } if *blocker == who)
                })
        };
        assert!(offered(&s, tyrant), "control: the Mycotyrant may block");
        assert!(!offered(&s, token), "the Fungus token can't block");
    }

    #[test]
    fn the_mycotyrant_makes_nothing_without_a_descent() {
        let mut s = five_color_setup(&["The Mycotyrant"]);
        s.force_permanent_on_battlefield(0, "The Mycotyrant");
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(fungus_tokens(&s), 0);
    }

    /// CR 502.3 (as printed): untaps during the opponent's untap step too.
    #[test]
    fn thousand_moons_infantry_untaps_in_the_opponents_untap_step() {
        let mut s = five_color_setup(&["Thousand Moons Infantry"]);
        let inf = s.force_permanent_on_battlefield(0, "Thousand Moons Infantry");
        s.advance_to_active_step(0, StepKind::Main);
        tap(&mut s, inf);
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!tapped(&s, inf));
    }

    /// Entering with three counters makes three Gnomes; attacking makes more.
    #[test]
    fn threefold_thunderhulk_makes_gnomes_equal_to_power() {
        let mut s = five_color_setup(&["Threefold Thunderhulk"]);
        let hulk = enter_and_settle(&mut s, "Threefold Thunderhulk");
        let hulk = permanent_of(&s, hulk).unwrap();
        assert_eq!(counters_of(&s, hulk, CounterKind::PlusOnePlusOne), 3);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 3);
        clear_summoning_sickness(&mut s, hulk);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, hulk);
        resolve_everything(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 6);
    }

    /// Sacrificing another artifact grows it.
    #[test]
    fn threefold_thunderhulk_sacrifices_another_artifact_for_a_counter() {
        let mut s = five_color_unfunded_setup(&["Threefold Thunderhulk", "Dowsing Device"]);
        let hulk = s.force_permanent_on_battlefield(0, "Threefold Thunderhulk");
        s.force_permanent_on_battlefield(0, "Dowsing Device");
        crate::support::game::set_counters(&mut s, hulk, CounterKind::PlusOnePlusOne, 3);
        s.set_player_mana_pool(0, "RR");
        activate(&mut s, hulk, 0);
        select_cost_cards(&mut s);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, hulk, CounterKind::PlusOnePlusOne), 4);
        assert!(s
            .battlefield_permanents_named(0, "Dowsing Device")
            .is_empty());
    }

    fn select_cost_cards(s: &mut Scenario) {
        crate::support::play::select_cost_cards(s);
    }

    /// Needs eight permanent cards in the graveyard.
    #[test]
    fn uchbenbak_returns_with_finality_only_with_descend_eight() {
        let fodder = [
            "Gray Ogre",
            "Hill Giant",
            "Forest",
            "Island",
            "Mountain",
            "Plains",
            "Swamp",
        ];
        let mut names = vec!["Uchbenbak, the Great Mistake"];
        names.extend(fodder);
        let mut s = five_color_setup(&names);
        let card = plant_in_graveyard(&mut s, 0, "Uchbenbak, the Great Mistake");
        for name in &fodder[..6] {
            plant_in_graveyard(&mut s, 0, name);
        }
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "4UB");
        assert!(
            !crate::support::inspect::can_activate_card(&s, card),
            "seven cards"
        );
        plant_in_graveyard(&mut s, 0, fodder[6]);
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::activate_card(&mut s, card, 0);
        pay_rest(&mut s);
        settle(&mut s);
        let back = permanent_of(&s, card).expect("returned");
        assert_eq!(counters_of(&s, back, CounterKind::Finality), 1);
    }

    /// Sacrificing another creature makes it indestructible, and it taps.
    #[test]
    fn vanguard_of_the_rose_survives_damage_after_sacrificing() {
        let mut s = five_color_setup(&["Vanguard of the Rose", "Gray Ogre", "Lightning Bolt"]);
        let van = s.force_permanent_on_battlefield(0, "Vanguard of the Rose");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "RR");
        activate(&mut s, van, 0);
        select_cost_cards(&mut s);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert!(tapped(&s, van));
        crate::support::play::bolt(&mut s, van);
        resolve_everything(&mut s);
        assert!(
            permanent_of(&s, card_of(&s, van)).is_some(),
            "indestructible"
        );
    }

    /// A counter and menace until end of turn.
    #[test]
    fn vitos_inquisitor_grows_and_gains_menace() {
        let mut s = five_color_unfunded_setup(&["Vito's Inquisitor", "Gray Ogre"]);
        let inq = s.force_permanent_on_battlefield(0, "Vito's Inquisitor");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "B");
        activate(&mut s, inq, 0);
        select_cost_cards(&mut s);
        pay_rest(&mut s);
        resolve_everything(&mut s);
        assert_eq!(counters_of(&s, inq, CounterKind::PlusOnePlusOne), 1);
        assert!(keywords(&s, inq).has(Keyword::Menace));
    }

    /// First sacrifice gains 2, second drains 2, third makes the token,
    /// fourth does nothing (ruling 8efa5837e7fb).
    #[test]
    fn vito_fanatic_of_aclazotz_escalates_per_sacrifice() {
        let mut s = five_color_unfunded_setup(&[
            "Vito, Fanatic of Aclazotz",
            "Vanguard of the Rose",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Vito, Fanatic of Aclazotz");
        let van = s.force_permanent_on_battlefield(0, "Vanguard of the Rose");
        let ogres: Vec<_> = (0..4)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        let mut ogres = ogres.into_iter();
        let (mine, theirs) = (s.life(0), s.life(1));
        let mut sacrifice = |s: &mut Scenario| {
            s.set_player_mana_pool(0, "R");
            activate(s, van, 0);
            let ogre = ogres.next().unwrap();
            select_card(s, card_of(s, ogre));
            pay_rest(s);
            resolve_everything(s);
        };
        sacrifice(&mut s);
        assert_eq!((s.life(0), s.life(1)), (mine + 2, theirs));
        sacrifice(&mut s);
        assert_eq!((s.life(0), s.life(1)), (mine + 2, theirs - 2));
        sacrifice(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Vampire Demon Token")
                .len(),
            1
        );
        sacrifice(&mut s);
        assert_eq!((s.life(0), s.life(1)), (mine + 2, theirs - 2));
        assert_eq!(
            s.battlefield_permanents_named(0, "Vampire Demon Token")
                .len(),
            1
        );
    }

    /// Becoming tapped (by attacking): optionally discard, and if you do, draw.
    #[test]
    fn volatile_wanderglyph_loots_when_tapped() {
        let mut s = five_color_setup(&["Volatile Wanderglyph", "Gray Ogre"]);
        let glyph = s.force_permanent_on_battlefield(0, "Volatile Wanderglyph");
        crate::support::game::clear_hand(&mut s, 0);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let drawn = pin_top(&mut s, &["Gray Ogre"])[0];
        clear_summoning_sickness(&mut s, glyph);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, glyph);
        pass_until(&mut s, ActionSpaceKind::Discard);
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, drawn), Some(ZoneType::Hand));
    }

    #[test]
    fn waterwind_scout_creates_a_map() {
        let mut s = five_color_setup(&["Waterwind Scout"]);
        enter_and_settle(&mut s, "Waterwind Scout");
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }

    /// With an artifact, taps an opponent's creature and stuns it, even one
    /// that is already tapped (ruling d7d864ec8fc9).
    #[test]
    fn waylaying_pirates_stuns_an_already_tapped_creature() {
        let mut s = five_color_setup(&["Waylaying Pirates", "Dowsing Device", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Dowsing Device");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        tap(&mut s, ogre);
        enter_until_target(&mut s, "Waylaying Pirates");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert!(tapped(&s, ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 1);
    }

    /// Intervening-if: no artifact, no trigger.
    #[test]
    fn waylaying_pirates_does_nothing_without_an_artifact() {
        let mut s = five_color_setup(&["Waylaying Pirates", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_and_settle(&mut s, "Waylaying Pirates");
        assert!(!tapped(&s, ogre));
        assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 0);
    }

    fn zoyowa_end_step(descend: bool, hand: bool) -> Scenario {
        use crate::support::game::{clear_hand, move_from_library};
        let mut s = five_color_unfunded_setup(&["Zoyowa Lava-Tongue", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Zoyowa Lava-Tongue");
        clear_hand(&mut s, 1);
        if hand {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        s.advance_to_active_step(0, StepKind::Main);
        if descend {
            move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        }
        s.advance_to_active_step(0, StepKind::End);
        s
    }

    /// Declining the discard-or-sacrifice costs 3 life.
    #[test]
    fn zoyowa_lava_tongue_damages_an_opponent_who_declines() {
        let mut s = zoyowa_end_step(true, true);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.life(1), 17);
    }

    #[test]
    fn zoyowa_lava_tongue_spares_an_opponent_who_discards() {
        let mut s = zoyowa_end_step(true, true);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(s.life(1), 20);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
    }

    /// Intervening-if: no descent, no trigger.
    #[test]
    fn zoyowa_lava_tongue_needs_a_descent() {
        let mut s = zoyowa_end_step(false, true);
        settle(&mut s);
        assert_eq!(s.life(1), 20);
    }

    /// An opponent with no cards in hand and no permanents cannot choose
    /// either cost, so the 3 damage is dealt without a choice.
    #[test]
    fn zoyowa_lava_tongue_cannot_make_an_empty_handed_opponent_discard() {
        let mut s = zoyowa_end_step(true, false);
        settle(&mut s);
        assert_eq!(s.life(1), 17);
    }

    /// CR 701.24-style "may" costs: Infantry untaps in its controller's own
    /// untap step as well as the opponent's.
    #[test]
    fn thousand_moons_infantry_still_untaps_in_its_own_untap_step() {
        let mut s = five_color_setup(&["Thousand Moons Infantry"]);
        let inf = s.force_permanent_on_battlefield(0, "Thousand Moons Infantry");
        s.advance_to_active_step(1, StepKind::Main);
        tap(&mut s, inf);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, inf));
    }

    /// Leaving the battlefield with the attack trigger on the stack uses the
    /// last-known power: three counters make three more Gnomes.
    #[test]
    fn threefold_thunderhulk_uses_last_known_power_when_it_leaves() {
        let mut s = five_color_setup(&["Threefold Thunderhulk", "Lightning Bolt"]);
        let hulk = enter_and_settle(&mut s, "Threefold Thunderhulk");
        let hulk = permanent_of(&s, hulk).unwrap();
        clear_summoning_sickness(&mut s, hulk);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, hulk);
        crate::support::play::bolt(&mut s, hulk);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Threefold Thunderhulk")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 6);
    }
}

mod sovereign_okinec_ahau {
    use super::*;

    fn attack_board(
        ogre_counters: i32,
        okinec_counters: i32,
    ) -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Sovereign Okinec Ahau", "Gray Ogre"]);
        let okinec = s.force_permanent_on_battlefield(0, "Sovereign Okinec Ahau");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, okinec);
        clear_summoning_sickness(&mut s, ogre);
        if ogre_counters > 0 {
            set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, ogre_counters);
        }
        if okinec_counters > 0 {
            set_counters(&mut s, okinec, CounterKind::PlusOnePlusOne, okinec_counters);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, okinec);
        settle(&mut s);
        (s, okinec, ogre)
    }

    fn plus_ones(s: &Scenario, id: PermanentId) -> i32 {
        counters_of(s, id, CounterKind::PlusOnePlusOne)
    }

    /// Each creature with power above its base power gets counters equal to
    /// the difference, itself included; an unbuffed creature gets none.
    #[test]
    fn counters_equal_to_each_creatures_own_difference() {
        let (s, okinec, ogre) = attack_board(2, 1);
        assert_eq!(plus_ones(&s, ogre), 4, "2 counters doubled");
        assert_eq!(plus_ones(&s, okinec), 2, "1 counter doubled");
    }

    #[test]
    fn creatures_at_base_power_get_nothing() {
        let (s, okinec, ogre) = attack_board(0, 0);
        assert_eq!(plus_ones(&s, ogre), 0);
        assert_eq!(plus_ones(&s, okinec), 0);
    }

    /// Ward {2} is a keyword ability of the card.
    #[test]
    fn has_ward() {
        use managym::state::card::StaticAbility;
        let mut s = five_color_setup(&["Sovereign Okinec Ahau"]);
        let okinec = s.force_permanent_on_battlefield(0, "Sovereign Okinec Ahau");
        assert_eq!(s.game().characteristics(okinec).power, 3);
        assert_eq!(s.game().characteristics(okinec).toughness, 4);
        let chars = s.game().characteristics(okinec);
        let wards: Vec<_> = chars
            .static_abilities
            .iter()
            .filter(|a| matches!(a, StaticAbility::Ward(_)))
            .collect();
        assert_eq!(wards.len(), 1);
        assert!(format!("{:?}", wards[0]).contains('2'), "{:?}", wards[0]);
    }

    /// A layer-7b base-power setter is the base power: Diminish makes a
    /// Craw Wurm's base 1, so with two counters it is 3 power and gets 2 more,
    /// not nothing as its printed 6 power would suggest (CR 613.4b).
    #[test]
    fn a_base_power_setter_is_the_base_power_the_difference_is_measured_from() {
        let mut s = five_color_setup(&["Sovereign Okinec Ahau", "Craw Wurm", "Diminish"]);
        let okinec = s.force_permanent_on_battlefield(0, "Sovereign Okinec Ahau");
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        clear_summoning_sickness(&mut s, okinec);
        set_counters(&mut s, wurm, CounterKind::PlusOnePlusOne, 2);
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Diminish");
        crate::support::play::cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(wurm)));
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(
            s.game().characteristics(wurm).power,
            3,
            "base 1 plus two counters"
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, okinec);
        settle(&mut s);
        assert_eq!(
            plus_ones(&s, wurm),
            4,
            "2 counters plus power 3 minus base 1"
        );
    }

    /// A creature whose power comes from a bonus (not a base power) counts
    /// that bonus as the difference from its 0 base power.
    #[test]
    fn a_zero_base_power_creature_with_a_bonus_gets_counters_for_the_bonus() {
        let mut s = five_color_setup(&["Sovereign Okinec Ahau", "Flourishing Bloom-Kin"]);
        let okinec = s.force_permanent_on_battlefield(0, "Sovereign Okinec Ahau");
        let kin = s.force_permanent_on_battlefield(0, "Flourishing Bloom-Kin");
        for _ in 0..3 {
            enter_battlefield(&mut s, "Forest");
        }
        clear_summoning_sickness(&mut s, okinec);
        let bonus = s.game().characteristics(kin).power;
        assert!(bonus > 0, "Forests give the Bloom-Kin its power");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, okinec);
        settle(&mut s);
        assert_eq!(plus_ones(&s, kin), bonus);
    }
}

mod starving_revenant {
    use super::*;
    use crate::support::game::pin_library_top;

    /// Surveil 2 over two pinned cards, sending `bin` of them to the graveyard,
    /// then settle. Returns (cards drawn, life lost).
    fn enter_and_surveil(s: &mut Scenario, bin: usize, top: &[ObjectId]) -> (usize, i32) {
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_battlefield(s, "Starving Revenant");
        pass_until(s, ActionSpaceKind::LookAndSelect);
        for card in &top[..bin] {
            select_card(s, *card);
        }
        if bin < top.len() {
            choose(s, |a| matches!(a, Action::Decline { .. }));
        }
        // Two kept cards ask for an order; any order will do here.
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            choose(s, |_| true);
        }
        settle(s);
        (s.zone_size(0, ZoneType::Hand) - hand, 20 - s.life(0))
    }

    /// XMage StarvingRevenantTest: each card put back on top draws a card and
    /// costs 3 life; cards put into the graveyard do neither.
    #[test]
    fn each_card_kept_on_top_draws_and_loses_three() {
        for (bin, drawn, lost) in [(2, 0, 0), (1, 1, 3), (0, 2, 6)] {
            let mut s = five_color_setup(&["Starving Revenant", "Gray Ogre", "Forest"]);
            let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Forest"]);
            let result = enter_and_surveil(&mut s, bin, &top[..2]);
            assert_eq!(result, (drawn, lost), "bin={bin}");
        }
    }

    /// CR 614.6: Rest in Peace exiles a card sent to the graveyard instead,
    /// so surveilling it away neither keeps it on top nor counts as a card
    /// put back: no draws, no life lost.
    #[test]
    fn rest_in_peace_exiling_the_surveilled_cards_leaves_the_count_at_zero() {
        let mut s =
            five_color_setup(&["Starving Revenant", "Rest in Peace", "Gray Ogre", "Forest"]);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Forest"]);
        assert_eq!(enter_and_surveil(&mut s, 2, &top[..2]), (0, 0));
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
    }

    /// Descend 8 triggers on the draw once eight permanent cards are in the
    /// graveyard, even when the surveil itself reached eight.
    #[test]
    fn descend_eight_drains_on_a_draw_after_surveil_fills_the_graveyard() {
        let yard = ["Gray Ogre", "Craw Wurm", "Island", "Swamp"];
        let mut s = five_color_setup(&[
            "Starving Revenant",
            "Gray Ogre",
            "Craw Wurm",
            "Island",
            "Swamp",
            "Forest",
        ]);
        for name in yard.iter().chain(&yard[..3]) {
            plant_in_graveyard(&mut s, 0, name);
        }
        let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest", "Forest"]);
        let (drawn, lost) = enter_and_surveil(&mut s, 1, &top[..2]);
        assert_eq!((drawn, lost), (1, 2), "3 lost, 1 regained from Descend 8");
        assert_eq!(s.life(1), 19, "target opponent lost 1 on the draw");
        assert_eq!(s.life(0), 20 - 3 + 1);
    }

    /// A one-card library keeps one card at most: draw one, lose three.
    #[test]
    fn a_short_library_counts_only_the_cards_it_had() {
        let mut s = five_color_setup(&["Starving Revenant"]);
        let top = pin_library_top(&mut s, 0, &["Forest", "Starving Revenant"]);
        for object in crate::support::inspect::library(&s, 0) {
            if !top.contains(&object) {
                s.game_mut().move_object(object, ZoneType::Exile);
            }
        }
        assert_eq!(enter_and_surveil(&mut s, 0, &top[..1]), (1, 3));
    }
}

/// Sunbird Standard // Sunbird Effigy: Craft with one or more; the Effigy's
/// size and mana come from the colors among its exiled materials
/// (CR 702.167b, 105.2).
mod sunbird_effigy {
    use super::*;

    const DECK: [&str; 9] = [
        "Sunbird Standard",
        "Minsc, Beloved Ranger",
        "Lightning Bolt",
        "Llanowar Elves",
        "Savannah Lions",
        "Sol Ring",
        "Island",
        "Hullbreacher",
        "Vampire Interloper",
    ];

    fn effigy_from(materials: &[&str]) -> (Scenario, PermanentId) {
        let mut s = five_color_unfunded_setup(&DECK);
        let standard = s.force_permanent_on_battlefield(0, "Sunbird Standard");
        let cards: Vec<_> = materials
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "5U");
        activate(&mut s, standard, 1);
        spend_colorless(&mut s);
        for card in cards {
            select_card(&mut s, card);
        }
        pay_rest(&mut s);
        settle(&mut s);
        let effigy = s.battlefield_permanents_named(0, "Sunbird Effigy");
        assert_eq!(effigy.len(), 1);
        s.allow_priority_floats();
        (s, effigy[0])
    }

    /// One mana per distinct color among all materials: Bolt (R), Elves (G)
    /// and Lions (W) make a 3/3 that taps for {R}{G}{W}.
    #[test]
    fn size_and_mana_follow_the_colors_among_materials() {
        let (mut s, effigy) = effigy_from(&["Lightning Bolt", "Llanowar Elves", "Savannah Lions"]);
        let c = s.game().characteristics(effigy);
        assert_eq!((c.power, c.toughness), (3, 3));
        let before = s.game().state.players[0].mana_pool.total();
        activate(&mut s, effigy, 0);
        settle(&mut s);
        let pool = &s.game().state.players[0].mana_pool;
        assert_eq!(pool.total(), before + 3);
        for color in [Color::Red, Color::Green, Color::White] {
            assert_eq!(pool.mana[color as usize], 1);
        }
    }

    /// Mana abilities are solver sources (CR 605.3b): with no other mana, the
    /// Effigy's {R}{G}{W} pays a real {W}{R}{G} spell cost, mixing materials
    /// from the battlefield and the graveyard (XMage `CraftTest::testEffigy`).
    #[test]
    fn the_effigys_colors_pay_a_real_three_color_spell_cost() {
        use crate::support::play::{cast_card, castable};
        let mut s = five_color_unfunded_setup(&DECK);
        let standard = s.force_permanent_on_battlefield(0, "Sunbird Standard");
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let (elves, lions) = (card_of(&s, elves), card_of(&s, lions));
        s.set_player_mana_pool(0, "5U");
        let minsc = crate::support::game::move_to_hand(&mut s, "Minsc, Beloved Ranger");
        activate(&mut s, standard, 1);
        spend_colorless(&mut s);
        select_card(&mut s, bolt);
        select_card(&mut s, elves);
        select_card(&mut s, lions);
        pay_rest(&mut s);
        settle(&mut s);
        let effigy = s.battlefield_permanents_named(0, "Sunbird Effigy");
        assert_eq!(effigy.len(), 1);
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        assert!(
            castable(&mut s, minsc),
            "the Effigy alone pays {{W}}{{R}}{{G}}"
        );
        cast_card(&mut s, minsc);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Minsc, Beloved Ranger")
                .len(),
            1
        );
        assert!(tapped(&s, effigy[0]), "the Effigy paid the cost");
    }

    /// All five colors among the materials cap the size at 5/5 and the
    /// mana at one of each color (CR 105.2); a repeated color adds none.
    #[test]
    fn five_colors_make_a_five_five_that_taps_for_five() {
        let (mut s, effigy) = effigy_from(&[
            "Lightning Bolt",
            "Llanowar Elves",
            "Savannah Lions",
            "Hullbreacher",
            "Vampire Interloper",
        ]);
        let c = s.game().characteristics(effigy);
        assert_eq!((c.power, c.toughness), (5, 5));
        let before = s.game().state.players[0].mana_pool.total();
        activate(&mut s, effigy, 0);
        settle(&mut s);
        let pool = &s.game().state.players[0].mana_pool;
        assert_eq!(pool.total(), before + 5);
        for color in Color::COLORS {
            assert!(pool.mana[color as usize] >= 1);
        }
    }

    /// Colorless materials add no color: the Effigy is 0/0 and dies, and
    /// a repeated color counts once.
    #[test]
    fn repeated_colors_count_once() {
        let (s, effigy) = effigy_from(&["Lightning Bolt", "Lightning Bolt"]);
        let c = s.game().characteristics(effigy);
        assert_eq!((c.power, c.toughness), (1, 1));
    }

    #[test]
    fn colorless_materials_leave_a_dead_effigy() {
        let mut s = five_color_unfunded_setup(&DECK);
        let standard = s.force_permanent_on_battlefield(0, "Sunbird Standard");
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "5");
        activate(&mut s, standard, 1);
        select_card(&mut s, ring);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Sunbird Effigy")
            .is_empty());
    }
}

/// Throne of the Grim Captain // The Grim Captain and Visage of Dread //
/// Dread Osseosaur: Craft with one material per slot (CR 702.167a).
mod slot_craft {
    use super::*;
    use crate::support::{game::shorten_library, inspect::library};

    const DECK: [&str; 12] = [
        "Three Tree Mascot",
        "Jace, the Mind Sculptor",
        "Grasping Shadows",
        "Throne of the Grim Captain",
        "Visage of Dread",
        "Hullbreacher",
        "Kitesail Corsair",
        "Swab Goblin",
        "Rampaging Ceratops",
        "Vampire Interloper",
        "Craw Wurm",
        "Gray Ogre",
    ];

    /// Index of the Craft ability on Throne (after its mill ability).
    const THRONE_CRAFT: usize = 1;

    fn throne(materials: &[&str]) -> (Scenario, PermanentId, Vec<ObjectId>) {
        let mut s = five_color_unfunded_setup(&DECK);
        let throne = s.force_permanent_on_battlefield(0, "Throne of the Grim Captain");
        let cards = materials
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "4");
        (s, throne, cards)
    }

    /// Without a Merfolk the four slots cannot all be filled, however many
    /// creatures there are: the Craft is not offered.
    #[test]
    fn three_types_cannot_craft() {
        let (mut s, throne, _) = throne(&[
            "Kitesail Corsair",
            "Rampaging Ceratops",
            "Vampire Interloper",
            "Craw Wurm",
        ]);
        assert!(!offers_ability(&mut s, throne, THRONE_CRAFT));
    }

    /// CR 702.167a: a card with two of the types fills one slot; a second
    /// Pirate has no slot left, so it is no longer offered once a Pirate
    /// is chosen (no dead end).
    #[test]
    fn offers_keep_every_slot_fillable() {
        // Enumerate complete assignments independently of the engine. At every
        // prefix, offer exactly the unused cards in some surviving assignment.
        fn check(
            s: &Scenario,
            pool: &[ObjectId],
            completions: &[[ObjectId; 4]],
            picks: &[ObjectId],
        ) {
            let expected: Vec<_> = pool
                .iter()
                .copied()
                .filter(|card| {
                    !picks.contains(card) && completions.iter().any(|set| set.contains(card))
                })
                .collect();
            assert_eq!(offered_cards(s), expected, "after {picks:?}");
            if picks.len() == 3 {
                return;
            }
            for card in expected {
                let mut next = s.clone();
                select_card(&mut next, card);
                let remaining: Vec<_> = completions
                    .iter()
                    .copied()
                    .filter(|set| set.contains(&card))
                    .collect();
                let mut chosen = picks.to_vec();
                chosen.push(card);
                check(&next, pool, &remaining, &chosen);
            }
        }

        let (mut s, throne, cards) = throne(&[
            "Hullbreacher",
            "Kitesail Corsair",
            "Swab Goblin",
            "Three Tree Mascot",
            "Vampire Interloper",
        ]);
        let ceratops = s.force_permanent_on_battlefield(0, "Rampaging Ceratops");
        let dino = card_of(&s, ceratops);
        let any = cards[3];
        let mut completions = Vec::new();
        for dinosaur in [dino, any] {
            for merfolk in [cards[0], any] {
                for pirate in [cards[0], cards[1], cards[2], any] {
                    for vampire in [cards[4], any] {
                        let set = [dinosaur, merfolk, pirate, vampire];
                        if set
                            .iter()
                            .enumerate()
                            .all(|(i, card)| !set[..i].contains(card))
                        {
                            completions.push(set);
                        }
                    }
                }
            }
        }
        assert!(offers_ability(&mut s, throne, THRONE_CRAFT));
        activate(&mut s, throne, THRONE_CRAFT);
        let mut pool = vec![dino];
        pool.extend(cards);
        check(&s, &pool, &completions, &[]);
    }

    /// Four materials craft The Grim Captain, mixing a battlefield permanent
    /// with graveyard cards (CR 702.167a); all four are exiled.
    #[test]
    fn four_materials_make_the_grim_captain() {
        let (mut s, throne, cards) = throne(&MATERIALS);
        let ceratops = s.force_permanent_on_battlefield(0, "Rampaging Ceratops");
        let ceratops_card = card_of(&s, ceratops);
        activate(&mut s, throne, THRONE_CRAFT);
        select_card(&mut s, cards[0]);
        select_card(&mut s, cards[1]);
        select_card(&mut s, ceratops_card);
        select_card(&mut s, cards[3]);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "The Grim Captain").len(),
            1
        );
        assert_eq!(s.zone_size(0, ZoneType::Exile), 4);
        assert!(s.game().state.permanents[ceratops].is_none());
    }

    fn visage(materials: &[&str]) -> (Scenario, PermanentId, Vec<ObjectId>) {
        let mut s = five_color_unfunded_setup(&DECK);
        let visage = s.force_permanent_on_battlefield(0, "Visage of Dread");
        let cards = materials
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        s.set_player_mana_pool(0, "5B");
        (s, visage, cards)
    }

    /// "Craft with two creatures": one creature is not enough, and a
    /// noncreature card never counts.
    #[test]
    fn two_creatures_are_required() {
        let (mut s, visage, _) = visage(&["Craw Wurm"]);
        assert!(!offers_ability(&mut s, visage, 0));
    }

    #[test]
    fn two_creatures_make_the_osseosaur() {
        let (mut s, visage, cards) = visage(&["Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        assert!(offers_ability(&mut s, visage, 0));
        activate(&mut s, visage, 0);
        select_card(&mut s, cards[0]);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Dread Osseosaur").len(),
            1
        );
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
    }

    const MATERIALS: [&str; 4] = [
        "Hullbreacher",
        "Kitesail Corsair",
        "Rampaging Ceratops",
        "Vampire Interloper",
    ];

    fn grim_captain_attacking(walker: bool) -> (Scenario, PermanentId, PermanentId) {
        let (mut s, throne, cards) = throne(&MATERIALS);
        activate(&mut s, throne, THRONE_CRAFT);
        for card in cards {
            select_card(&mut s, card);
        }
        settle(&mut s);
        s.force_permanent_on_battlefield(0, "Grasping Shadows");
        let defender_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let jace = walker.then(|| {
            let jace = s.force_permanent_on_battlefield(1, "Jace, the Mind Sculptor");
            set_counters(&mut s, jace, CounterKind::Loyalty, 3);
            jace
        });
        let captain = s.battlefield_permanents_named(0, "The Grim Captain")[0];
        clear_summoning_sickness(&mut s, captain);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, captain);
        choose(&mut s, |a| matches!(a, Action::ChooseTrigger { .. }));
        for _ in 0..8 {
            if s.action_space().player == Some(PlayerId(1))
                && s.action_space().kind == ActionSpaceKind::LookAndSelect
            {
                // The opponent sacrifices the Ogre, keeping any planeswalker.
                let ogre_card = card_of(&s, defender_ogre);
                choose(
                    &mut s,
                    |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre_card),
                );
                continue;
            }
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
            {
                break;
            }
            s.pass_priority();
        }
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        if let Some(jace) = jace {
            assert!(s.choose_target(Target::Permanent(jace)));
        }
        resolve_everything(&mut s);
        let entrants: Vec<_> = MATERIALS
            .iter()
            .flat_map(|name| s.battlefield_permanents_named(0, name))
            .collect();
        assert_eq!(entrants.len(), 1, "one exiled creature returned");
        (s, captain, entrants[0])
    }

    /// The creature put onto the battlefield attacks the opponent (the only
    /// defender) tapped, and was never declared as an attacker, so "whenever a
    /// creature you control attacks alone" does not trigger for it.
    #[test]
    fn the_grim_captain_brings_an_exiled_creature_in_attacking_without_declaring_it() {
        let (s, captain, entrant) = grim_captain_attacking(false);
        assert!(tapped(&s, entrant));
        assert!(s
            .game()
            .characteristics(captain)
            .keywords
            .has(Keyword::Deathtouch));
        assert!(!s
            .game()
            .characteristics(entrant)
            .keywords
            .has(Keyword::Deathtouch));
    }

    /// A planeswalker is a second defender: the returned creature enters
    /// attacking whatever its controller chooses, not necessarily the
    /// defender The Grim Captain attacks (ruling 38ae7c38dbeb).
    #[test]
    fn the_grim_captains_returned_creature_may_attack_a_different_defender() {
        use managym::flow::combat::AttackTarget as Defender;
        let (s, captain, entrant) = grim_captain_attacking(true);
        let combat = s.game().state.combat.as_ref().unwrap();
        assert!(matches!(
            combat.defender(captain),
            Some(Defender::Player(_))
        ));
        assert!(matches!(
            combat.defender(entrant),
            Some(Defender::Permanent(_))
        ));
    }

    /// Every action-space kind seen while the Osseosaur's enters trigger
    /// resolves, stepping priority without declining any prompt.
    fn kinds_while_osseosaur_trigger_resolves(
        library_cards: usize,
    ) -> (Scenario, Vec<ActionSpaceKind>) {
        let (mut s, visage, cards) = visage(&["Craw Wurm"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        shorten_library(&mut s, 0, library_cards);
        activate(&mut s, visage, 0);
        select_card(&mut s, cards[0]);
        select_card(&mut s, ogre_card);
        pay_rest(&mut s);
        let mut kinds = vec![];
        for _ in 0..12 {
            kinds.push(s.action_space().kind);
            if kinds.len() > 1
                && s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
            {
                break;
            }
            if matches!(
                s.action_space().kind,
                ActionSpaceKind::OrderTriggers | ActionSpaceKind::Modal
            ) {
                // Modal is the "you may" prompt; the last mode declines it.
                let last = s.action_space().actions.len() - 1;
                s.step_action(last);
            } else {
                s.pass_priority();
            }
        }
        (s, kinds)
    }

    /// With fewer than two cards in the library the Osseosaur cannot mill
    /// (ruling c508e38864d7); with enough cards the same trigger does offer
    /// the optional mill, so the absence is not an artifact of the driver.
    #[test]
    fn dread_osseosaur_cannot_mill_two_from_a_one_card_library() {
        let (_, kinds) = kinds_while_osseosaur_trigger_resolves(3);
        assert!(
            kinds.contains(&ActionSpaceKind::Modal),
            "control: {kinds:?}"
        );
        let (s, kinds) = kinds_while_osseosaur_trigger_resolves(1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Dread Osseosaur").len(),
            1
        );
        assert!(!kinds.contains(&ActionSpaceKind::Modal), "{kinds:?}");
        assert_eq!(library(&s, 0).len(), 1);
    }

    /// Front face ETB: the opponent reveals their hand and you discard an
    /// artifact or creature card from it, never a land.
    #[test]
    fn the_front_face_discards_a_creature_or_artifact_from_the_opponents_hand() {
        let mut s = five_color_unfunded_setup(&DECK);
        s.force_card_in_hand(1, "Craw Wurm");
        s.force_card_in_hand(1, "Forest");
        enter_and_settle(&mut s, "Visage of Dread");
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 1);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 1, "the land stays");
    }
}

/// Unstable Glyphbridge // Sandswirl Wanderglyph: a was-cast sweep that spares
/// one small creature per player, and a back face whose attack and casting
/// prohibitions follow the opponent's turn history (CR 508.1a, 611.2c).
mod glyphbridge {
    use super::*;
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::has_action,
        play::{cast_only, resolve_everything},
    };
    use managym::agent::action::ActionType;
    use managym::state::game_object::AttackTarget;

    const DECK: [&str; 9] = [
        "Raging Goblin",
        "Jace, the Mind Sculptor",
        "Unstable Glyphbridge",
        "Sol Ring",
        "Gray Ogre",
        "Craw Wurm",
        "Hullbreacher",
        "Rampaging Ceratops",
        "Invasion of Gobakhan",
    ];

    /// For each player a creature with power 2 or less survives; every other
    /// creature is destroyed at once.
    #[test]
    fn cast_etb_spares_one_small_creature_per_player_and_destroys_the_rest() {
        let mut s = five_color_unfunded_setup(&DECK);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.force_permanent_on_battlefield(1, "Rampaging Ceratops");
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, "Unstable Glyphbridge");
        resolve_everything(&mut s);
        settle(&mut s);
        assert!(
            s.game().state.permanents[ogre].is_some(),
            "the Ogre is spared"
        );
        assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
        assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
        assert!(s
            .battlefield_permanents_named(1, "Rampaging Ceratops")
            .is_empty());
        assert_eq!(
            s.battlefield_permanents_named(0, "Unstable Glyphbridge")
                .len(),
            1
        );
    }

    /// CR 603.4 "if you cast it": a Glyphbridge put onto the battlefield does
    /// nothing.
    #[test]
    fn put_onto_the_battlefield_it_destroys_nothing() {
        let mut s = five_color_unfunded_setup(&DECK);
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        enter_and_settle(&mut s, "Unstable Glyphbridge");
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
    }

    /// The trigger needs the spell to be cast during the opponent's own turn:
    /// an instant they cast on your turn, with the Wanderglyph out, bars
    /// nothing later (intervening "if", CR 603.4).
    #[test]
    fn casting_it_on_your_own_turn_does_not_bar_the_opponent_later() {
        let mut s = wanderglyph();
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_card_in_hand(1, "Hullbreacher");
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        assert_eq!(
            s.action_space().player,
            Some(PlayerId(1)),
            "the opponent has priority on your turn"
        );
        cast_only(&mut s);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Hullbreacher").len(),
            1,
            "the flash cast happened"
        );
        assert!(!s
            .battlefield_permanents_named(0, "Sandswirl Wanderglyph")
            .is_empty());
        assert!(opponent_can_attack_you(&mut s));
    }

    /// Craft with an artifact: Sol Ring from the graveyard transforms it.
    fn wanderglyph() -> Scenario {
        let mut s = five_color_unfunded_setup(&DECK);
        let front = s.force_permanent_on_battlefield(0, "Unstable Glyphbridge");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "3WW");
        // The front face has only the Craft ability, so it is index 0.
        activate(&mut s, front, 0);
        let ring = offered_cards(&s)[0];
        select_card(&mut s, ring);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Sandswirl Wanderglyph")
                .len(),
            1
        );
        s
    }

    /// CR 702.167a: "Craft with artifact" exiles exactly one material, so a
    /// second artifact is never offered once the first is chosen.
    #[test]
    fn craft_exiles_exactly_one_artifact() {
        let mut s = five_color_unfunded_setup(&DECK);
        let front = s.force_permanent_on_battlefield(0, "Unstable Glyphbridge");
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let ring_card = card_of(&s, ring);
        let spare = plant_in_graveyard(&mut s, 0, "Sol Ring");
        s.set_player_mana_pool(0, "3WW");
        activate(&mut s, front, 0);
        select_card(&mut s, ring_card);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Sandswirl Wanderglyph")
                .len(),
            1
        );
        assert_eq!(zone_of(&s, now(&s, ring_card)), Some(ZoneType::Exile));
        assert_eq!(
            zone_of(&s, now(&s, spare)),
            Some(ZoneType::Graveyard),
            "the second artifact stays put"
        );
    }

    fn opponent_can_attack_you(s: &mut Scenario) -> bool {
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(s, ActionSpaceKind::DeclareAttacker);
        has_action(s, |a| {
            matches!(
                a,
                Action::DeclareAttacker {
                    attack: Some(_),
                    ..
                }
            )
        })
    }

    /// Every defender an offered `DeclareAttacker` action can attack.
    fn offered_attack_targets(s: &Scenario) -> Vec<AttackTarget> {
        s.action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::DeclareAttacker {
                    attack: Some(t), ..
                } => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    /// The opponent's spell on their own turn bars their attacks at you and
    /// your planeswalkers for the turn, even after the Wanderglyph leaves
    /// and for a haste creature that arrives later (CR 611.2c); a battle you
    /// protect is not "you" and stays attackable (ruling c9a8b8662bd2).
    #[test]
    fn an_opponents_spell_on_their_turn_bars_their_attack() {
        let mut s = wanderglyph();
        let glyph = s.battlefield_permanents_named(0, "Sandswirl Wanderglyph")[0];
        let walker =
            crate::support::game::planeswalker_with_loyalty(&mut s, "Jace, the Mind Sculptor", 3);
        let battle = s.force_permanent_on_battlefield(1, "Invasion of Gobakhan");
        set_counters(&mut s, battle, CounterKind::Defense, 3);
        let battle_object = card_of(&s, battle);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_card_in_hand(1, "Hullbreacher");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_only(&mut s);
        resolve_everything(&mut s);
        let glyph_card = card_of(&s, glyph);
        crate::support::game::move_card(&mut s, glyph_card, ZoneType::Graveyard);
        assert!(s
            .battlefield_permanents_named(0, "Sandswirl Wanderglyph")
            .is_empty());
        let haste = s.force_permanent_on_battlefield(1, "Raging Goblin");
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        let targets = offered_attack_targets(&s);
        assert!(
            targets.contains(&AttackTarget::Permanent(battle_object)),
            "positive control: the battle may still be attacked"
        );
        assert!(
            targets
                .iter()
                .all(|t| *t == AttackTarget::Permanent(battle_object)),
            "no attack at you or planeswalker {walker:?}: {targets:?}"
        );
        assert!(
            s.action_space().actions.iter().any(|a| matches!(a,
                Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == haste)),
            "the haste creature may attack the battle"
        );
    }

    /// Without the trigger the opponent attacks freely.
    #[test]
    fn an_opponent_that_cast_nothing_can_attack() {
        let mut s = wanderglyph();
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        assert!(opponent_can_attack_you(&mut s));
    }

    /// An opponent who attacked you can't cast spells for the rest of the
    /// turn (even a Wanderglyph that arrived after combat would bar them).
    #[test]
    fn attacking_you_locks_the_opponent_out_of_casting() {
        let mut s = wanderglyph();
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_card_in_hand(1, "Hullbreacher");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell),
            "positive control: Hullbreacher is castable before the attack"
        );
        assert!(opponent_can_attack_you(&mut s));
        attack_with(&mut s, ogre);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell));
    }

    /// With the Wanderglyph gone the attacker may cast spells again.
    #[test]
    fn the_opponent_casts_again_once_the_wanderglyph_leaves() {
        let mut s = wanderglyph();
        let glyph = s.battlefield_permanents_named(0, "Sandswirl Wanderglyph")[0];
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_card_in_hand(1, "Hullbreacher");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(opponent_can_attack_you(&mut s));
        attack_with(&mut s, ogre);
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell));
        let card = card_of(&s, glyph);
        crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell));
    }

    /// Attacking a battle you protect is no attack on you: the opponent keeps
    /// casting spells (ruling c9a8b8662bd2).
    #[test]
    fn attacking_a_battle_you_protect_does_not_lock_the_opponent_out_of_casting() {
        let mut s = wanderglyph();
        let battle = s.force_permanent_on_battlefield(1, "Invasion of Gobakhan");
        set_counters(&mut s, battle, CounterKind::Defense, 3);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        s.force_card_in_hand(1, "Hullbreacher");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        let battle_object = card_of(&s, battle);
        choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(managym::state::game_object::AttackTarget::Permanent(o)), .. } if *permanent == ogre && *o == battle_object),
        );
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            s.decline_attack();
        }
        s.set_player_mana_pool(1, "2U");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(has_action(&s, |a| a.action_type() == ActionType::PriorityCastSpell));
    }
}

/// Oracle-ruling witnesses for part-four cards that need their own boards.
mod part_four_rulings {
    use super::*;
    use crate::support::{game::move_card, play::offers_ability};

    /// The target is chosen before the Viper is sacrificed, so it is never
    /// its own legal target: with no other creature card in the graveyard
    /// the ability is not offered.
    #[test]
    fn soulcoil_viper_cannot_target_itself() {
        let mut s = five_color_setup(&["Soulcoil Viper"]);
        let viper = s.force_permanent_on_battlefield(0, "Soulcoil Viper");
        clear_summoning_sickness(&mut s, viper);
        s.set_player_mana_pool(0, "B");
        assert!(!offers_ability(&mut s, viper, 0));
    }

    /// The animation has no duration: the land is still a creature in later
    /// turns.
    #[test]
    fn tendril_of_the_mycotyrant_animation_lasts_across_turns() {
        let mut s = five_color_setup(&["Tendril of the Mycotyrant"]);
        let tendril = s.force_permanent_on_battlefield(0, "Tendril of the Mycotyrant");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        s.set_player_mana_pool(0, "5GG");
        activate(&mut s, tendril, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        pay_rest(&mut s);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        let c = s.game().characteristics(forest);
        assert!(c.is_land() && c.is_creature());
    }

    /// Once it has attacked, losing the graveyard cards does not remove The
    /// Ancient One from combat.
    #[test]
    fn the_ancient_one_stays_attacking_after_the_graveyard_empties() {
        let mut s = five_color_setup(&["The Ancient One", "Gray Ogre", "Craw Wurm"]);
        let one = s.force_permanent_on_battlefield(0, "The Ancient One");
        clear_summoning_sickness(&mut s, one);
        let cards: Vec<_> = (0..8)
            .map(|i| {
                plant_in_graveyard(
                    &mut s,
                    0,
                    if i % 2 == 0 { "Gray Ogre" } else { "Craw Wurm" },
                )
            })
            .collect();
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, one);
        for card in cards {
            move_card(&mut s, card, ZoneType::Exile);
        }
        let life = s.life(1);
        s.advance_to_active_step(0, StepKind::End);
        assert!(tapped(&s, one), "still attacked and tapped");
        assert_eq!(s.life(1), life - 8, "dealt its damage");
    }
}

/// Remaining Oracle-ruling witnesses for part-four cards.
mod part_four_ruling_tail {
    use super::*;
    use crate::support::play::tap;
    use managym::state::{
        card::Restriction,
        effect::{EffectDuration, Modification},
    };

    /// An effect that stops the Infantry untapping "during your untap step"
    /// leaves the opponent's untap step alone (ruling b34f781f431e).
    #[test]
    fn thousand_moons_infantry_still_untaps_for_the_opponent_when_its_own_untap_is_stopped() {
        let mut s = five_color_unfunded_setup(&["Thousand Moons Infantry"]);
        let inf = s.force_permanent_on_battlefield(0, "Thousand Moons Infantry");
        s.advance_to_active_step(0, StepKind::Main);
        tap(&mut s, inf);
        let affected = s.game().affected_permanent(inf).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(0),
            [affected],
            Modification::Restriction(Restriction::DoesntUntap),
            EffectDuration::Indefinite,
        );
        s.advance_to_active_step(1, StepKind::Main);
        assert!(
            !tapped(&s, inf),
            "the opponent's untap step still untaps it"
        );
        tap(&mut s, inf);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(tapped(&s, inf), "its own untap step is stopped");
    }

    /// Sacrificed together with another permanent, Vito still sees the other
    /// one go (CR 603.10a; ruling e5f9281672c1).
    #[test]
    fn vito_sacrificed_alongside_another_permanent_triggers_for_it() {
        let mut s = five_color_setup(&[
            "Zodiark, Umbral God",
            "Vito, Fanatic of Aclazotz",
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
        ]);
        let vito = s.force_permanent_on_battlefield(0, "Vito, Fanatic of Aclazotz");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        s.set_player_mana_pool(0, "BBBBB");
        cast(&mut s, "Zodiark, Umbral God");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        for permanent in [vito, ogre] {
            let object = card_of(&s, permanent);
            select_card(&mut s, object);
        }
        let life = s.life(0);
        settle(&mut s);
        assert!(s.game().state.permanents[vito].is_none());
        assert!(s.game().state.permanents[ogre].is_none());
        assert_eq!(s.life(0), life + 2, "one trigger, for the Ogre");
    }
}

// ---- LCI creatures, part 1 ----

fn graveyard_permanents(s: &mut Scenario, n: usize) {
    for _ in 0..n {
        plant_in_graveyard(s, 0, "Gray Ogre");
    }
}

/// Descend 4 (+3/+0) switches on at four permanent cards in your graveyard.
#[test]
fn basking_capybara_gets_power_at_descend_four() {
    let mut s = five_color_setup(&["Basking Capybara", "Gray Ogre", "Lightning Bolt"]);
    let c = s.force_permanent_on_battlefield(0, "Basking Capybara");
    graveyard_permanents(&mut s, 3);
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    settle(&mut s);
    assert_eq!(s.game().characteristics(c).power, 1, "instants don't count");
    graveyard_permanents(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.game().characteristics(c).power, 4);
}

/// Descend 4 (+2/+2, trample) and Descend 8 (another +2/+2, blocked by at most one).
#[test]
fn akawalli_the_seething_tower_descend_four_and_eight() {
    let mut s = five_color_setup(&["Akawalli, the Seething Tower", "Gray Ogre", "Craw Wurm"]);
    let a = s.force_permanent_on_battlefield(0, "Akawalli, the Seething Tower");
    graveyard_permanents(&mut s, 4);
    settle(&mut s);
    let ch = s.game().characteristics(a);
    assert_eq!((ch.power, ch.toughness), (5, 5));
    assert!(ch.keywords.has(Keyword::Trample));
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Craw Wurm");
    }
    settle(&mut s);
    let ch = s.game().characteristics(a);
    assert_eq!((ch.power, ch.toughness), (7, 7));
}

/// Tap two untapped artifacts and/or creatures (itself included): a counter, sorcery speed.
#[test]
fn adaptive_gemguard_taps_two_for_a_counter() {
    let mut s = five_color_setup(&["Adaptive Gemguard", "Gray Ogre"]);
    let g = s.force_permanent_on_battlefield(0, "Adaptive Gemguard");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, g, 0);
    settle(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!(counters_of(&s, g, CounterKind::PlusOnePlusOne), 1);
}

/// "Sacrifice another creature or artifact: +1/+1 counter."
#[test]
fn bartolome_del_presidio_sacrifices_for_a_counter() {
    let mut s = five_color_setup(&["Bartolomé del Presidio", "Gray Ogre"]);
    let b = s.force_permanent_on_battlefield(0, "Bartolomé del Presidio");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, b, 0);
    settle(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!(counters_of(&s, b, CounterKind::PlusOnePlusOne), 1);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// "{T}, sacrifice another creature or artifact: drain 1."
#[test]
fn acolyte_of_aclazotz_drains_for_a_sacrifice() {
    let mut s = five_color_setup(&["Acolyte of Aclazotz", "Gray Ogre"]);
    let a = s.force_permanent_on_battlefield(0, "Acolyte of Aclazotz");
    clear_summoning_sickness(&mut s, a);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, a, 0);
    settle(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!((s.life(0), s.life(1)), (21, 19));
}

/// Scry on becoming tapped; entering tapped is not becoming tapped.
#[test]
fn attentive_sunscribe_scries_when_tapped() {
    let mut s = five_color_setup(&["Attentive Sunscribe", "Gray Ogre"]);
    let a = s.force_permanent_on_battlefield(0, "Attentive Sunscribe");
    clear_summoning_sickness(&mut s, a);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, a);
    let mut saw_scry = false;
    for _ in 0..10 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            saw_scry = true;
            break;
        }
        s.pass_priority();
    }
    assert!(saw_scry, "a scry decision is offered");
}

/// Entering with the Dinosaur reveal or another Dinosaur gains 3, once.
#[test]
fn armored_kincaller_gains_three_with_another_dinosaur() {
    let mut s = five_color_setup(&["Armored Kincaller"]);
    s.force_permanent_on_battlefield(0, "Armored Kincaller");
    let before = s.life(0);
    enter_and_settle(&mut s, "Armored Kincaller");
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!(s.life(0), before + 3);
}

/// Each player sacrifices two creatures of their choice.
#[test]
fn abyssal_gorestalker_each_player_sacrifices_two() {
    let mut s = five_color_setup(&["Abyssal Gorestalker", "Gray Ogre"]);
    for p in 0..2 {
        for _ in 0..3 {
            s.force_permanent_on_battlefield(p, "Gray Ogre");
        }
    }
    enter_and_settle(&mut s, "Abyssal Gorestalker");
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        s.step_action(0);
    }
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Pumps only if two or more artifacts are controlled when it attacks.
#[test]
fn brazen_blademaster_pumps_with_two_artifacts() {
    let mut s = five_color_setup(&["Brazen Blademaster", "Gray Ogre"]);
    let b = s.force_permanent_on_battlefield(0, "Brazen Blademaster");
    clear_summoning_sickness(&mut s, b);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, b);
    settle(&mut s);
    assert_eq!(s.game().characteristics(b).power, 2, "no artifacts");
}

/// Pumps +1/+1 attacking while you control a Dinosaur.
#[test]
fn burning_sun_cavalry_pumps_with_a_dinosaur() {
    let mut s = five_color_setup(&["Burning Sun Cavalry", "Armored Kincaller"]);
    let c = s.force_permanent_on_battlefield(0, "Burning Sun Cavalry");
    s.force_permanent_on_battlefield(0, "Armored Kincaller");
    clear_summoning_sickness(&mut s, c);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, c);
    settle(&mut s);
    assert_eq!(s.game().characteristics(c).power, 3);
}

/// A Pirate gets a counter whenever an artifact enters.
#[test]
fn captain_storm_cosmium_raider_counters_a_pirate() {
    let mut s = five_color_setup(&["Captain Storm, Cosmium Raider", "Adaptive Gemguard"]);
    let c = s.force_permanent_on_battlefield(0, "Captain Storm, Cosmium Raider");
    enter_and_settle(&mut s, "Adaptive Gemguard");
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
}

/// An opponent's creature is hexproof-free on their turn; ours is hexproof on ours.
#[test]
fn bedrock_tortoise_grants_hexproof_on_your_turn() {
    let mut s = five_color_setup(&["Bedrock Tortoise", "Gray Ogre"]);
    let t = s.force_permanent_on_battlefield(0, "Bedrock Tortoise");
    s.advance_to_active_step(0, StepKind::Main);
    assert!(s.game().characteristics(t).keywords.has(Keyword::Hexproof));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().characteristics(t).keywords.has(Keyword::Hexproof));
}

/// Base power becomes the entering Dinosaur's power until end of turn.
#[test]
fn belligerent_yearling_copies_a_dinosaurs_power() {
    let mut s = five_color_setup(&["Belligerent Yearling", "Armored Kincaller"]);
    let y = s.force_permanent_on_battlefield(0, "Belligerent Yearling");
    assert!(s.game().characteristics(y).keywords.has(Keyword::Trample));
    enter_and_settle(&mut s, "Armored Kincaller");
    for _ in 0..10 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        s.step_action(0);
    }
    let p = s.game().characteristics(y).power;
    assert!(p == 3 || p == 4, "power {p}");
}

/// At your end step, after a descent, a 1/1 Fungus that can't block arrives.
#[test]
fn broodrage_mycoid_makes_a_fungus_after_a_descent() {
    use crate::support::game::move_from_library;
    let mut s = five_color_setup(&["Broodrage Mycoid", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Broodrage Mycoid");
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Fungus Token").len(), 1);
}

/// Each end step, if an artifact entered under your control this turn: look at
/// two, keep one in hand and put the other into the graveyard.
#[test]
fn akal_pakal_first_among_equals_digs_after_an_artifact() {
    use crate::support::game::clear_hand;
    for artifact in [true, false] {
        let mut s = five_color_setup(&[
            "Akal Pakal, First Among Equals",
            "Adaptive Gemguard",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Akal Pakal, First Among Equals");
        s.advance_to_active_step(0, StepKind::Main);
        clear_hand(&mut s, 0);
        if artifact {
            enter_and_settle(&mut s, "Adaptive Gemguard");
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        for _ in 0..10 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            s.step_action(0);
        }
        let kept = crate::support::inspect::hand(&s, 0).len();
        assert_eq!(kept, usize::from(artifact), "artifact={artifact}");
    }
}

/// "{1}{W}{U}: Exile another target creature or artifact you control, then return it at end step."
#[test]
fn abuelo_ancestral_echo_flickers_to_the_next_end_step() {
    let mut s = five_color_setup(&["Abuelo, Ancestral Echo", "Gray Ogre"]);
    let a = s.force_permanent_on_battlefield(0, "Abuelo, Ancestral Echo");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "1WU");
    activate(&mut s, a, 0);
    s.choose_target_named("Gray Ogre");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// Steps default choices until the stack is clear and a player has priority.
fn drain_to_priority(s: &mut Scenario) {
    for _ in 0..30 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        s.step_action(0);
    }
    settle(s);
}

/// Attacking makes each opponent discard a card.
#[test]
fn aclazotz_deepest_betrayal_attack_makes_an_opponent_discard() {
    let mut s = five_color_setup(&["Aclazotz, Deepest Betrayal", "Gray Ogre"]);
    let a = s.force_permanent_on_battlefield(0, "Aclazotz, Deepest Betrayal");
    clear_summoning_sickness(&mut s, a);
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let before = s.zone_size(1, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, a);
    drain_to_priority(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Hand), before - 1);
}

/// Attacking Pirate: the first chosen mode makes a Treasure.
#[test]
fn breeches_eager_pillager_attack_offers_a_mode() {
    let mut s = five_color_setup(&["Breeches, Eager Pillager"]);
    let b = s.force_permanent_on_battlefield(0, "Breeches, Eager Pillager");
    clear_summoning_sickness(&mut s, b);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, b);
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose_mode(&mut s, 0);
    }
    drain_to_priority(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Cast: everyone else's creatures are sacrificed and earlier graveyard
/// creatures return.
#[test]
fn bringer_of_the_last_gift_resets_the_board_when_cast() {
    let mut s = five_color_setup(&["Bringer of the Last Gift", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Craw Wurm");
    cast(&mut s, "Bringer of the Last Gift");
    resolve_everything(&mut s);
    drain_to_priority(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
}

/// Enters with a Map token.
#[test]
fn cartographers_companion_makes_a_map() {
    let mut s = five_color_setup(&["Cartographer's Companion"]);
    enter_and_settle(&mut s, "Cartographer's Companion");
    drain_to_priority(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
}

/// Scry 2 on entry finishes with the Stomper on the battlefield.
#[test]
fn cavern_stomper_scries_on_entry() {
    let mut s = five_color_setup(&["Cavern Stomper"]);
    enter_and_settle(&mut s, "Cavern Stomper");
    drain_to_priority(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Cavern Stomper").len(), 1);
}

/// Explores: a land on top goes to hand.
#[test]
fn cenote_scout_explores_a_land_into_hand() {
    let mut s = five_color_setup(&["Cenote Scout", "Forest"]);
    pin_top(&mut s, &["Forest"]);
    let before = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Cenote Scout");
    drain_to_priority(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
}

/// Grows at end step after a permanent card went to the graveyard.
#[test]
fn child_of_the_volcano_grows_after_a_descent() {
    use crate::support::game::move_from_library;
    let mut s = five_color_setup(&["Child of the Volcano", "Gray Ogre"]);
    let c = s.force_permanent_on_battlefield(0, "Child of the Volcano");
    s.advance_to_active_step(0, StepKind::Main);
    move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, c, CounterKind::PlusOnePlusOne), 1);
}

/// Target creature gets -X/-X where X counts permanent cards in your graveyard.
#[test]
fn chupacabra_echo_shrinks_by_the_graveyard() {
    let mut s = five_color_setup(&["Chupacabra Echo", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    enter_and_settle(&mut s, "Chupacabra Echo");
    drain_to_priority(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Descend 4: returns a permanent card from the graveyard to hand.
#[test]
fn coati_scavenger_returns_a_permanent_card_with_descend() {
    let mut s = five_color_setup(&["Coati Scavenger", "Gray Ogre"]);
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
    }
    let before = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Coati Scavenger");
    drain_to_priority(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
}

/// Target opposing creature gets -2/-0.
#[test]
fn cogwork_wrestler_shrinks_an_opposing_creature() {
    let mut s = five_color_setup(&["Cogwork Wrestler", "Gray Ogre"]);
    let o = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_and_settle(&mut s, "Cogwork Wrestler");
    drain_to_priority(&mut s);
    assert_eq!(s.game().characteristics(o).power, 0);
}

/// Reach and trample.
#[test]
fn colossadactyl_has_reach_and_trample() {
    let mut s = five_color_setup(&["Colossadactyl"]);
    let c = s.force_permanent_on_battlefield(0, "Colossadactyl");
    let k = s.game().characteristics(c).keywords;
    assert!(k.has(Keyword::Reach) && k.has(Keyword::Trample));
}

/// Searching for a basic land or Cave leaves play at priority.
#[test]
fn compass_gnome_searches_on_entry() {
    let mut s = five_color_setup(&["Compass Gnome", "Forest"]);
    enter_and_settle(&mut s, "Compass Gnome");
    drain_to_priority(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Compass Gnome").len(), 1);
}

/// Descend 4: bounces another nonland permanent.
#[test]
fn council_of_echoes_bounces_with_descend() {
    let mut s = five_color_setup(&["Council of Echoes", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    for _ in 0..4 {
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
    }
    enter_until_target(&mut s, "Council of Echoes");
    s.choose_target_named("Gray Ogre");
    drain_to_priority(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Opponents' artifacts enter tapped.
#[test]
fn dauntless_dismantler_taps_opposing_artifacts_as_they_enter() {
    let mut s = five_color_setup(&["Dauntless Dismantler", "Adaptive Gemguard"]);
    s.force_permanent_on_battlefield(0, "Dauntless Dismantler");
    let id = crate::support::inspect::library_card(&s, 1, "Adaptive Gemguard");
    move_card(&mut s, id, ZoneType::Battlefield);
    settle(&mut s);
    let g = s.battlefield_permanents_named(1, "Adaptive Gemguard")[0];
    assert!(tapped(&s, g));
}

/// "If an opponent would lose life during your turn, they lose twice that
/// much life instead": damage and drain on your turn double, damage on the
/// other player's turn does not.
#[test]
fn bloodletter_of_aclazotz_doubles_opponents_life_loss_on_your_turn() {
    let mut s = five_color_setup(&["Bloodletter of Aclazotz", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 14);

    let mut s = five_color_setup(&[
        "Bloodletter of Aclazotz",
        "Acolyte of Aclazotz",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    let a = s.force_permanent_on_battlefield(0, "Acolyte of Aclazotz");
    clear_summoning_sickness(&mut s, a);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, a, 0);
    let card = card_of(&s, fodder);
    select_card(&mut s, card);
    settle(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!((s.life(0), s.life(1)), (21, 18));

    let mut s = five_color_setup(&["Bloodletter of Aclazotz", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(1, "Bloodletter of Aclazotz");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(s.life(0), 17);
}

/// Two Bloodletters quadruple the loss without asking for an order.
#[test]
fn two_bloodletters_of_aclazotz_quadruple_life_loss() {
    let mut s = five_color_setup(&["Bloodletter of Aclazotz", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 8);
}

/// Two Bloodletters fold into one ×4 on non-damage life loss too (Acolyte's
/// drain), with no order prompt; the drain's gain is not doubled.
#[test]
fn two_bloodletters_of_aclazotz_quadruple_a_drain() {
    let mut s = five_color_setup(&[
        "Bloodletter of Aclazotz",
        "Acolyte of Aclazotz",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    let a = s.force_permanent_on_battlefield(0, "Acolyte of Aclazotz");
    clear_summoning_sickness(&mut s, a);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    activate(&mut s, a, 0);
    let card = card_of(&s, fodder);
    select_card(&mut s, card);
    settle(&mut s);
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }
    assert_eq!((s.life(0), s.life(1)), (21, 16));
}

/// CR 119.7/119.8: a life total that can't change is untouched, so Bloodletter's
/// doubling has nothing to double.
#[test]
fn bloodletter_of_aclazotz_leaves_a_locked_life_total_alone() {
    use managym::state::effect::{EffectDuration, Modification};
    let mut s = five_color_setup(&["Bloodletter of Aclazotz", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
    crate::support::game::player_effect(
        &mut s,
        1,
        Modification::LifeTotalCantChange,
        EffectDuration::Indefinite,
    );
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.life(1), 20);
}

/// Slice-4 Oracle ruling witnesses for the LCI creature batch.
mod slice4_rulings {
    use super::*;
    use crate::support::game::set_counters;

    /// A player who controls only one creature as the ability resolves sacrifices it.
    #[test]
    fn gorestalker_makes_a_player_with_one_creature_sacrifice_it() {
        let mut s = five_color_setup(&["Abyssal Gorestalker", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_and_settle(&mut s, "Abyssal Gorestalker");
        drain_to_priority(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }

    /// The Gorestalker may be sacrificed to its own ability, and must be when it
    /// is one of only two creatures its controller has.
    #[test]
    fn gorestalker_sacrifices_itself_when_it_is_one_of_two_creatures() {
        let mut s = five_color_setup(&["Abyssal Gorestalker", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        enter_and_settle(&mut s, "Abyssal Gorestalker");
        drain_to_priority(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert!(s
            .battlefield_permanents_named(0, "Abyssal Gorestalker")
            .is_empty());
    }

    /// The ability changes only the damage a creature assigns, never its power.
    #[test]
    fn bedrock_tortoise_leaves_real_power_and_toughness_alone() {
        let mut s = five_color_setup(&["Bedrock Tortoise"]);
        let t = s.force_permanent_on_battlefield(0, "Bedrock Tortoise");
        let ch = s.game().characteristics(t);
        assert_eq!((ch.power, ch.toughness), (0, 6));
    }

    /// Any two untapped creatures or artifacts pay, including the Gemguard
    /// itself and creatures that have not been controlled since the turn began.
    #[test]
    fn adaptive_gemguard_may_tap_itself_and_a_summoning_sick_creature() {
        let mut s = five_color_setup(&["Adaptive Gemguard", "Gray Ogre"]);
        let g = s.force_permanent_on_battlefield(0, "Adaptive Gemguard");
        let o = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.allow_priority_floats();
        activate(&mut s, g, 0);
        settle(&mut s);
        drain_to_priority(&mut s);
        assert_eq!(counters_of(&s, g, CounterKind::PlusOnePlusOne), 1);
        assert!(tapped(&s, g) && tapped(&s, o));
    }

    /// "Another Dinosaur" is checked on resolution; the Kincaller is not its own.
    #[test]
    fn armored_kincaller_gains_nothing_without_another_dinosaur() {
        let mut s = five_color_setup(&["Armored Kincaller"]);
        let before = s.life(0);
        enter_and_settle(&mut s, "Armored Kincaller");
        drain_to_priority(&mut s);
        assert_eq!(s.life(0), before);
    }

    /// Counters modify the new base power whenever they were put on.
    #[test]
    fn belligerent_yearling_counters_apply_to_the_new_base_power() {
        let mut s = five_color_setup(&["Belligerent Yearling", "Armored Kincaller"]);
        let y = s.force_permanent_on_battlefield(0, "Belligerent Yearling");
        set_counters(&mut s, y, CounterKind::PlusOnePlusOne, 2);
        enter_and_settle(&mut s, "Armored Kincaller");
        drain_to_priority(&mut s);
        let k = s.battlefield_permanents_named(0, "Armored Kincaller")[0];
        let base = s.game().characteristics(k).power;
        assert_eq!(s.game().characteristics(y).power, base + 2);
    }

    /// Only permanent cards count as descents; an instant does not.
    #[test]
    fn broodrage_mycoid_ignores_a_nonpermanent_card_in_the_graveyard() {
        use crate::support::game::move_from_library;
        let mut s = five_color_setup(&["Broodrage Mycoid", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Broodrage Mycoid");
        s.advance_to_active_step(0, StepKind::Main);
        move_from_library(&mut s, 0, "Lightning Bolt", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Fungus Token").is_empty());
    }

    /// The artifact count is checked only on attack; losing artifacts before
    /// the trigger resolves does not undo the pump.
    #[test]
    fn brazen_blademaster_keeps_its_pump_after_the_artifacts_leave() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Brazen Blademaster", "Adaptive Gemguard"]);
        let b = s.force_permanent_on_battlefield(0, "Brazen Blademaster");
        clear_summoning_sickness(&mut s, b);
        let gems = [
            s.force_permanent_on_battlefield(0, "Adaptive Gemguard"),
            s.force_permanent_on_battlefield(0, "Adaptive Gemguard"),
        ];
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, b);
        for g in gems {
            let card = crate::support::inspect::card_of(&s, g);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(s.game().characteristics(b).power, 4);
    }

    /// The Dinosaur is checked on attack; losing it before the trigger
    /// resolves does not undo the pump.
    #[test]
    fn burning_sun_cavalry_keeps_its_pump_after_the_dinosaur_leaves() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Burning Sun Cavalry", "Armored Kincaller"]);
        let c = s.force_permanent_on_battlefield(0, "Burning Sun Cavalry");
        let k = s.force_permanent_on_battlefield(0, "Armored Kincaller");
        clear_summoning_sickness(&mut s, c);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, c);
        let card = crate::support::inspect::card_of(&s, k);
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.game().characteristics(c).power, 3);
    }

    /// The end-step trigger needs only that an artifact entered, not that it
    /// is still there.
    #[test]
    fn akal_pakal_still_digs_after_the_artifact_left() {
        use crate::support::game::{clear_hand, move_card};
        let mut s = five_color_setup(&[
            "Akal Pakal, First Among Equals",
            "Adaptive Gemguard",
            "Gray Ogre",
            "Craw Wurm",
        ]);
        s.force_permanent_on_battlefield(0, "Akal Pakal, First Among Equals");
        s.advance_to_active_step(0, StepKind::Main);
        clear_hand(&mut s, 0);
        enter_and_settle(&mut s, "Adaptive Gemguard");
        let g = s.battlefield_permanents_named(0, "Adaptive Gemguard")[0];
        let card = crate::support::inspect::card_of(&s, g);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        drain_to_priority(&mut s);
        assert_eq!(crate::support::inspect::hand(&s, 0).len(), 1);
    }

    /// Putting Bringer onto the battlefield without casting it does not
    /// trigger the board reset.
    #[test]
    fn bringer_of_the_last_gift_does_not_reset_when_put_onto_the_battlefield() {
        let mut s = five_color_setup(&["Bringer of the Last Gift", "Gray Ogre"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        enter_and_settle(&mut s, "Bringer of the Last Gift");
        drain_to_priority(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    /// The exiled card returns at the next end step even if Abuelo is gone.
    #[test]
    fn abuelo_ancestral_echo_returns_the_card_after_abuelo_leaves() {
        use crate::support::game::move_card;
        let mut s = five_color_setup(&["Abuelo, Ancestral Echo", "Gray Ogre"]);
        let a = s.force_permanent_on_battlefield(0, "Abuelo, Ancestral Echo");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "1WU");
        activate(&mut s, a, 0);
        s.choose_target_named("Gray Ogre");
        settle(&mut s);
        let card = crate::support::inspect::card_of(&s, a);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// A token sent to exile ceases to exist and never returns.
    #[test]
    fn abuelo_ancestral_echo_loses_an_exiled_token_for_good() {
        let mut s = five_color_setup(&["Abuelo, Ancestral Echo", "Cartographer's Companion"]);
        let a = s.force_permanent_on_battlefield(0, "Abuelo, Ancestral Echo");
        enter_and_settle(&mut s, "Cartographer's Companion");
        drain_to_priority(&mut s);
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "1WU");
        activate(&mut s, a, 0);
        s.choose_target_named("Map Token");
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Map Token").is_empty());
    }

    /// An Equipment that Awakening made a creature stays unattached.
    #[test]
    fn abuelos_awakening_equipment_creature_cannot_be_attached() {
        use crate::support::{
            game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
            inspect::permanent_of,
            play::{cast_card, choose_mode, pay_rest, resolve_top},
        };
        let mut s = five_color_setup(&["Abuelo's Awakening", "Diamond Pick-Axe", "Gray Ogre"]);
        let gear = plant_in_graveyard(&mut s, 0, "Diamond Pick-Axe");
        let wurm = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Abuelo's Awakening");
        cast_card(&mut s, spell);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::GraveyardCard(gear)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        let axe = permanent_of(&s, gear).unwrap();
        if crate::support::inspect::can_activate(&s, axe) {
            equip_with(&mut s, axe, 0, "2", wurm);
        }
        assert_eq!(s.game().characteristics(wurm).pt(), (2, 2));
    }

    /// A later Dinosaur's power overwrites the earlier one.
    #[test]
    fn belligerent_yearling_overwrites_its_earlier_power() {
        let mut s = five_color_setup(&[
            "Belligerent Yearling",
            "Cavern Stomper",
            "Armored Kincaller",
        ]);
        let y = s.force_permanent_on_battlefield(0, "Belligerent Yearling");
        enter_and_settle(&mut s, "Cavern Stomper");
        drain_to_priority(&mut s);
        assert_eq!(s.game().characteristics(y).power, 7);
        enter_and_settle(&mut s, "Armored Kincaller");
        drain_to_priority(&mut s);
        let k = s.battlefield_permanents_named(0, "Armored Kincaller")[0];
        assert_eq!(
            s.game().characteristics(y).power,
            s.game().characteristics(k).power
        );
    }

    /// Bloodletter doubles only the opponent's loss; lifelink gains stay put.
    #[test]
    fn bloodletter_of_aclazotz_does_not_double_lifelink_gain() {
        let mut s = five_color_setup(&["Bloodletter of Aclazotz", "Aclazotz, Deepest Betrayal"]);
        s.force_permanent_on_battlefield(0, "Bloodletter of Aclazotz");
        let a = s.force_permanent_on_battlefield(0, "Aclazotz, Deepest Betrayal");
        clear_summoning_sickness(&mut s, a);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, a);
        drain_to_priority(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!((s.life(0), s.life(1)), (24, 12));
    }

    /// Only artifacts with mana value exactly X are destroyed.
    #[test]
    fn dauntless_dismantler_destroys_only_artifacts_with_mana_value_x() {
        use crate::support::play::choose_mode;
        let mut s =
            five_color_unfunded_setup(&["Dauntless Dismantler", "Sol Ring", "Adaptive Gemguard"]);
        let d = s.force_permanent_on_battlefield(0, "Dauntless Dismantler");
        s.force_permanent_on_battlefield(1, "Sol Ring");
        s.force_permanent_on_battlefield(1, "Adaptive Gemguard");
        s.set_player_mana_pool(0, "11W");
        s.allow_priority_floats();
        activate(&mut s, d, 0);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
        assert_eq!(
            s.battlefield_permanents_named(1, "Adaptive Gemguard").len(),
            1
        );
    }

    /// Blockers are fixed at declaration: Stomper's ability afterwards undoes nothing.
    #[test]
    fn cavern_stomper_stays_blocked_by_a_small_creature_after_activation() {
        let mut s = stomper_blocked_by("Gray Ogre");
        s.set_player_mana_pool(0, "3G");
        let stomper = s.battlefield_permanents_named(0, "Cavern Stomper")[0];
        activate(&mut s, stomper, 0);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(s.life(1), 20);
    }

    /// Shrinking a blocker after blocks does not unblock the Stomper.
    #[test]
    fn cavern_stomper_stays_blocked_when_the_blocker_shrinks() {
        use managym::state::effect::Modification;
        let mut s = stomper_blocked_by("Gray Ogre");
        let blocker = s.battlefield_permanents_named(1, "Gray Ogre")[0];
        crate::support::game::until_end_of_turn(&mut s, blocker, Modification::pump(-1, 0));
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(s.life(1), 20);
    }

    fn stomper_blocked_by(blocker: &str) -> Scenario {
        let mut s = five_color_unfunded_setup(&["Cavern Stomper", blocker]);
        let st = s.force_permanent_on_battlefield(0, "Cavern Stomper");
        clear_summoning_sickness(&mut s, st);
        s.force_permanent_on_battlefield(1, blocker);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, st);
        drain_blocks(&mut s);
        s
    }

    fn drain_blocks(s: &mut Scenario) {
        for _ in 0..10 {
            if s.current_step() == StepKind::DeclareBlockers {
                break;
            }
            s.step_action(0);
        }
        s.declare_block();
    }

    /// A non-transforming copy of Aclazotz stays dead.
    #[test]
    fn aclazotz_deepest_betrayal_copy_does_not_return_when_it_dies() {
        use crate::support::play::{bolt, cast_clone_as};
        let mut s = five_color_setup(&["Aclazotz, Deepest Betrayal", "Clone", "Lightning Bolt"]);
        let a = s.force_permanent_on_battlefield(1, "Aclazotz, Deepest Betrayal");
        cast_clone_as(&mut s, a);
        let copy = s.battlefield_permanents_named(0, "Aclazotz, Deepest Betrayal");
        assert_eq!(copy.len(), 1);
        let clone = copy[0];
        bolt(&mut s, clone);
        bolt(&mut s, clone);
        drain_to_priority(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Aclazotz, Deepest Betrayal")
            .is_empty());
        assert!(s
            .battlefield_permanents_named(0, "Temple of the Dead")
            .is_empty());
    }

    /// A land exiled by Breeches' attack trigger can't be played in combat.
    #[test]
    fn breeches_eager_pillager_exiled_land_waits_for_a_main_phase() {
        use crate::support::{
            game::pin_top,
            inspect::{can_play_land, now},
        };
        let mut s = five_color_setup(&["Breeches, Eager Pillager", "Mountain"]);
        let b = s.force_permanent_on_battlefield(0, "Breeches, Eager Pillager");
        clear_summoning_sickness(&mut s, b);
        let top = pin_top(&mut s, &["Mountain"]);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, b);
        choose_mode(&mut s, 2);
        drain_to_priority(&mut s);
        assert!(!can_play_land(&s, now(&s, top[0])));
    }

    /// Cards that return simultaneously with the Dismantler are not tapped by it.
    #[test]
    fn dauntless_dismantler_does_not_tap_an_artifact_entering_with_it() {
        let mut s = five_color_setup(&[
            "Bringer of the Last Gift",
            "Dauntless Dismantler",
            "Adaptive Gemguard",
        ]);
        plant_in_graveyard(&mut s, 0, "Dauntless Dismantler");
        plant_in_graveyard(&mut s, 1, "Adaptive Gemguard");
        cast(&mut s, "Bringer of the Last Gift");
        resolve_everything(&mut s);
        drain_to_priority(&mut s);
        let g = s.battlefield_permanents_named(1, "Adaptive Gemguard")[0];
        assert!(!tapped(&s, g));
    }

    /// The transform ability's hand-size condition is checked only on activation.
    #[test]
    fn temple_of_the_dead_still_transforms_when_the_hand_fills_before_resolution() {
        use crate::support::{
            game::{clear_hand, force_new_card_in_hand},
            play::bolt,
        };
        let mut s =
            five_color_setup(&["Aclazotz, Deepest Betrayal", "Lightning Bolt", "Gray Ogre"]);
        let a = s.force_permanent_on_battlefield(0, "Aclazotz, Deepest Betrayal");
        bolt(&mut s, a);
        bolt(&mut s, a);
        drain_to_priority(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        let temple = s.battlefield_permanents_named(0, "Temple of the Dead")[0];
        clear_hand(&mut s, 0);
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "2B");
        activate(&mut s, temple, 1);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        settle(&mut s);
        drain_to_priority(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Aclazotz, Deepest Betrayal")
                .len(),
            1
        );
    }

    /// An untapped Caparocti (vigilance) may tap itself for its own ability.
    #[test]
    fn caparocti_sunborn_may_tap_itself_when_it_has_vigilance() {
        use crate::support::{
            game::pin_top,
            inspect::{tapped, zone_of},
            play::{choose, pass_until, resolve_top},
        };
        use managym::state::{
            card::{Keyword, Keywords},
            effect::Modification,
        };
        let mut s = five_color_setup(&["Caparocti Sunborn", "Gray Ogre", "Disenchant"]);
        let c = s.force_permanent_on_battlefield(0, "Caparocti Sunborn");
        clear_summoning_sickness(&mut s, c);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::game::until_end_of_turn(
            &mut s,
            c,
            Modification::AddKeywords(Keywords::of(&[Keyword::Vigilance])),
        );
        let top = pin_top(&mut s, &["Disenchant"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, c);
        resolve_top(&mut s);
        for _ in 0..2 {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
        settle(&mut s);
        assert!(tapped(&s, c));
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Hand));
    }
}

/// Review-fix witnesses: concrete choices in place of smoke assertions.
mod review_fixes {
    use super::*;
    use crate::support::{
        game::{clear_hand, move_card},
        inspect::library_card,
        play::{choose, settle_answering_may},
    };

    /// Moves the card onto the battlefield and passes once so its entry
    /// trigger resolves up to the first decision.
    fn enter_to_decision(s: &mut Scenario, name: &str) {
        let id = library_card(s, 0, name);
        move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        for _ in 0..4 {
            if s.action_space().kind != ActionSpaceKind::Priority
                || (s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty())
            {
                break;
            }
            s.pass_priority();
        }
    }

    /// Accepting the optional mill puts two cards in the graveyard; declining puts none.
    #[test]
    fn deathcap_marionette_mills_two_only_when_accepted() {
        for accept in [true, false] {
            let mut s = five_color_setup(&["Deathcap Marionette"]);
            let before = s.zone_size(0, ZoneType::Graveyard);
            enter_to_decision(&mut s, "Deathcap Marionette");
            settle_answering_may(&mut s, accept);
            let milled = s.zone_size(0, ZoneType::Graveyard) - before;
            assert_eq!(milled, if accept { 2 } else { 0 });
        }
    }

    /// CR 101.4: the active player chooses first and the non-active player
    /// chooses while the active player's creatures are still on the battlefield.
    #[test]
    fn gorestalker_choices_are_made_in_apnap_order_before_any_sacrifice() {
        let mut s = five_color_setup(&["Abyssal Gorestalker", "Gray Ogre"]);
        for p in 0..2 {
            for _ in 0..3 {
                s.force_permanent_on_battlefield(p, "Gray Ogre");
            }
        }
        enter_to_decision(&mut s, "Abyssal Gorestalker");
        let mut choosers: Vec<Option<managym::state::game_object::PlayerId>> = Vec::new();
        for _ in 0..30 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                break;
            }
            let chooser = s.action_space().player;
            if choosers.last() != Some(&chooser) {
                choosers.push(chooser);
                if chooser.is_some_and(|p| p.0 != 0) {
                    assert_eq!(
                        s.battlefield_permanents_named(0, "Gray Ogre").len(),
                        3,
                        "the active player's picks are not sacrificed yet"
                    );
                }
            }
            s.step_action(0);
        }
        assert_eq!(choosers.first().copied().flatten().map(|p| p.0), Some(0));
        assert!(choosers.iter().flatten().any(|p| p.0 == 1));
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    }

    /// Revealing a Dinosaur from hand gains 3 even with no other Dinosaur in play.
    #[test]
    fn armored_kincaller_gains_three_when_revealing_a_dinosaur_from_hand() {
        let mut s = five_color_setup(&["Armored Kincaller"]);
        force_new_card_in_hand(&mut s, 0, "Armored Kincaller");
        let before = s.life(0);
        enter_to_decision(&mut s, "Armored Kincaller");
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        drain_to_priority(&mut s);
        assert_eq!(s.life(0), before + 3);
    }

    /// Entering tapped is not becoming tapped: no scry decision is offered.
    #[test]
    fn attentive_sunscribe_entering_tapped_via_dismantler_does_not_scry() {
        let mut s = five_color_setup(&["Attentive Sunscribe", "Dauntless Dismantler"]);
        s.force_permanent_on_battlefield(0, "Dauntless Dismantler");
        let id = library_card(&mut s, 1, "Attentive Sunscribe");
        move_card(&mut s, id, ZoneType::Battlefield);
        drain_to_priority(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        let sunscribe = s.battlefield_permanents_named(1, "Attentive Sunscribe");
        assert_eq!(sunscribe.len(), 1);
        assert!(tapped(&s, sunscribe[0]));
    }

    /// With no card to discard, Aclazotz's controller draws instead.
    #[test]
    fn aclazotz_deepest_betrayal_draws_when_the_opponent_has_no_hand() {
        let mut s = five_color_setup(&["Aclazotz, Deepest Betrayal"]);
        let a = s.force_permanent_on_battlefield(0, "Aclazotz, Deepest Betrayal");
        clear_summoning_sickness(&mut s, a);
        clear_hand(&mut s, 1);
        let before = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, a);
        drain_to_priority(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
    }

    /// A discarded land makes a Bat; a nonland discard does not.
    #[test]
    fn aclazotz_deepest_betrayal_bat_only_for_a_discarded_land() {
        for (card, bats) in [("Forest", 1), ("Gray Ogre", 0)] {
            let mut s = five_color_setup(&["Aclazotz, Deepest Betrayal", card]);
            let a = s.force_permanent_on_battlefield(0, "Aclazotz, Deepest Betrayal");
            clear_summoning_sickness(&mut s, a);
            clear_hand(&mut s, 1);
            force_new_card_in_hand(&mut s, 1, card);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, a);
            drain_to_priority(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, "Bat Token").len(), bats);
        }
    }

    /// Resolves each pending discover cast offer by casting the offered card.
    fn cast_each_discover_hit(s: &mut Scenario, hits: &[ObjectId]) {
        use crate::support::{inspect::offered_cards, play::select_card};
        for hit in hits {
            loop {
                s.advance_until(
                    |s| s.action_space().kind != ActionSpaceKind::Priority,
                    "offer discover cast".into(),
                );
                if s.action_space().kind != ActionSpaceKind::OrderTriggers {
                    break;
                }
                s.step_action(0);
            }
            assert_eq!(
                offered_cards(s),
                [now(s, *hit)],
                "discover hit {hit:?}: {:?}",
                s.action_space().kind
            );
            select_card(s, *hit);
        }
        settle(s);
    }

    /// XMage `CuratorOfSunsCreationTest`: the repeated discover keeps N = 5, so
    /// a 4-mana-value card past a 6-mana-value card is still a hit.
    #[test]
    fn curator_of_suns_creation_repeats_discover_five_not_a_lower_value() {
        use crate::support::game::{enter_battlefield, pin_top};
        let mut s = five_color_setup(&[
            "Trumpeting Carnosaur",
            "Curator of Sun's Creation",
            "Hill Giant",
            "Craw Wurm",
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        let top = pin_top(
            &mut s,
            &["Craw Wurm", "Hill Giant", "Craw Wurm", "Hill Giant"],
        );
        enter_battlefield(&mut s, "Trumpeting Carnosaur");
        cast_each_discover_hit(&mut s, &[top[1], top[3]]);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 2);
    }

    /// Two Curators trigger on one discover: three discovers in all, and each
    /// Curator's trigger is spent for the turn.
    #[test]
    fn two_curators_make_three_discovers() {
        use crate::support::game::{enter_battlefield, pin_top};
        let mut s = five_color_setup(&[
            "Trumpeting Carnosaur",
            "Curator of Sun's Creation",
            "Gray Ogre",
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        let top = pin_top(
            &mut s,
            &["Gray Ogre", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
        );
        enter_battlefield(&mut s, "Trumpeting Carnosaur");
        cast_each_discover_hit(&mut s, &top[..3]);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    }

    /// Caparocti's discover 3 is repeated for 3, not 5: the 4-mana-value card is skipped.
    #[test]
    fn curator_repeats_caparocti_discover_three() {
        use crate::support::{
            game::{enter_battlefield, pin_top},
            play::{attack_with, pass_until, resolve_top},
        };
        let mut s = five_color_setup(&[
            "Caparocti Sunborn",
            "Curator of Sun's Creation",
            "Gray Ogre",
            "Hill Giant",
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        let caparocti = s.force_permanent_on_battlefield(0, "Caparocti Sunborn");
        clear_summoning_sickness(&mut s, caparocti);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let top = pin_top(&mut s, &["Hill Giant", "Gray Ogre", "Gray Ogre"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, caparocti);
        resolve_top(&mut s);
        for _ in 0..2 {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
        cast_each_discover_hit(&mut s, &top[1..]);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 0);
    }

    /// CR 701.57b: discover is complete on a library with no nonland card.
    /// Curator still triggers, and its own discover finds nothing either.
    #[test]
    fn curator_triggers_when_discover_finds_nothing_in_a_lands_only_library() {
        use crate::support::game::enter_battlefield;
        let mut s = crate::support::game::five_color_setup_counts(&[
            ("Trumpeting Carnosaur", 1),
            ("Curator of Sun's Creation", 1),
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        let hand = s.zone_size(0, ZoneType::Hand);
        enter_battlefield(&mut s, "Trumpeting Carnosaur");
        // Carnosaur's own trigger and Curator's are two distinct stack objects.
        let mut triggers = std::collections::HashSet::new();
        for _ in 0..30 {
            for object in &s.game().state.stack_objects {
                if let managym::state::stack_object::StackObject::TriggeredAbility(t) = object {
                    triggers.insert(t.id);
                }
            }
            if s.action_space().kind == ActionSpaceKind::Priority
                && s.game().state.stack_objects.is_empty()
                && !triggers.is_empty()
            {
                break;
            }
            s.step_action(0);
        }
        settle(&mut s);
        assert_eq!(triggers.len(), 2, "Carnosaur's trigger and Curator's");
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }

    /// Ruling 2023-11-10: Curator's trigger goes on the stack above the spell
    /// cast from the discover that caused it.
    #[test]
    fn curator_trigger_goes_above_the_discovered_spell() {
        use crate::support::game::enter_battlefield;
        use managym::state::stack_object::StackObject;
        let mut s = five_color_setup(&[
            "Trumpeting Carnosaur",
            "Curator of Sun's Creation",
            "Gray Ogre",
        ]);
        enter_battlefield(&mut s, "Curator of Sun's Creation");
        let top = pin_top(&mut s, &["Gray Ogre", "Gray Ogre"]);
        enter_battlefield(&mut s, "Trumpeting Carnosaur");
        s.advance_until(
            |s| s.action_space().kind != ActionSpaceKind::Priority,
            "offer discover cast".into(),
        );
        select_card(&mut s, top[0]);
        s.advance_until(
            |s| {
                s.action_space().kind != ActionSpaceKind::Priority
                    || s.game().state.stack_objects.len() >= 2
            },
            "curator trigger above the spell".into(),
        );
        let stack = &s.game().state.stack_objects;
        assert!(matches!(
            stack.last(),
            Some(StackObject::TriggeredAbility(_))
        ));
        assert!(stack.iter().any(|o| matches!(o, StackObject::Spell(_))));
    }

    /// Ruling 2023-11-10: leaving in response to its own entry trigger does not
    /// stop the gain while another Dinosaur remains.
    #[test]
    fn armored_kincaller_gains_three_after_leaving_in_response() {
        let mut s = five_color_setup(&["Armored Kincaller", "Trumpeting Carnosaur"]);
        s.force_permanent_on_battlefield(0, "Trumpeting Carnosaur");
        let before = s.life(0);
        let id = library_card(&mut s, 0, "Armored Kincaller");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.advance_until(
            |s| !s.game().state.stack_objects.is_empty(),
            "entry trigger on the stack".into(),
        );
        move_card(&mut s, id, ZoneType::Graveyard);
        drain_to_priority(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Armored Kincaller")
            .is_empty());
        assert_eq!(s.life(0), before + 3);
    }

    /// Sakashima copying Breeches (CR 707.9b keeps both): two attacking Pirates
    /// each trigger once and must choose different modes.
    #[test]
    fn breeches_two_pirates_choose_distinct_modes() {
        use crate::support::play::cast_card;
        let mut s = five_color_setup(&[
            "Breeches, Eager Pillager",
            "Sakashima of a Thousand Faces",
            "Gray Ogre",
        ]);
        let breeches = s.force_permanent_on_battlefield(0, "Breeches, Eager Pillager");
        clear_summoning_sickness(&mut s, breeches);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let sakashima = crate::support::game::move_to_hand(&mut s, "Sakashima of a Thousand Faces");
        cast_card(&mut s, sakashima);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        settle(&mut s);
        let copy = permanent_of(&s, sakashima).expect("entered");
        clear_summoning_sickness(&mut s, copy);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with_group(&mut s, &[breeches, copy]);
        let mut chosen = Vec::new();
        for _ in 0..2 {
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "offer mode".into(),
            );
            let offered = offered_modes(&s);
            if !chosen.is_empty() {
                assert!(!offered.contains(&chosen[0]));
            }
            chosen.push(offered[0]);
            choose_mode(&mut s, offered[0]);
        }
        assert_ne!(chosen[0], chosen[1]);
    }

    /// Each Breeches tracks its own chosen modes: with two under one controller,
    /// one Pirate attacking triggers both, and the second still offers the mode
    /// the first chose.
    #[test]
    fn breeches_tracks_chosen_modes_per_permanent() {
        use crate::support::play::cast_card;
        let mut s = five_color_setup(&[
            "Breeches, Eager Pillager",
            "Sakashima of a Thousand Faces",
            "Gray Ogre",
        ]);
        let breeches = s.force_permanent_on_battlefield(0, "Breeches, Eager Pillager");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let sakashima = crate::support::game::move_to_hand(&mut s, "Sakashima of a Thousand Faces");
        cast_card(&mut s, sakashima);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        settle(&mut s);
        let copy = permanent_of(&s, sakashima).expect("entered");
        clear_summoning_sickness(&mut s, copy);
        clear_summoning_sickness(&mut s, breeches);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, copy);
        let mut offers = Vec::new();
        for _ in 0..2 {
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "offer mode".into(),
            );
            let offered = offered_modes(&s);
            choose_mode(&mut s, 0);
            offers.push(offered);
        }
        assert!(offers[0].contains(&0));
        assert!(
            offers[1].contains(&0),
            "second Breeches offers mode 0 again"
        );
    }

    /// Mode 1 stops the targeted creature from blocking.
    #[test]
    fn breeches_cant_block_mode_stops_the_target_blocking() {
        let mut s = five_color_setup(&["Breeches, Eager Pillager", "Gray Ogre"]);
        let breeches = s.force_permanent_on_battlefield(0, "Breeches, Eager Pillager");
        clear_summoning_sickness(&mut s, breeches);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, breeches);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "offer mode".into(),
        );
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let asked = crate::support::cards::walk_block_declaration(&mut s);
        let offered = asked.iter().any(|(b, _)| *b == ogre);
        assert!(!offered, "the targeted Ogre can't block");
    }

    fn library_names(s: &Scenario) -> Vec<String> {
        crate::support::inspect::library(s, 0)
            .iter()
            .map(|id| s.game().state[*id].name.to_string())
            .collect()
    }

    /// Compass Gnome offers only basic lands and Caves, and the chosen card
    /// ends up on top of the library.
    #[test]
    fn compass_gnome_puts_a_basic_land_on_top() {
        let mut s = five_color_setup(&["Compass Gnome", "Forest", "Gray Ogre", "Echoing Deeps"]);
        pin_top(&mut s, &["Gray Ogre", "Echoing Deeps", "Forest"]);
        enter_to_decision(&mut s, "Compass Gnome");
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = offered_cards(&s);
        assert!(!offered.is_empty());
        let forest = offered
            .iter()
            .copied()
            .find(|o| s.game().state[*o].name == "Forest")
            .expect("Forest offered");
        assert!(offered
            .iter()
            .all(|o| s.game().state[*o].name != "Gray Ogre"));
        assert!(offered
            .iter()
            .any(|o| s.game().state[*o].name == "Echoing Deeps"));
        select_card(&mut s, forest);
        settle(&mut s);
        assert_eq!(library_names(&s).last().map(String::as_str), Some("Forest"));
    }

    /// Declining the search leaves the library's size alone and the Gnome in play.
    #[test]
    fn compass_gnome_decline_changes_no_zone() {
        let mut s = five_color_setup(&["Compass Gnome", "Forest"]);
        let before = library_names(&s).len();
        enter_to_decision(&mut s, "Compass Gnome");
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Compass Gnome").len(), 1);
        assert_eq!(library_names(&s).len(), before - 1);
    }

    /// Entering scries 2.
    #[test]
    fn cavern_stomper_entry_offers_a_scry() {
        let mut s = five_color_setup(&["Cavern Stomper"]);
        enter_to_decision(&mut s, "Cavern Stomper");
        pass_until(&mut s, ActionSpaceKind::Scry);
    }

    /// `{3}{G}` before blocks: power 2 or less can't block, power 3+ can.
    #[test]
    fn cavern_stomper_activation_stops_small_blockers() {
        use crate::support::cards::blocks_against;
        let mut s = five_color_unfunded_setup(&["Cavern Stomper", "Gray Ogre", "Craw Wurm"]);
        let st = s.force_permanent_on_battlefield(0, "Cavern Stomper");
        clear_summoning_sickness(&mut s, st);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "3G");
        s.allow_priority_floats();
        activate(&mut s, st, 0);
        settle(&mut s);
        let asked = blocks_against(&mut s, st);
        let offered = |who| {
            asked
                .iter()
                .find(|(b, _)| *b == who)
                .unwrap()
                .1
                .contains(&st)
        };
        assert!(!offered(ogre), "{asked:?}");
        assert!(offered(wurm), "{asked:?}");
    }

    /// Descend 8: once one creature blocks Akawalli, no second blocker may.
    #[test]
    fn akawalli_at_descend_eight_takes_only_one_blocker() {
        let mut s = five_color_setup(&["Akawalli, the Seething Tower", "Gray Ogre", "Craw Wurm"]);
        let a = s.force_permanent_on_battlefield(0, "Akawalli, the Seething Tower");
        clear_summoning_sickness(&mut s, a);
        graveyard_permanents(&mut s, 4);
        for _ in 0..4 {
            plant_in_graveyard(&mut s, 0, "Craw Wurm");
        }
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Craw Wurm");
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, a);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        s.declare_block();
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            assert!(
                !s.action_space().actions.iter().any(|x| matches!(
                    x,
                    Action::DeclareBlocker { attacker: Some(t), .. } if *t == a
                )),
                "second blocker offered"
            );
            s.decline_block();
        }
    }

    /// The Fungus token never gets a block declaration, while another creature does.
    #[test]
    fn broodrage_fungus_is_never_asked_to_block() {
        use crate::support::game::move_from_library;
        let mut s = five_color_setup(&["Broodrage Mycoid", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Broodrage Mycoid");
        s.advance_to_active_step(0, StepKind::Main);
        move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let fungus = s.battlefield_permanents_named(0, "Fungus Token")[0];
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        let attacker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        let asked = crate::support::cards::walk_block_declaration(&mut s);
        let ids: Vec<_> = asked.iter().map(|(b, _)| *b).collect();
        assert!(ids.contains(&wurm), "{asked:?}");
        assert!(!ids.contains(&fungus), "{asked:?}");
    }

    /// A 0/6 Tortoise assigns 6 combat damage.
    #[test]
    fn bedrock_tortoise_deals_its_toughness_in_combat() {
        let mut s = five_color_setup(&["Bedrock Tortoise"]);
        let t = s.force_permanent_on_battlefield(0, "Bedrock Tortoise");
        clear_summoning_sickness(&mut s, t);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, t);
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(s.life(1), 14);
    }

    /// A creature whose power exceeds its toughness keeps assigning its power.
    #[test]
    fn bedrock_tortoise_leaves_a_bigger_power_alone_in_combat() {
        let mut s = five_color_setup(&["Bedrock Tortoise", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Bedrock Tortoise");
        let w = s.force_permanent_on_battlefield(0, "Craw Wurm");
        clear_summoning_sickness(&mut s, w);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, w);
        s.advance_to_active_step(0, StepKind::End);
        assert_eq!(s.life(1), 14);
    }
}
