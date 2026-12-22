//! Urza's Destiny card behavior.

use crate::support::{
    cards::blink_with_ascension,
    game::{controlled_permanents_named, five_color_setup, move_to_hand, Scenario},
    inspect::{card_of, now, permanent, permanent_of, zone_of},
    play::{cast, cast_card, resolve_top, settle, spend_colorless},
};
use managym::{
    agent::action::ActionSpaceKind,
    flow::{decision::Decision, turn::StepKind},
    state::{
        ability::{Effect, ObjectSelector},
        card::CardType,
        effect::Modification,
        game_object::Target,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

#[test]
fn emperor_crocodile_triggers_while_its_only_companion_is_in_exile() {
    let mut s = five_color_setup(&["Emperor Crocodile", "Airbender Ascension", "Gray Ogre"]);
    let crocodile = s.force_permanent_on_battlefield(0, "Emperor Crocodile");
    let crocodile = card_of(&s, crocodile);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);

    blink_with_ascension(&mut s, ogre);
    assert_ne!(permanent_of(&s, ogre_card).expect("Ogre returned"), ogre);
    assert_eq!(zone_of(&s, crocodile), Some(ZoneType::Battlefield));
    settle(&mut s);
    assert_eq!(zone_of(&s, crocodile), Some(ZoneType::Graveyard));
}

#[test]
fn emperor_crocodile_capture_survives_clone_entry_choice_and_exact_restore() {
    let mut s = five_color_setup(&[
        "Emperor Crocodile",
        "Airbender Ascension",
        "Clone",
        "Gray Ogre",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let clone = cast(&mut s, "Clone");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);

    let crocodile = s.force_permanent_on_battlefield(0, "Emperor Crocodile");
    let crocodile = card_of(&s, crocodile);
    let copy = permanent_of(&s, clone).expect("Clone entered as Gray Ogre");
    blink_with_ascension(&mut s, copy);
    assert!(matches!(
        s.game()
            .state
            .suspended_decision
            .as_ref()
            .map(|s| &s.decision),
        Some(Decision::EnterAsCopy { .. })
    ));
    let [StackObject::TriggeredAbility(blink)] = s.game().state.stack_objects.as_slice() else {
        panic!("Airbender Ascension's trigger stays on the stack during Clone's choice")
    };
    let ascension = s.battlefield_permanents_named(0, "Airbender Ascension")[0];
    assert_eq!(blink.source_ref(), Some(permanent(&s, ascension).object));
    let blink_id = blink.id;
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Exile));
    let [capture] = s.game().state.pending_triggers.as_slice() else {
        panic!("one Crocodile occurrence while Clone is in exile")
    };
    assert_eq!(capture.source_ref(), Some(crocodile));

    s.assert_exact_restore(|line| {
        assert_eq!(line.game().state.stack_objects[0].id(), blink_id);
        assert!(line.choose_target(Target::Permanent(ogre)));
        assert_ne!(permanent_of(line, clone).expect("Clone returned"), copy);
        assert!(line
            .game()
            .state
            .stack_objects
            .iter()
            .all(|item| item.id() != blink_id));
        settle(line);
        assert_eq!(zone_of(line, crocodile), Some(ZoneType::Graveyard));
    });
}

#[test]
fn emperor_crocodile_does_not_trigger_when_a_wipe_also_kills_its_companion() {
    let mut s = five_color_setup(&["Emperor Crocodile", "Gray Ogre", "Day of Judgment"]);
    // Visiting the companion first would leave Crocodile alone if the batch
    // exposed its individual moves.
    let [ogre, crocodile] = ["Gray Ogre", "Emperor Crocodile"].map(|name| {
        let permanent = s.force_permanent_on_battlefield(0, name);
        card_of(&s, permanent)
    });

    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, crocodile), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert!(s.game().state.pending_triggers.is_empty());
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn emperor_crocodile_captures_a_type_change_and_triggers_for_each_appearance() {
    let mut s = five_color_setup(&["Emperor Crocodile", "Gray Ogre", "Day of Judgment"]);
    let crocodile = s.force_permanent_on_battlefield(0, "Emperor Crocodile");
    let original = card_of(&s, crocodile);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let change_ogre_to = |kind| {
        Effect::until_end_of_turn(
            controlled_permanents_named("Gray Ogre"),
            Modification::SetTypes {
                types: vec![kind],
                subtypes: Vec::new(),
            },
        )
    };
    let spell = move_to_hand(&mut s, "Day of Judgment");
    s.game_mut().state[spell].spell_effects = vec![
        change_ogre_to(CardType::Artifact),
        Effect::exile(controlled_permanents_named("Emperor Crocodile")),
        Effect::put_onto_battlefield(ObjectSelector::Moved, false),
        change_ogre_to(CardType::Creature),
    ]
    .into();
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);

    let returned = now(&s, original);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Battlefield));
    assert_ne!(original, returned);
    assert!(s.game().characteristics(ogre).is_creature());
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    let placing = s.game().state.trigger_placement.as_ref().unwrap();
    let sources: Vec<_> = placing.remaining.iter().map(|t| t.source_ref()).collect();
    assert_eq!(sources, [Some(original), Some(returned)]);
    settle(&mut s);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Graveyard));
}

