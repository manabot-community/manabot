//! Tests for cards filed in `src/ktk.rs`, in card order.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, until_end_of_turn},
    inspect::{offered_cards, top_spell},
    play::{
        attack_with, cast, cast_card, select_card, settle, spend_colorless, spend_named,
        tapped_dual_land_pays_either_color,
    },
};
use managym::agent::action::ActionSpaceKind;
use managym::state::{
    card::{Keyword, Keywords},
    effect::Modification,
    game_object::{PermanentId, PlayerId, Target},
};

#[test]
fn prowess_resolves_above_the_noncreature_spell() {
    let mut s = five_color_setup(&["Monastery Swiftspear", "Abandon Attachments"]);
    let swift = s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    cast(&mut s, "Abandon Attachments");
    spend_named(&mut s, |label| label.starts_with("Spend {U}"));
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).spent.amounts(), [0, 1, 0, 0, 0, 1]);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.game().characteristics(swift).power, 2);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
}

#[test]
fn prowess_ignores_artifact_creatures_and_land_plays() {
    use crate::support::play::play_land;
    let mut s = five_color_setup(&["Monastery Swiftspear", "Juggernaut", "Abandon Attachments"]);
    let swift = s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    play_land(&mut s, "Mountain");
    assert!(s.game().state.stack_objects.is_empty());
    s.set_player_mana_pool(0, "4");
    cast(&mut s, "Juggernaut");
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert_eq!(s.game().characteristics(swift).pt(), (1, 2));

    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Abandon Attachments");
    settle(&mut s);
    assert_eq!(s.game().characteristics(swift).pt(), (2, 3));
}

#[test]
fn prowess_still_resolves_if_the_noncreature_spell_is_countered() {
    use crate::support::cards::counter_pending_spell;
    let mut s = five_color_setup(&[
        "Monastery Swiftspear",
        "Abandon Attachments",
        "Counterspell",
    ]);
    let swift = s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    s.set_player_mana_pool(0, "1U");
    let spell = cast(&mut s, "Abandon Attachments");
    s.set_player_mana_pool(1, "UU");
    counter_pending_spell(&mut s, spell, 1);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(s.game().characteristics(swift).pt(), (1, 2));
    settle(&mut s);
    assert_eq!(s.game().characteristics(swift).pt(), (2, 3));
}

/// The ten gain-lands enter tapped, gain 1 life as they enter and pay either
/// of their two colors, and no other.
#[test]
fn gain_lands_enter_tapped_gain_one_life_and_supply_either_color() {
    let lands = [
        ("Bloodfell Caves", "BR"),
        ("Blossoming Sands", "GW"),
        ("Dismal Backwater", "UB"),
        ("Jungle Hollow", "BG"),
        ("Rugged Highlands", "RG"),
        ("Scoured Barrens", "WB"),
        ("Swiftwater Cliffs", "UR"),
        ("Thornwood Falls", "GU"),
        ("Tranquil Cove", "WU"),
        ("Wind-Scarred Crag", "RW"),
    ];
    for (name, colors) in lands {
        tapped_dual_land_pays_either_color(name, colors, |s, _| {
            settle(s);
            s.assert_life(0, 21);
        });
    }
}

/// The clan tri-lands enter tapped and pay any one of their three colors.
#[test]
fn tri_lands_enter_tapped_and_supply_any_of_three_colors() {
    for (name, colors) in [
        ("Frontier Bivouac", "GUR"),
        ("Opulent Palace", "BGU"),
        ("Sandsteppe Citadel", "WBG"),
    ] {
        crate::support::play::tapped_dual_land_pays_either_color(name, colors, |_, _| {});
    }
}

// Morph (CR 702.37) and face-down spells (CR 708) through Grim Haruspex.
use crate::support::{
    game::Scenario,
    play::{cast_profile, cast_profiles},
};
use managym::{
    agent::{action::Action, observation::Observation},
    flow::event::GameEvent,
    state::{card::SpellProfile, game_object::ObjectId, zone::ZoneType},
    Game,
};

const HARUSPEX: &str = "Grim Haruspex";

fn hand_haruspex(s: &mut Scenario) -> ObjectId {
    crate::support::game::move_to_hand(s, HARUSPEX)
}

/// Cast Haruspex face down for {3} and leave the spell on the stack.
fn cast_face_down(s: &mut Scenario) -> ObjectId {
    let card = hand_haruspex(s);
    s.set_player_mana_pool(0, "3");
    cast_profile(s, card, SpellProfile::FaceDown);
    spend_colorless(s);
    s.game()
        .state
        .stack_objects
        .last()
        .and_then(|item| item.source_object())
        .unwrap()
}

fn face_down_haruspex(s: &mut Scenario) -> managym::state::game_object::PermanentId {
    let spell = cast_face_down(s);
    settle(s);
    let spell = crate::support::inspect::now(s, spell);
    s.game().state.permanent_of(spell).expect("entered")
}

fn turn_up(game: &mut Game) -> Option<usize> {
    game.action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| matches!(action, Action::TurnFaceUp { .. }))
}

fn turn_face_up(s: &mut Scenario) {
    s.set_player_mana_pool(0, "B");
    s.game_mut().scenario_refresh_priority().unwrap();
    let index = turn_up(s.game_mut()).expect("turn face up offered");
    s.step_action(index);
    while s.action_space().kind == ActionSpaceKind::PayOrNot {
        let pay = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. }))
            .expect("a payment");
        s.step_action(pay);
    }
}

