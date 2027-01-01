//! Tempest card behavior.

#[test]
fn goblin_bombardment_sacrifices_before_dealing_damage() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{card_of, zone_of},
        play::{activate, select_card, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_unfunded_setup(&["Goblin Bombardment", "Gray Ogre", "Hill Giant"]);
    let enchantment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let fodder = card_of(&s, giant);
    activate(&mut s, enchantment, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_card(&mut s, fodder);
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
    assert!(s.game().state.permanents[ogre].is_some());
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 19);
}

#[test]
fn cr_707_4_shapeshifter_keeps_giant_growth_when_it_changes_copy() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};

    let mut s = five_color_setup(&["Unstable Shapeshifter", "Giant Growth", "Hill Giant"]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    let object = card_of(&s, shifter);
    s.set_player_mana_pool(0, "3GR");
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(shifter)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(shifter).pt(), (3, 4));
    cast(&mut s, "Hill Giant");
    settle(&mut s);
    let view = s.game().characteristics(shifter);
    assert_eq!(view.name, "Hill Giant");
    assert_eq!(view.pt(), (6, 6));
    assert_eq!(card_of(&s, shifter), object);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(shifter).pt(), (3, 3));
}

#[test]
fn cr_707_9a_clone_inherits_shapeshifters_retained_trigger() {
    use crate::support::{
        game::five_color_setup,
        inspect::{permanent, permanent_of},
        play::{cast, choose_entry_value, resolve_top, settle},
    };
    use managym::state::{game_object::Target, mana::Color, permanent::ValueChoice};

    let mut s = five_color_setup(&[
        "Unstable Shapeshifter",
        "Quirion Elves",
        "Clone",
        "Hill Giant",
    ]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    s.set_player_mana_pool(0, "1G");
    cast(&mut s, "Quirion Elves");
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Blue");
    settle(&mut s);
    assert_eq!(s.game().characteristics(shifter).name, "Quirion Elves");
    assert!(permanent(&s, shifter).chosen.is_none());

    s.set_player_mana_pool(0, "3U");
    let clone = cast(&mut s, "Clone");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(shifter)));
    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    let clone = permanent_of(&s, clone).expect("Clone entered");
    assert_eq!(s.game().characteristics(clone).name, "Quirion Elves");
    assert_eq!(
        permanent(&s, clone).chosen.as_deref(),
        Some(&ValueChoice::Color(Color::Red))
    );

    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Hill Giant");
    settle(&mut s);
    assert_eq!(s.game().characteristics(clone).name, "Hill Giant");
}

#[test]
fn foundations_spell_overrun() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Overrun", "Hill Giant"]);
    let subject = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Overrun");
    settle(&mut s);
    assert_eq!(s.game().characteristics(subject).pt(), (6, 6));
    assert!(s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Trample));
    let late = s.force_permanent_on_battlefield(0, "Hill Giant");
    assert_ne!(late, subject);
    assert_eq!(s.game().characteristics(late).pt(), (3, 3));
    assert!(!s
        .game()
        .characteristics(late)
        .keywords
        .has(Keyword::Trample));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(subject).pt(), (3, 3));
    assert!(!s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Trample));
}

#[test]
fn cr_701_23c_lobotomy_searches_an_empty_hands_owner_without_a_name() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_top},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        flow::{decision::Decision, event::GameEvent},
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let caster = PlayerId(0);
    let owner = PlayerId(1);
    let mut s = five_color_setup(&["Lobotomy", "Gray Ogre"]);
    let library_before = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, owner)
        .to_vec();
    s.assert_zone_size(1, ZoneType::Hand, 0);
    s.set_player_mana_pool(0, "2UB");
    cast(&mut s, "Lobotomy");
    assert!(s.choose_target(Target::Player(owner)));
    resolve_top(&mut s);
    let suspended = s.game().state.suspended_decision.as_ref().unwrap();
    assert!(matches!(
        suspended.decision,
        Decision::SearchNamed {
            player,
            owner: searched_owner,
            name: None,
            ..
        } if player == caster && searched_owner == owner
    ));
    let observation = Observation::for_player(s.game(), caster);
    assert_eq!(
        observation
            .opponent_cards
            .iter()
            .filter(|card| card.zone == ZoneType::Library)
            .count(),
        library_before.len()
    );
    assert!(matches!(
        &s.action_space().actions[..],
        [Action::Decline { .. }]
    ));
    s.step_action(0);
    assert!(
        !s.drain_events()
            .iter()
            .any(|event| matches!(event, GameEvent::LibrarySearched { .. })),
        "neither player searched their own library"
    );

    let library_after = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, owner)
        .to_vec();
    assert_ne!(library_after, library_before);
    assert_eq!(library_after.len(), library_before.len());
    s.assert_zone_size(1, ZoneType::Exile, 0);
}

