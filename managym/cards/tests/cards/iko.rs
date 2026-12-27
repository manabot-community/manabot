//! Tests for cards filed in `src/iko.rs`, in card order.

use crate::support::{
    game::{
        animate, clear_summoning_sickness, five_color_setup, five_color_unfunded_setup, move_card,
        plant_in_graveyard, player_effect, until_end_of_turn, Scenario,
    },
    inspect::{
        card_of, keywords, library, library_card, library_top, now, offer_labels, offered_cards,
        offered_targets, permanent_named, permanent_of, tapped, zone_of,
    },
    play::{
        activate, activate_first, cast, choose, choose_mode, command, enter_and_settle,
        offers_ability, pass_until, play_and_settle, resolve_top, select_card, settle,
        spend_colorless, target_opponent,
    },
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::{event::GameEvent, turn::StepKind},
    search_state::witness,
    state::{
        card::{Keyword, Keywords},
        effect::{EffectDuration, Modification},
        game_object::{PlayerId, Target},
        permanent::CounterKind,
        player::DecklistDisclosure,
        zone::ZoneType,
    },
};

#[test]
fn fiend_artisan_casts_with_either_color_or_both() {
    for mana in ["BB", "GG", "BG"] {
        let mut s = five_color_unfunded_setup(&["Fiend Artisan"]);
        s.set_player_mana_pool(0, mana);
        let artisan = play_and_settle(&mut s, "Fiend Artisan");
        assert_eq!(zone_of(&s, artisan), Some(ZoneType::Battlefield));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    }
}

#[test]
fn fiend_artisan_counts_its_controllers_creature_cards_and_can_lose_toughness() {
    let mut s = five_color_setup(&[
        "Fiend Artisan",
        "Gray Ogre",
        "Lightning Bolt",
        "Soul-Guide Lantern",
    ]);
    let source = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    let artisan = card_of(&s, source);
    plant_in_graveyard(&mut s, 0, "Forest");
    plant_in_graveyard(&mut s, 1, "Gray Ogre");
    assert_eq!(s.game().characteristics(source).pt(), (1, 1));
    let exiled = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    for _ in 0..2 {
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
    }
    assert_eq!(s.game().characteristics(source).pt(), (4, 4));
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(source)));
    settle(&mut s);
    assert_eq!(zone_of(&s, artisan), Some(ZoneType::Battlefield));

    cast(&mut s, "Soul-Guide Lantern");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::GraveyardCard(exiled)));
    settle(&mut s);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, artisan), Some(ZoneType::Graveyard));
}

#[test]
fn fiend_artisan_is_small_enough_for_squad_rallier_while_in_the_library() {
    use crate::support::game::pin_top;

    let mut s = five_color_unfunded_setup(&["Fiend Artisan", "Squad Rallier", "Gray Ogre"]);
    let rallier = s.force_permanent_on_battlefield(0, "Squad Rallier");
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
    }
    let top = pin_top(&mut s, &["Fiend Artisan", "Island", "Forest", "Plains"]);
    s.set_player_mana_pool(0, "2W");
    activate(&mut s, rallier, 0);
    resolve_top(&mut s);
    assert_eq!(offered_cards(&s), [top[0]]);
    select_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
}

#[test]
fn fiend_artisan_requires_another_creature_and_sorcery_timing() {
    let mut s = five_color_unfunded_setup(&["Fiend Artisan", "Gray Ogre", "Opt"]);
    s.set_player_mana_pool(0, "BU");
    let source = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, source);
    assert!(!offers_ability(&mut s, source, 0));

    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().state.permanents[source]
        .as_mut()
        .unwrap()
        .without_continuous_control = true;
    assert!(!offers_ability(&mut s, source, 0));
    clear_summoning_sickness(&mut s, source);
    assert!(offers_ability(&mut s, source, 0));

    cast(&mut s, "Opt");
    assert!(!offers_ability(&mut s, source, 0));
    settle(&mut s);
    assert!(offers_ability(&mut s, source, 0));
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "B");
    assert!(!offers_ability(&mut s, source, 0));
}

fn activation_x_offers(s: &Scenario) -> Vec<usize> {
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    s.action_space()
        .actions
        .iter()
        .map(|a| match *a {
            Action::ChooseMode { mode, .. } => mode,
            _ => panic!("expected a value of X, got {a:?}"),
        })
        .collect()
}

#[test]
fn fiend_artisan_cannot_spend_its_only_sacrifice_for_mana() {
    let mut s = five_color_unfunded_setup(&["Fiend Artisan", "Gray Ogre"]);
    let source = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    clear_summoning_sickness(&mut s, source);
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    animate(&mut s, treasure);
    s.game_mut().state.permanents[treasure]
        .as_mut()
        .unwrap()
        .change_counters(CounterKind::PlusOnePlusOne, 1);
    assert!(!offers_ability(&mut s, source, 0));

    s.force_permanent_on_battlefield(0, "Swamp");
    let mut with_only_treasure = s.clone();
    activate(&mut with_only_treasure, source, 0);
    assert_eq!(activation_x_offers(&with_only_treasure), [0]);

    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, source, 0);
    assert_eq!(activation_x_offers(&s), [0, 1]);
    choose_mode(&mut s, 1);
    let fodder = card_of(&s, ogre);
    assert_eq!(offered_cards(&s), [fodder]);
    select_card(&mut s, fodder);
    assert!(s.game().state.stack_objects.is_empty());
    crate::support::play::pay_rest(&mut s);
    assert!(s.game().state.permanents[treasure].is_none());
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
}

#[test]
fn fiend_artisan_can_tap_a_creature_for_mana_before_sacrificing_it() {
    let mut s = five_color_unfunded_setup(&["Fiend Artisan", "Llanowar Elves", "Opt"]);
    let source = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    for permanent in [source, elves] {
        clear_summoning_sickness(&mut s, permanent);
    }
    let fodder = card_of(&s, elves);
    // An opponent who can respond keeps the game at the paid activation.
    s.force_card_in_hand(1, "Opt");
    s.set_player_mana_pool(1, "U");
    s.game_mut().skip_trivial = true;
    activate(&mut s, source, 0);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(s.game().state.events.iter().any(|event| matches!(event,
        GameEvent::PermanentTapped { permanent, for_mana: true, .. } if *permanent == elves
    )));
    assert!(tapped(&s, source));
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert!(s.game().state.events.iter().any(|event| matches!(
        event,
        GameEvent::LibrarySearched {
            player: PlayerId(0)
        }
    )));
}

#[test]
fn fiend_artisan_searches_privately_and_shuffles_on_either_choice() {
    let mut s = five_color_unfunded_setup(&[
        "Fiend Artisan",
        "Gray Ogre",
        "Llanowar Elves",
        "Wildwood Scourge",
        "Opt",
    ]);
    s.game_mut().state.disclosure = DecklistDisclosure::Closed;
    let source = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    clear_summoning_sickness(&mut s, source);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sacrificed = card_of(&s, fodder);
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, source, 0);
    assert_eq!(activation_x_offers(&s), [0, 1]);
    command(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
    assert_eq!(offered_cards(&s), [sacrificed]);
    command(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == sacrificed),
    );
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let elves = library_card(&s, 0, "Llanowar Elves");
    let hydra = library_card(&s, 0, "Wildwood Scourge");
    let expected: Vec<_> = library(&s, 0)
        .into_iter()
        .filter(|object| {
            matches!(
                s.game().state[*object].name.as_str(),
                "Llanowar Elves" | "Wildwood Scourge"
            )
        })
        .collect();
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), expected.len());
    assert!(expected.iter().all(|object| offered.contains(object)));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(opponent
        .opponent_cards
        .iter()
        .all(|c| c.zone != ZoneType::Library));
    assert!(opponent.action_space.actions.is_empty());

    let before = witness(s.game()).diagnostics.rng_probe;
    let mut decline = s.clone();
    command(&mut decline, |a| matches!(a, Action::Decline { .. }));
    command(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == elves),
    );
    assert_eq!(zone_of(&s, elves), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&decline, elves), Some(ZoneType::Library));
    for branch in [&s, &decline] {
        assert_ne!(witness(branch.game()).diagnostics.rng_probe, before);
        assert_eq!(zone_of(branch, hydra), Some(ZoneType::Library));
        assert_eq!(
            branch
                .game()
                .state
                .events
                .iter()
                .filter(|event| matches!(
                    event,
                    GameEvent::LibrarySearched {
                        player: PlayerId(0)
                    }
                ))
                .count(),
            1
        );
    }
}

#[test]
fn fiend_artisan_puts_goblin_bushwhacker_onto_the_battlefield_unkicked() {
    let mut s = five_color_unfunded_setup(&["Fiend Artisan", "Goblin Bushwhacker", "Gray Ogre"]);
    let artisan = s.force_permanent_on_battlefield(0, "Fiend Artisan");
    clear_summoning_sickness(&mut s, artisan);
    let fodder = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sacrifice = card_of(&s, fodder);
    let goblin = library_card(&s, 0, "Goblin Bushwhacker");
    s.set_player_mana_pool(0, "1G");
    activate(&mut s, artisan, 0);
    choose_mode(&mut s, 1);
    select_card(&mut s, sacrifice);
    resolve_top(&mut s);
    select_card(&mut s, goblin);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
    let bushwhacker = permanent_of(&s, goblin).unwrap();
    assert_eq!(s.game().characteristics(bushwhacker).pt(), (1, 1));
    assert!(!keywords(&s, bushwhacker).has(Keyword::Haste));
    assert_eq!(s.game().characteristics(artisan).pt(), (2, 2));
}

#[test]
fn death_rewards_and_selected_activation_costs() {
    let mut s = five_color_setup(&[
        "Bastion of Remembrance",
        "Callous Inspector",
        "Weaponize the Monsters",
    ]);
    play_and_settle(&mut s, "Bastion of Remembrance");
    assert_eq!(
        s.battlefield_permanents_named(0, "Human Soldier Token")
            .len(),
        1
    );
    let fodder = play_and_settle(&mut s, "Callous Inspector");
    play_and_settle(&mut s, "Weaponize the Monsters");
    let life = s.game().state.players[0].life;
    let weapon = permanent_named(&s, "Weaponize the Monsters");
    activate_first(&mut s, weapon);
    target_opponent(&mut s);
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Battlefield));
    select_card(&mut s, fodder);
    spend_colorless(&mut s);
    assert_eq!(zone_of(&s, fodder), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 17);
    assert_eq!(s.game().state.players[0].life, life);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
}

#[test]
fn bastion_uses_a_sacrificed_lands_last_known_creature_type() {
    let mut s = five_color_setup(&["Bastion of Remembrance", "Cycle of Renewal"]);
    play_and_settle(&mut s, "Bastion of Remembrance");
    let land = s.force_permanent_on_battlefield(0, "Forest");
    animate(&mut s, land);
    let source = s.game_mut().state.permanents[land].as_mut().unwrap();
    source.change_counters(CounterKind::PlusOnePlusOne, 1);
    let object = source.object;
    cast(&mut s, "Cycle of Renewal");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, object);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.game().state.players[0].life, 21);
    assert_eq!(s.game().state.players[1].life, 19);
}

#[test]
fn weaponize_keeps_its_exact_damage_source_after_removal() {
    let mut s = five_color_setup(&["Weaponize the Monsters", "Callous Inspector"]);
    let weapon = play_and_settle(&mut s, "Weaponize the Monsters");
    let fodder = play_and_settle(&mut s, "Callous Inspector");
    let source = permanent_named(&s, "Weaponize the Monsters");
    until_end_of_turn(
        &mut s,
        source,
        Modification::AddKeywords(Keywords::of(&[Keyword::Lifelink])),
    );
    activate_first(&mut s, source);
    target_opponent(&mut s);
    select_card(&mut s, fodder);
    spend_colorless(&mut s);
    // Model a completed removal response before the activated ability resolves.
    move_card(&mut s, weapon, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].life, 21); // Inspector -1, Weaponize lifelink +2.
    assert_eq!(s.game().state.players[1].life, 18);
    assert!(s.game().state.events.iter().any(|event|matches!(event,managym::flow::event::GameEvent::DamageDealt {source:Some(object),target:managym::flow::event::DamageTarget::Player(PlayerId(1)),amount:2,..} if *object==weapon)));
}