#[test]
fn morph_is_castable_face_down_without_the_printed_colors() {
    let mut s = five_color_setup(&["Grim Haruspex"]);
    let card = hand_haruspex(&mut s);
    s.set_player_mana_pool(0, "3");
    assert_eq!(cast_profiles(&mut s, card), [SpellProfile::FaceDown]);
}

#[test]
fn morph_spell_and_permanent_are_nameless_two_twos_with_no_mana_value() {
    let mut s = five_color_setup(&[HARUSPEX]);
    let spell = cast_face_down(&mut s);
    assert_eq!(s.game().state[spell].name, "");
    let observed = Observation::new(s.game(), &[]);
    let row = observed.stack_objects[0].spell.as_ref().unwrap();
    assert_eq!(row.effective_mana_value, 0);
    settle(&mut s);
    let spell = crate::support::inspect::now(&s, spell);
    let permanent = s.game().state.permanent_of(spell).unwrap();
    let view = s.game().characteristics(permanent);
    assert_eq!((view.power, view.toughness), (2, 2));
    assert!(view.colors.is_empty());
    assert!(view.name.is_empty());
}

#[test]
fn morph_turns_face_up_for_its_morph_cost_without_using_the_stack() {
    let mut s = five_color_setup(&[HARUSPEX]);
    let permanent = face_down_haruspex(&mut s);
    turn_face_up(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    let view = s.game().characteristics(permanent);
    assert_eq!(view.name, HARUSPEX);
    assert_eq!((view.power, view.toughness), (3, 2));
}

#[test]
fn haruspex_draws_only_while_face_up_and_never_for_itself() {
    for face_up in [false, true] {
        let mut s = five_color_setup(&[HARUSPEX, "Gray Ogre", "Day of Judgment"]);
        let morph = face_down_haruspex(&mut s);
        let card = crate::support::inspect::card_of(&s, morph);
        if face_up {
            turn_face_up(&mut s);
        }
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hand = s.game().state.zones.size(ZoneType::Hand, PlayerId(0));
        s.set_player_mana_pool(0, "2WW");
        cast(&mut s, "Day of Judgment");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, card),
            Some(ZoneType::Graveyard)
        );
        let drawn = s.game().state.zones.size(ZoneType::Hand, PlayerId(0)) - hand;
        assert_eq!(drawn, usize::from(face_up), "face up: {face_up}");
    }
}

#[test]
fn only_its_controller_sees_which_card_a_face_down_spell_is() {
    let mut s = five_color_setup(&[HARUSPEX]);
    let spell = cast_face_down(&mut s);
    let definition = s.game().state[spell].retained_base().0;
    let physical = s.game().state[spell].id.0 as i32;
    let own = Observation::new(s.game(), &[]);
    let row = own.stack_objects[0].spell.as_ref().unwrap();
    assert_eq!(row.registry_key, definition.0 as i32);

    s.pass_priority();
    let theirs = Observation::new(s.game(), &[]);
    let row = theirs.stack_objects[0].spell.as_ref().unwrap();
    assert_eq!(row.registry_key, -1);
    assert_ne!(row.object_id, physical);
    assert!(!theirs.to_json().contains(HARUSPEX));
    assert_eq!(
        theirs.stack_objects[0].description.as_deref(),
        Some("Face-down spell")
    );
}

/// CR 708.9: the game ending reveals face-down spells and permanents.
#[test]
fn the_game_ending_reveals_face_down_spells_and_permanents() {
    for resolved in [false, true] {
        let mut s = five_color_setup(&[HARUSPEX]);
        let spell = cast_face_down(&mut s);
        let definition = s.game().state[spell].retained_base().0;
        if resolved {
            settle(&mut s);
        }
        s.game_mut().take_observation_events();
        s.game_mut().win_game(PlayerId(0));
        let revealed = s.game_mut().take_observation_events().iter().any(|event| {
            matches!(event, GameEvent::CardRevealed { definition: shown, .. }
                if Some(*shown) == definition.catalog_id())
        });
        assert!(revealed, "resolved: {resolved}");
    }
}

/// CR 708.8: turning face up keeps the same permanent, so a spell already
/// targeting it still does, and a face-down spell can't be turned up.
#[test]
fn turning_face_up_keeps_a_spell_targeting_the_permanent() {
    let mut s = five_color_setup(&[HARUSPEX, "Unsummon"]);
    let spell = cast_face_down(&mut s);
    s.set_player_mana_pool(0, "B");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(turn_up(s.game_mut()), None, "a spell can't be turned up");
    settle(&mut s);
    let spell = crate::support::inspect::now(&s, spell);
    let permanent = s.game().state.permanent_of(spell).unwrap();
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Unsummon");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(permanent)));
    spend_colorless(&mut s);
    turn_face_up(&mut s);
    assert_eq!(s.game().characteristics(permanent).name, HARUSPEX);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    assert!(s.game().state.permanents[permanent].is_none());
}

#[test]
fn bouncing_a_face_down_permanent_reveals_it() {
    let mut s = five_color_setup(&[HARUSPEX, "Unsummon"]);
    let target = face_down_haruspex(&mut s);
    let object = s.game().state.permanents[target].as_ref().unwrap().object;
    let definition = s.game().state[object].retained_base().0;
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Unsummon");
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(target)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.fixture_hand(0).get(&definition), Some(&1));
}