/// CR 605.3a: Rofellos adds {G} for each Forest its controller controls
/// (opponents' not), is a creature so summoning sickness stops its tap
/// (CR 302.6), and adds nothing, so triggers on tapping add nothing, with no
/// Forest (CR 106.12a).
#[test]
fn rofellos_counts_your_forests_and_is_summoning_sick() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::tapped,
        play::tap_for_mana,
    };
    const GREEN: usize = 4;
    let tap = |s: &mut Scenario, rofellos| {
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(s, rofellos);
        s.game().state.players[0].mana_pool.mana[GREEN]
    };

    let mut s = five_color_setup(&["Rofellos, Llanowar Emissary", "Forest"]);
    let sick = s.force_permanent_on_battlefield(0, "Rofellos, Llanowar Emissary");
    s.force_permanent_on_battlefield(0, "Forest");
    s.allow_priority_floats();
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a,
        managym::agent::action::Action::ActivateAbility { permanent, .. }
            | managym::agent::action::Action::TapForMana { permanent, .. }
            if *permanent == sick
    )));

    let mut s = five_color_setup(&["Rofellos, Llanowar Emissary", "Forest", "Badgermole Cub"]);
    let rofellos = s.force_permanent_on_battlefield(0, "Rofellos, Llanowar Emissary");
    clear_summoning_sickness(&mut s, rofellos);
    s.force_permanent_on_battlefield(0, "Badgermole Cub");
    assert_eq!(tap(&mut s, rofellos), 0, "no Forest, no mana, no bonus");
    assert!(tapped(&s, rofellos));

    let mut s = five_color_setup(&["Rofellos, Llanowar Emissary", "Forest"]);
    let rofellos = s.force_permanent_on_battlefield(0, "Rofellos, Llanowar Emissary");
    clear_summoning_sickness(&mut s, rofellos);
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(1, "Forest");
    assert_eq!(tap(&mut s, rofellos), 2);
}

/// CR 605.3a: Rofellos counts a nonbasic Forest, and it counts only the
/// Forests still on the battlefield when it taps, so tapping it before
/// Orcish Lumberjack sacrifices a Forest adds one more {G}.
#[test]
fn rofellos_counts_a_nonbasic_forest_and_the_lumberjack_sacrifice_order() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::tap_for_mana,
    };
    const GREEN: usize = 4;
    let setup = || {
        let mut s = five_color_unfunded_setup(&[
            "Rofellos, Llanowar Emissary",
            "Orcish Lumberjack",
            "Forest",
            "Tropical Island",
        ]);
        let rofellos = s.force_permanent_on_battlefield(0, "Rofellos, Llanowar Emissary");
        clear_summoning_sickness(&mut s, rofellos);
        let lumberjack = s.force_permanent_on_battlefield(0, "Orcish Lumberjack");
        clear_summoning_sickness(&mut s, lumberjack);
        s.force_permanent_on_battlefield(0, "Forest");
        s.force_permanent_on_battlefield(0, "Tropical Island");
        s.allow_priority_floats();
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, rofellos, lumberjack)
    };
    let green = |s: &Scenario| s.game().state.players[0].mana_pool.mana[GREEN];

    let (mut s, rofellos, _) = setup();
    tap_for_mana(&mut s, rofellos);
    assert_eq!(green(&s), 2, "Forest and Tropical Island");

    let (mut s, rofellos, lumberjack) = setup();
    tap_for_mana(&mut s, lumberjack);
    s.step_action(0);
    crate::support::play::choose_mode(&mut s, 0);
    let before = green(&s);
    tap_for_mana(&mut s, rofellos);
    assert_eq!(green(&s) - before, 1, "one Forest left after the sacrifice");
}