#[test]
fn drannith_magistrate_stops_opponents_casting_from_the_graveyard() {
    use crate::support::{game::plant_in_graveyard, inspect::can_cast, play::castable};
    let mut s = five_color_setup(&["Drannith Magistrate", "Join the Dance"]);
    let dance = plant_in_graveyard(&mut s, 0, "Join the Dance");
    assert!(castable(&mut s, dance));
    // Your own Magistrate does not restrict you.
    let mine = s.force_permanent_on_battlefield(0, "Drannith Magistrate");
    assert!(castable(&mut s, dance));
    let theirs = s.force_permanent_on_battlefield(1, "Drannith Magistrate");
    assert!(!castable(&mut s, dance));
    // The restriction ends with the source.
    for magistrate in [mine, theirs] {
        let object = s.game().state.permanents[magistrate]
            .as_ref()
            .unwrap()
            .object;
        move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, dance));
}

#[test]
fn printed_creature_aegis_turtle() {
    crate::printed_creature_combat("Aegis Turtle", 0, 5, &[]);
}

/// "When this creature enters, counter target artifact or creature spell":
/// cast with flash over a creature spell and an instant, it offers only the
/// creature spell.
#[test]
fn foundations_5f_voracious_greatshark() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{now, offered_targets, zone_of};
    use crate::support::play::{cast, pass_until, settle, spend_colorless};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Voracious Greatshark", "Gray Ogre", "Lightning Bolt"]);
    let ogre = cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    let bolt = cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    cast(&mut s, "Voracious Greatshark");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offers = offered_targets(&s);
    assert_eq!(offers, [Target::StackSpell(now(&s, ogre))]);
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);
}

#[test]
fn voracious_greatshark_can_enter_without_a_spell_to_counter() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Voracious Greatshark"]);
    let shark = cast(&mut s, "Voracious Greatshark");
    settle(&mut s);
    assert_eq!(zone_of(&s, shark), Some(ZoneType::Battlefield));
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn drannith_magistrate_allows_noncasting_actions_from_the_graveyard() {
    let mut s = five_color_setup(&[
        "Drannith Magistrate",
        "Muldrotha, the Gravetide",
        "Reassembling Skeleton",
    ]);
    s.force_permanent_on_battlefield(1, "Drannith Magistrate");
    s.force_permanent_on_battlefield(0, "Muldrotha, the Gravetide");
    let land = plant_in_graveyard(&mut s, 0, "Forest");
    let skeleton = plant_in_graveyard(&mut s, 0, "Reassembling Skeleton");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
    );
    assert_eq!(zone_of(&s, land), Some(ZoneType::Battlefield));
    crate::support::play::activate_card(&mut s, skeleton, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, skeleton), Some(ZoneType::Battlefield));
}

#[test]
fn bastion_sees_each_creature_die_even_when_destroyed_in_the_same_batch() {
    use managym::state::{
        ability::{Effect, ObjectClause, ObjectSelector},
        predicate::CardPredicate,
    };
    let mut s = five_color_setup(&["Bastion of Remembrance", "Gray Ogre", "Day of Judgment"]);
    let bastion = s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
    let victims = [
        bastion,
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ]
    .map(|id| card_of(&s, id));
    let wrath = crate::support::game::move_to_hand(&mut s, "Day of Judgment");
    s.game_mut().state[wrath].spell_effects = vec![Effect::destroy(ObjectSelector::each(
        ObjectClause::permanent(CardPredicate::nonland()),
    ))]
    .into();
    crate::support::play::cast_card(&mut s, wrath);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(victims
        .into_iter()
        .all(|id| zone_of(&s, id) == Some(ZoneType::Graveyard)));
    s.assert_life(0, 22);
    s.assert_life(1, 18);
}

#[test]
fn bastion_cannot_drain_before_lethal_damage_ends_the_game() {
    use managym::state::{
        ability::{Effect, ObjectClause, ObjectSelector},
        predicate::CardPredicate,
    };
    for life in [2, 3] {
        let mut s = five_color_setup(&["Bastion of Remembrance", "Gray Ogre", "Pyroclasm"]);
        s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
        let creature = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre = card_of(&s, creature);
        s.game_mut().scenario_set_life(PlayerId(0), life);
        let damage = crate::support::game::move_to_hand(&mut s, "Pyroclasm");
        s.game_mut().state[damage].spell_effects = vec![Effect::Simultaneously {
            effects: vec![
                Effect::deal_damage(
                    2,
                    ObjectSelector::each(ObjectClause::permanent(CardPredicate::creature())),
                ),
                Effect::deal_damage(2, ObjectSelector::you()),
            ],
        }]
        .into();
        crate::support::play::cast_card(&mut s, damage);
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state.events.iter().any(|event| matches!(
            event,
            GameEvent::DamageDealt { target: managym::flow::event::DamageTarget::Permanent(id), amount: 2, .. }
                if *id == creature
        )));
        assert!(s.game().state.stack_objects.is_empty());
        if life > 2 {
            assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        }
        assert_eq!(s.game().is_game_over(), life == 2);
        s.assert_life(0, if life == 2 { 0 } else { 2 });
        s.assert_life(1, if life == 2 { 20 } else { 19 });
    }
}

/// Kinnan adds one mana of a type a nonland permanent produced, and never
/// for a land (CR 106.12, 605.1b).
#[test]
fn kinnan_doubles_a_mana_creature_but_not_a_land() {
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy", "Llanowar Elves", "Forest"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    clear_summoning_sickness(&mut s, elves);
    s.allow_priority_floats();
    assert_eq!(
        s.game().producible_mana(PlayerId(0)),
        managym::state::mana::Mana::parse("GGG")
    );
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == forest),
    );
    assert_eq!(
        s.game().state.players[0].mana_pool,
        managym::state::mana::Mana::parse("G")
    );
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == elves),
    );
    assert_eq!(
        s.game().state.players[0].mana_pool,
        managym::state::mana::Mana::parse("GGG")
    );
}

/// Kinnan's activation looks at five cards, offers only non-Human creatures,
/// and sends the other four to the bottom of the library.
#[test]
fn kinnan_puts_a_non_human_creature_from_the_top_five_onto_the_battlefield() {
    use crate::support::game::pin_top;

    let mut s = five_color_unfunded_setup(&[
        "Kinnan, Bonder Prodigy",
        "Gray Ogre",
        "Llanowar Elves",
        "Opt",
        "Forest",
        "Island",
        "Plains",
    ]);
    let kinnan = s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let top = pin_top(
        &mut s,
        &[
            "Opt",
            "Gray Ogre",
            "Kinnan, Bonder Prodigy",
            "Llanowar Elves",
            "Forest",
            "Island",
        ],
    );
    s.set_player_mana_pool(0, "5GU");
    activate(&mut s, kinnan, 0);
    resolve_top(&mut s);
    let offered = offered_cards(&s);
    assert_eq!(
        offered.len(),
        2,
        "only the non-Human creatures: {offered:?}"
    );
    assert!(offered.contains(&top[1]) && offered.contains(&top[3]));
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Battlefield));
    for unchosen in [top[0], top[2], top[3], top[4]] {
        assert_eq!(zone_of(&s, unchosen), Some(ZoneType::Library));
    }
    assert_eq!(zone_of(&s, top[5]), Some(ZoneType::Library));
    assert_eq!(library_top(&s, 0), top[5]);
}

#[test]
fn kinnan_doubles_mana_from_a_sacrificed_nontoken_artifact() {
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy", "Omni-Cheese Pizza"]);
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let pizza = s.force_permanent_on_battlefield(0, "Omni-Cheese Pizza");
    let card = card_of(&s, pizza);
    s.set_player_mana_pool(0, "1");
    s.allow_priority_floats();
    activate(&mut s, pizza, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
}

/// Kinnan also doubles a Treasure's mana, which is sacrificed as it is tapped
/// (CR 106.12): the second mana matches the color the Treasure produced.
#[test]
fn kinnan_doubles_a_treasure_tap_sacrifice() {
    use crate::support::{inspect::permanent_named, play::settle};
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy"]);
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    s.game_mut().create_token("token.treasure", PlayerId(0));
    let treasure = permanent_named(&s, "Treasure Token");
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::activate_first(&mut s, treasure);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    let pool = &s.game().state.players[0].mana_pool;
    assert_eq!(pool.total(), 2, "one produced, one from Kinnan: {pool:?}");
}

/// Kinnan's extra mana carries none of the tapped source's restriction: a
/// Powerstone's restricted {C} is joined by one unrestricted mana.
#[test]
fn kinnan_adds_unrestricted_mana_to_a_restricted_source() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::game_object::PlayerId;
    use managym::state::mana::Color;
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let stone = s
        .game_mut()
        .create_token("token.powerstone", PlayerId(0))
        .unwrap();
    s.game_mut().state.permanents[stone]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
    s.allow_priority_floats();
    crate::support::play::activate(&mut s, stone, 0);
    // A mana ability surfaces its single printed mode as a Modal choice.
    s.step_action(0);
    // Kinnan's bonus mana is the tapped permanent's own type: restricted
    // units stay restricted, and Kinnan's extra unit is unrestricted.
    let pool = &s.game().state.players[0].mana_pool;
    assert_eq!(pool.total(), 2);
    assert_eq!(pool.unrestricted_colors()[Color::Colorless as usize], 1);
}

/// Tapping for mana means a mana ability with {T} in its cost: Ramos's
/// counter-removal ability gives Kinnan nothing.
#[test]
fn kinnan_ignores_a_mana_ability_without_the_tap_symbol() {
    use crate::support::game::{five_color_unfunded_setup, set_counters};
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy", "Ramos, Dragon Engine"]);
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let ramos = s.force_permanent_on_battlefield(0, "Ramos, Dragon Engine");
    set_counters(&mut s, ramos, CounterKind::PlusOnePlusOne, 5);
    s.allow_priority_floats();
    crate::support::play::activate(&mut s, ramos, 0);
    s.step_action(0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 10);
}

/// Sol Ring's two {C} count as one produced type: Kinnan adds exactly one
/// more {C}, not one per unit (CR 106.12, 605.1b).
#[test]
fn kinnan_adds_one_mana_for_a_sol_ring_tap() {
    use crate::support::game::five_color_unfunded_setup;
    use managym::state::game_object::PlayerId;
    use managym::state::mana::Color;
    let mut s = five_color_unfunded_setup(&["Kinnan, Bonder Prodigy", "Sol Ring"]);
    for permanent in s.game_mut().state.permanents.iter_mut().flatten() {
        permanent.tapped = true;
    }
    s.force_permanent_on_battlefield(0, "Kinnan, Bonder Prodigy");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.game_mut().state.permanents[ring].as_mut().unwrap().tapped = false;
    s.allow_priority_floats();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == ring),
    );
    let pool = &s.game().state.players[PlayerId(0).0 as usize].mana_pool;
    assert_eq!(pool.total(), 3, "{{C}}{{C}} plus Kinnan's one: {pool:?}");
    assert_eq!(pool.unrestricted_colors()[Color::Colorless as usize], 3);
}