#[test]
fn a_sampled_world_backs_a_cast_face_down_object_only_with_a_morph_card() {
    for on_battlefield in [false, true] {
        let mut s = five_color_setup(&[HARUSPEX, "Gray Ogre", "Day of Judgment"]);
        if on_battlefield {
            face_down_haruspex(&mut s);
        } else {
            cast_face_down(&mut s);
        }
        for seed in 0..20 {
            let mut world = s.game().clone();
            world.determinize(PlayerId(1), seed).unwrap();
            let cards: Vec<_> = world
                .state
                .latest_objects()
                .filter(|(_, object)| object.is_face_down())
                .map(|(_, object)| object.retained_base().1.name.to_string())
                .collect();
            assert_eq!(cards, [HARUSPEX], "seed {seed}");
        }
    }
}

const PALM: &str = "Deflecting Palm";

/// Give `player` priority with a fresh copy of `name` and cast it.
fn respond(s: &mut Scenario, player: usize, name: &str) -> ObjectId {
    s.advance_until(
        |s| {
            s.action_space().kind == ActionSpaceKind::Priority
                && s.action_space().player == Some(PlayerId(player))
        },
        "no priority".into(),
    );
    let card = force_new_card_in_hand(s, player, name);
    s.set_player_mana_pool(player, "RWRR");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(s, card);
    top_spell(s).object
}

/// Resolve the top spell up to its source choice, then make it.
fn choose_source(s: &mut Scenario, source: ObjectId) {
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
        "no source choice".into(),
    );
    select_card(s, source);
}

/// Player 1's creature attacks and player 0 palms it before damage.
fn palm_the_attacker(s: &mut Scenario, attacker: PermanentId) {
    let source = crate::support::inspect::card_of(s, attacker);
    s.advance_until(
        |s| s.active_player() == 1 && s.action_space().kind == ActionSpaceKind::DeclareAttacker,
        "never attacked".into(),
    );
    attack_with(s, attacker);
    respond(s, 0, PALM);
    choose_source(s, source);
}

#[test]
fn deflecting_palm_turns_a_burn_spell_back_on_its_controller() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let palm = respond(&mut s, 1, PALM);
    choose_source(&mut s, bolt);
    settle(&mut s);
    for spell in [bolt, palm] {
        assert_eq!(
            crate::support::inspect::zone_of(&s, spell),
            Some(ZoneType::Graveyard)
        );
    }
    s.assert_life(1, 20);
    s.assert_life(0, 17);
}

#[test]
fn deflecting_palm_prevents_damage_to_you_but_not_your_blocker() {
    use crate::support::{
        inspect::permanent,
        play::{choose, pass_until},
    };
    use managym::{agent::action::Action, flow::turn::StepKind};

    for blocked in [false, true] {
        let mut s = five_color_setup(&[PALM, "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        palm_the_attacker(&mut s, ogre);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        choose(&mut s, |a| {
            matches!(a, Action::DeclareBlocker { blocker, attacker, .. }
            if *blocker == giant && *attacker == blocked.then_some(ogre))
        });
        s.advance_until(
            |s| s.current_step() == StepKind::EndOfCombat,
            "combat never ended".into(),
        );
        assert_eq!(permanent(&s, giant).damage, if blocked { 2 } else { 0 });
        s.assert_life(0, 20);
        s.assert_life(1, if blocked { 20 } else { 18 });
    }
}

#[test]
fn deflecting_palm_stops_only_the_next_damage_from_a_double_striker() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::DoubleStrike])),
    );
    // Granted for the attacking turn as well.
    s.advance_until(|s| s.active_player() == 1, "no turn".into());
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::DoubleStrike])),
    );
    palm_the_attacker(&mut s, ogre);
    s.advance_until(
        |s| s.current_step() == managym::flow::turn::StepKind::EndOfCombat,
        "combat never ended".into(),
    );
    s.assert_life(0, 18);
    s.assert_life(1, 18);
}

#[test]
fn deflecting_palm_offers_every_permanent_without_targeting() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Gigantic Big Bear"]);
    let scout = s.force_permanent_on_battlefield(1, "Gigantic Big Bear");
    let scout = crate::support::inspect::card_of(&s, scout);
    cast(&mut s, PALM);
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
        "no source choice".into(),
    );
    assert!(offered_cards(&s).contains(&scout), "hexproof is no bar");
}

#[test]
fn deflecting_palm_can_prevent_another_palms_damage() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let theirs = respond(&mut s, 1, PALM);
    respond(&mut s, 0, PALM);
    // Player 0's Palm resolves first and watches player 1's Palm.
    choose_source(&mut s, theirs);
    choose_source(&mut s, bolt);
    settle(&mut s);
    // Their Palm's 3 damage to player 0 is prevented and sent back.
    s.assert_life(0, 20);
    s.assert_life(1, 17);
}

#[test]
fn deflecting_palm_follows_a_chosen_permanent_spell_onto_the_battlefield() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Raging Goblin"]);
    s.advance_until(
        |s| s.active_player() == 1 && s.current_step() == managym::flow::turn::StepKind::Main,
        "no turn".into(),
    );
    let goblin = respond(&mut s, 1, "Raging Goblin");
    respond(&mut s, 0, PALM);
    choose_source(&mut s, goblin);
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::DeclareAttacker,
        "never attacked".into(),
    );
    let permanent = s.battlefield_permanents_named(1, "Raging Goblin")[0];
    attack_with(&mut s, permanent);
    s.advance_until(
        |s| s.current_step() == managym::flow::turn::StepKind::EndOfCombat,
        "combat never ended".into(),
    );
    s.assert_life(0, 20);
    s.assert_life(1, 19);
}