#[test]
fn lobotomy_chooses_one_name_and_requires_only_public_matches() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::{card_of, offered_cards, zone_of},
        play::{cast, choose, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Lobotomy", "Gray Ogre", "Hill Giant"]);
    let creature = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let battlefield_match = card_of(&s, creature);
    let basic = move_from_library(&mut s, 1, "Island", ZoneType::Hand);
    let other = move_from_library(&mut s, 1, "Hill Giant", ZoneType::Hand);
    let chosen = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Hand);
    let public_match = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    let library_match = crate::support::inspect::library_card(&s, 1, "Gray Ogre");
    assert_ne!(library_match, battlefield_match);
    s.set_player_mana_pool(0, "2UB");
    cast(&mut s, "Lobotomy");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_top(&mut s);
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 2);
    assert!([chosen, other].iter().all(|card| offered.contains(card)));
    select_card(&mut s, chosen);

    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 3);
    assert!([chosen, public_match, library_match]
        .iter()
        .all(|card| offered.contains(card)));
    let can_stop = |a: &Action| matches!(a, Action::Decline { .. });
    assert!(!s.action_space().actions.iter().any(can_stop));
    select_card(&mut s, public_match);
    assert_eq!(zone_of(&s, public_match), Some(ZoneType::Exile));

    for take_private_matches in [false, true] {
        let mut branch = s.clone();
        if take_private_matches {
            for card in [chosen, library_match] {
                select_card(&mut branch, card);
                assert_eq!(zone_of(&branch, card), Some(ZoneType::Exile));
            }
        }
        choose(&mut branch, can_stop);
        settle(&mut branch);
        assert_eq!(
            zone_of(&branch, battlefield_match),
            Some(ZoneType::Battlefield)
        );
        assert_eq!(zone_of(&branch, basic), Some(ZoneType::Hand));
        assert_eq!(zone_of(&branch, other), Some(ZoneType::Hand));
        if !take_private_matches {
            assert_eq!(zone_of(&branch, chosen), Some(ZoneType::Hand));
            assert_eq!(zone_of(&branch, library_match), Some(ZoneType::Library));
        }
    }
}

/// Lotus Petal sacrifices itself as a cost for one mana of any color.
#[test]
fn lotus_petal_adds_one_mana_of_any_color_and_is_sacrificed() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode},
    };
    use managym::state::mana::Mana;
    for (mode, color) in "WUBRG".chars().enumerate() {
        let mut s = five_color_unfunded_setup(&["Lotus Petal"]);
        s.allow_priority_floats();
        let petal = s.force_permanent_on_battlefield(0, "Lotus Petal");
        activate(&mut s, petal, 0);
        assert_eq!(s.action_space().actions.len(), 5);
        choose_mode(&mut s, mode);
        assert_eq!(
            s.game().state.players[0].mana_pool,
            Mana::parse(&color.to_string())
        );
        assert!(s.battlefield_permanents_named(0, "Lotus Petal").is_empty());
    }
}

/// "Artifacts and lands enter tapped" applies to every player's artifacts
/// and lands, cards and tokens alike, and to nothing else: Eye of Ugin and
/// the opponent's Island enter tapped, a Treasure token enters tapped,
/// while Gray Ogre and a Saproling token enter untapped.
#[test]
fn root_maze_makes_every_artifact_and_land_enter_tapped() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{library_card, tapped},
        play::{enter_and_settle, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};

    let mut s = five_color_setup(&["Root Maze", "Eye of Ugin", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Root Maze");
    enter_and_settle(&mut s, "Eye of Ugin");
    enter_and_settle(&mut s, "Gray Ogre");
    let island = library_card(&s, 1, "Island");
    move_card(&mut s, island, ZoneType::Battlefield);
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    let saproling = s
        .game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    settle(&mut s);

    let eye = s.battlefield_permanents_named(0, "Eye of Ugin")[0];
    let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    let theirs = s.battlefield_permanents_named(1, "Island")[0];
    assert!(tapped(&s, eye), "a land");
    assert!(tapped(&s, theirs), "the opponent's land");
    assert!(tapped(&s, treasure), "an artifact token");
    assert!(!tapped(&s, ogre), "a creature");
    assert!(!tapped(&s, saproling), "a creature token");
}

/// Rolling Thunder announces X and divides that much damage among any number
/// of targets.
#[test]
fn rolling_thunder_divides_x_damage_among_chosen_targets() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Rolling Thunder", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "3RR");
    cast(&mut s, "Rolling Thunder");
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    assert_eq!(
        s.action_space().actions.len(),
        2,
        "both targets must receive damage"
    );
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(s.life(1), 18);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 1);
}

#[test]
fn rolling_thunder_at_zero_cannot_choose_targets() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::top_spell,
        play::{cast, choose_mode, settle},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&["Rolling Thunder"]);
    s.set_player_mana_pool(0, "1RR");
    cast(&mut s, "Rolling Thunder");
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(top_spell(&s).answers.chosen.is_empty());
    assert_eq!(top_spell(&s).x, 0);
    settle(&mut s);
    s.assert_life(1, 20);
}