/// 2020-04-17 rulings: the power check happens only as the ability is
/// activated.
#[test]
fn bonders_enclave_checks_power_only_on_activation() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, hand},
        play::{activate, offers_ability, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Bonders' Enclave", "Serra Angel", "Gray Ogre"]);
    let enclave = s.force_permanent_on_battlefield(0, "Bonders' Enclave");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "3");
    assert!(!offers_ability(&mut s, enclave, 0));
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    let angel = card_of(&s, angel);
    let before = hand(&s, 0).len();
    activate(&mut s, enclave, 0);
    spend_colorless(&mut s);
    move_card(&mut s, angel, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

#[test]
fn ruinous_ultimatum_spares_your_board_and_every_land() {
    let mut s = five_color_setup(&["Ruinous Ultimatum", "Gray Ogre", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    play_and_settle(&mut s, "Ruinous Ultimatum");
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert!(s.game().state.permanents[forest].is_some());
}

#[test]
fn inspired_ultimatum_gains_burns_and_draws() {
    let mut s = five_color_setup(&["Inspired Ultimatum"]);
    cast(&mut s, "Inspired Ultimatum");
    let before = library(&s, 0).len();
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (25, 15));
    let after = library(&s, 0).len();
    assert_eq!(before - after, 5);
}

#[test]
fn eerie_ultimatum_returns_one_permanent_card_of_each_name() {
    let mut s = five_color_setup(&["Eerie Ultimatum", "Gray Ogre", "Gray Ogre", "Sol Ring"]);
    let first = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let second = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    cast(&mut s, "Eerie Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, first);
    assert!(!offered_cards(&s).contains(&second));
    select_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
}

#[test]
fn emergent_ultimatum_shuffles_the_opponents_pick_and_casts_the_rest_free() {
    let mut s = five_color_setup(&[
        "Emergent Ultimatum",
        "Gray Ogre",
        "Divination",
        "Llanowar Elves",
    ]);
    let found: Vec<_> = ["Gray Ogre", "Divination", "Llanowar Elves"]
        .into_iter()
        .map(|name| library_card(&s, 0, name))
        .collect();
    cast(&mut s, "Emergent Ultimatum");
    resolve_top(&mut s);
    for &card in &found {
        select_card(&mut s, card);
    }
    // The opponent shuffles the Ogre back.
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let pick = offered_cards(&s)[0];
    select_card(&mut s, pick);
    let mut cast_count = 0;
    for _ in 0..30 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            if s.game().state.stack_objects.is_empty() {
                break;
            }
            s.pass_priority();
            continue;
        }
        let cast = s
            .action_space()
            .actions
            .iter()
            .position(|action| !matches!(action, Action::Decline { .. }));
        cast_count += 1;
        s.step_action(cast.unwrap_or(0));
    }
    assert!(cast_count >= 2);
}

#[test]
fn genesis_ultimatum_selects_a_modal_front_from_a_short_library() {
    use crate::support::game::pin_top;

    let mut s = five_color_setup(&[
        "Genesis Ultimatum",
        "Bruce Banner",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let top = pin_top(
        &mut s,
        &["Bruce Banner", "Forest", "Gray Ogre", "Hill Giant"],
    );
    let spell = cast(&mut s, "Genesis Ultimatum");
    for id in library(&s, 0) {
        if !top.contains(&id) {
            move_card(&mut s, id, ZoneType::Exile);
        }
    }
    resolve_top(&mut s);
    for &id in &top[..3] {
        select_card(&mut s, id);
    }
    settle(&mut s);
    for name in ["Bruce Banner", "Forest", "Gray Ogre"] {
        assert_eq!(s.battlefield_permanents_named(0, name).len(), 1);
    }
    assert_eq!(zone_of(&s, top[3]), Some(ZoneType::Hand));
    assert!(library(&s, 0).is_empty());
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
}

#[test]
fn genesis_ultimatum_deploys_permanents_and_draws_the_rest() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Genesis Ultimatum", "Gray Ogre", "Divination"]);
    let top = pin_top(&mut s, &["Gray Ogre", "Divination"]);
    cast(&mut s, "Genesis Ultimatum");
    resolve_top(&mut s);
    assert!(!offered_cards(&s).contains(&top[1]));
    select_card(&mut s, top[0]);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Hand));
}

/// Only monocolored cards can be found (CR 105.2a), and a lone find is the
/// opponent's pick: it shuffles back and nothing is cast.
#[test]
fn emergent_ultimatum_with_one_card_found_casts_nothing() {
    let mut s = five_color_setup(&[
        "Emergent Ultimatum",
        "Gray Ogre",
        "Sol Ring",
        "Kotis, the Fangkeeper",
    ]);
    let gold = library_card(&s, 0, "Kotis, the Fangkeeper");
    let ogre = library_card(&s, 0, "Gray Ogre");
    let ring = library_card(&s, 0, "Sol Ring");
    let ultimatum = cast(&mut s, "Emergent Ultimatum");
    resolve_top(&mut s);
    assert!(!offered_cards(&s).contains(&ring));
    assert!(!offered_cards(&s).contains(&gold));
    // The Ogre is the only monocolored card, so the search ends with it and
    // the opponent has one card to pick.
    select_card(&mut s, ogre);
    if s.action_space().player == Some(PlayerId(1)) {
        let pick = offered_cards(&s)[0];
        select_card(&mut s, pick);
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, now(&s, ultimatum)), Some(ZoneType::Exile));
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// "The rest into your hand": an Aura with nothing it can enchant can't enter
/// (CR 303.4g), so it is part of the rest.
#[test]
fn genesis_ultimatum_draws_an_aura_with_nothing_to_enchant() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Genesis Ultimatum", "Rancor"]);
    let aura = pin_top(&mut s, &["Rancor"])[0];
    cast(&mut s, "Genesis Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, aura);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, aura)), Some(ZoneType::Hand));
}

/// Eerie Ultimatum rulings: one card alone may be returned, and it enters as
/// the spell resolves with no priority after the choice.
#[test]
fn eerie_ultimatum_may_return_just_one_card() {
    let mut s = five_color_setup(&["Eerie Ultimatum", "Gray Ogre", "Sol Ring"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    cast(&mut s, "Eerie Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Graveyard));
}

/// Spells cast while Emergent Ultimatum resolves may target it, though it has
/// left the stack by the time they resolve.
#[test]
fn emergent_ultimatum_can_be_targeted_by_the_spells_it_casts() {
    let mut s = five_color_setup(&["Emergent Ultimatum", "Counterspell", "Gray Ogre"]);
    let counter = library_card(&s, 0, "Counterspell");
    let ogre = library_card(&s, 0, "Gray Ogre");
    let ultimatum = cast(&mut s, "Emergent Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, counter);
    select_card(&mut s, ogre);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    // The opponent shuffles the Ogre back.
    let pick = offered_cards(&s)
        .into_iter()
        .find(|&card| s.game().state[card].name == "Gray Ogre")
        .unwrap();
    select_card(&mut s, pick);
    let card = now(&s, counter);
    select_card(&mut s, card);
    let target = Target::StackSpell(now(&s, ultimatum));
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(offered_targets(&s).contains(&target));
        assert!(s.choose_target(target));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, counter)), Some(ZoneType::Graveyard));
    // Ultimatum exiled itself first, so Counterspell's target was gone.
    assert_eq!(zone_of(&s, now(&s, ultimatum)), Some(ZoneType::Exile));
}

/// "You may": every permanent card can be left for the hand.
#[test]
fn genesis_ultimatum_may_deploy_nothing() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Genesis Ultimatum", "Gray Ogre"]);
    let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
    cast(&mut s, "Genesis Ultimatum");
    resolve_top(&mut s);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Hand));
}

/// Enters triggers wait until Genesis Ultimatum has exiled itself.
#[test]
fn genesis_ultimatum_is_exiled_before_enters_triggers_are_stacked() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Genesis Ultimatum", "Wall of Omens"]);
    let wall = pin_top(&mut s, &["Wall of Omens"])[0];
    let genesis = cast(&mut s, "Genesis Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, wall);
    if s.action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::Decline { .. }))
    {
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    }
    assert_eq!(zone_of(&s, now(&s, genesis)), Some(ZoneType::Exile));
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

/// An Aura put onto the battlefield picks its host without targeting, so
/// hexproof does not protect it.
#[test]
fn genesis_ultimatum_attaches_an_aura_to_a_hexproof_creature() {
    use crate::support::game::pin_top;
    let mut s = five_color_setup(&["Genesis Ultimatum", "Rancor", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    let aura = pin_top(&mut s, &["Rancor"])[0];
    cast(&mut s, "Genesis Ultimatum");
    resolve_top(&mut s);
    select_card(&mut s, aura);
    for _ in 0..3 {
        let host = s
            .action_space()
            .actions
            .iter()
            .position(|action| !matches!(action, Action::Decline { .. }));
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        s.step_action(host.unwrap_or(0));
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, aura)), Some(ZoneType::Battlefield));
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
}

/// Inspired Ultimatum: you may be the player who gains life, one illegal
/// target leaves the rest, and with both illegal nothing happens.
#[test]
fn inspired_ultimatum_resolves_unless_every_target_is_illegal() {
    for both in [false, true] {
        let mut s = five_color_setup(&["Inspired Ultimatum", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Inspired Ultimatum");
        let before = library(&s, 0).len();
        let gainer = PlayerId(usize::from(both));
        assert!(s.choose_target(Target::Player(gainer)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        if both {
            player_effect(&mut s, 1, Modification::Hexproof, EffectDuration::EndOfTurn);
        }
        let card = card_of(&s, ogre);
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        let drawn = before - library(&s, 0).len();
        if both {
            assert_eq!((s.life(1), drawn), (20, 0));
        } else {
            assert_eq!((s.life(0), drawn), (25, 5));
        }
    }
}

/// Reconnaissance Mission: cycling {2} draws a card from hand.
#[test]
fn reconnaissance_mission_cycles_for_two_or_one_with_zirda() {
    use crate::support::{game::force_new_card_in_hand, inspect::has_action};
    for reduced in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Reconnaissance Mission",
            "Forest",
            "Zirda, the Dawnwaker",
        ]);
        if reduced {
            s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
        }
        let card = force_new_card_in_hand(&mut s, 0, "Reconnaissance Mission");
        let cycle =
            |a: &Action| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card);
        if !reduced {
            s.set_player_mana_pool(0, "1");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!has_action(&s, cycle));
        s.set_player_mana_pool(0, if reduced { "1" } else { "2" });
        s.game_mut().scenario_refresh_priority().unwrap();
        let hand = s.zone_size(0, ZoneType::Hand);
        choose(&mut s, cycle);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

#[test]
fn zirda_reduces_equip_two_to_one() {
    let sword = "Sword of Fire and Ice";
    let mut s = five_color_unfunded_setup(&[sword, "Zirda, the Dawnwaker"]);
    let zirda = s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
    let equipment = s.force_permanent_on_battlefield(0, sword);
    assert!(!offers_ability(&mut s, equipment, 0));
    s.set_player_mana_pool(0, "1");
    activate(&mut s, equipment, 0);
    assert!(s.choose_target(Target::Permanent(zirda)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(zirda).pt(), (5, 5));
}

/// Extinction Event exiles every creature with the chosen mana-value parity;
/// zero counts as even.
#[test]
fn extinction_event_exiles_the_chosen_parity() {
    use crate::support::play::choose_entry_value;
    let mut s = five_color_setup(&["Extinction Event", "Gray Ogre", "Hill Giant", "Mountain"]);
    let odd = s.force_permanent_on_battlefield(0, "Gray Ogre"); // mana value 3
    let even = s.force_permanent_on_battlefield(1, "Hill Giant"); // mana value 4
    cast(&mut s, "Extinction Event");
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "odd");
    settle(&mut s);
    assert!(s.game().state.permanents[odd].is_none());
    assert!(s.game().state.permanents[even].is_some());
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
}

/// A token that is not a copy has mana value 0, so it counts as even and
/// Extinction Event exiles it only when "even" is chosen (CR 202.3b).
#[test]
fn extinction_event_treats_a_noncopy_token_as_mana_value_zero() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, choose_entry_value, settle},
    };
    let mut s = five_color_setup(&["Extinction Event", "Dragon Fodder", "Gray Ogre", "Mountain"]);
    s.set_player_mana_pool(0, "1R");
    let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
    cast_card(&mut s, fodder);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
    let odd = s.force_permanent_on_battlefield(1, "Gray Ogre"); // mana value 3
    let event = force_new_card_in_hand(&mut s, 0, "Extinction Event");
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, event);
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "even");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Goblin Token").is_empty());
    assert!(s.game().state.permanents[odd].is_some());
}

