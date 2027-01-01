//! Type lines and single creature-type choices (CR 205, 302.3 and 305.5).

use crate::support::{
    game::five_color_setup,
    inspect::{library_card, permanent_of},
    play::{cast, choose_entry_value, resolve_top, spend_colorless},
};
use managym::state::card::{CardType, CardTypes, PrintedCharacteristics};

#[test]
fn cr_205_3b_302_3_305_5_subtypes_are_separate_entries() {
    let s = five_color_setup(&["Trusty Boomerang"]);
    let mountain = &s.game().state[library_card(&s, 0, "Mountain")];
    let equipment = &s.game().state[library_card(&s, 0, "Trusty Boomerang")];
    let goblin_wizard = PrintedCharacteristics {
        types: CardTypes::new([CardType::Creature]),
        subtypes: vec!["Goblin".into(), "Wizard".into()],
        ..Default::default()
    };
    assert!(mountain.types.is_land() && mountain.has_subtype("Mountain"));
    assert!(mountain.creature_types().is_empty());
    let creature_types = goblin_wizard.creature_types();
    assert!(goblin_wizard.types.is_creature());
    assert!(creature_types.contains("Goblin") && creature_types.contains("Wizard"));
    assert!(!creature_types.contains("Goblin Wizard"));
    assert!(equipment.types.is_artifact() && equipment.has_subtype("Equipment"));
    assert!(equipment.creature_types().is_empty());
}

#[test]
fn cr_205_3e_choose_one_actual_creature_type() {
    let mut s = five_color_setup(&["Adaptive Automaton"]);
    let card = cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    resolve_top(&mut s);

    let mut choices = Vec::new();
    let mut scopes = vec![s.clone()];
    while let Some(scope) = scopes.pop() {
        let frame = scope.game().semantic_decision_frame().unwrap();
        for (index, offer) in frame.offers.iter().enumerate() {
            if let Some(choice) = offer.label.strip_prefix("Choose ") {
                choices.push(choice.to_owned());
            } else {
                assert!(offer.label.starts_with("Types "));
                let mut child = scope.clone();
                child.step_action(index);
                scopes.push(child);
            }
        }
    }
    for name in [
        "Merfolk Wizard",
        "artifact",
        "legendary",
        "opponent",
        "Swamp",
        "truck",
        "Food",
        "Shrine",
        "Vehicle",
    ] {
        assert!(!choices
            .iter()
            .any(|choice| choice.eq_ignore_ascii_case(name)));
    }
    for name in ["Merfolk", "Wizard", "Construct", "Dwarf", "Warrior"] {
        assert!(choices.iter().any(|choice| choice == name));
        let mut branch = s.clone();
        choose_entry_value(&mut branch, name);
        let permanent = permanent_of(&branch, card).unwrap();
        assert!(branch.game().characteristics(permanent).has_subtype(name));
    }
}

#[test]
fn cr_205_3d_702_73a_noncreature_with_changeling_has_no_creature_types() {
    use crate::support::{
        game::move_to_hand,
        inspect::visible_permanent,
        play::{activate, cast_card, pay_rest, settle},
    };
    use managym::{
        agent::{action::ActionSpaceKind, observation::Observation},
        state::player::ManaPayment,
        state::{
            card::{Keyword, Keywords},
            game_object::{PlayerId, Target},
        },
    };

    let mut face = PrintedCharacteristics {
        types: CardTypes::new([CardType::Land]),
        keywords: Keywords::of(&[Keyword::Changeling]),
        ..Default::default()
    };
    assert!(!face.has_all_creature_types());
    assert!(face.creature_types().is_empty());
    assert!(!face.has_subtype("Elf"));
    face.types.types.insert(CardType::Creature);
    assert!(face.has_all_creature_types());
    assert!(face.creature_types().is_all());

    // Animate Soulstone Sanctuary, then have Omni-Changeling enter as a copy
    // of it with changeling. Under CR 707.2 the copy is a noncreature Land
    // with Changeling, so CR 205.3d gives it no creature types and debug
    // `assert_finished` must agree with `build_source_seed`.
    let mut s = five_color_setup(&["Omni-Changeling", "Soulstone Sanctuary"]);
    let sanctuary = s.force_permanent_on_battlefield(0, "Soulstone Sanctuary");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "4");
    activate(&mut s, sanctuary, 0);
    settle(&mut s);
    assert!(s.game().characteristics(sanctuary).is_creature());

    let omni = move_to_hand(&mut s, "Omni-Changeling");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, omni);
    pay_rest(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(sanctuary)));
    settle(&mut s);

    let copy = permanent_of(&s, omni).expect("copy stays on the battlefield as a Land");
    let view = s.game().characteristics(copy);
    assert!(view.is_land() && !view.is_creature());
    assert!(!view.has_all_creature_types());
    assert!(view.creature_types.is_empty());

    // All creature types includes Ally, but not the spell type Lesson (CR 205.3).
    let observation = Observation::for_player(s.game(), PlayerId(1));
    let animated = visible_permanent(s.game(), &observation, sanctuary);
    assert!(animated.is_ally && !animated.is_lesson);
    let land = visible_permanent(s.game(), &observation, copy);
    assert!(!land.is_ally && !land.is_lesson);
}