#[test]
fn rolling_thunder_keeps_its_division_with_copied_or_illegal_targets() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{now, permanent, zone_of},
        play::{cast, choose, choose_mode, resolve_top, settle},
    };
    use managym::{
        agent::action::Action,
        flow::event::GameEvent,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_unfunded_setup(&[
        "Rolling Thunder",
        "Fork",
        "Unsummon",
        "Hill Giant",
        "Gray Ogre",
    ]);
    let first = s.force_permanent_on_battlefield(1, "Hill Giant");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3RR");
    let thunder = cast(&mut s, "Rolling Thunder");
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose_mode(&mut s, 2);

    let mut copied = s.clone();
    copied.set_player_mana_pool(0, "RR");
    cast(&mut copied, "Fork");
    let original = now(&copied, thunder);
    assert!(copied.choose_target(Target::StackSpell(original)));
    resolve_top(&mut copied);
    assert!(copied.choose_target(Target::Player(PlayerId(1))));
    choose(&mut copied, |a| matches!(a, Action::Decline { .. }));
    resolve_top(&mut copied);
    copied.assert_life(1, 18);
    assert_eq!(permanent(&copied, first).damage, 0);
    assert_eq!(permanent(&copied, second).damage, 1);

    s.set_player_mana_pool(0, "UU");
    for all_illegal in [false, true] {
        let mut branch = s.clone();
        for target in [first, second]
            .into_iter()
            .take(if all_illegal { 2 } else { 1 })
        {
            cast(&mut branch, "Unsummon");
            assert!(branch.choose_target(Target::Permanent(target)));
            resolve_top(&mut branch);
        }
        let spell = now(&branch, thunder);
        branch.drain_events();
        settle(&mut branch);
        let resolved = branch.drain_events().iter().any(
            |event| matches!(event, GameEvent::SpellResolved { object_id } if *object_id == spell),
        );
        assert_eq!(resolved, !all_illegal);
        assert_eq!(zone_of(&branch, thunder), Some(ZoneType::Graveyard));
        if !all_illegal {
            assert_eq!(permanent(&branch, second).damage, 1);
        }
    }
}

#[test]
fn shapeshifter_copies_a_shrouded_creature_without_replaying_entry() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Unstable Shapeshifter", "Wall of Omens"]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    let wall = cast(&mut s, "Wall of Omens");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let wall = crate::support::inspect::permanent_of(&s, wall).unwrap();
    until_end_of_turn(
        &mut s,
        wall,
        Modification::AddKeywords(Keywords::of(&[Keyword::Shroud])),
    );
    let before = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    let view = s.game().characteristics(shifter);
    assert_eq!(view.name, "Wall of Omens");
    assert!(!view.keywords.has(Keyword::Shroud));
    s.assert_zone_size(0, ZoneType::Hand, before + 1);
}

#[test]
fn shapeshifter_recalculates_copied_power_and_toughness() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::play_and_settle,
    };

    let mut s = five_color_setup(&[
        "Unstable Shapeshifter",
        "Tarmogoyf",
        "Gray Ogre",
        "Lightning Bolt",
    ]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    play_and_settle(&mut s, "Tarmogoyf");
    assert_eq!(s.game().characteristics(shifter).pt(), (1, 2));
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    assert_eq!(s.game().characteristics(shifter).pt(), (2, 3));
}

#[test]
fn shapeshifter_copies_both_triggers_then_returns_to_one() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_top, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Unstable Shapeshifter", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    cast(&mut s, "Unstable Shapeshifter");
    settle(&mut s);
    assert_eq!(s.game().characteristics(first).triggered_abilities.len(), 2);

    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::OrderTriggers
    );
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    let host = crate::support::inspect::card_of(&s, first);
    assert_eq!(
        s.game()
            .state
            .stack_objects
            .iter()
            .filter(|ability| ability.source_object() == Some(host))
            .count(),
        2,
    );
    settle(&mut s);
    let view = s.game().characteristics(first);
    assert_eq!(view.name, "Gray Ogre");
    assert_eq!(view.triggered_abilities.len(), 1);
}

#[test]
fn shapeshifter_loses_its_retained_trigger_to_an_earlier_ability_loss() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        play::{cast, resolve_top, settle, spend_colorless},
    };
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Unstable Shapeshifter", "Gray Ogre", "Hill Giant"]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    until_end_of_turn(&mut s, shifter, Modification::LoseAllAbilities);
    settle(&mut s);
    let view = s.game().characteristics(shifter);
    assert_eq!(view.name, "Gray Ogre");
    assert!(view.triggered_abilities.is_empty());
    cast(&mut s, "Hill Giant");
    settle(&mut s);
    assert_eq!(s.game().characteristics(shifter).name, "Gray Ogre");
}

#[test]
fn reflecting_pool_adds_only_types_other_lands_could_produce() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::mana::Mana;

    let mut s =
        five_color_unfunded_setup(&["Reflecting Pool", "Forest", "Island", "Plaza of Heroes"]);
    let pool = s.force_permanent_on_battlefield(0, "Reflecting Pool");
    s.force_permanent_on_battlefield(0, "Reflecting Pool");
    s.force_permanent_on_battlefield(1, "Island");
    let offered = |s: &crate::support::game::Scenario| {
        s.game().characteristics(pool).activated_abilities[0]
            .mana_choices()
            .unwrap()
    };
    // Two Pools alone help each other with nothing, and an opponent's lands
    // don't count (CR 106.7). Activating stays legal.
    assert_eq!(offered(&s), [Mana::default()]);
    s.allow_priority_floats();
    assert!(crate::support::play::offers_ability(&mut s, pool, 0));
    // A tapped land still counts.
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    s.game_mut().state.permanents[forest]
        .as_mut()
        .unwrap()
        .tapped = true;
    assert_eq!(offered(&s), [Mana::parse("G")]);
    // Plaza's restriction is dropped and its colorless is a type too.
    s.force_permanent_on_battlefield(0, "Plaza of Heroes");
    assert_eq!(offered(&s), ["W", "U", "B", "R", "G", "C"].map(Mana::parse));
}