/// Reconnaissance Mission triggers once per creature that deals combat damage
/// to a player, and each resolution asks again whether to draw.
#[test]
fn reconnaissance_mission_triggers_per_creature_and_the_draw_is_optional_each_time() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::hand,
        play::{attack_with_group, choose_mode},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_setup(&["Reconnaissance Mission", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Reconnaissance Mission");
    let ogres = [
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
        s.force_permanent_on_battlefield(0, "Gray Ogre"),
    ];
    for ogre in ogres {
        clear_summoning_sickness(&mut s, ogre);
    }
    for _ in 0..4 {
        if s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            break;
        }
        s.pass_priority();
    }
    attack_with_group(&mut s, &ogres);
    let before = hand(&s, 0).len();
    let mut asked = Vec::new();
    for _ in 0..40 {
        if s.action_space().kind == ActionSpaceKind::Modal {
            // Draw the first time, decline the second.
            let take = asked.is_empty();
            asked.push(take);
            choose_mode(&mut s, usize::from(!take));
        } else if s.action_space().kind == ActionSpaceKind::OrderTriggers {
            s.step_action(0);
        } else if s.life(1) < 20 && asked.len() == 2 {
            break;
        } else {
            s.pass_priority();
        }
    }
    assert_eq!(asked, [true, false], "one optional draw per creature");
    s.assert_life(1, 16);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Winota triggers for each attacking non-Human, not for a Human attacker;
/// the Human found among the top six enters tapped and attacking with
/// indestructible, and the other five go to the bottom.
#[test]
fn winota_puts_a_human_from_the_top_six_onto_the_battlefield_attacking() {
    use crate::support::play::{attack_with, select_card};
    use managym::flow::turn::StepKind;
    use managym::state::{card::Keyword, zone::ZoneType};

    let mut s = five_color_setup(&[
        "Winota, Joiner of Forces",
        "Gray Ogre",
        "Tymna the Weaver",
        "Craw Wurm",
    ]);
    let winota = s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, winota);
    clear_summoning_sickness(&mut s, ogre);
    let pinned = crate::support::game::pin_top(&mut s, &["Craw Wurm", "Tymna the Weaver"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    for _ in 0..4 {
        if !offered_cards(&s).is_empty() {
            break;
        }
        s.pass_priority();
    }
    let offered = offered_cards(&s);
    assert_eq!(
        offered,
        vec![now(&s, pinned[1])],
        "only the Human is offered"
    );
    select_card(&mut s, offered[0]);
    assert_eq!(zone_of(&s, pinned[0]), Some(ZoneType::Library));
    let tymna = permanent_named(&s, "Tymna the Weaver");
    assert!(tapped(&s, tymna));
    assert!(keywords(&s, tymna).has(Keyword::Indestructible));
}

#[test]
fn winota_bottoms_all_six_cards_when_none_is_human() {
    use crate::support::{
        game::pin_top,
        inspect::{library, library_top},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[
        "Winota, Joiner of Forces",
        "Gray Ogre",
        "Craw Wurm",
        "Tymna the Weaver",
    ]);
    s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let pinned = pin_top(
        &mut s,
        &[
            "Gray Ogre",
            "Craw Wurm",
            "Gray Ogre",
            "Craw Wurm",
            "Gray Ogre",
            "Craw Wurm",
            "Tymna the Weaver",
        ],
    );
    attack_with(&mut s, ogre);
    for _ in 0..4 {
        assert!(offered_cards(&s).is_empty());
        if s.game().state.stack_objects.is_empty() {
            break;
        }
        s.pass_priority();
    }
    assert!(offered_cards(&s).is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Tymna the Weaver")
        .is_empty());
    assert_eq!(library_top(&s, 0), now(&s, pinned[6]));
    let library = library(&s, 0);
    for card in &pinned[..6] {
        assert!(library[..6].contains(&now(&s, *card)));
    }
}

#[test]
fn winota_ignores_a_human_attacker() {
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Winota, Joiner of Forces", "Tymna the Weaver"]);
    let winota = s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    clear_summoning_sickness(&mut s, winota);
    let pinned = crate::support::game::pin_top(&mut s, &["Tymna the Weaver"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, winota);
    s.pass_priority();
    assert!(offered_cards(&s).is_empty());
    assert_eq!(
        zone_of(&s, pinned[0]),
        Some(managym::state::zone::ZoneType::Library)
    );
}

/// Pass priority until Winota's trigger offers a Human to put onto the battlefield.
fn winota_offer(s: &mut crate::support::game::Scenario) {
    for _ in 0..4 {
        if !offered_cards(s).is_empty() {
            return;
        }
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        } else {
            s.step_action(0);
        }
    }
    panic!("Winota's trigger offered no card");
}

/// Each attacking non-Human triggers Winota on its own: two Ogres put two
/// Humans onto the battlefield, one per trigger.
#[test]
fn winota_triggers_separately_for_each_attacking_non_human() {
    use crate::support::play::{attack_with_group, select_card};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[
        "Winota, Joiner of Forces",
        "Gray Ogre",
        "Tymna the Weaver",
        "Adeline, Resplendent Cathar",
    ]);
    s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, first);
    clear_summoning_sickness(&mut s, second);
    let top = crate::support::game::pin_top(&mut s, &["Tymna the Weaver"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[first, second]);
    winota_offer(&mut s);
    select_card(&mut s, top[0]);
    let next = crate::support::game::pin_top(&mut s, &["Adeline, Resplendent Cathar"]);
    winota_offer(&mut s);
    select_card(&mut s, next[0]);
    for name in ["Tymna the Weaver", "Adeline, Resplendent Cathar"] {
        assert!(
            tapped(&s, permanent_named(&s, name)),
            "{name} entered attacking"
        );
    }
}

/// The Human's controller chooses whether it attacks the player or a planeswalker.
#[test]
fn winota_human_chooses_which_defender_it_attacks() {
    use crate::support::{
        game::set_counters,
        inspect::offered_targets,
        play::{attack_with, select_card},
    };
    use managym::{
        flow::{combat::AttackTarget, turn::StepKind},
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    let mut s = five_color_setup(&[
        "Winota, Joiner of Forces",
        "Gray Ogre",
        "Tymna the Weaver",
        "Ajani Resolute",
    ]);
    s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    let top = crate::support::game::pin_top(&mut s, &["Tymna the Weaver"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    winota_offer(&mut s);
    select_card(&mut s, top[0]);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    assert!(offered.contains(&Target::Permanent(walker)));
    assert!(s.choose_target(Target::Permanent(walker)));
    let human = permanent_named(&s, "Tymna the Weaver");
    assert_eq!(
        s.game().state.combat.as_ref().unwrap().defender(human),
        Some(AttackTarget::Permanent(walker_object))
    );
}

/// Dáin's attack tax applies when attackers are declared; a Human Winota
/// puts onto the battlefield attacking pays nothing (the ruling's Propaganda
/// case: attack restrictions and costs only affect the declaration).
#[test]
fn winota_human_enters_attacking_past_an_attack_tax() {
    use crate::support::play::{attack_with, select_card};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    let mut s = five_color_setup(&[
        "Winota, Joiner of Forces",
        "Gray Ogre",
        "Tymna the Weaver",
        "Dáin, Lord of the Iron Hills",
        "Plains",
    ]);
    s.force_permanent_on_battlefield(0, "Winota, Joiner of Forces");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.force_permanent_on_battlefield(1, "Dáin, Lord of the Iron Hills");
    s.game_mut().state.players[1].enduring_story = true;
    let lands = [
        s.force_permanent_on_battlefield(0, "Plains"),
        s.force_permanent_on_battlefield(0, "Plains"),
    ];
    let top = crate::support::game::pin_top(&mut s, &["Tymna the Weaver"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        s.step_action(0);
    }
    winota_offer(&mut s);
    select_card(&mut s, top[0]);
    let human = permanent_named(&s, "Tymna the Weaver");
    assert!(s
        .game()
        .state
        .combat
        .as_ref()
        .unwrap()
        .defender(human)
        .is_some());
    let tapped_lands = lands.iter().filter(|&&l| tapped(&s, l)).count();
    assert_eq!(tapped_lands, 1, "only the Ogre's declaration paid the tax");
}

/// The companion condition checks the starting main deck before any draw.
fn can_reveal_companion(card: &str, main_deck_card: &str) -> bool {
    use managym::state::player::PlayerConfig;
    let game = managym::Game::new(
        vec![
            PlayerConfig::new(
                "companion",
                [("Forest".into(), 12), (main_deck_card.into(), 1)].into(),
            )
            .with_sideboard([(card.into(), 1), ("Counterspell".into(), 1)].into()),
            PlayerConfig::new("opponent", [("Mountain".into(), 12)].into()),
        ],
        7,
        false,
    );
    game.action_space().unwrap().actions.iter().any(|action| {
        matches!(action, Action::SelectCard { object, .. } if game.state[*object].name == card)
    })
}

#[test]
fn jegantha_requires_distinct_printed_symbols() {
    assert!(can_reveal_companion(
        "Jegantha, the Wellspring",
        "Gray Ogre"
    ));
    assert!(!can_reveal_companion(
        "Jegantha, the Wellspring",
        "Counterspell"
    ));
    // CR 709.4b: each half has just one red symbol, but the card has two.
    assert!(!can_reveal_companion(
        "Jegantha, the Wellspring",
        "Dead // Gone"
    ));
    assert!(can_reveal_companion(
        "Jegantha, the Wellspring",
        "Life // Death"
    ));
}

#[test]
fn jegantha_checks_symbols_across_split_halves() {
    // CR 709.4b. Fire and Ice each print {1}, even with distinct colors.
    for (card, eligible) in [
        ("Fire // Ice", false),
        ("Spiked Corridor // Torture Pit", false),
        ("Consign // Oblivion", true),
        ("Life // Death", true),
    ] {
        assert_eq!(
            can_reveal_companion("Jegantha, the Wellspring", card),
            eligible,
            "{card}"
        );
    }
}

#[test]
fn jegantha_produces_five_nongeneric_mana() {
    let mut s = five_color_unfunded_setup(&["Jegantha, the Wellspring"]);
    let jegantha = s.force_permanent_on_battlefield(0, "Jegantha, the Wellspring");
    clear_summoning_sickness(&mut s, jegantha);
    s.allow_priority_floats();
    crate::support::play::tap_for_mana(&mut s, jegantha);
    let mana = s.game().state.players[0].mana_pool.mana();
    assert!(mana.can_pay(&managym::state::mana::ManaCost::parse("WUBRG")));
    assert!(!mana.can_pay(&managym::state::mana::ManaCost::parse("1")));
}

#[test]
fn jegantha_funds_colored_pips_while_lands_pay_generic() {
    use crate::support::{
        game::move_to_hand,
        play::{cast_card, castable, pay_rest, tap_for_mana},
    };

    for (spell, lands, payable) in [
        (
            "Concerted Effort",
            &["Plains", "Wastes", "Wastes"][..],
            true,
        ),
        ("Gray Ogre", &["Mountain", "Mountain"][..], true),
        ("Concerted Effort", &["Plains"][..], false),
    ] {
        let mut s = five_color_unfunded_setup(&["Jegantha, the Wellspring", spell, "Wastes"]);
        let jegantha = s.force_permanent_on_battlefield(0, "Jegantha, the Wellspring");
        clear_summoning_sickness(&mut s, jegantha);
        for land in lands {
            s.force_permanent_on_battlefield(0, land);
        }
        s.allow_priority_floats();
        tap_for_mana(&mut s, jegantha);
        let card = move_to_hand(&mut s, spell);
        assert_eq!(castable(&mut s, card), payable, "{spell} with {lands:?}");
        if payable {
            cast_card(&mut s, card);
            pay_rest(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Battlefield));
        }
    }
}

#[test]
fn kaheera_accepts_changeling_and_buffs_other_matching_creatures() {
    let name = "Kaheera, the Orphanguard";
    assert!(can_reveal_companion(name, "Chameleon Colossus"));
    assert!(!can_reveal_companion(name, "Gray Ogre"));

    let mut s = five_color_setup(&[name, "Chameleon Colossus", "Gray Ogre"]);
    let kaheera = s.force_permanent_on_battlefield(0, name);
    let changeling = s.force_permanent_on_battlefield(0, "Chameleon Colossus");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(s.game().characteristics(changeling).power, 5);
    assert!(keywords(&s, changeling).has(Keyword::Vigilance));
    assert_eq!(s.game().characteristics(kaheera).power, 3);
    assert_eq!(s.game().characteristics(ogre).power, 2);
}

#[test]
fn lurrus_checks_permanents_and_casts_one_from_your_graveyard() {
    use crate::support::{inspect::can_cast, play::cast_card};
    let name = "Lurrus of the Dream-Den";
    assert!(can_reveal_companion(name, "Divination"));
    assert!(!can_reveal_companion(name, "Gray Ogre"));

    let mut s = five_color_setup(&[name, "Sol Ring", "Llanowar Elves", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, name);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ring));
    assert!(can_cast(&s, elves));
    assert!(!can_cast(&s, ogre));
    cast_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    assert!(!can_cast(&s, elves));
}

#[test]
fn obosh_doubles_odd_sources_only() {
    let name = "Obosh, the Preypiercer";
    assert!(can_reveal_companion(name, "Lightning Bolt"));
    assert!(!can_reveal_companion(name, "Lightning Strike"));

    let mut s = five_color_setup(&[name, "Lightning Bolt", "Lightning Strike", "Ancient Tomb"]);
    s.force_permanent_on_battlefield(0, name);
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 14);
    assert!(s.game().state.events.iter().any(|event| matches!(event,
        GameEvent::DamageDealt { source: Some(source), amount: 6, .. } if *source == bolt
    )));
    cast(&mut s, "Lightning Strike");
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 11);

    let tomb = s.force_permanent_on_battlefield(0, "Ancient Tomb");
    s.allow_priority_floats();
    crate::support::play::tap_for_mana(&mut s, tomb);
    assert_eq!(s.life(0), 18, "Ancient Tomb has mana value zero");
}

#[test]
fn umori_offers_creature_and_reduces_spells_of_the_chosen_type() {
    use crate::support::{game::move_from_library, inspect::can_cast};
    let mut s = five_color_setup(&["Umori, the Collector", "Gray Ogre", "Lightning Strike"]);
    s.set_player_mana_pool(0, "2BB");
    cast(&mut s, "Umori, the Collector");
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    let labels = offer_labels(&s);
    let creature = labels
        .iter()
        .position(|label| label == "Choose Creature")
        .unwrap();
    assert!(labels.iter().any(|label| label == "Choose Land"));
    s.step_action(creature);
    let ogre = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Hand);
    let strike = move_from_library(&mut s, 0, "Lightning Strike", ZoneType::Hand);
    s.set_player_mana_pool(0, "CR");
    // Spend the same two units on Gray Ogre, whose printed cost is {2}{R}.
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, ogre));
    assert!(can_cast(&s, strike));
    s.set_player_mana_pool(0, "CC");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ogre));
    s.set_player_mana_pool(0, "CR");
    crate::support::play::cast_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Battlefield));
}