#[test]
fn deflecting_palm_expires_with_the_turn() {
    let mut s = five_color_setup(&["Deflecting Palm", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let source = crate::support::inspect::card_of(&s, ogre);
    cast(&mut s, "Deflecting Palm");
    choose_source(&mut s, source);
    settle(&mut s);
    s.advance_until(
        |s| s.active_player() == 1 && s.action_space().kind == ActionSpaceKind::DeclareAttacker,
        "never attacked".into(),
    );
    crate::support::play::attack_with(&mut s, ogre);
    s.advance_until(
        |s| s.current_step() == managym::flow::turn::StepKind::EndOfCombat,
        "combat never ended".into(),
    );
    s.assert_life(0, 18);
    s.assert_life(1, 20);
}

/// Two shields on one source: the player being damaged picks which applies.
#[test]
fn deflecting_palm_shields_let_the_damaged_player_order_them() {
    let mut s = five_color_setup(&["Deflecting Palm", "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    for _ in 0..2 {
        respond(&mut s, 1, "Deflecting Palm");
        choose_source(&mut s, bolt);
    }
    s.advance_until(
        |s| s.action_space().kind == ActionSpaceKind::Modal,
        "no replacement order".into(),
    );
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.action_space().actions.len(), 2);
    s.step_action(0);
    settle(&mut s);
    s.assert_life(1, 20);
    s.assert_life(0, 17);
}

#[test]
fn deflecting_palm_names_its_chosen_source_to_both_viewers() {
    let mut s = crate::support::game::five_color_setup(&[PALM, "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    respond(&mut s, 1, PALM);
    choose_source(&mut s, bolt);
    let observed = Observation::new(s.game(), &[]);
    let shields: Vec<_> = observed
        .agent
        .effects
        .iter()
        .chain(&observed.opponent.effects)
        .filter_map(|effect| effect.description.as_deref())
        .collect();
    assert_eq!(shields.len(), 1);
    assert!(
        shields[0].starts_with("The next time Lightning Bolt would deal damage"),
        "{shields:?}"
    );
}

#[test]
fn disdainful_stroke_only_targets_spells_with_mana_value_four_or_more() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Lightning Bolt", "Disdainful Stroke", "Craw Wurm"]);
    s.force_card_in_hand(1, "Disdainful Stroke");
    s.game_mut().scenario_refresh_priority().unwrap();
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    spend_colorless(&mut s);
    s.pass_priority();
    // The opponent holds Stroke, but Bolt has mana value one: no legal target.
    assert!(!crate::support::inspect::can_cast(
        &s,
        crate::support::inspect::find_owned_card_off_battlefield(&s, 1, "Disdainful Stroke")
    ));
    let _ = bolt;
}

#[test]
fn disdainful_stroke_counters_a_spell_with_mana_value_four() {
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Craw Wurm", "Disdainful Stroke"]);
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Disdainful Stroke");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    crate::support::play::cast_only(&mut s);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, wurm),
        Some(managym::state::zone::ZoneType::Graveyard)
    );
}

/// Dig Through Time: two of the top seven cards go to hand, the other five
/// to the bottom of the library.
#[test]
fn dig_through_time_takes_two_of_the_top_seven() {
    use crate::support::game::{five_color_unfunded_setup, pin_library_top};
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&[
        "Dig Through Time",
        "Forest",
        "Island",
        "Swamp",
        "Mountain",
        "Plains",
    ]);
    let top = pin_library_top(
        &mut s,
        0,
        &[
            "Forest", "Island", "Swamp", "Mountain", "Plains", "Forest", "Island",
        ],
    );
    s.set_player_mana_pool(0, "6UU");
    cast(&mut s, "Dig Through Time");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    select_card(&mut s, top[1]);
    select_card(&mut s, top[5]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[5]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
}

/// Delve pays only the generic {6}: with {U}{U} floating, six graveyard
/// cards fund Dig Through Time and a seventh stays. Delve changes what is
/// paid, not the spell's mana value (CR 702.66a, 202.3).
#[test]
fn dig_through_time_delve_exiles_at_most_its_generic_cost_and_keeps_mana_value() {
    use crate::support::game::{five_color_unfunded_setup, plant_in_graveyard};
    use crate::support::inspect::{can_cast, now};
    use managym::state::{
        payment::{How, Toward},
        player::ManaPayment,
        zone::ZoneType,
    };
    let mut s = five_color_unfunded_setup(&[
        "Dig Through Time",
        "Hill Giant",
        "Gray Ogre",
        "Savannah Lions",
        "Llanowar Elves",
        "Wall of Stone",
        "Forest",
        "Island",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "UU");
    let dig = force_new_card_in_hand(&mut s, 0, "Dig Through Time");
    let names = [
        "Hill Giant",
        "Gray Ogre",
        "Savannah Lions",
        "Llanowar Elves",
        "Wall of Stone",
        "Forest",
        "Island",
    ];
    let graveyard: Vec<_> = names
        .into_iter()
        .map(|name| {
            let card = plant_in_graveyard(&mut s, 0, name);
            now(&s, card)
        })
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, dig));
    cast_card(&mut s, dig);
    for card in &graveyard[..6] {
        select_card(&mut s, *card);
    }
    let spell = top_spell(&s);
    assert_eq!(
        spell.spent.contributed(How::Exiled, Toward::Delve).count(),
        6
    );
    assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 8);
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
}