/// Rulings: a conditional ability counts while its condition is false, and a
/// land's changed types change what it could produce (CR 106.7, 305.6).
#[test]
fn reflecting_pool_ignores_activation_conditions_and_follows_land_types() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::mana::Mana;

    let mut s = five_color_setup(&["Reflecting Pool", "Sunbillow Verge", "Energybending"]);
    let pool = s.force_permanent_on_battlefield(0, "Reflecting Pool");
    s.force_permanent_on_battlefield(0, "Sunbillow Verge");
    let offered = |s: &crate::support::game::Scenario| {
        s.game().characteristics(pool).activated_abilities[0]
            .mana_choices()
            .unwrap()
    };
    // The Verge's {R} needs a Mountain or Plains, which nobody controls.
    assert_eq!(offered(&s), ["W", "R"].map(Mana::parse));
    s.set_player_mana_pool(0, "CC");
    cast(&mut s, "Energybending");
    settle(&mut s);
    assert_eq!(offered(&s), ["W", "U", "B", "R", "G"].map(Mana::parse));
}

/// One tap is {C}{C} and 2 damage.
#[test]
fn ancient_tomb_makes_two_colorless_and_deals_two_damage() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };

    let mut s = five_color_unfunded_setup(&["Ancient Tomb", "Divination"]);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Ancient Tomb");
    let divination = force_new_card_in_hand(&mut s, 0, "Divination");
    s.set_player_mana_pool(0, "U");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, divination);
    s.assert_life(0, 18);
    settle(&mut s);
}

/// Pool pays with the types it reads: unrestricted, and without the other
/// land's life gain.
#[test]
fn reflecting_pool_pays_with_borrowed_types() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, pay_rest, settle},
    };
    use managym::state::player::ManaPayment;

    let cases: &[(&[&str], &str, bool)] = &[
        (&[], "Runeclaw Bear", false),
        (&["Reflecting Pool"], "Runeclaw Bear", false),
        (&["Forest"], "Runeclaw Bear", true),
        (&["Plains"], "Runeclaw Bear", false),
        (&["Plains"], "Llanowar Elves", false),
        (&["Plaza of Heroes"], "Llanowar Elves", true),
        (&["Plaza of Heroes"], "Runeclaw Bear", true),
        (&["Grove of the Burnwillows"], "Llanowar Elves", true),
        (
            &["Plains", "Plains", "Mana Confluence"],
            "Gnarlback Rhino",
            true,
        ),
    ];
    for &(lands, spell, payable) in cases {
        let names = [&["Reflecting Pool", spell][..], lands].concat();
        let mut s = five_color_unfunded_setup(&names);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Reflecting Pool");
        for &land in lands {
            let other = s.force_permanent_on_battlefield(0, land);
            // A tapped Grove still lends its types and leaves Pool to pay.
            if land == "Grove of the Burnwillows" {
                s.game_mut().state.permanents[other]
                    .as_mut()
                    .unwrap()
                    .tapped = true;
            }
        }
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        let card = force_new_card_in_hand(&mut s, 0, spell);
        assert_eq!(castable(&mut s, card), payable, "{lands:?} {spell}");
        if payable {
            cast_card(&mut s, card);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, spell).len(), 1);
            assert_eq!(s.life(1), 20);
        }
    }
}

#[test]
fn reanimate_uses_graveyard_mana_value_and_loses_life_before_entry_trigger() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::permanent_of,
        play::{cast, resolve_top, settle},
    };
    use managym::{
        flow::event::GameEvent,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Reanimate", "Clone", "Balamb T-Rexaur", "Wildwood Scourge"]);
    let trex = s.force_permanent_on_battlefield(1, "Balamb T-Rexaur");
    let clone = move_from_library(&mut s, 1, "Clone", ZoneType::Graveyard);
    let scourge = move_from_library(&mut s, 1, "Wildwood Scourge", ZoneType::Graveyard);
    s.set_player_mana_pool(0, "B");
    cast(&mut s, "Reanimate");
    let mut x = s.clone();
    assert!(x.choose_target(Target::GraveyardCard(scourge)));
    settle(&mut x);
    x.assert_life(0, 19);
    assert!(permanent_of(&x, scourge).is_none());
    assert!(s.choose_target(Target::GraveyardCard(clone)));
    resolve_top(&mut s);
    s.drain_events();
    assert!(s.choose_target(Target::Permanent(trex)));
    let events = s.drain_events();
    let arrival = events
        .iter()
        .position(|event| {
            matches!(
                event,
                GameEvent::CardMoved {
                    from: Some(ZoneType::Graveyard),
                    to: ZoneType::Battlefield,
                    ..
                }
            )
        })
        .unwrap();
    let loss = events
        .iter()
        .position(|event| {
            matches!(
                event,
                GameEvent::LifeChanged {
                    old: 20,
                    new: 16,
                    ..
                }
            )
        })
        .unwrap();
    assert!(arrival < loss);
    s.assert_life(0, 16);
    settle(&mut s);
    s.assert_life(0, 19);

    let mut game = five_color_setup(&["Reanimate", "Balamb T-Rexaur"]);
    let dead = move_from_library(&mut game, 1, "Balamb T-Rexaur", ZoneType::Graveyard);
    game.game_mut().state.players[0].life = 6;
    game.set_player_mana_pool(0, "B");
    cast(&mut game, "Reanimate");
    assert!(game.choose_target(Target::GraveyardCard(dead)));
    settle(&mut game);
    game.assert_winner(1);
}