#[test]
fn cr_205_3d_removing_a_type_removes_its_subtypes() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Dryad Arbor", "Colossus Hammer"]);
    let arbor = s.force_permanent_on_battlefield(0, "Dryad Arbor");
    let hammer = s.force_permanent_on_battlefield(0, "Colossus Hammer");
    assert!(s.game().characteristics(arbor).has_subtype("Forest"));
    assert!(s.game().characteristics(hammer).has_subtype("Equipment"));

    until_end_of_turn(
        &mut s,
        arbor,
        Modification::RemoveTypes(vec![CardType::Land]),
    );
    until_end_of_turn(
        &mut s,
        hammer,
        Modification::RemoveTypes(vec![CardType::Artifact]),
    );

    let view = s.game().characteristics(arbor);
    assert!(view.is_creature() && view.has_subtype("Dryad"));
    assert!(!view.is_land() && !view.has_subtype("Forest"));
    let view = s.game().characteristics(hammer);
    assert!(!view.types.is_artifact() && !view.has_subtype("Equipment"));
}

#[test]
fn cr_205_3d_removing_kindred_clears_creature_types_before_animation() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Firdoch Core"]);
    let core = s.force_permanent_on_battlefield(0, "Firdoch Core");
    assert!(s.game().characteristics(core).creature_types.is_all());
    let remove_kindred = Modification::RemoveTypes(vec![CardType::Kindred]);

    let mut creature = s.clone();
    until_end_of_turn(&mut creature, core, Modification::BecomeCreature);
    until_end_of_turn(&mut creature, core, remove_kindred.clone());
    assert!(creature
        .game()
        .characteristics(core)
        .creature_types
        .is_all());

    until_end_of_turn(&mut s, core, remove_kindred);
    assert!(s.game().characteristics(core).creature_types.is_empty());
    until_end_of_turn(&mut s, core, Modification::BecomeCreature);
    let view = s.game().characteristics(core);
    assert!(view.is_creature());
    assert!(view.creature_types.is_empty());
    assert!(!view.has_subtype("Shapeshifter"));
}

#[test]
fn cr_205_3e_listed_creature_types_offer_only_printed_names_in_order() {
    use managym::state::card::{ReplacementEffect, ValueChoiceKind};

    let mut s = five_color_setup(&["Adaptive Automaton"]);
    let card = cast(&mut s, "Adaptive Automaton");
    spend_colorless(&mut s);
    let spell = crate::support::inspect::now(&s, card);
    s.game_mut().state[spell].replacement_effects = vec![ReplacementEffect::AsEntersChoose {
        kind: ValueChoiceKind::CreatureTypes(vec!["Human", "Merfolk", "Goblin"]),
        look_at_opponent_hand: false,
    }];
    resolve_top(&mut s);
    let frame = s.game().semantic_decision_frame().unwrap();
    let labels: Vec<_> = frame
        .offers
        .iter()
        .map(|offer| offer.label.as_str())
        .collect();
    assert_eq!(labels, ["Choose Human", "Choose Merfolk", "Choose Goblin"]);
    choose_entry_value(&mut s, "Merfolk");
    let permanent = permanent_of(&s, card).unwrap();
    assert!(s.game().characteristics(permanent).has_subtype("Merfolk"));
    assert!(!s.game().characteristics(permanent).has_subtype("Human"));
}