#[test]
fn clever_impersonator_copies_nonland_permanents_without_targeting() {
    use crate::support::{
        inspect::{offered_targets, permanent_of},
        play::resolve_top,
    };
    let mut s = five_color_setup(&[
        "Clever Impersonator",
        "Ajani, Caller of the Pride",
        "Sol Ring",
    ]);
    let ajani = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    crate::support::game::set_counters(
        &mut s,
        ajani,
        managym::state::permanent::CounterKind::Loyalty,
        8,
    );
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(1, "Forest");
    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    assert_eq!(offered_targets(&s).len(), 2);
    let mut declined = s.clone();
    settle(&mut declined);
    assert!(permanent_of(&declined, spell).is_none());
    assert!(s.choose_target(Target::Permanent(ajani)));
    settle(&mut s);
    let copy = permanent_of(&s, spell).unwrap();
    assert_eq!(
        s.game().characteristics(copy).name,
        "Ajani, Caller of the Pride"
    );
    assert_eq!(
        crate::support::inspect::permanent(&s, copy)
            .counters
            .get(managym::state::permanent::CounterKind::Loyalty),
        4
    );
    s.set_player_mana_pool(0, "2UU");
    let duplicate = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(copy)));
    assert_eq!(s.action_space().kind, ActionSpaceKind::LegendRule);
    let newest = permanent_of(&s, duplicate).unwrap();
    assert_eq!(
        crate::support::inspect::permanent(&s, newest)
            .counters
            .get(managym::state::permanent::CounterKind::Loyalty),
        4
    );
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Ajani, Caller of the Pride")
            .len(),
        1
    );
}

#[test]
fn clever_impersonator_copies_token_characteristics_and_copied_entry_abilities() {
    use crate::support::{
        inspect::{permanent_of, tapped},
        play::resolve_top,
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Clever Impersonator", "Balamb T-Rexaur"]);
    let token = s
        .game_mut()
        .create_token("token.goblin_1_1_r", PlayerId(1))
        .unwrap();
    let trex = s.force_permanent_on_battlefield(1, "Balamb T-Rexaur");
    for (model, name, expected_life) in [(token, "Goblin Token", 20), (trex, "Balamb T-Rexaur", 23)]
    {
        s.set_player_mana_pool(0, "2UU");
        let spell = cast(&mut s, "Clever Impersonator");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(model)));
        settle(&mut s);
        let copy = permanent_of(&s, spell).unwrap();
        assert_eq!(s.game().characteristics(copy).name, name);
        assert!(!tapped(&s, copy));
        assert!(s
            .game()
            .state
            .card_of(s.game().permanent_object(copy).unwrap())
            .is_some());
        s.assert_life(0, expected_life);
    }
}

#[test]
fn clever_impersonator_cannot_copy_a_simultaneous_entrant() {
    use crate::support::{game::move_from_library, play::resolve_top};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Clever Impersonator",
        "Gray Ogre",
        "Rise of the Dark Realms",
    ]);
    move_from_library(&mut s, 0, "Clever Impersonator", ZoneType::Graveyard);
    move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    s.set_player_mana_pool(0, "7BB");
    cast(&mut s, "Rise of the Dark Realms");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Clever Impersonator")
        .is_empty());
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
}

#[test]
fn clever_impersonator_copies_a_copy_and_uses_its_own_entry_choices() {
    use crate::support::{
        inspect::{observed, permanent_of},
        play::{choose_mode, resolve_top},
    };
    let mut s = five_color_setup(&["Clever Impersonator", "Voice of All"]);
    s.set_player_mana_pool(0, "2WW");
    let original = cast(&mut s, "Voice of All");
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    let mut model = permanent_of(&s, original).unwrap();
    for (color, protection) in [(1, "blue"), (2, "black")] {
        s.set_player_mana_pool(0, "2UU");
        let spell = cast(&mut s, "Clever Impersonator");
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(model)));
        choose_mode(&mut s, color);
        model = permanent_of(&s, spell).unwrap();
        assert_eq!(s.game().characteristics(model).name, "Voice of All");
        assert_eq!(observed(&s, model).protection_from, [protection]);
    }
}

#[test]
fn clever_impersonator_and_its_set_base_pt_copies_read_x_as_zero() {
    use crate::support::{
        inspect::permanent_of,
        play::{choose_mode, resolve_top},
    };
    let mut s = five_color_setup(&["Clever Impersonator", "Triceraton Commander", "Saw in Half"]);
    s.set_player_mana_pool(0, "2WW");
    let commander_spell = cast(&mut s, "Triceraton Commander");
    choose_mode(&mut s, 1);
    settle(&mut s);
    let commander = permanent_of(&s, commander_spell).unwrap();
    assert_eq!(
        s.battlefield_permanents_named(0, "Dinosaur Soldier Token")
            .len(),
        1
    );

    s.set_player_mana_pool(0, "2UU");
    let copy_spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(commander)));
    settle(&mut s);
    let copy = permanent_of(&s, copy_spell).unwrap();
    assert_eq!(s.game().characteristics(copy).name, "Triceraton Commander");
    assert_eq!(
        s.battlefield_permanents_named(0, "Dinosaur Soldier Token")
            .len(),
        1
    );

    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Saw in Half");
    assert!(s.choose_target(Target::Permanent(commander)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Triceraton Commander")
            .len(),
        3
    );
    assert_eq!(
        s.battlefield_permanents_named(0, "Dinosaur Soldier Token")
            .len(),
        1
    );
}