#[test]
fn reflecting_pool_reads_tapped_rainbow_and_colorless_lands() {
    use crate::support::{
        game::{five_color_unfunded_setup, Scenario},
        inspect::tapped,
        play::{activate, choose_mode, tap_for_mana},
    };
    use managym::state::mana::Mana;

    let mut s = five_color_unfunded_setup(&["Reflecting Pool", "Mana Confluence", "Wastes"]);
    let pool = s.force_permanent_on_battlefield(0, "Reflecting Pool");
    let rainbow = s.force_permanent_on_battlefield(0, "Mana Confluence");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    s.allow_priority_floats();
    activate(&mut s, rainbow, 0);
    choose_mode(&mut s, 2);
    tap_for_mana(&mut s, plains);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WB"));
    for land in [rainbow, plains] {
        assert!(tapped(&s, land));
    }
    assert!(!tapped(&s, pool));
    let offered = |s: &Scenario| {
        s.game().characteristics(pool).activated_abilities[0]
            .mana_choices()
            .unwrap()
    };
    assert_eq!(offered(&s), ["W", "U", "B", "R", "G"].map(Mana::parse));
    s.force_permanent_on_battlefield(0, "Wastes");
    assert_eq!(offered(&s), ["W", "U", "B", "R", "G", "C"].map(Mana::parse));
}

/// CR 500.7: the targeted player takes the extra turn, whoever cast the spell.
#[test]
fn time_warp_gives_the_extra_turn_to_the_target_player() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };

    for (target, order) in [(1, [1, 1, 0]), (0, [0, 1, 0])] {
        let mut s = five_color_setup(&["Time Warp"]);
        s.set_player_mana_pool(0, "3UU");
        cast(&mut s, "Time Warp");
        assert!(s.choose_target(Target::Player(PlayerId(target))));
        settle(&mut s);
        let mut turn = s.game().state.turn.turn_number;
        for expected in order {
            s.advance_until(
                |s| s.game().state.turn.turn_number > turn && s.current_step() == StepKind::Upkeep,
                "next turn".into(),
            );
            turn = s.game().state.turn.turn_number;
            assert_eq!(s.active_player(), expected);
        }
    }
}

/// Tolarian Academy counts Lotus Petal only while the Petal is still on the
/// battlefield (CR 605.3a): tapping the Academy first adds {U}, but
/// sacrificing the Petal first leaves the Academy nothing to count.
#[test]
fn tolarian_academy_counts_lotus_petal_only_before_it_is_sacrificed() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode, tap_for_mana},
    };
    const BLUE: usize = 1;

    let setup = || {
        let mut s = five_color_unfunded_setup(&["Tolarian Academy", "Lotus Petal"]);
        let academy = s.force_permanent_on_battlefield(0, "Tolarian Academy");
        let petal = s.force_permanent_on_battlefield(0, "Lotus Petal");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, academy, petal)
    };

    let (mut s, academy, petal) = setup();
    tap_for_mana(&mut s, academy);
    assert_eq!(s.game().state.players[0].mana_pool.mana[BLUE], 1);
    activate(&mut s, petal, 0);
    choose_mode(&mut s, 0);
    assert_eq!(s.game().state.players[0].mana_pool.mana[BLUE], 1);

    let (mut s, academy, petal) = setup();
    activate(&mut s, petal, 0);
    choose_mode(&mut s, 1);
    assert_eq!(s.game().state.players[0].mana_pool.mana[BLUE], 1);
    tap_for_mana(&mut s, academy);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana[BLUE],
        1,
        "the Academy added nothing"
    );
}

/// Auto payment of {U}{U} taps Tolarian Academy before sacrificing Lotus
/// Petal, so the Academy still counts the Petal (CR 605.3a).
#[test]
fn academy_and_lotus_petal_pay_two_blue_in_either_payment_mode() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{activate, cast_card, choose_mode, settle, tap_for_mana},
    };
    use managym::state::player::ManaPayment;

    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s =
            five_color_unfunded_setup(&["Tolarian Academy", "Lotus Petal", "Lord of Atlantis"]);
        s.game_mut().mana_payment[0] = payment;
        let academy = s.force_permanent_on_battlefield(0, "Tolarian Academy");
        let petal = s.force_permanent_on_battlefield(0, "Lotus Petal");
        s.game_mut().scenario_refresh_priority().unwrap();
        let lord = move_to_hand(&mut s, "Lord of Atlantis");
        cast_card(&mut s, lord);
        if payment == ManaPayment::Manual {
            tap_for_mana(&mut s, academy);
            activate(&mut s, petal, 0);
            choose_mode(&mut s, 1);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Lord of Atlantis").len(),
            1,
            "{payment:?}"
        );
        assert!(s.battlefield_permanents_named(0, "Lotus Petal").is_empty());
    }
}

/// Wasteland destroys only nonbasic lands: a basic Forest is not a target, a
/// nonbasic land is, and Wasteland is sacrificed as a cost.
#[test]
fn wasteland_targets_only_nonbasic_lands() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Wasteland", "Strip Mine", "Forest"]);
    let wasteland = s.force_permanent_on_battlefield(0, "Wasteland");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    let mine = s.force_permanent_on_battlefield(1, "Strip Mine");
    activate(&mut s, wasteland, 0);
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(mine)));
    assert!(!targets.contains(&Target::Permanent(forest)));
    assert!(s.choose_target(Target::Permanent(mine)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Strip Mine").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Forest").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Wasteland").is_empty());
}