#[test]
fn cr_701_23b_splinter_requires_the_public_match() {
    use crate::support::game::{clear_hand, move_from_library};
    use managym::agent::action::{Action, ActionType};

    let mut s = Scenario::new(
        crate::support::game::deck_of("Forest", "Splinter"),
        crate::support::game::deck(&[("Island", 36), ("Howling Mine", 4)]),
        161,
    );
    s.advance_to_active_step(0, StepKind::Main);
    clear_hand(&mut s, 1);
    let target = s.force_permanent_on_battlefield(1, "Howling Mine");
    let mine = card_of(&s, target);
    let graveyard = move_from_library(&mut s, 1, "Howling Mine", ZoneType::Graveyard);
    s.set_player_mana_pool(0, "2GG");
    cast(&mut s, "Splinter");
    assert!(s.choose_target(Target::Permanent(target)));
    resolve_top(&mut s);

    assert_eq!(zone_of(&s, mine), Some(ZoneType::Exile));
    assert!(s
        .action_space()
        .actions
        .iter()
        .all(|action| !matches!(action, Action::Decline { .. })));
    let public_offer = s
        .action_space()
        .actions
        .iter()
        .position(
            |action| matches!(action, Action::SelectCard { object, .. } if *object == graveyard),
        )
        .unwrap();
    s.step_action(public_offer);
    assert_eq!(zone_of(&s, graveyard), Some(ZoneType::Exile));

    for hidden_matches in 0..=2 {
        let mut branch = s.clone();
        for _ in 0..hidden_matches {
            let index = branch
                .action_space()
                .actions
                .iter()
                .position(|action| matches!(action, Action::SelectCard { .. }))
                .unwrap();
            branch.step_action(index);
        }
        assert!(branch.take_action_by_type(ActionType::DeclineChoice));
        branch.assert_zone_size(1, ZoneType::Exile, 2 + hidden_matches);
    }
}

#[test]
fn splinter_exiles_a_temporary_artifact_and_searches_by_name_not_type() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_from_library},
        inspect::offered_cards,
        play::{choose_mode, pay_rest, select_card},
    };

    let mut s = five_color_unfunded_setup(&["Splinter", "Gray Ogre", "Stone by Sunlight"]);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let untouched = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let graveyard = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Stone by Sunlight");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.game().characteristics(target).types.is_artifact());
    s.set_player_mana_pool(0, "2GG");
    cast(&mut s, "Splinter");
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(&mut s);
    let card = card_of(&s, target);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(offered_cards(&s).contains(&graveyard));
    assert!(
        s.action_space()
            .actions
            .iter()
            .all(|action| !matches!(action, managym::agent::action::Action::Decline { .. })),
        "a nonartifact card with the name is mandatory"
    );
    select_card(&mut s, graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, graveyard), Some(ZoneType::Exile));
    assert_eq!(
        zone_of(&s, card_of(&s, untouched)),
        Some(ZoneType::Battlefield)
    );
}