#[test]
fn zirda_checks_own_front_face_activated_abilities() {
    let zirda = "Zirda, the Dawnwaker";
    assert!(can_reveal_companion(zirda, "Basilisk Collar"));
    assert!(can_reveal_companion(zirda, "Ajani, Caller of the Pride"));
    assert!(!can_reveal_companion(zirda, "Biolume Egg"));
    assert!(!can_reveal_companion(zirda, "Imprisoned in the Moon"));
}

#[test]
fn zirda_counts_intrinsic_land_abilities_and_leaves_the_mana_floor() {
    use managym::state::mana::ManaCost;
    let name = "Zirda, the Dawnwaker";
    assert!(can_reveal_companion(name, "Mountain"));
    assert!(!can_reveal_companion(name, "Gray Ogre"));

    let mut s = five_color_unfunded_setup(&[name, "Gray Ogre"]);
    let zirda = s.force_permanent_on_battlefield(0, name);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, zirda);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!offers_ability(&mut s, zirda, 0));
    s.set_player_mana_pool(0, "C");
    assert!(s
        .game()
        .can_pay_mana_cost(PlayerId(0), &ManaCost::parse("1")));
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, zirda, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(tapped(&s, zirda));
}

#[test]
fn companion_declaration_and_special_action_use_the_live_game() {
    use managym::state::{
        mana::{Mana, ManaRestriction},
        player::{GameSetup, PlayerConfig},
    };
    let name = "Kaheera, the Orphanguard";
    let config = |name_of_player| {
        PlayerConfig::new(
            name_of_player,
            [
                ("Forest".into(), 12),
                ("Phyrexian Tower".into(), 1),
                ("Chameleon Colossus".into(), 1),
                (name.into(), 1),
            ]
            .into(),
        )
        .with_sideboard([(name.into(), 1), ("Counterspell".into(), 1)].into())
    };
    let mut setup = GameSetup::from(vec![config("first"), config("second")]);
    setup.decklists = DecklistDisclosure::Closed.into();
    let mut game = managym::Game::new(setup.clone(), 7, true);
    let owner = PlayerId(0);
    let viewer = PlayerId(1);
    let choose = |game: &mut managym::Game, matches: fn(&Action) -> bool| {
        let idx = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(matches)
            .unwrap();
        game.step(idx).unwrap();
    };

    for player in [owner, viewer] {
        assert_eq!(game.state.zones.size(ZoneType::Hand, player), 0);
    }
    assert_eq!(game.action_space().unwrap().player, Some(owner));
    let before = Observation::for_player(&game, viewer);
    assert!(before.opponent.companion.is_none());
    assert!(before
        .agent_sideboard
        .iter()
        .all(|card| card.owner_id == before.agent.id));

    let known = game.known_decklist(owner).unwrap();
    let without_companion = managym::state::deck::Deck {
        main: [("Plains".into(), 15)].into(),
        sideboard: [("Sol Ring".into(), 1), ("Mountain".into(), 1)].into(),
    };
    // The second seat's unrevealed roster cannot change the first offer.
    assert!(game
        .hypothesize_decklist(&known, &without_companion, 42)
        .is_ok());

    choose(&mut game, |action| {
        matches!(action, Action::SelectCard { .. })
    });
    assert_eq!(game.action_space().unwrap().player, Some(viewer));
    assert_eq!(game.state.zones.size(ZoneType::Hand, owner), 0);
    let known = game.known_decklist(owner).unwrap();
    // Once the second seat is choosing, a hypothesis must support that prompt.
    assert!(game
        .hypothesize_decklist(&known, &without_companion, 42)
        .is_err());
    let known = game.known_decklist(viewer).unwrap();
    assert_eq!(known.known_sideboard[name], 1);
    let deck = managym::state::deck::Deck {
        main: [("Plains".into(), 15)].into(),
        sideboard: [(name.into(), 1), ("Sol Ring".into(), 1)].into(),
    };
    let revealed = game.state.players[owner.0].companion.unwrap();
    for hypothesis in [&setup[owner.0].deck, &deck] {
        let branch = game.hypothesize_decklist(&known, hypothesis, 42).unwrap();
        assert_eq!(branch.state.players[owner.0].companion, Some(revealed));
    }
    let incompatible = managym::state::deck::Deck {
        main: [("Plains".into(), 14), ("Gray Ogre".into(), 1)].into(),
        sideboard: deck.sideboard,
    };
    assert!(game
        .hypothesize_decklist(&known, &incompatible, 42)
        .is_err());

    choose(&mut game, |action| matches!(action, Action::Decline { .. }));
    for player in [owner, viewer] {
        assert_eq!(game.state.zones.size(ZoneType::Hand, player), 7);
        choose(&mut game, |action| {
            matches!(action, Action::ChooseMode { mode: 0, .. })
        });
    }
    assert!(game.state.players[viewer.0].companion.is_none());
    for _ in 0..8 {
        if game.can_cast_sorceries(owner) {
            break;
        }
        choose(&mut game, |action| {
            matches!(action, Action::PassPriority { .. })
        });
    }

    assert!(game.can_cast_sorceries(owner));
    game.scenario_force_battlefield(owner, name, true).unwrap();
    let tower = game
        .scenario_force_battlefield(owner, "Phyrexian Tower", true)
        .unwrap();
    let creature = game
        .scenario_force_battlefield(owner, "Chameleon Colossus", true)
        .unwrap();
    let pool = &mut game.state.players[owner.0].mana_pool;
    pool.add(
        &Mana::restricted_to(ManaRestriction::ExceptNonartifactSpells, [0, 0, 0, 0, 0, 1]),
        None,
    );
    game.scenario_refresh_priority().unwrap();
    choose(&mut game, |action| {
        matches!(action, Action::TakeCompanion { .. })
    });
    let sacrifice = game.permanent_object(creature).unwrap();
    for _ in 0..8 {
        let space = game.action_space().unwrap();
        if space.kind == ActionSpaceKind::Priority {
            break;
        }
        if let Some(index) = space.actions.iter().position(
            |action| matches!(action, Action::SelectCard { object, .. } if *object == sacrifice),
        ) {
            game.step(index).unwrap();
        } else {
            choose(&mut game, |action| {
                matches!(
                    action,
                    Action::ActivateAbility {
                        ability_index: 0,
                        ..
                    } | Action::PayCost { .. }
                        | Action::ChooseMode { .. }
                )
            });
        }
    }
    assert!(game.state.permanents[tower].as_ref().unwrap().tapped);
    assert!(game.state.permanents[creature].is_none());
    assert_eq!(game.action_space().unwrap().player, Some(owner));
    assert!(game.state.stack_objects.is_empty());
    let card = game.state.object_of(revealed.card);
    assert!(game.state.zones.contains(card, ZoneType::Hand, owner));
    let known = game.known_decklist(viewer).unwrap();
    assert_eq!(known.known_sideboard[name], 1);
    assert_eq!(known.known_main[name], 1);
    let after = Observation::for_player(&game, viewer);
    assert!(!after.opponent.companion.unwrap().available);
    assert!(!game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .any(|action| { matches!(action, Action::TakeCompanion { .. }) }));

    game.state.players[owner.0]
        .mana_pool
        .add(&Mana::parse("GGC"), None);
    game.scenario_refresh_priority().unwrap();
    choose(&mut game, |action| {
        matches!(action, Action::CastSpell { .. })
    });
    let cast_zone = game
        .state
        .zones
        .zone_of(game.state.object_of(revealed.card));
    assert!(matches!(
        cast_zone,
        Some(ZoneType::Stack | ZoneType::Battlefield)
    ));
}

#[test]
fn lurrus_caps_announced_x_and_cannot_play_a_land() {
    use crate::support::{inspect::can_play_land, play::cast_card};
    let mut s = five_color_setup(&["Lurrus of the Dream-Den", "Engineered Explosives"]);
    s.force_permanent_on_battlefield(0, "Lurrus of the Dream-Den");
    let spell = plant_in_graveyard(&mut s, 0, "Engineered Explosives");
    let land = plant_in_graveyard(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, land));
    cast_card(&mut s, spell);
    assert_eq!(offer_labels(&s), ["X = 0", "X = 1", "X = 2"]);
}

#[test]
fn lurrus_allowances_belong_to_the_granting_permanent() {
    use crate::support::{inspect::can_cast, play::cast_card};
    let name = "Lurrus of the Dream-Den";
    let mut s = five_color_setup(&[
        name,
        "Muldrotha, the Gravetide",
        "Sol Ring",
        "Llanowar Elves",
    ]);
    let first = s.force_permanent_on_battlefield(0, name);
    s.force_permanent_on_battlefield(0, "Muldrotha, the Gravetide");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");

    s.game_mut().scenario_refresh_priority().unwrap();
    let ring = now(&s, ring);
    let offers = s.action_space().actions.clone();
    let index = offers
        .iter()
        .enumerate()
        .find_map(|(index, action)| {
            matches!(action, Action::CastSpell { object, .. } if *object == ring)
                .then_some(index)
                .filter(|&index| offer_labels(&s)[index].contains("Muldrotha"))
        })
        .expect("Muldrotha offers its own permission");
    s.step_action(index);
    settle(&mut s);

    let elves = now(&s, elves);
    assert!(can_cast(&s, elves));
    // Spend Lurrus's own permission, while Muldrotha's artifact allowance is spent.
    let second_ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    cast_card(&mut s, second_ring);
    settle(&mut s);
    let third_ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, third_ring));

    let card = card_of(&s, first);
    move_card(&mut s, card, ZoneType::Graveyard);
    s.force_permanent_on_battlefield(0, name);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, third_ring));
}

#[test]
fn jegantha_distinguishes_hybrid_announcements() {
    use managym::state::mana::{Mana, ManaCost, ManaRestriction};
    let mana = Mana::restricted_to(ManaRestriction::CannotPayGeneric, [1, 1, 1, 1, 1, 0]);
    let hybrid = ManaCost::parse("{2/W}");
    let white = hybrid
        .clone()
        .with_announced_hybrid(1, [1, 0, 0, 0, 0, 0, 0], false);
    let generic = hybrid.with_announced_hybrid(1, [0, 0, 0, 0, 0, 0, 2], false);
    assert!(mana.can_pay(&white));
    assert!(!mana.can_pay(&generic));
    assert!(can_reveal_companion(
        "Jegantha, the Wellspring",
        "Jegantha, the Wellspring"
    ));
    assert!(!can_reveal_companion(
        "Jegantha, the Wellspring",
        "Kaheera, the Orphanguard"
    ));
}

#[test]
fn obosh_doubles_only_after_rolling_thunder_divides_announced_x() {
    let mut s = five_color_setup(&["Obosh, the Preypiercer", "Rolling Thunder", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Obosh, the Preypiercer");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "3RR");
    cast(&mut s, "Rolling Thunder");
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.take_action_by_type(managym::agent::action::ActionType::DeclineChoice));
    assert_eq!(s.action_space().actions.len(), 2);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(s.life(1), 16);
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);
}