/// Wasteland destroys a nonbasic land that has basic land types (a dual
/// land), since "nonbasic" is about the supertype, not the land types.
#[test]
fn wasteland_destroys_a_dual_land_with_basic_land_types() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Wasteland", "Tropical Island"]);
    let wasteland = s.force_permanent_on_battlefield(0, "Wasteland");
    let island = s.force_permanent_on_battlefield(1, "Tropical Island");
    activate(&mut s, wasteland, 0);
    assert!(offered_targets(&s).contains(&Target::Permanent(island)));
    assert!(s.choose_target(Target::Permanent(island)));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Tropical Island")
        .is_empty());
}

/// Wasteland's {T}: Add {C} ability keeps the land on the battlefield.
#[test]
fn wasteland_taps_for_colorless_and_stays() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Wasteland"]);
    s.allow_priority_floats();
    let wasteland = s.force_permanent_on_battlefield(0, "Wasteland");
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, managym::agent::action::Action::TapForMana { permanent, .. } if *permanent == wasteland),
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("C"));
    assert_eq!(s.battlefield_permanents_named(0, "Wasteland").len(), 1);
}

fn painted_grindstone(cards: &[&str]) -> crate::support::game::Scenario {
    use crate::support::{
        game::{five_color_setup, move_card, pin_library_top},
        inspect::library,
        play::{activate_named, cast, choose_entry_value, resolve_top, settle, target_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Grindstone", "Painter's Servant", cards[0]]);
    s.force_permanent_on_battlefield(0, "Grindstone");
    let keep = pin_library_top(&mut s, 1, cards);
    for card in library(&s, 1) {
        if !keep.contains(&card) {
            move_card(&mut s, card, ZoneType::Exile);
        }
    }
    s.set_player_mana_pool(0, "2");
    cast(&mut s, "Painter's Servant");
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Blue");
    settle(&mut s);
    s.set_player_mana_pool(0, "3");
    activate_named(&mut s, "Grindstone", 0);
    target_opponent(&mut s);
    s
}

#[test]
fn grindstone_cannot_follow_progenitus_into_the_library() {
    use crate::support::play::settle;
    use managym::state::zone::ZoneType;
    // CR 701.17c only follows milled cards into public zones.
    for count in 1..=2 {
        let mut s = painted_grindstone(&vec!["Progenitus"; count]);
        settle(&mut s);
        assert!(!s.game().is_game_over());
        assert_eq!(s.zone_size(1, ZoneType::Library), count);
        assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    }
}

#[test]
fn grindstone_finishes_before_ulamogs_shuffle_triggers() {
    use crate::support::play::{resolve_top, settle};
    use managym::state::zone::ZoneType;
    let mut s = painted_grindstone(&[
        "Ulamog, the Infinite Gyre",
        "Ulamog, the Infinite Gyre",
        "Plains",
        "Forest",
    ]);
    resolve_top(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 4);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 0);
    assert_eq!(s.zone_size(1, ZoneType::Library), 4);
}

#[test]
fn grindstone_mills_two_and_repeats_while_the_milled_cards_share_a_color() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        play::{activate_named, settle, target_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Grindstone",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Serra Angel",
        "Plains",
    ]);
    s.force_permanent_on_battlefield(0, "Grindstone");
    pin_library_top(
        &mut s,
        1,
        &[
            "Gray Ogre",
            "Hill Giant",
            "Craw Wurm",
            "Serra Angel",
            "Plains",
        ],
    );
    s.set_player_mana_pool(0, "3");
    let before = s.zone_size(1, ZoneType::Library);
    activate_named(&mut s, "Grindstone", 0);
    target_opponent(&mut s);
    settle(&mut s);
    // Ogre + Giant share red and repeat; Wurm (green) + Angel (white) stop.
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 4);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 4);
}

#[test]
fn grindstone_stops_when_both_milled_cards_are_colorless() {
    use crate::support::{
        game::{five_color_setup, pin_library_top},
        play::{activate_named, settle, target_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Grindstone", "Plains", "Forest", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Grindstone");
    pin_library_top(&mut s, 1, &["Plains", "Forest", "Gray Ogre", "Hill Giant"]);
    s.set_player_mana_pool(0, "3");
    let before = s.zone_size(1, ZoneType::Library);
    activate_named(&mut s, "Grindstone", 0);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Library), before - 2);
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 2);
}

#[test]
fn corpse_dance_buyback_returns_the_resolving_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::{keywords, permanent_of, top_spell, zone_of},
        play::{cast, pay_or_decline, pay_rest, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, player::ManaPayment, zone::ZoneType},
    };

    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        for (mana, paid) in [("4B", true), ("4B", false), ("2B", false)] {
            let mut s = five_color_unfunded_setup(&["Corpse Dance", "Gray Ogre"]);
            s.game_mut().mana_payment = [mode; 2];
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            s.set_player_mana_pool(0, mana);
            let dance = cast(&mut s, "Corpse Dance");
            if mana == "4B" {
                pay_or_decline(&mut s, paid);
            }
            pay_rest(&mut s);
            let costs = &top_spell(&s).announced_costs;
            assert_eq!(costs.was_buyback_paid(), paid);
            assert!(!costs.was_kicked());
            s.assert_exact_restore(|s| {
                settle(s);
                assert_eq!(
                    zone_of(s, dance),
                    Some(if paid {
                        ZoneType::Hand
                    } else {
                        ZoneType::Graveyard
                    })
                );
                assert!(keywords(s, permanent_of(s, ogre).unwrap()).has(Keyword::Haste));
                s.advance_to_active_step(1, StepKind::Main);
                assert_eq!(zone_of(s, ogre), Some(ZoneType::Exile));
            });
        }
    }
}