/// Treachery chooses lands on resolution, including an opponent's hexproof land.
#[test]
fn treachery_steals_the_creature_untaps_up_to_five_lands_and_returns_it_when_it_leaves() {
    use crate::support::{
        game::move_card,
        inspect::{offered_cards, permanent_named, tapped},
        play::select_card,
    };
    use managym::state::game_object::PlayerId;

    for count in [0, 2, 5] {
        let mut s = five_color_setup(&["Treachery", "Gray Ogre", "Lotus Field"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mut lands = vec![s.force_permanent_on_battlefield(1, "Lotus Field")];
        for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
            lands.push(s.force_permanent_on_battlefield(0, name));
        }
        for &land in &lands {
            s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
        }

        s.set_player_mana_pool(0, "3UU");
        cast(&mut s, "Treachery");
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_top(&mut s);
        assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
        resolve_top(&mut s);
        assert!(lands.iter().all(|&land| tapped(&s, land)));
        assert!(!offered_cards(&s).is_empty());
        for &land in &lands[..count] {
            let card = card_of(&s, land);
            select_card(&mut s, card);
        }
        if count == 5 {
            assert!(offered_cards(&s).is_empty(), "cannot select a sixth land");
        }
        settle(&mut s);
        for (i, &land) in lands.iter().enumerate() {
            assert_eq!(tapped(&s, land), i >= count);
        }

        let aura = card_of(&s, permanent_named(&s, "Treachery"));
        move_card(&mut s, aura, ZoneType::Graveyard);
        assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
    }
}

mod academy_rector {
    use crate::support::{
        game::{five_color_setup, move_card, Scenario},
        inspect::{card_of, offered_cards, zone_of},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::ObjectId, zone::ZoneType},
    };

    fn rector_dies() -> (Scenario, ObjectId) {
        let mut s = five_color_setup(&["Academy Rector", "Fastbond"]);
        let rector = s.force_permanent_on_battlefield(0, "Academy Rector");
        let card = card_of(&s, rector);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        (s, card)
    }

    /// Exiling it is optional; if you do, an enchantment card from the
    /// library enters the battlefield and the library is shuffled.
    #[test]
    fn exile_then_search_puts_an_enchantment_onto_the_battlefield() {
        let (mut s, card) = rector_dies();
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let found = offered_cards(&s);
        assert!(found.iter().all(|c| s.game().state[*c].name == "Fastbond"));
        select_card(&mut s, found[0]);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Fastbond").len(), 1);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// Declining the exile means no search ("if you do").
    #[test]
    fn declining_the_exile_does_not_search() {
        let (mut s, card) = rector_dies();
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Fastbond").is_empty());
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// 2004-10-04: the search may find nothing even with an enchantment in the
    /// library.
    #[test]
    fn the_search_may_be_declined() {
        let (mut s, card) = rector_dies();
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::Decline { .. })
        });
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Fastbond").is_empty());
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }

    /// 2005-08-01: an Aura card is an enchantment card the search may find.
    #[test]
    fn an_aura_is_an_enchantment_card() {
        let mut s = five_color_setup(&["Academy Rector", "Pacifism"]);
        let rector = s.force_permanent_on_battlefield(0, "Academy Rector");
        let card = card_of(&s, rector);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let found = offered_cards(&s);
        assert!(!found.is_empty());
        assert!(found.iter().all(|c| s.game().state[*c].name == "Pacifism"));
    }

    /// CR 608.2b: if the Rector left the graveyard before the trigger
    /// resolves, the exile fails and no search happens.
    #[test]
    fn leaving_the_graveyard_first_means_no_search() {
        let mut s = five_color_setup(&["Academy Rector", "Fastbond"]);
        let rector = s.force_permanent_on_battlefield(0, "Academy Rector");
        let card = card_of(&s, rector);
        move_card(&mut s, card, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        move_card(&mut s, card, ZoneType::Exile);
        pass_until(&mut s, ActionSpaceKind::Priority);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Fastbond").is_empty());
    }
}

mod opposition {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{activate, offers_ability, pay_rest, select_card, settle},
    };
    use managym::state::game_object::Target;

    /// Tapping an untapped creature, even a summoning-sick one, is the cost;
    /// the target artifact, creature or land becomes tapped.
    #[test]
    fn taps_a_sick_creature_to_tap_an_opposing_permanent() {
        let mut s = five_color_setup(&["Opposition", "Gray Ogre", "Forest"]);
        let opp = s.force_permanent_on_battlefield(0, "Opposition");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let land = s.force_permanent_on_battlefield(1, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, opp, 0);
        assert!(s.choose_target(Target::Permanent(land)));
        pay_rest(&mut s);
        settle(&mut s);
        assert!(tapped(&s, mine));
        assert!(tapped(&s, land));
        assert!(!tapped(&s, theirs));
        let _ = select_card;
    }

    /// CR 602.2b, 601.2h: the {T} cost is paid on activation, so by the time
    /// the ability sits on the stack and any player can respond, the
    /// creature is already tapped while the target is not.
    #[test]
    fn the_tap_cost_is_paid_before_anyone_can_respond() {
        let mut s = five_color_setup(&["Opposition", "Gray Ogre", "Forest"]);
        let opp = s.force_permanent_on_battlefield(0, "Opposition");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let land = s.force_permanent_on_battlefield(1, "Forest");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, opp, 0);
        assert!(s.choose_target(Target::Permanent(land)));
        pay_rest(&mut s);
        assert!(!s.game().state.stack_objects.is_empty());
        assert!(
            tapped(&s, mine),
            "the cost is paid with the ability on the stack"
        );
        assert!(!tapped(&s, land), "the effect has not resolved yet");
        assert!(!tapped(&s, opp));
        settle(&mut s);
        assert!(tapped(&s, land));
    }

    /// A tapped creature cannot pay the cost.
    #[test]
    fn needs_an_untapped_creature() {
        let mut s = five_color_setup(&["Opposition", "Gray Ogre"]);
        let opp = s.force_permanent_on_battlefield(0, "Opposition");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(offers_ability(&mut s, opp, 0));
        s.game_mut().state.permanents[mine].as_mut().unwrap().tapped = true;
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!offers_ability(&mut s, opp, 0));
    }
}