#[test]
fn clever_impersonator_copying_an_aura_picks_its_own_host() {
    use crate::support::{
        inspect::{permanent, permanent_of},
        play::resolve_top,
    };
    use managym::state::game_object::AttachmentTarget;
    let mut s = five_color_setup(&[
        "Clever Impersonator",
        "Pacifism",
        "Gray Ogre",
        "Runeclaw Bear",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
    s.set_player_mana_pool(0, "1W");
    let aura = cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let model = permanent_of(&s, aura).unwrap();
    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(model)));
    assert!(s.choose_target(Target::Permanent(bear)));
    settle(&mut s);
    let copied_aura = permanent_of(&s, spell).unwrap();
    assert_eq!(s.game().characteristics(copied_aura).name, "Pacifism");
    assert!(
        matches!(permanent(&s, copied_aura).attached_to, Some(AttachmentTarget::Permanent(id)) if Some(id) == s.game().permanent_object(bear))
    );
}

#[test]
fn clever_impersonator_returning_attacking_can_enter_as_a_planeswalker() {
    use crate::support::{
        game::{combat_priority_setup, move_from_library, set_counters},
        inspect::{permanent, permanent_of},
        play::{activate, attack_with, pass_until},
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = combat_priority_setup(&[
        "Clever Impersonator",
        "Olivia, Crimson Bride",
        "Ajani, Caller of the Pride",
    ]);
    let olivia = s.force_permanent_on_battlefield(0, "Olivia, Crimson Bride");
    let ajani = s.force_permanent_on_battlefield(1, "Ajani, Caller of the Pride");
    set_counters(&mut s, ajani, CounterKind::Loyalty, 8);
    let grave = move_from_library(&mut s, 0, "Clever Impersonator", ZoneType::Graveyard);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, olivia);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::GraveyardCard(grave)));
    }
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ajani)));
    let walker = permanent_of(&s, grave).unwrap();
    assert!(permanent(&s, walker).tapped);
    assert!(!permanent(&s, walker).attacking);
    assert_eq!(permanent(&s, walker).counters.get(CounterKind::Loyalty), 4);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 17);
    activate(&mut s, walker, 0);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(olivia)));
    }
    settle(&mut s);
    assert_eq!(permanent(&s, walker).counters.get(CounterKind::Loyalty), 5);
}

#[test]
fn clever_impersonator_stays_in_exile_when_its_copied_saga_would_return_transformed() {
    use crate::support::{
        game::set_counters,
        inspect::{permanent_of, zone_of},
        play::resolve_top,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Clever Impersonator", "The Legend of Kuruk"]);
    let saga = s.force_permanent_on_battlefield(1, "The Legend of Kuruk");
    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(saga)));
    settle(&mut s);
    let copy = permanent_of(&s, spell).unwrap();
    set_counters(&mut s, copy, CounterKind::Lore, 2);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    settle(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
    assert!(s.game().permanent_object(saga).is_some());
}

#[test]
fn clever_impersonator_names_its_own_creature_type_for_copied_triggers() {
    use crate::support::{
        inspect::permanent_of,
        play::{choose_entry_value, enter_and_settle, resolve_top},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Clever Impersonator", "Roaming Throne", "Wall of Omens"]);
    s.set_player_mana_pool(0, "4");
    let original = cast(&mut s, "Roaming Throne");
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Golem");
    let model = permanent_of(&s, original).unwrap();

    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(model)));
    choose_entry_value(&mut s, "Wall");
    let copy = permanent_of(&s, spell).unwrap();
    assert!(s.game().characteristics(copy).has_subtype("Wall"));
    assert!(!s.game().characteristics(model).has_subtype("Wall"));

    s.set_player_mana_pool(0, "1W");
    enter_and_settle(&mut s, "Wall of Omens");
    s.assert_zone_size(0, ZoneType::Hand, 2);
}

#[test]
fn clever_impersonator_copied_entry_trigger_targets_with_its_new_controller() {
    use crate::support::{
        inspect::{permanent_of, zone_of},
        play::resolve_top,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Clever Impersonator",
        "Banisher Priest",
        "Gray Ogre",
        "Runeclaw Bear",
    ]);
    let priest = s.force_permanent_on_battlefield(1, "Banisher Priest");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(1, "Runeclaw Bear");
    let target = s.game().permanent_object(bear).unwrap();

    s.set_player_mana_pool(0, "2UU");
    let spell = cast(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(priest)));
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(bear)));
    settle(&mut s);
    assert!(permanent_of(&s, spell).is_some());
    assert_eq!(zone_of(&s, target), Some(ZoneType::Exile));
}

fn crackling_doom_setup(opponent: &[&str]) -> (crate::support::game::Scenario, Vec<PermanentId>) {
    let mut s = five_color_setup(&["Crackling Doom", "Gray Ogre", "Hill Giant", "Comeuppance"]);
    let board = opponent
        .iter()
        .map(|name| s.force_permanent_on_battlefield(1, name))
        .collect();
    (s, board)
}