#[test]
fn corpse_dance_cast_for_free_still_charges_for_buyback() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{top_spell, zone_of},
        play::{cast, pay_or_decline, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Omniscience", "Corpse Dance"]);
    s.force_permanent_on_battlefield(0, "Omniscience");
    s.set_player_mana_pool(0, "2");
    let dance = cast(&mut s, "Corpse Dance");
    pay_or_decline(&mut s, true);
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 2);
    settle(&mut s);
    assert_eq!(zone_of(&s, dance), Some(ZoneType::Hand));
}

#[test]
fn corpse_dance_counter_and_fork_only_return_a_resolving_card() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{hand, top_spell, zone_of},
        play::{cast, pay_or_decline, resolve_top, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    for response in ["Fork", "Counterspell"] {
        let mut s = five_color_setup(&["Corpse Dance", response, "Gray Ogre", "Hill Giant"]);
        let older = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let newer = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Corpse Dance");
        pay_or_decline(&mut s, true);
        spend_colorless(&mut s);
        let dance = top_spell(&s).object;
        cast(&mut s, response);
        assert!(s.choose_target(Target::StackSpell(dance)));
        resolve_top(&mut s);
        if response == "Fork" {
            assert_ne!(top_spell(&s).object, dance);
            assert!(top_spell(&s).announced_costs.was_buyback_paid());
            resolve_top(&mut s);
            assert_eq!(zone_of(&s, newer), Some(ZoneType::Battlefield));
            assert!(hand(&s, 0).is_empty());
            settle(&mut s);
            assert_eq!(zone_of(&s, older), Some(ZoneType::Battlefield));
            assert_eq!(zone_of(&s, dance), Some(ZoneType::Hand));
            assert_eq!(hand(&s, 0).len(), 1);
        } else {
            assert_eq!(zone_of(&s, dance), Some(ZoneType::Graveyard));
            assert_eq!(zone_of(&s, newer), Some(ZoneType::Graveyard));
        }
    }
}

#[test]
fn corpse_dance_competes_with_rest_in_peace_even_on_an_empty_graveyard() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, choose_replacement, pay_or_decline, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let destinations = [0, 1].map(|pick| {
        let mut s = five_color_setup(&["Corpse Dance", "Rest in Peace"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let dance = cast(&mut s, "Corpse Dance");
        pay_or_decline(&mut s, true);
        spend_colorless(&mut s);
        choose_replacement(&mut s, pick);
        settle(&mut s);
        zone_of(&s, dance).unwrap()
    });
    assert!(destinations.contains(&ZoneType::Hand));
    assert!(destinations.contains(&ZoneType::Exile));
}

#[test]
fn corpse_dance_cast_during_end_step_loses_haste_before_next_exile() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{keywords, permanent_of, zone_of},
        play::{cast, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Corpse Dance", "Gray Ogre"]);
    s.advance_to_active_step(0, StepKind::End);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Corpse Dance");
    settle(&mut s);
    let permanent = permanent_of(&s, ogre).unwrap();
    assert!(keywords(&s, permanent).has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!keywords(&s, permanent).has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

/// Altar of Dementia mills the sacrificed creature's power in cards.
#[test]
fn altar_of_dementia_mills_the_sacrificed_creatures_power() {
    use crate::support::{
        game::five_color_setup,
        inspect::library,
        play::{activate, select_card, settle, target_opponent},
    };
    let mut s = five_color_setup(&["Altar of Dementia", "Hill Giant"]);
    let altar = s.force_permanent_on_battlefield(0, "Altar of Dementia");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let before = library(&s, 1).len();
    activate(&mut s, altar, 0);
    target_opponent(&mut s);
    select_card(&mut s, giant_card);
    settle(&mut s);
    assert_eq!(library(&s, 1).len(), before - 3, "Hill Giant has power 3");
}

/// Altar of Dementia mills the sacrificed creature's last known power,
/// counters included, and a library shorter than that is simply emptied.
#[test]
fn altar_of_dementia_uses_last_known_power_and_a_short_library_survives() {
    use crate::support::{
        game::{five_color_setup, set_counters, shorten_library},
        inspect::{card_of, library},
        play::{activate, select_card, settle, target_opponent},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Altar of Dementia", "Hill Giant"]);
    let altar = s.force_permanent_on_battlefield(0, "Altar of Dementia");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
    shorten_library(&mut s, 1, 4);
    let giant_card = card_of(&s, giant);
    activate(&mut s, altar, 0);
    target_opponent(&mut s);
    select_card(&mut s, giant_card);
    settle(&mut s);
    assert_eq!(
        library(&s, 1).len(),
        0,
        "power 5 empties a four-card library"
    );
    assert!(
        !s.game().is_game_over(),
        "no draw from an empty library yet"
    );
}

/// Perish: destroy all green creatures; they can't be regenerated.
mod perish {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn destroys_green_creatures_and_spares_others() {
        let mut s = five_color_setup(&["Perish", "Craw Wurm", "Gray Ogre"]);
        let wurm_p = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let wurm = card_of(&s, wurm_p);
        let ogre_p = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre = card_of(&s, ogre_p);
        let spell = force_new_card_in_hand(&mut s, 0, "Perish");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    }

    /// "They can't be regenerated": a regeneration shield does not save a green creature.
    #[test]
    fn a_regeneration_shield_does_not_save_a_green_creature() {
        use crate::support::game::until_end_of_turn;
        use managym::state::{card::ReplacementEffect, effect::Modification};
        let mut s = five_color_setup(&["Perish", "Craw Wurm"]);
        let wurm_p = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let wurm = card_of(&s, wurm_p);
        until_end_of_turn(
            &mut s,
            wurm_p,
            Modification::Replacement(Box::new(ReplacementEffect::Regenerate)),
        );
        let spell = force_new_card_in_hand(&mut s, 0, "Perish");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));
    }
}

/// Living Death: both players swap graveyard creatures onto the battlefield.
mod living_death {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{card_of, zone_of},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn graveyard_creatures_return_and_battlefield_creatures_die() {
        let mut s = five_color_setup(&["Living Death", "Gray Ogre", "Craw Wurm"]);
        let alive_p = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let alive = card_of(&s, alive_p);
        let dead = plant_in_graveyard(&mut s, 1, "Craw Wurm");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Death");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, alive), Some(ZoneType::Graveyard));
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, dead)),
            Some(ZoneType::Battlefield)
        );
    }

    /// Ruling 2018-03-16: a sacrificed creature that Rest in Peace exiles was
    /// not exiled by the first instruction, so it does not come back.
    #[test]
    fn sacrificed_creatures_a_replacement_exiles_stay_exiled() {
        let mut s = five_color_setup(&["Living Death", "Rest in Peace", "Gray Ogre", "Craw Wurm"]);
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        let alive_p = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let alive = card_of(&s, alive_p);
        let dead = plant_in_graveyard(&mut s, 1, "Craw Wurm");
        let spell = force_new_card_in_hand(&mut s, 0, "Living Death");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, alive), Some(ZoneType::Exile));
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, dead)),
            Some(ZoneType::Battlefield)
        );
    }
}