#[test]
fn obosh_applies_after_trample_assignment() {
    let mut s = five_color_setup(&["Obosh, the Preypiercer", "Gray Ogre", "Bear Cub", "Rancor"]);
    s.force_permanent_on_battlefield(0, "Obosh, the Preypiercer");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
    let bear_card = card_of(&s, bear);
    clear_summoning_sickness(&mut s, ogre);
    cast(&mut s, "Rancor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    crate::support::play::attack_with(&mut s, ogre);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, bear_card)), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 16);
}

#[test]
fn obosh_and_torbran_let_the_affected_player_order_damage() {
    for (first, life) in [("Obosh", 12), ("Torbran", 10)] {
        let mut s = five_color_setup(&[
            "Obosh, the Preypiercer",
            "Torbran, Thane of Red Fell",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Obosh, the Preypiercer");
        s.force_permanent_on_battlefield(0, "Torbran, Thane of Red Fell");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        let index = offer_labels(&s)
            .iter()
            .position(|label| label.contains(first))
            .unwrap();
        s.step_action(index);
        settle(&mut s);
        assert_eq!(s.life(1), life);
    }
}

#[test]
fn companion_condition_is_inert_in_the_main_deck() {
    use managym::state::player::PlayerConfig;
    for name in [
        "Jegantha, the Wellspring",
        "Kaheera, the Orphanguard",
        "Lurrus of the Dream-Den",
        "Obosh, the Preypiercer",
        "Umori, the Collector",
        "Zirda, the Dawnwaker",
    ] {
        let game = managym::Game::new(
            vec![
                PlayerConfig::new(
                    "first",
                    [
                        ("Forest".into(), 12),
                        (name.into(), 1),
                        ("Gray Ogre".into(), 1),
                        ("Counterspell".into(), 1),
                    ]
                    .into(),
                ),
                PlayerConfig::new("second", [("Forest".into(), 12)].into()),
            ],
            7,
            false,
        );
        assert_eq!(game.state.zones.size(ZoneType::Hand, PlayerId(0)), 7);
        assert!(game.state.players[0].companion.is_none());
    }
}

#[test]
fn an_outside_companion_does_not_grant_its_battlefield_abilities() {
    use managym::state::player::PlayerConfig;
    let owner = PlayerId(0);
    let mut game = managym::Game::new(
        vec![
            PlayerConfig::new(
                "first",
                [("Forest".into(), 12), ("Chameleon Colossus".into(), 1)].into(),
            )
            .with_sideboard([("Kaheera, the Orphanguard".into(), 1)].into()),
            PlayerConfig::new("second", [("Mountain".into(), 12)].into()),
        ],
        7,
        false,
    );
    let choice = game
        .action_space()
        .unwrap()
        .actions
        .iter()
        .position(|action| matches!(action, Action::SelectCard { .. }))
        .unwrap();
    game.step(choice).unwrap();
    assert!(game.state.players[0].companion.is_some());
    let colossus = game
        .scenario_force_battlefield(owner, "Chameleon Colossus", true)
        .unwrap();
    assert_eq!(game.characteristics(colossus).power, 4);
    assert!(!game
        .characteristics(colossus)
        .keywords
        .has(Keyword::Vigilance));
}

#[test]
fn umori_needs_one_common_card_type_and_ignores_lands() {
    use managym::state::player::PlayerConfig;
    for (first, second, expected) in [
        ("Arcbound Ravager", "Gray Ogre", true),
        ("Arcbound Ravager", "Sol Ring", true),
        ("Gray Ogre", "Sol Ring", false),
    ] {
        let game = managym::Game::new(
            vec![
                PlayerConfig::new(
                    "first",
                    [
                        ("Forest".into(), 12),
                        ("Dryad Arbor".into(), 1),
                        (first.into(), 2),
                        (second.into(), 1),
                    ]
                    .into(),
                )
                .with_sideboard([("Umori, the Collector".into(), 1)].into()),
                PlayerConfig::new("second", [("Forest".into(), 12)].into()),
            ],
            7,
            false,
        );
        assert_eq!(
            game.action_space()
                .unwrap()
                .actions
                .iter()
                .any(|action| { matches!(action, Action::SelectCard { .. }) }),
            expected
        );
    }
}

#[test]
fn special_x_symbols_are_zero_in_companion_deck_checks() {
    assert!(can_reveal_companion(
        "Lurrus of the Dream-Den",
        "Engineered Explosives"
    ));
    assert!(!can_reveal_companion(
        "Obosh, the Preypiercer",
        "Engineered Explosives"
    ));
}

#[test]
fn zirda_does_not_remove_an_existing_blocker() {
    use crate::support::play::attack_with;
    let name = "Zirda, the Dawnwaker";
    let mut s = five_color_setup(&[name, "Gray Ogre", "Bear Cub"]);
    let zirda = s.force_permanent_on_battlefield(0, name);
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let blocker = s.force_permanent_on_battlefield(1, "Bear Cub");
    let attacker_card = card_of(&s, attacker);
    clear_summoning_sickness(&mut s, zirda);
    clear_summoning_sickness(&mut s, attacker);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, attacker);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.set_player_mana_pool(0, "C");
    activate(&mut s, zirda, 0);
    assert!(s.choose_target(Target::Permanent(blocker)));
    settle(&mut s);
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(
        zone_of(&s, now(&s, attacker_card)),
        Some(ZoneType::Graveyard)
    );
    assert_eq!(s.life(1), 20);
}

#[test]
fn lurrus_cast_remains_announced_if_the_spell_sacrifices_lurrus() {
    use crate::support::play::cast_card;
    use managym::state::{
        ability::PaymentCost,
        card::{AdditionalCost, SacrificeCost},
        predicate::CardPredicate,
    };

    let name = "Lurrus of the Dream-Den";
    let mut s = five_color_setup(&[name, "Sol Ring"]);
    let lurrus = s.force_permanent_on_battlefield(0, name);
    let source = card_of(&s, lurrus);
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.game_mut().state[ring]
        .additional_costs
        .push(AdditionalCost::Pay(PaymentCost::Sacrifice(SacrificeCost {
            count: 1,
            predicate: CardPredicate::creature(),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        })));
    cast_card(&mut s, ring);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, source)), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
}

#[test]
fn lurrus_obeys_turn_timing_and_accepts_a_printed_alternative_cost() {
    use crate::support::{inspect::can_cast, play::cast_card};
    let name = "Lurrus of the Dream-Den";
    let monkey = "Ragavan, Nimble Pilferer";
    let mut s = five_color_unfunded_setup(&[name, monkey, "Sol Ring"]);
    s.force_permanent_on_battlefield(0, name);
    let card = plant_in_graveyard(&mut s, 0, monkey);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, card));

    s.set_player_mana_pool(0, "1R");
    cast_card(&mut s, card);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    settle(&mut s);
    let ragavan = permanent_of(&s, now(&s, card)).unwrap();
    assert!(keywords(&s, ragavan).has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "C");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, ring));
}

mod triomes {
    //! Triomes enter tapped, tap for any of their three colors, and cycle for {3} only from
    //! hand (CR 614.1c, 305.6, 702.29a).
    use crate::support::cards::{self as shared, Triome};

    const LANDS: [Triome; 5] = [
        ("Indatha Triome", ["Plains", "Swamp", "Forest"], "WBG"),
        ("Ketria Triome", ["Forest", "Island", "Mountain"], "GUR"),
        ("Raugrin Triome", ["Island", "Mountain", "Plains"], "URW"),
        ("Savai Triome", ["Mountain", "Plains", "Swamp"], "RWB"),
        ("Zagoth Triome", ["Swamp", "Forest", "Island"], "BGU"),
    ];

    #[test]
    fn enter_tapped_tap_for_three_colors_and_are_nonbasic() {
        shared::triomes_enter_tapped_and_tap_for_three_colors(&LANDS);
    }

    #[test]
    fn cycle_for_three_from_hand_only() {
        shared::triomes_cycle_for_three_from_hand_only(&LANDS);
    }

    #[test]
    fn cycling_can_be_stifled() {
        shared::triomes_cycling_can_be_stifled(&LANDS);
    }

    #[test]
    fn cycling_discards_and_costs_less_under_zirda() {
        shared::triomes_cycle_with_discard_triggers_and_zirda(&LANDS);
    }

    #[test]
    fn become_mountains_under_magus_of_the_moon() {
        shared::triomes_become_mountains_under_magus_of_the_moon(&LANDS);
    }

    #[test]
    fn are_legal_zirda_companions() {
        for (name, _, _) in LANDS {
            assert!(
                super::can_reveal_companion("Zirda, the Dawnwaker", name),
                "{name}"
            );
        }
    }
}

fn lutri_companion_deck(duplicate_nonland: bool, sideboard_duplicate: bool) -> bool {
    use managym::state::player::PlayerConfig;
    let mut main: std::collections::BTreeMap<String, usize> =
        [("Forest".into(), 12), ("Lightning Bolt".into(), 1)].into();
    if duplicate_nonland {
        main.insert("Lightning Bolt".into(), 2);
    }
    let mut side: std::collections::BTreeMap<String, usize> =
        [("Lutri, the Spellchaser".into(), 1)].into();
    if sideboard_duplicate {
        side.insert("Lightning Bolt".into(), 3);
    }
    let game = managym::Game::new(
        vec![
            PlayerConfig::new("companion", main.into_iter().collect())
                .with_sideboard(side.into_iter().collect()),
            PlayerConfig::new("opponent", [("Mountain".into(), 12)].into()),
        ],
        7,
        false,
    );
    game.action_space().unwrap().actions.iter().any(|action| {
        matches!(action, Action::SelectCard { object, .. } if game.state[*object].name == "Lutri, the Spellchaser")
    })
}

#[test]
fn lutri_companion_requires_unique_nonland_names_in_the_main_deck() {
    assert!(
        lutri_companion_deck(false, false),
        "repeated lands are fine"
    );
    assert!(!lutri_companion_deck(true, false));
    assert!(lutri_companion_deck(false, true), "sideboard is ignored");
}

#[test]
fn lutri_copies_an_instant_or_sorcery_you_cast_with_it() {
    let mut s = five_color_setup(&["Lutri, the Spellchaser", "Lightning Bolt"]);
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    cast(&mut s, "Lutri, the Spellchaser");
    settle(&mut s);
    assert_eq!(s.life(1), 14);
}

#[test]
fn lutri_put_onto_the_battlefield_does_not_copy() {
    let mut s = five_color_setup(&["Lutri, the Spellchaser", "Lightning Bolt"]);
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    enter_and_settle(&mut s, "Lutri, the Spellchaser");
    settle(&mut s);
    assert_eq!(s.life(1), 17);
}

/// CR 707.10: Lutri's copy is created on the stack, not cast, so "whenever
/// you cast" triggers see only the original Bolt.
#[test]
fn lutri_copy_is_not_cast() {
    let mut s = five_color_setup(&["Lutri, the Spellchaser", "Lightning Bolt", "Guttersnipe"]);
    s.force_permanent_on_battlefield(0, "Guttersnipe");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    cast(&mut s, "Lutri, the Spellchaser");
    settle(&mut s);
    // Two from Guttersnipe for the cast Bolt, three from each Bolt.
    assert_eq!(s.life(1), 12);
}

/// Lutri's copy is put on the stack above the original, so it resolves first
/// while the original card is still on the stack.
#[test]
fn lutri_copy_resolves_before_the_original_spell() {
    let mut s = five_color_setup(&["Lutri, the Spellchaser", "Lightning Bolt"]);
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    cast(&mut s, "Lutri, the Spellchaser");
    crate::support::play::pay_rest(&mut s);
    resolve_top(&mut s);
    // Lutri has resolved; its trigger now copies the Bolt.
    s.step_action(0);
    resolve_top(&mut s);
    // Keep the copy's target.
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    resolve_top(&mut s);
    assert_eq!(s.life(1), 17, "the copy resolved first");
    assert_eq!(
        zone_of(&s, now(&s, bolt)),
        Some(ZoneType::Stack),
        "the original Bolt is still waiting on the stack"
    );
    settle(&mut s);
    assert_eq!(s.life(1), 14);
}