fn cast_crackling_doom(s: &mut crate::support::game::Scenario) {
    cast(s, "Crackling Doom");
    spend_colorless(s);
    s.pass_priority();
    s.pass_priority();
}

/// One greatest-power creature is sacrificed without a choice, and the
/// opponent also takes 2 damage (CR 101.4).
#[test]
fn crackling_doom_sacrifices_the_unique_greatest_power_creature() {
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;
    let (mut s, board) = crackling_doom_setup(&["Gray Ogre", "Hill Giant"]);
    let (ogre, giant) = (
        crate::support::inspect::card_of(&s, board[0]),
        crate::support::inspect::card_of(&s, board[1]),
    );
    let life = s.life(1);
    cast_crackling_doom(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    s.assert_life(1, life - 2);
}

/// Tied greatest power: the opponent chooses among exactly the tied creatures.
#[test]
fn crackling_doom_offers_only_the_creatures_tied_for_greatest_power() {
    use crate::support::inspect::{card_of, zone_of};
    use managym::state::zone::ZoneType;
    let (mut s, board) = crackling_doom_setup(&["Gray Ogre", "Hill Giant", "Hill Giant"]);
    let ids: Vec<_> = board.iter().map(|&p| card_of(&s, p)).collect();
    cast_crackling_doom(&mut s);
    assert_eq!(s.action_space().player.unwrap().0, 1);
    let mut offered = crate::support::inspect::offered_cards_with_aliases(&s);
    offered.sort();
    let mut tied = vec![ids[1], ids[2]];
    tied.sort();
    assert_eq!(offered, tied);
    select_card(&mut s, ids[2]);
    settle(&mut s);
    // Identical giants are interchangeable choices: exactly one is gone.
    let gone = [ids[1], ids[2]]
        .into_iter()
        .filter(|&id| zone_of(&s, id) == Some(ZoneType::Graveyard))
        .count();
    assert_eq!(gone, 1);
    assert_eq!(zone_of(&s, ids[0]), Some(ZoneType::Battlefield));
}

/// Greatest power can be negative: -1 beats -2.
#[test]
fn crackling_doom_compares_negative_powers() {
    use crate::support::inspect::{card_of, zone_of};
    use managym::state::zone::ZoneType;
    let (mut s, board) = crackling_doom_setup(&["Gray Ogre", "Hill Giant"]);
    until_end_of_turn(
        &mut s,
        board[0],
        Modification::ModifyPt {
            power: -3,
            toughness: 5,
        },
    );
    until_end_of_turn(
        &mut s,
        board[1],
        Modification::ModifyPt {
            power: -5,
            toughness: 5,
        },
    );
    let (ogre, giant) = (card_of(&s, board[0]), card_of(&s, board[1]));
    cast_crackling_doom(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
}

/// The sacrifice does not target: hexproof does not save the creature
/// (2014-09-20 ruling).
#[test]
fn crackling_doom_ignores_hexproof() {
    use crate::support::inspect::{card_of, zone_of};
    use managym::state::zone::ZoneType;
    let (mut s, board) = crackling_doom_setup(&["Gray Ogre", "Hill Giant"]);
    until_end_of_turn(
        &mut s,
        board[1],
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    let giant = card_of(&s, board[1]);
    cast_crackling_doom(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
}

#[test]
fn mantis_rider_has_flying_vigilance_and_haste() {
    use crate::support::{game::five_color_setup, inspect::keywords};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Mantis Rider"]);
    let rider = s.force_permanent_on_battlefield(0, "Mantis Rider");
    let k = keywords(&s, rider);
    assert!(k.has(Keyword::Flying) && k.has(Keyword::Vigilance) && k.has(Keyword::Haste));
}

#[test]
fn siege_rhino_drains_three_on_entering() {
    use crate::support::{game::five_color_setup, inspect::keywords, play::enter_and_settle};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Siege Rhino"]);
    let rhino = enter_and_settle(&mut s, "Siege Rhino");
    s.assert_life(0, 23);
    s.assert_life(1, 17);
    let id = crate::support::inspect::permanent_named(&s, "Siege Rhino");
    let _ = rhino;
    assert!(keywords(&s, id).has(Keyword::Trample));
}

/// The sacrifice does not depend on the damage being dealt: with the damage to
/// the opponent prevented (Comeuppance in response), the greatest-power
/// creature is still sacrificed (2014-09-20 ruling).
#[test]
fn crackling_doom_sacrifices_even_when_its_damage_is_prevented() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{card_of, zone_of},
        play::cast_card,
    };
    use managym::state::zone::ZoneType;
    let (mut s, board) = crackling_doom_setup(&["Gray Ogre", "Hill Giant"]);
    let giant = card_of(&s, board[1]);
    let shield = force_new_card_in_hand(&mut s, 1, "Comeuppance");
    cast(&mut s, "Crackling Doom");
    spend_colorless(&mut s);
    s.pass_priority();
    s.set_player_mana_pool(1, "3W");
    cast_card(&mut s, shield);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Graveyard));
    s.assert_life(1, 20);
}