/// Cranial Insertion 3870#q10: Clone returning with the graveyard creatures
/// cannot copy any of them (they enter simultaneously); the only creature
/// it can copy is the Bear Cub that Banisher Priest's leaving returned
/// mid-resolution. Thragtusk's token does not exist yet.
#[test]
fn clone_returning_with_living_death_copies_only_the_returned_bear_cub() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, permanent_of},
        play::{cast_card, enter_until_target, pay_rest, resolve_everything, settle},
    };
    use managym::state::target::Target;

    let mut s = five_color_setup(&[
        "Living Death",
        "Banisher Priest",
        "Bear Cub",
        "Thragtusk",
        "Clone",
        "Shivan Dragon",
        "Serra Angel",
    ]);
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    s.force_permanent_on_battlefield(0, "Thragtusk");
    let _ = enter_until_target(&mut s, "Banisher Priest");
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    let clone = plant_in_graveyard(&mut s, 0, "Clone");
    plant_in_graveyard(&mut s, 0, "Shivan Dragon");
    plant_in_graveyard(&mut s, 1, "Serra Angel");
    let spell = force_new_card_in_hand(&mut s, 0, "Living Death");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    resolve_everything(&mut s);
    let permanent = permanent_of(&s, now(&s, clone)).expect("Clone returned");
    let c = s.game().characteristics(permanent);
    assert_eq!((c.power, c.toughness), (2, 2), "copied Bear Cub");
}

/// Dismiss counters the target spell and draws a card, even when the spell can't be countered.
#[test]
fn dismiss_counters_the_spell_and_draws() {
    use crate::support::{
        game::five_color_setup,
        inspect::{now, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Dismiss", "Gray Ogre"]);
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    cast(&mut s, "Dismiss");
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    spend_colorless(&mut s);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}

#[test]
fn dismiss_draws_even_when_the_spell_cannot_be_countered() {
    use crate::support::{
        game::five_color_setup,
        inspect::now,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Dismiss", "Howlpack Piper"]);
    let piper = cast(&mut s, "Howlpack Piper");
    spend_colorless(&mut s);
    cast(&mut s, "Dismiss");
    assert!(s.choose_target(Target::StackSpell(now(&s, piper))));
    spend_colorless(&mut s);
    let library = s.zone_size(0, ZoneType::Library);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Howlpack Piper").len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}

/// A Pool can read a land that itself reads nonlands. The artifact is
/// outside the Pool's own predicate, and the Mountain also produces red.
#[test]
fn reflecting_pool_follows_nested_mana_sources() {
    use crate::support::game::{five_color_unfunded_setup, until_end_of_turn};
    use managym::state::{
        ability::{Effect, ManaTypeSource},
        card::{ActivatedAbilityDefinition, CardType},
        effect::Modification,
        mana::Mana,
        predicate::CardPredicate,
    };

    let mut s = five_color_unfunded_setup(&["Reflecting Pool", "Sol Ring"]);
    let pool = s.force_permanent_on_battlefield(0, "Reflecting Pool");
    let land = s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    until_end_of_turn(
        &mut s,
        land,
        Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
            effects: vec![Effect::AddManaOfType {
                of: ManaTypeSource::CouldProduce(Box::new(CardPredicate::card_type(
                    CardType::Artifact,
                ))),
            }]
            .into(),
            ..Default::default()
        })),
    );
    assert_eq!(
        s.game().characteristics(pool).activated_abilities[0]
            .mana_choices()
            .unwrap(),
        ["R", "C"].map(Mana::parse)
    );
}