/// Cast Magma Opus (3 damage to the opponent, 1 to a Hill Giant) and copy it
/// with Lutri; `retarget` moves the copy's first target to the Gray Ogre.
/// Returns (opponent life, Gray Ogre damage if it survives, Hill Giant damage).
fn lutri_copies_magma_opus(retarget: bool) -> (i32, Option<i32>, i32) {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_card, pay_rest},
    };
    let mut s = five_color_setup(&[
        "Lutri, the Spellchaser",
        "Magma Opus",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let opus = force_new_card_in_hand(&mut s, 0, "Magma Opus");
    cast_card(&mut s, opus);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    cast(&mut s, "Lutri, the Spellchaser");
    pay_rest(&mut s);
    resolve_top(&mut s);
    s.step_action(0);
    resolve_top(&mut s);
    if retarget {
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let ogre_damage = s.game().state.permanents[ogre].as_ref().map(|p| p.damage);
    let giant_damage = s.game().state.permanents[giant].as_ref().unwrap().damage;
    (s.life(1), ogre_damage, giant_damage)
}

/// CR 707.10c: the copy keeps the 3 and 1 damage division the original was
/// cast with.
#[test]
fn lutri_copy_of_a_divided_damage_spell_keeps_the_division() {
    assert_eq!(lutri_copies_magma_opus(false), (14, Some(0), 2));
}

/// The division can't change, but the copy's targets still can: the
/// 3 damage meant for the opponent kills the Gray Ogre instead.
#[test]
fn lutri_copy_of_a_divided_damage_spell_can_retarget_its_share() {
    assert_eq!(lutri_copies_magma_opus(true), (17, None, 2));
}

/// Lutri copies any instant or sorcery you control, targeted or not: two
/// Pyroclasms kill a 3/3 that one would not.
#[test]
fn lutri_copies_a_spell_without_targets() {
    use crate::support::{game::five_color_setup, play::cast};
    let mut s = five_color_setup(&["Lutri, the Spellchaser", "Pyroclasm", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Pyroclasm");
    crate::support::play::pay_rest(&mut s);
    cast(&mut s, "Lutri, the Spellchaser");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

mod vivien_monsters_advocate {
    use super::*;
    use crate::support::{
        game::{enter_battlefield, pin_library_top},
        inspect::counters_of,
    };
    use managym::state::permanent::CounterKind;

    const VIVIEN: &str = "Vivien, Monsters' Advocate";

    /// `+1` makes a 3/3 Beast; its controller picks reach, vigilance or trample.
    #[test]
    fn plus_one_makes_a_beast_with_the_chosen_keyword_counter() {
        for (pick, keyword) in [
            (0, Keyword::Reach),
            (1, Keyword::Vigilance),
            (2, Keyword::Trample),
        ] {
            let mut s = five_color_setup(&[VIVIEN]);
            let vivien = enter_battlefield(&mut s, VIVIEN);
            activate(&mut s, vivien, 0);
            settle_to_choice(&mut s);
            choose_mode(&mut s, pick);
            settle(&mut s);
            assert_eq!(counters_of(&s, vivien, CounterKind::Loyalty), 4);
            let [beast] = s.battlefield_permanents_named(0, "Beast Token")[..] else {
                panic!("one Beast")
            };
            assert!(keywords(&s, beast).has(keyword), "{keyword:?}");
            for other in [Keyword::Reach, Keyword::Vigilance, Keyword::Trample] {
                assert_eq!(keywords(&s, beast).has(other), other == keyword);
            }
        }
    }

    fn settle_to_choice(s: &mut Scenario) {
        for _ in 0..8 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                return;
            }
            s.step_action(0);
        }
    }

    /// Its owner may look at the top card any time and cast creature spells
    /// from there, but not noncreature ones.
    #[test]
    fn vivien_looks_at_the_top_card_and_casts_creatures_from_it() {
        let mut s = five_color_setup(&[VIVIEN, "Gray Ogre", "Forest"]);
        enter_battlefield(&mut s, VIVIEN);
        let [ogre] = pin_library_top(&mut s, 0, &["Gray Ogre"])[..] else {
            unreachable!()
        };
        let own = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(
            own.agent.known_library.keys().copied().collect::<Vec<_>>(),
            [0]
        );
        let theirs = Observation::for_player(s.game(), PlayerId(1));
        assert!(theirs.opponent.known_library.is_empty());
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// `-2` (XMage/Forge precedent: delayed "next creature spell"): the search
    /// resolves before the spell, takes a creature of lesser mana value, and
    /// shuffles; the spell's own mana value is the bound.
    #[test]
    fn minus_two_searches_for_a_creature_of_lesser_mana_value_on_the_next_creature_spell() {
        let mut s = five_color_setup(&[VIVIEN, "Gray Ogre", "Llanowar Elves", "Craw Wurm"]);
        let vivien = enter_battlefield(&mut s, VIVIEN);
        let ogre = crate::support::game::move_to_hand(&mut s, "Gray Ogre");
        let elves = library_card(&s, 0, "Llanowar Elves");
        let wurm = library_card(&s, 0, "Craw Wurm");
        activate(&mut s, vivien, 1);
        settle(&mut s);
        assert_eq!(counters_of(&s, vivien, CounterKind::Loyalty), 1);
        cast_card_at_priority(&mut s, ogre);
        // The delayed trigger waits on the stack above the spell.
        for _ in 0..12 {
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                break;
            }
            s.step_action(0);
        }
        let offered = offered_cards(&s);
        assert!(offered.contains(&elves), "mana value 1 < 3");
        assert!(!offered.contains(&wurm), "mana value 4 is not lesser");
        select_card(&mut s, elves);
        assert_eq!(
            s.battlefield_permanents_named(0, "Llanowar Elves").len(),
            1,
            "the creature enters before the spell that triggered the search"
        );
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Llanowar Elves").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// Vivien's permission is creature spells only, in your main phase with an
    /// empty stack; the top card stays visible to you on the opponent's turn.
    #[test]
    fn top_creature_is_castable_only_in_your_main_phase_with_an_empty_stack() {
        use crate::support::play::castable;
        let mut s = five_color_setup(&[VIVIEN, "Gray Ogre", "Lightning Bolt"]);
        enter_battlefield(&mut s, VIVIEN);
        let bolt = crate::support::game::move_to_hand(&mut s, "Lightning Bolt");
        let [ogre] = pin_library_top(&mut s, 0, &["Gray Ogre"])[..] else {
            unreachable!()
        };
        assert!(castable(&mut s, ogre), "main phase, empty stack");
        // With a spell on the stack the top creature cannot be cast.
        cast_card_at_priority(&mut s, bolt);
        crate::support::play::choose(&mut s, |a| {
            matches!(
                a,
                Action::ChooseTarget {
                    target: Target::Player(PlayerId(1)),
                    ..
                }
            )
        });
        assert!(!castable(&mut s, ogre), "stack is not empty");
        settle(&mut s);
        // Not in the opponent's turn, though Vivien's owner still sees the card.
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!castable(&mut s, ogre), "not your main phase");
        let own = Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(own.agent.known_library.len(), 1);
        // A noncreature top card is not offered.
        s.advance_to_active_step(0, StepKind::Main);
        let [bolt_top] = pin_library_top(&mut s, 0, &["Lightning Bolt"])[..] else {
            unreachable!()
        };
        assert!(!castable(&mut s, bolt_top), "creature spells only");
    }

    /// Casting from the top still pays every cost, including additional ones.
    #[test]
    fn top_creature_still_pays_its_additional_cost() {
        let mut s = five_color_setup(&[VIVIEN, "Lesser Masticore", "Gray Ogre"]);
        enter_battlefield(&mut s, VIVIEN);
        let ogre = crate::support::game::move_to_hand(&mut s, "Gray Ogre");
        let [masticore] = pin_library_top(&mut s, 0, &["Lesser Masticore"])[..] else {
            unreachable!()
        };
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(&mut s, masticore);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Lesser Masticore").len(),
            1
        );
        assert_eq!(
            crate::support::inspect::zone_of(&s, crate::support::inspect::now(&s, ogre)),
            Some(managym::state::zone::ZoneType::Graveyard),
            "the discard additional cost was paid"
        );
    }

    fn cast_card_at_priority(s: &mut Scenario, card: managym::state::game_object::ObjectId) {
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::cast_card(s, card);
    }
}

pub(super) const YORION: &str = "Yorion, Sky Nomad";

pub(super) fn offers_yorion(main_size: usize) -> bool {
    offers_yorion_with_minimum(main_size, 60)
}

pub(super) fn offers_yorion_with_minimum(main_size: usize, minimum_deck_size: u16) -> bool {
    use managym::state::player::{GameSetup, PlayerConfig};
    let main = [("Forest".to_string(), main_size)].into();
    let side = [(YORION.to_string(), 1), ("Forest".to_string(), 5)].into();
    let setup = GameSetup {
        minimum_deck_size,
        ..GameSetup::from(vec![
            PlayerConfig::new("companion", main).with_sideboard(side),
            PlayerConfig::new("opponent", [("Mountain".into(), 60)].into()),
        ])
    };
    let game = managym::Game::new(setup, 7, false);
    game.action_space().unwrap().actions.iter().any(|action| {
        matches!(action, Action::SelectCard { object, .. } if game.state[*object].name == YORION)
    })
}

/// Judge Q&A 3870#q2, 2020-04-17 ruling: Limited events set the minimum
/// deck size to forty, so Yorion needs sixty main-deck cards there.
#[test]
fn limited_companion_needs_sixty_main_deck_cards() {
    assert!(offers_yorion_with_minimum(60, 40));
    assert!(!offers_yorion_with_minimum(59, 40));
    assert!(
        !offers_yorion_with_minimum(60, 60),
        "Constructed floor is unchanged"
    );
}

mod yorion_sky_nomad {
    use super::*;

    /// CR 702.139a, 100.2a: the starting deck needs at least twenty cards
    /// more than the 60-card Constructed minimum; sideboard cards do not
    /// count (2020-04-17 ruling).
    #[test]
    fn companion_needs_eighty_main_deck_cards() {
        assert!(offers_yorion(80));
        assert!(!offers_yorion(79));
    }

    /// A possible-world deck for an opponent who revealed Yorion is checked
    /// against the same count, including repeated cards.
    #[test]
    fn known_decklist_counts_every_copy() {
        use managym::state::card::CompanionCondition;
        let content = managym::cards::content_pack::default_content_pack();
        let forest = content
            .definition(content.definition_id("Forest").unwrap())
            .unwrap()
            .printed
            .clone();
        let yorion = CompanionCondition::MinimumDeckSizePlus(20);
        let deck = |n: usize| std::iter::repeat_n(forest.as_ref(), n);
        assert!(yorion.accepts(deck(80), 60));
        assert!(!yorion.accepts(deck(79), 60));
        assert!(yorion.accepts(deck(60), 40), "Limited minimum is 40");
        assert!(!yorion.accepts(deck(59), 40));
    }

    /// Yorion exiles only the other nonland permanents its controller owns
    /// and controls, and they return at the beginning of the next end step.
    #[test]
    fn blinks_chosen_own_nonland_permanents_until_the_end_step() {
        let mut s = five_color_setup(&[YORION, "Gray Ogre", "Hill Giant"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let stolen = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (ogre_card, giant_card, stolen_card) =
            (card_of(&s, ogre), card_of(&s, giant), card_of(&s, stolen));
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, YORION);
        resolve_top(&mut s);
        resolve_top(&mut s);
        let offered = offered_cards(&s);
        let object = |card| now(&s, card);
        assert!(offered.contains(&object(ogre_card)) && offered.contains(&object(giant_card)));
        assert!(!offered.contains(&object(stolen_card)));
        let target = now(&s, ogre_card);
        select_card(&mut s, target);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Battlefield));
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    }

    /// Valley Questcaller returns with another Bat at the end step: the two
    /// enter at the same time, so Questcaller's scry trigger fires for the
    /// batch (2024-07-26 ruling). Yorion's choice also happens as the trigger
    /// resolves: nothing is on the stack between choosing and exiling, and
    /// counters on the exiled permanents are gone on return (ruling
    /// 2020-04-17).
    #[test]
    fn blink_returns_together_for_questcaller_and_drops_counters() {
        let mut s = five_color_setup(&[YORION, "Valley Questcaller", "Darkstar Augur"]);
        let q = s.force_permanent_on_battlefield(0, "Valley Questcaller");
        let bat = s.force_permanent_on_battlefield(0, "Darkstar Augur");
        crate::support::game::set_counters(
            &mut s,
            bat,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            2,
        );
        let (qc, bc) = (card_of(&s, q), card_of(&s, bat));
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, YORION);
        for _ in 0..12 {
            let space = s.action_space();
            if space
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
            {
                break;
            }
            if matches!(
                space.kind,
                ActionSpaceKind::OrderTriggers | ActionSpaceKind::Scry
            ) {
                s.step_action(0);
            } else {
                s.pass_priority();
            }
        }
        let o = now(&s, qc);
        select_card(&mut s, o);
        let o = now(&s, bc);
        select_card(&mut s, o);
        // Chosen and exiled as the trigger resolves: no stack object, no
        // priority window between choice and exile.
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(zone_of(&s, qc), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, bc), Some(ZoneType::Exile));
        s.advance_to_active_step(0, StepKind::End);
        let mut scries = 0;
        for _ in 0..20 {
            let space = s.action_space();
            match space.kind {
                ActionSpaceKind::Scry => {
                    scries += 1;
                    s.step_action(0);
                }
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority if s.game().state.stack_objects.is_empty() => break,
                _ => s.pass_priority(),
            }
        }
        assert_eq!(zone_of(&s, qc), Some(ZoneType::Battlefield));
        assert_eq!(zone_of(&s, bc), Some(ZoneType::Battlefield));
        assert_eq!(scries, 1, "one scry for the simultaneous batch");
        let returned = crate::support::inspect::permanent_named(&s, "Darkstar Augur");
        assert_eq!(
            crate::support::inspect::counters(&s, returned),
            0,
            "counters cease to exist"
        );
    }

    /// Ruling 2020-04-17: Auras attached to the exiled permanents go to their
    /// owners' graveyards; Equipment becomes unattached and stays; the
    /// returned permanent is a new object with no relation to the old one.
    #[test]
    fn exiled_host_loses_aura_and_equipment_and_returns_as_a_new_object() {
        use managym::state::game_object::AttachmentTarget;
        let mut s = five_color_setup(&[YORION, "Gray Ogre", "Pacifism", "Trusty Boomerang"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        let [aura, equipment] = ["Pacifism", "Trusty Boomerang"].map(|name| {
            let id = s.force_permanent_on_battlefield(0, name);
            s.game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .attached_to = Some(AttachmentTarget::Permanent(ogre_card));
            id
        });
        let aura_card = card_of(&s, aura);
        s.set_player_mana_pool(0, "3WW");
        cast(&mut s, YORION);
        resolve_top(&mut s);
        resolve_top(&mut s);
        let target = now(&s, ogre_card);
        select_card(&mut s, target);
        settle(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, aura_card), Some(ZoneType::Graveyard));
        assert_eq!(
            crate::support::inspect::permanent(&s, equipment).attached_to,
            None,
            "Equipment stays on the battlefield unattached"
        );
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let returned = permanent_of(&s, ogre_card).unwrap();
        assert_ne!(returned, ogre, "a new object");
    }
}