/// Treasure Cruise: delve pays its generic {7} from the graveyard, then the
/// spell draws three.
#[test]
fn treasure_cruise_delves_seven_cards_and_draws_three() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{hand, now},
        play::{cast_card, resolve_top, select_card},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Treasure Cruise", "Hill Giant", "Forest"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "U");
    let cruise = force_new_card_in_hand(&mut s, 0, "Treasure Cruise");
    let graveyard: Vec<_> = (0..7)
        .map(|i| {
            let card =
                plant_in_graveyard(&mut s, 0, if i % 2 == 0 { "Hill Giant" } else { "Forest" });
            now(&s, card)
        })
        .collect();
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, cruise);
    for card in &graveyard {
        select_card(&mut s, *card);
    }
    resolve_top(&mut s);
    assert_eq!(hand(&s, 0).len(), 3);
    s.assert_zone_size(0, ZoneType::Exile, 7);
}

#[allow(unused_imports)]
mod murderous_cut_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    #[test]
    fn murderous_cut_delves_the_graveyard_to_destroy_a_creature() {
        let mut s = five_color_unfunded_setup(&["Murderous Cut", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Murderous Cut");
        // Delve (CR 702.66) pays costs, it never lowers the mana value.
        assert_eq!(s.game().state[card].mana_value_with_x(0), 5);
        for _ in 0..3 {
            plant_in_graveyard(&mut s, 0, "Gray Ogre");
        }
        s.set_player_mana_pool(0, "1B");
        cast_card(&mut s, card);
        let _ = ogre;
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }
}

mod become_immense {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::pt_modifications,
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::state::game_object::Target;

    #[test]
    fn gives_plus_six_plus_six_and_keeps_its_mana_value() {
        let mut s = five_color_setup(&["Become Immense", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spell = force_new_card_in_hand(&mut s, 0, "Become Immense");
        assert_eq!(s.game().state[spell].mana_value_with_x(0), 6);
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(ogre)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(pt_modifications(&s, ogre), (6, 6));
    }
}

/// Raid — Bloodsoaked Champion returns from the graveyard only after its
/// controller attacked this turn.
#[test]
fn bloodsoaked_champion_returns_only_after_attacking() {
    use crate::support::game::{clear_summoning_sickness, plant_in_graveyard};
    use crate::support::inspect::{can_activate_card, zone_of};
    use crate::support::play::{activate_card, pay_rest, resolve_top};
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Bloodsoaked Champion", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let card = plant_in_graveyard(&mut s, 0, "Bloodsoaked Champion");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate_card(&s, card), "no attack yet");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "1B");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, card), "attacked this turn");
    activate_card(&mut s, card, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        zone_of(&s, card).map(|z| z == ZoneType::Battlefield),
        Some(true)
    );
}

#[test]
fn defiant_strike_gives_plus_one_power_and_draws() {
    use crate::support::{
        game::five_color_setup,
        inspect::pt_modifications,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Defiant Strike", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Defiant Strike");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(pt_modifications(&s, ogre), (1, 0));
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}

/// [2020-06-23] If the target is illegal on resolution, nothing happens and no card is drawn.
#[test]
fn defiant_strike_with_an_illegal_target_does_not_draw() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Defiant Strike", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Defiant Strike");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.game_mut().move_object(card, ZoneType::Graveyard);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library);
}

#[test]
fn stubborn_denial_cannot_target_a_creature_spell() {
    use crate::support::{game::move_to_hand, play::castable};

    let mut s = five_color_setup(&["Gray Ogre", "Stubborn Denial"]);
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    let denial = move_to_hand(&mut s, "Stubborn Denial");
    assert!(!castable(&mut s, denial));
}

#[test]
fn stubborn_denial_checks_ferocious_on_resolution_before_offering_payment() {
    use crate::support::{
        inspect::zone_of,
        play::{pay_rest, resolve_top},
    };
    use managym::{agent::action::ActionType, state::zone::ZoneType};

    let mut s = five_color_setup(&[
        "Sol Ring",
        "Stubborn Denial",
        "Craw Wurm",
        "Llanowar Elves",
        "Giant Growth",
    ]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    let elves = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let denial = force_new_card_in_hand(&mut s, 1, "Stubborn Denial");
    cast(&mut s, "Sol Ring");
    spend_colorless(&mut s);
    let ring = top_spell(&s).object;
    s.set_player_mana_pool(0, "1");
    s.pass_priority();
    cast_card(&mut s, denial);
    assert!(s.choose_target(Target::StackSpell(ring)));
    pay_rest(&mut s);

    // Only the Denial controller's creatures count. The Ring controller can pay.
    let mut ordinary = s.clone();
    resolve_top(&mut ordinary);
    assert_eq!(ordinary.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(ordinary.action_space().player, Some(PlayerId(0)));
    let mut declined = ordinary.clone();
    assert!(declined.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut declined);
    assert_eq!(zone_of(&declined, ring), Some(ZoneType::Graveyard));
    assert!(ordinary.take_action_by_type(ActionType::PayCost));
    settle(&mut ordinary);
    assert_eq!(zone_of(&ordinary, ring), Some(ZoneType::Battlefield));
    assert_eq!(ordinary.game().state.players[0].mana_pool.total(), 0);

    // A response brings the Elves to exactly four power.
    let growth = force_new_card_in_hand(&mut s, 1, "Giant Growth");
    cast_card(&mut s, growth);
    assert!(s.choose_target(Target::Permanent(elves)));
    resolve_top(&mut s);
    assert_eq!(s.game().characteristics(elves).power, 4);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}