#[test]
fn replenish_preserves_host_order_inside_and_after_entry_choices() {
    use crate::support::{game::plant_in_graveyard, inspect::offered_targets, play::choose_mode};
    use managym::{agent::observation::Observation, state::game_object::PlayerId};

    for mixed in [false, true] {
        let mut s = five_color_setup(&[
            "Replenish",
            "Pacifism",
            "Barrensteppe Siege",
            "Gray Ogre",
            "Hill Giant",
            "Ureni, the Song Unending",
        ]);
        s.force_permanent_on_battlefield(0, "Ureni, the Song Unending");
        let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let other = s.force_permanent_on_battlefield(1, "Hill Giant");
        plant_in_graveyard(&mut s, 0, "Pacifism");
        if mixed {
            plant_in_graveyard(&mut s, 0, "Barrensteppe Siege");
        }
        plant_in_graveyard(&mut s, 0, "Pacifism");
        cast(&mut s, "Replenish");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.assert_exact_restore(|line| {
            if mixed {
                assert_eq!(line.action_space().actions.len(), 3);
                // Pick the last Aura while the Siege still needs a choice.
                choose_mode(line, 2);
            }
            let hosts = [Target::Permanent(own), Target::Permanent(other)];
            for (index, host) in hosts.into_iter().enumerate() {
                assert_eq!(offered_targets(line), hosts);
                let view = |seat| Observation::for_player(line.game(), PlayerId(seat)).action_space;
                assert_eq!(view(0).actions.len(), 2);
                assert!(view(1).actions.is_empty());
                assert!(line.choose_target(host));
                if mixed && index == 0 {
                    choose_mode(line, 1); // Siege
                    choose_mode(line, 0); // Abzan
                }
            }
            settle(line);
            let auras = line.battlefield_permanents_named(0, "Pacifism");
            assert_eq!(auras.len(), 2);
            for host in [own, other] {
                assert!(auras
                    .iter()
                    .any(|&id| permanent(line, id).attached_object() == Some(card_of(line, host))));
            }
        });
    }
}

/// Replenish returns every enchantment card in your graveyard, and an Aura
/// with a legal host rides along.
#[test]
fn replenish_returns_enchantments_and_attaches_auras() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        play::{cast, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Replenish", "Pacifism", "Gray Ogre", "Honor of the Pure"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Pacifism");
    plant_in_graveyard(&mut s, 0, "Honor of the Pure");
    cast(&mut s, "Replenish");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Honor of the Pure").len(),
        1
    );
    assert_eq!(s.battlefield_permanents_named(0, "Pacifism").len(), 1);
}

/// Replenish's Auras are not cast, so hexproof on the only host does not stop
/// them from entering attached to it.
#[test]
fn replenish_aura_attaches_to_a_hexproof_host() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, until_end_of_turn},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
    };
    let mut s = five_color_setup(&["Replenish", "Pacifism", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    plant_in_graveyard(&mut s, 0, "Pacifism");
    cast(&mut s, "Replenish");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Pacifism").len(), 1);
}

/// Replenish picks its enchantments when resolution starts, so an Aura cannot
/// enter attached to an enchantment creature returning in the same event.
#[test]
fn replenish_leaves_an_aura_with_only_a_simultaneous_host_in_the_graveyard() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Replenish", "Pacifism", "Sanctum Weaver"]);
    let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
    let weaver = plant_in_graveyard(&mut s, 0, "Sanctum Weaver");
    cast(&mut s, "Replenish");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sanctum Weaver").len(), 1);
    assert_eq!(zone_of(&s, weaver), Some(ZoneType::Battlefield));
    assert!(s.battlefield_permanents_named(0, "Pacifism").is_empty());
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
}

/// Replenish never returns itself or cards that reach the graveyard after its
/// resolution began: only the enchantments present at that moment return.
#[test]
fn replenish_returns_only_enchantments_present_when_it_resolves() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Replenish", "Honor of the Pure", "Gray Ogre"]);
    let honor = plant_in_graveyard(&mut s, 0, "Honor of the Pure");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let replenish = cast(&mut s, "Replenish");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, honor), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, replenish), Some(ZoneType::Graveyard));
}