/// Cranial Insertion 3548 q3: an overloaded Cyclonic Rift still has mana
/// value 2 (CR 202.3), so the Shark is 2/2 whatever mana was spent.
#[test]
fn overloaded_cyclonic_rift_makes_a_shark_of_its_printed_mana_value() {
    use crate::support::{
        game::force_new_card_in_hand,
        play::{cast_profile, settle},
    };
    use managym::state::card::{SpellProfile, TextSwap};
    let mut s = five_color_unfunded_setup(&["Shark Typhoon", "Cyclonic Rift"]);
    s.force_permanent_on_battlefield(0, "Shark Typhoon");
    let rift = force_new_card_in_hand(&mut s, 0, "Cyclonic Rift");
    s.set_player_mana_pool(0, "6U");
    cast_profile(&mut s, rift, SpellProfile::Swapped(TextSwap::Overload));
    settle(&mut s);
    let made = s.battlefield_permanents_named(0, "Shark Token");
    assert_eq!(made.len(), 1);
    assert_eq!(s.game().characteristics(made[0]).pt(), (2, 2));
}

mod shark_typhoon {
    use crate::support::{
        game::{five_color_setup, five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{keywords, zone_of},
        play::{cast, choose, choose_mode, settle},
    };
    use managym::agent::action::Action;
    use managym::state::{game_object::Target, zone::ZoneType};

    const TYPHOON: &str = "Shark Typhoon";

    fn sharks(s: &crate::support::game::Scenario) -> Vec<managym::state::game_object::PermanentId> {
        s.battlefield_permanents_named(0, "Shark Token")
    }

    /// Casting a noncreature spell creates a Shark whose size is that
    /// spell's mana value, read from the spell as cast (CR 202.3).
    #[test]
    fn noncreature_spell_makes_a_shark_of_its_mana_value() {
        for (spell, mv) in [("Lightning Bolt", 1), ("Divination", 3)] {
            let mut s = five_color_setup(&[TYPHOON, spell, "Gray Ogre"]);
            s.force_permanent_on_battlefield(0, TYPHOON);
            let id = cast(&mut s, spell);
            let _ = s.choose_target(Target::Player(managym::state::game_object::PlayerId(1)));
            let _ = id;
            settle(&mut s);
            let made = sharks(&s);
            assert_eq!(made.len(), 1, "{spell}");
            assert_eq!(s.game().characteristics(made[0]).pt(), (mv, mv), "{spell}");
            assert!(keywords(&s, made[0]).has(managym::state::card::Keyword::Flying));
        }
    }

    /// A creature spell does not trigger Shark Typhoon.
    #[test]
    fn creature_spell_makes_no_shark() {
        let mut s = five_color_setup(&[TYPHOON, "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, TYPHOON);
        cast(&mut s, "Gray Ogre");
        settle(&mut s);
        assert!(sharks(&s).is_empty());
    }

    /// Cycling announces X before payment; the cycling trigger makes an X/X
    /// Shark (a 0/0 dies at X=0) and the cycling draw still happens.
    #[test]
    fn cycling_x_makes_an_x_by_x_shark() {
        for x in [0usize, 2] {
            let mut s = five_color_unfunded_setup(&[TYPHOON, "Forest"]);
            let card = force_new_card_in_hand(&mut s, 0, TYPHOON);
            s.set_player_mana_pool(0, "5U");
            s.game_mut().scenario_refresh_priority().unwrap();
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
            );
            choose_mode(&mut s, x);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
            let made = sharks(&s);
            if x == 0 {
                assert!(made.is_empty(), "0/0 Shark dies to state-based actions");
            } else {
                assert_eq!(made.len(), 1);
                assert_eq!(s.game().characteristics(made[0]).pt(), (x as i32, x as i32));
            }
            assert_eq!(s.zone_size(0, ZoneType::Hand), 1, "the cycled card draws");
        }
    }

    /// The cycling trigger goes on the stack above the cycling ability, so the
    /// Shark exists before the cycling draw resolves.
    #[test]
    fn cycling_trigger_resolves_before_the_cycling_draw() {
        let mut s = five_color_unfunded_setup(&[TYPHOON, "Forest"]);
        let card = force_new_card_in_hand(&mut s, 0, TYPHOON);
        s.set_player_mana_pool(0, "5U");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
        );
        choose_mode(&mut s, 2);
        crate::support::play::resolve_top(&mut s);
        assert_eq!(sharks(&s).len(), 1, "the trigger resolved first");
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            0,
            "the draw is still pending"
        );
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }
}

/// Kogla fights up to one target creature you don't control when it enters.
#[test]
fn kogla_the_titan_ape_fights_an_opposing_creature_on_entering() {
    let mut s = five_color_setup(&["Kogla, the Titan Ape", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    crate::support::play::enter_until_target(&mut s, "Kogla, the Titan Ape");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(
        zone_of(&s, ogre_card),
        Some(managym::state::zone::ZoneType::Graveyard)
    );
    let kogla = s.battlefield_permanents_named(0, "Kogla, the Titan Ape")[0];
    assert_eq!(crate::support::inspect::permanent(&s, kogla).damage, 2);
}

/// Kogla's abilities fizzle on an illegal target: the fight needs both creatures still on
/// the battlefield, and the return-a-Human ability grants indestructible only on resolving.
#[test]
fn kogla_the_titan_ape_abilities_need_their_targets_on_resolution() {
    use crate::support::{
        game::move_card,
        inspect::{keywords, permanent},
        play::{activate, enter_until_target, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, zone::ZoneType};
    const KOGLA: &str = "Kogla, the Titan Ape";

    // Target gone: no fight.
    let mut s = five_color_setup(&[KOGLA, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    enter_until_target(&mut s, KOGLA);
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, ogre_card, ZoneType::Graveyard);
    settle(&mut s);
    let kogla = s.battlefield_permanents_named(0, KOGLA)[0];
    assert_eq!(permanent(&s, kogla).damage, 0);

    // Kogla gone: the legal target takes no damage.
    let mut s = five_color_setup(&[KOGLA, "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let kogla_object = enter_until_target(&mut s, KOGLA);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let kogla_now = crate::support::inspect::now(&s, kogla_object);
    move_card(&mut s, kogla_now, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).damage, 0);

    // The returned Human is gone: Kogla does not gain indestructible.
    let mut s = five_color_setup(&[KOGLA, "Basim Ibn Ishaq"]);
    let kogla = s.force_permanent_on_battlefield(0, KOGLA);
    let human = s.force_permanent_on_battlefield(0, "Basim Ibn Ishaq");
    let human_card = card_of(&s, human);
    activate(&mut s, kogla, 0);
    assert!(s.choose_target(Target::Permanent(human)));
    spend_colorless(&mut s);
    move_card(&mut s, human_card, ZoneType::Graveyard);
    settle(&mut s);
    assert!(!keywords(&s, kogla).has(Keyword::Indestructible));
}

/// Kogla's attack trigger destroys an opponent's artifact or enchantment; its activated
/// ability returns a Human you control to hand and grants indestructible until end of turn.
#[test]
fn kogla_the_titan_ape_attack_destroys_and_bounce_grants_indestructible() {
    use crate::support::{
        inspect::keywords,
        play::{attack_with, settle},
    };
    use managym::state::{card::Keyword, zone::ZoneType};
    const KOGLA: &str = "Kogla, the Titan Ape";

    let mut s = five_color_setup(&[KOGLA, "Sol Ring"]);
    let kogla = s.force_permanent_on_battlefield(0, KOGLA);
    clear_summoning_sickness(&mut s, kogla);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = card_of(&s, ring);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, kogla);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));

    let mut s = five_color_setup(&[KOGLA, "Basim Ibn Ishaq"]);
    let kogla = s.force_permanent_on_battlefield(0, KOGLA);
    let human = s.force_permanent_on_battlefield(0, "Basim Ibn Ishaq");
    let human_card = card_of(&s, human);
    activate(&mut s, kogla, 0);
    assert!(s.choose_target(Target::Permanent(human)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, human_card), Some(ZoneType::Hand));
    assert!(keywords(&s, kogla).has(Keyword::Indestructible));
}

mod thieving_otter {
    use super::*;

    #[test]
    fn thieving_otter_draws_when_it_damages_an_opponent_only() {
        let mut s = five_color_setup(&["Thieving Otter", "Gray Ogre"]);
        let otter = s.force_permanent_on_battlefield(0, "Thieving Otter");
        clear_summoning_sickness(&mut s, otter);
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, otter);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, 18);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }

    #[test]
    fn thieving_otter_blocked_damage_to_a_creature_draws_nothing() {
        let mut s = five_color_setup(&["Thieving Otter", "Gray Ogre"]);
        let otter = s.force_permanent_on_battlefield(0, "Thieving Otter");
        clear_summoning_sickness(&mut s, otter);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let hand = s.zone_size(0, ZoneType::Hand);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        crate::support::play::attack_with(&mut s, otter);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        s.declare_block();
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(1, 20);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    }
}

#[test]
fn sprite_dragon_grows_for_noncreature_spells_only() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Sprite Dragon", "Sol Ring", "Gray Ogre"]);
    let dragon = s.force_permanent_on_battlefield(0, "Sprite Dragon");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, dragon, CounterKind::PlusOnePlusOne), 0);
    cast(&mut s, "Sol Ring");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, dragon, CounterKind::PlusOnePlusOne), 1);
    assert_eq!(s.game().characteristics(dragon).pt(), (2, 2));
}

#[test]
fn colossification_taps_the_enchanted_creature_and_adds_twenty() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Colossification", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Colossification");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(tapped(&s, giant));
    assert_eq!(s.game().characteristics(giant).pt(), (23, 23));
}

#[test]
fn colossification_grows_even_an_already_tapped_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Colossification", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.game_mut().state.permanents[giant]
        .as_mut()
        .unwrap()
        .tapped = true;
    cast(&mut s, "Colossification");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(tapped(&s, giant));
    assert_eq!(s.game().characteristics(giant).pt(), (23, 23));
}
