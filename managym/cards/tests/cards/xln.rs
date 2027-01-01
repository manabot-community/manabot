use managym::state::card::NameFilter;

#[test]
fn printed_creature_bishops_soldier() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Bishop's Soldier", 2, 2, &[Keyword::Lifelink]);
}

#[test]
fn foundations_spell_rivers_rebuke() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, settle};
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["River's Rebuke", "Sol Ring", "Island", "Gray Ogre"]);
    let artifact = s.force_permanent_on_battlefield(1, "Sol Ring");
    let land = s.force_permanent_on_battlefield(1, "Island");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let object = card_of(&s, artifact);
    cast(&mut s, "River's Rebuke");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Hand));
    assert_eq!(s.game().characteristics(mine).pt(), (2, 2));
    assert!(s.game().state.permanents[land].is_some());
}

#[test]
fn foundations_spell_dive_down() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Dive Down", "Hill Giant"]);
    let subject = s.force_permanent_on_battlefield(0, "Hill Giant");
    cast(&mut s, "Dive Down");
    assert!(s.choose_target(Target::Permanent(subject)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(subject).pt(), (3, 6));
    assert!(s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Hexproof));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.game().characteristics(subject).pt(), (3, 3));
    assert!(!s
        .game()
        .characteristics(subject)
        .keywords
        .has(Keyword::Hexproof));
}

/// "When this Equipment enters, attach it to target Pirate you control":
/// only the controller's Pirate is offered, and it gets +2/+1; with no
/// Pirate the Cutlass enters unattached.
#[test]
fn foundations_5f_pirate_s_cutlass() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_targets, permanent_named},
        play::{enter_until_target, play_and_settle, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Pirate's Cutlass", "Kitesail Corsair", "Gray Ogre"]);
    let pirate = s.force_permanent_on_battlefield(0, "Kitesail Corsair");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Kitesail Corsair");
    let mut alone = s.clone();
    enter_until_target(&mut s, "Pirate's Cutlass");
    assert_eq!(offered_targets(&s), vec![Target::Permanent(pirate)]);
    assert!(s.choose_target(Target::Permanent(pirate)));
    settle(&mut s);
    let cutlass = permanent_named(&s, "Pirate's Cutlass");
    assert_eq!(
        s.game().state.permanents[cutlass]
            .as_ref()
            .unwrap()
            .attached_object(),
        Some(crate::support::inspect::card_of(&s, pirate))
    );
    assert_eq!(s.game().characteristics(pirate).pt(), (4, 2));

    let card = crate::support::inspect::card_of(&alone, pirate);
    crate::support::game::move_card(&mut alone, card, managym::state::zone::ZoneType::Graveyard);
    play_and_settle(&mut alone, "Pirate's Cutlass");
    let cutlass = permanent_named(&alone, "Pirate's Cutlass");
    assert_eq!(
        alone.game().state.permanents[cutlass]
            .as_ref()
            .unwrap()
            .attached_object(),
        None
    );
}

#[test]
fn entry_choice_sorcerous_spyglass() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::{has_action, permanent_named},
        play::{cast, choose_entry_value, offers_ability, resolve_top, spend_colorless},
    };
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Sorcerous Spyglass", "Giant Koi", "Llanowar Elves"]);
    let koi = s.force_permanent_on_battlefield(0, "Giant Koi");
    let hand = move_to_hand(&mut s, "Giant Koi");
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    crate::support::game::clear_summoning_sickness(&mut s, elf);
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let mut fork = s.clone();
    choose_entry_value(&mut fork, "Lightning Bolt");
    let glass = permanent_named(&fork, "Sorcerous Spyglass");
    assert_eq!(
        fork.game().state.permanents[glass]
            .as_ref()
            .unwrap()
            .chosen
            .as_deref(),
        Some(&managym::state::permanent::ValueChoice::CardName(
            "Lightning Bolt".into()
        ))
    );
    assert!(offers_ability(&mut fork, koi, 1));
    choose_entry_value(&mut s, "Giant Koi");
    assert!(!offers_ability(&mut s, koi, 1));
    assert!(!has_action(
        &s,
        |a| matches!(a,Action::ActivateCardAbility{object,..} if *object==hand)
    ));
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Llanowar Elves");
    s.allow_priority_floats();
    assert!(has_action(
        &s,
        |a| matches!(a,Action::TapForMana {permanent,..} if *permanent==elf)
    ));
}

#[test]
fn spyglass_naming_excludes_token_only_names_and_stops_equip_not_entry() {
    check_cutlass_entry("Sorcerous Spyglass", NameFilter::Any);
}

#[test]
fn phyrexian_revoker_stops_equip_but_allows_casting_and_the_entry_trigger() {
    check_cutlass_entry("Phyrexian Revoker", NameFilter::Nonland);
}

fn check_cutlass_entry(source: &str, filter: NameFilter) {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::{
            cast, choose_entry_value, offers_ability, pass_until, resolve_top, settle,
            spend_colorless,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::decision::Decision,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&[source, "Pirate's Cutlass", "Kitesail Corsair"]);
    let pirate = s.force_permanent_on_battlefield(0, "Kitesail Corsair");
    let boulder = s
        .game_mut()
        .create_token("token.ballistic_boulder", PlayerId(0))
        .unwrap();
    let token_name = s.game().characteristics(boulder).name.to_string();
    cast(&mut s, source);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let Decision::NameCard { names, scope, .. } =
        &s.game().state.suspended_decision.as_ref().unwrap().decision
    else {
        panic!("{source} must offer a card name");
    };
    assert_eq!(scope.filter, filter);
    if filter == NameFilter::Any {
        assert_eq!(*scope, names.root());
    }
    assert!(!names.iter().any(|entry| entry.name == token_name));
    choose_entry_value(&mut s, "Pirate's Cutlass");
    cast(&mut s, "Pirate's Cutlass");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(pirate)));
    settle(&mut s);
    let cutlass = permanent_named(&s, "Pirate's Cutlass");
    assert_eq!(
        s.game().state.permanents[cutlass]
            .as_ref()
            .unwrap()
            .attached_object(),
        Some(card_of(&s, pirate))
    );
    assert!(!offers_ability(&mut s, cutlass, 0));
}

#[test]
fn spyglass_stops_nonmana_activation_in_the_graveyard() {
    use crate::support::{
        game::{five_color_setup, move_from_library},
        inspect::has_action,
        play::{cast, choose_entry_value, resolve_top, spend_colorless},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let name = "Merchant of Many Hats";
    let mut s = five_color_setup(&["Sorcerous Spyglass", name]);
    let merchant = move_from_library(&mut s, 0, name, ZoneType::Graveyard);
    let is_recovery =
        |a: &Action| matches!(a, Action::ActivateCardAbility { object, .. } if *object == merchant);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(has_action(&s, is_recovery));
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, name);
    assert!(!has_action(&s, is_recovery));
}

/// Ruling 2021-03-19: the activation restriction follows the named card into
/// exile; a suspended Greater Gargadon can no longer remove time counters.
#[test]
fn spyglass_stops_nonmana_activation_in_exile() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::now,
        play::{cast, choose_entry_value, resolve_top, spend_colorless},
    };
    use managym::agent::action::Action;
    let name = "Greater Gargadon";
    let mut s = five_color_setup(&["Sorcerous Spyglass", name, "Sol Ring"]);
    let card = move_to_hand(&mut s, name);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    let suspend = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::Suspend { .. }))
        .expect("suspend offered");
    s.step_action(suspend);
    let offered = |s: &crate::support::game::Scenario| {
        s.action_space().actions.iter().any(
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == now(s, card)),
        )
    };
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offered(&s), "suspended Gargadon activates from exile");
    s.set_player_mana_pool(0, "1");
    cast(&mut s, "Sorcerous Spyglass");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, name);
    assert!(!offered(&s), "Spyglass stops the exile activation");
}

/// Resolve Brought Back to the first of two pending entry choices.
fn spyglass_and_banner_entry() -> crate::support::game::Scenario {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::card_of,
        play::{cast, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Brought Back", "Sorcerous Spyglass", "Heraldic Banner"]);
    let buried = ["Sorcerous Spyglass", "Heraldic Banner"].map(|card| {
        let permanent = s.force_permanent_on_battlefield(0, card);
        let object = card_of(&s, permanent);
        move_card(&mut s, object, ZoneType::Graveyard)
    });
    s.force_card_in_hand(1, "Forest");
    cast(&mut s, "Brought Back");
    for object in buried {
        assert!(s.choose_target(Target::GraveyardCard(object)));
    }
    resolve_top(&mut s);
    s
}

#[test]
fn entry_choice_simultaneous_spyglass_and_banner() {
    use crate::support::{
        inspect::permanent_named,
        play::{choose_entry_value, settle},
    };
    let s = spyglass_and_banner_entry();
    crate::support::inspect::assert_choice_contract(&s);
    for first in [0, 1] {
        let mut fork = s.clone();
        assert_eq!(fork.action_space().actions.len(), 2);
        assert!(fork.game().state.fixture_hand(1).is_empty());
        choose_entry_value(
            &mut fork,
            ["for Sorcerous Spyglass", "for Heraldic Banner"][first],
        );
        assert_eq!(fork.game().state.fixture_hand(1).is_empty(), first == 1);
        for i in [first, 1 - first] {
            assert!(fork
                .battlefield_permanents_named(0, "Heraldic Banner")
                .is_empty());
            assert!(fork
                .battlefield_permanents_named(0, "Sorcerous Spyglass")
                .is_empty());
            choose_entry_value(&mut fork, ["Mountain", "Red"][i]);
        }
        settle(&mut fork);
        for name in ["Heraldic Banner", "Sorcerous Spyglass"] {
            assert!(fork.game().state.permanents[permanent_named(&fork, name)]
                .as_ref()
                .unwrap()
                .chosen
                .is_some());
        }
    }
}

#[test]
fn spyglass_keeps_a_fixture_only_name_in_text_but_not_policy_input() {
    use crate::support::{
        inspect::permanent_named,
        play::{choose_entry_value, settle},
    };
    use managym::{
        agent::observation::Observation,
        cards::tokens::{name_value, TokenKind},
        state::{game_object::PlayerId, permanent::ValueChoice},
    };
    let viewer = PlayerId(0);
    let name = "Aboshan, Cephalid Emperor";
    let mut s = spyglass_and_banner_entry();
    choose_entry_value(&mut s, "for Sorcerous Spyglass");
    s.game_mut().scenario_naming_vocabulary().unwrap();
    choose_entry_value(&mut s, name);

    // Banner's unanswered replacement keeps Spyglass's entry in the batch.
    assert!(s
        .battlefield_permanents_named(0, "Sorcerous Spyglass")
        .is_empty());
    let capture = s.game().capture_decision(viewer, 0).unwrap();
    let entry = [
        (TokenKind::Text as u16, name_value("chosen on entry")),
        (
            TokenKind::Variant as u16,
            name_value("EntryChoice::CardName"),
        ),
        (TokenKind::Null as u16, 0),
    ];
    let frame = capture
        .frames
        .iter()
        .find(|frame| {
            frame
                .effect_execution
                .windows(entry.len())
                .any(|part| part == entry)
        })
        .expect("suspended entry retains the chosen-name variant with a Null payload");
    assert!(frame
        .effect_execution_description
        .as_deref()
        .unwrap()
        .contains(&format!("chosen on entry: {name}")));

    choose_entry_value(&mut s, "Red");
    settle(&mut s);
    let spyglass = permanent_named(&s, "Sorcerous Spyglass");
    let chosen = ValueChoice::CardName(name.into());
    assert_eq!(
        s.game().state.permanents[spyglass]
            .as_ref()
            .unwrap()
            .chosen
            .as_deref(),
        Some(&chosen)
    );
    let obs = Observation::for_player(s.game(), viewer);
    assert!(obs
        .agent_permanents
        .iter()
        .any(|permanent| permanent.chosen.as_ref() == Some(&chosen)));
}

#[test]
fn new_horizons_grants_the_land_two_mana_of_one_color() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, permanent_named, tapped},
        play::{activate, cast, choose_mode, pass_until, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::game_object::Target};
    let mut s = five_color_setup(&["New Horizons", "Gray Ogre", "Leonin Skyhunter"]);
    s.allow_priority_floats();
    let land = s.force_permanent_on_battlefield(0, "Forest");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "2G");
    cast(&mut s, "New Horizons");
    assert!(s.choose_target(Target::Permanent(land)));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    s.set_player_mana_pool(0, "0");
    activate(&mut s, land, 0);
    choose_mode(&mut s, 0);
    assert!(tapped(&s, land));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    cast(&mut s, "Leonin Skyhunter");
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert_eq!(
        s.game()
            .characteristics(permanent_named(&s, "Leonin Skyhunter"))
            .pt(),
        (2, 2)
    );
}

#[test]
fn new_horizons_can_be_cast_without_creatures_but_needs_its_land_at_resolution() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, counters, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    for illegal in [false, true] {
        let mut s = five_color_setup(&["New Horizons", "Gray Ogre"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let aura = cast(&mut s, "New Horizons");
        assert!(s.choose_target(Target::Permanent(forest)));
        spend_colorless(&mut s);
        let late = if illegal {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let card = card_of(&s, forest);
            move_card(&mut s, card, ZoneType::Hand);
            Some(ogre)
        } else {
            None
        };
        settle(&mut s);
        if let Some(late) = late {
            assert_eq!(counters(&s, late), 0);
        }
        assert_eq!(
            zone_of(&s, aura),
            Some(if illegal {
                ZoneType::Graveyard
            } else {
                ZoneType::Battlefield
            })
        );
    }
}

#[test]
fn crushing_canopy_destroys_a_flier_or_an_enchantment() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::offered_targets;
    use crate::support::play::{cast, choose_mode, settle, spend_colorless};
    use managym::state::game_object::Target;
    for mode in [0, 1] {
        let mut s = five_color_setup(&[
            "Crushing Canopy",
            "Courier Bat",
            "Gray Ogre",
            "Crawling Infestation",
        ]);
        let bat = s.force_permanent_on_battlefield(1, "Courier Bat");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let infestation = s.force_permanent_on_battlefield(1, "Crawling Infestation");
        cast(&mut s, "Crushing Canopy");
        choose_mode(&mut s, mode);
        let offered = offered_targets(&s);
        assert!(!offered.contains(&Target::Permanent(ogre)));
        let (hit, missed) = if mode == 0 {
            (bat, infestation)
        } else {
            (infestation, bat)
        };
        assert!(!offered.contains(&Target::Permanent(missed)));
        assert!(s.choose_target(Target::Permanent(hit)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().state.permanents[hit].is_none());
        assert!(s.game().state.permanents[missed].is_some());
    }
}

/// Settle the Wreckage exiles every creature the target player attacks
/// with, including tokens, hexproof attackers (CR 702.11b) and animated lands.
/// The targeted player can decline the search or find fewer basics (CR 701.23b).
#[test]
fn settle_the_wreckage_exiles_attackers_and_offers_that_many_tapped_basics() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, move_card, until_end_of_turn},
        inspect::{
            card_of, library, now, offered_cards, offered_targets, permanent_of, tapped, zone_of,
        },
        play::{
            activate, attack_with_group, cast, choose_mode, command, pass_until, select_card,
            settle,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            card::{Keyword, Keywords},
            effect::Modification,
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&[
        "Settle the Wreckage",
        "Gray Ogre",
        "Llanowar Elves",
        "Soulstone Sanctuary",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let token = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(1))
        .unwrap();
    let home = s.force_permanent_on_battlefield(1, "Llanowar Elves");
    let land = s.force_permanent_on_battlefield(1, "Soulstone Sanctuary");
    let ogre_card = card_of(&s, ogre);
    let home_card = card_of(&s, home);
    let land_card = card_of(&s, land);
    let basics: Vec<_> = library(&s, 1)
        .into_iter()
        .filter(|card| {
            s.game().state[*card]
                .supertypes
                .iter()
                .any(|t| t == "basic")
        })
        .collect();
    assert!(basics.len() > 3);

    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "4");
    activate(&mut s, land, 0);
    settle(&mut s);
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    for creature in [ogre, token, home, land] {
        clear_summoning_sickness(&mut s, creature);
    }
    assert!(s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Hexproof));

    for (scarce, find_count) in [(false, 3), (false, 1), (true, 1)] {
        let mut s = s.clone();
        if scarce {
            for &card in &basics[1..] {
                move_card(&mut s, card, ZoneType::Graveyard);
            }
        }
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &[ogre, token, land]);
        if s.action_space().player == Some(PlayerId(1)) {
            s.pass_priority();
        }
        s.set_player_mana_pool(0, "2WW");
        cast(&mut s, "Settle the Wreckage");
        let targets = offered_targets(&s);
        assert_eq!(targets.len(), 2);
        assert!(targets
            .iter()
            .all(|target| matches!(target, Target::Player(_))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
        assert!(s.game().state.permanents[token].is_none());
        assert_eq!(zone_of(&s, land_card), Some(ZoneType::Exile));
        assert!(!s.game().state[now(&s, land_card)].types.is_creature());
        assert!(permanent_of(&s, home_card).is_some(), "not attacking");

        if find_count == 3 {
            let order = library(&s, 1);
            let mut decline = s.clone();
            choose_mode(&mut decline, 1);
            settle(&mut decline);
            assert_eq!(library(&decline, 1), order);
        }

        let library_size = library(&s, 1).len();
        choose_mode(&mut s, 0);
        let offered = offered_cards(&s);
        assert_eq!(offered.len(), if scarce { 1 } else { basics.len() });
        let found = &offered[..find_count];
        for &card in found {
            select_card(&mut s, card);
        }
        if !scarce && find_count == 1 {
            command(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        settle(&mut s);
        assert_eq!(library(&s, 1).len(), library_size - find_count);
        for &card in found {
            let land = permanent_of(&s, card).expect("on the battlefield");
            assert!(tapped(&s, land));
            assert_eq!(
                s.game().state.permanents[land].as_ref().unwrap().controller,
                PlayerId(1)
            );
        }
    }
}

#[test]
fn storm_fleet_spy_draws_only_when_you_attacked_this_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, enters_battlefield_with_triggers, five_color_setup},
        play::resolve_everything,
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    for attacked in [false, true] {
        let mut s = five_color_setup(&["Storm Fleet Spy", "Gray Ogre"]);
        if attacked {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            s.declare_attack();
        }
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        enters_battlefield_with_triggers(&mut s, 0, "Storm Fleet Spy");
        let hand = s.zone_size(0, ZoneType::Hand);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + usize::from(attacked));
    }
}

/// Every Treasure its controller sacrifices (here for mana) pumps Captain
/// Lannery Storm; the boost lasts through the turn.
#[test]
fn captain_lannery_storm_gets_plus_one_power_per_treasure_sacrificed() {
    use crate::support::{
        game::five_color_setup,
        inspect::permanent_named,
        play::{activate_first, choose, settle},
    };
    use managym::{agent::action::Action, state::game_object::PlayerId};
    let mut s = five_color_setup(&["Captain Lannery Storm"]);
    s.allow_priority_floats();
    let captain = s.force_permanent_on_battlefield(0, "Captain Lannery Storm");
    assert_eq!(s.game().characteristics(captain).pt(), (2, 2));
    s.game_mut().create_token("token.treasure", PlayerId(0));
    let treasure = permanent_named(&s, "Treasure Token");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_first(&mut s, treasure);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    assert_eq!(s.game().characteristics(captain).pt(), (3, 2));
}

/// Attacking with Captain Lannery Storm creates a Treasure for its controller.
#[test]
fn captain_lannery_storm_attack_trigger_creates_a_treasure() {
    use crate::support::{
        game::five_color_setup,
        play::{attack_with, resolve_top},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Captain Lannery Storm"]);
    let captain = s.force_permanent_on_battlefield(0, "Captain Lannery Storm");
    crate::support::game::clear_summoning_sickness(&mut s, captain);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, captain);
    resolve_top(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Treasures sacrificed to cast Lannery don't pump her: she isn't on the
/// battlefield yet.
#[test]
fn captain_lannery_storm_ignores_treasures_sacrificed_to_cast_her() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent_named,
        play::{activate_first, cast, pay_rest, settle},
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_unfunded_setup(&["Captain Lannery Storm"]);
    s.allow_priority_floats();
    for _ in 0..4 {
        s.game_mut().create_token("token.treasure", PlayerId(0));
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..4 {
        let treasure = permanent_named(&s, "Treasure Token");
        activate_first(&mut s, treasure);
        crate::support::play::choose_mode(&mut s, 3);
        s.game_mut().scenario_refresh_priority().unwrap();
    }
    cast(&mut s, "Captain Lannery Storm");
    pay_rest(&mut s);
    settle(&mut s);
    let captain = s.battlefield_permanents_named(0, "Captain Lannery Storm")[0];
    assert_eq!(s.game().characteristics(captain).pt(), (2, 2));
}

/// Lannery triggers on any Treasure sacrifice, not only for mana: the Treasure
/// sacrificed as Deadly Dispute's additional cost still gives +1/+0.
#[test]
fn captain_lannery_storm_pumps_for_a_treasure_sacrificed_as_a_cost() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{library_card, permanent_named},
        play::{choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::PlayerId, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Captain Lannery Storm", "Deadly Dispute"]);
    let captain = s.force_permanent_on_battlefield(0, "Captain Lannery Storm");
    s.game_mut().create_token("token.treasure", PlayerId(0));
    let treasure = permanent_named(&s, "Treasure Token");
    let treasure_card = s.game().state.permanents[treasure].as_ref().unwrap().object;
    s.set_player_mana_pool(0, "BB");
    let dispute = library_card(&s, 0, "Deadly Dispute");
    let dispute = move_card(&mut s, dispute, ZoneType::Hand);
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == dispute),
    );
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == treasure_card),
    );
    settle(&mut s);
    assert!(s.game().state.permanents[treasure].is_none());
    assert_eq!(s.game().characteristics(captain).pt(), (3, 2));
}

#[test]
fn crucible_carnage_tyrant_resolves_through_counterspell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{keywords, permanent_of},
        play::{cast, cast_card, pay_rest, settle},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Carnage Tyrant", "Counterspell"]);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    let tyrant = cast(&mut s, "Carnage Tyrant");
    pay_rest(&mut s);
    s.pass_priority();
    cast_card(&mut s, counter);
    pay_rest(&mut s);
    settle(&mut s);
    let permanent = permanent_of(&s, tyrant).unwrap();
    assert!(keywords(&s, permanent).has(Keyword::Hexproof));
    assert!(keywords(&s, permanent).has(Keyword::Trample));
}

#[test]
fn heartless_pillage_discards_two_and_raid_is_needed_for_a_treasure() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Heartless Pillage", "Lightning Bolt", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    cast(&mut s, "Heartless Pillage");
    crate::support::play::target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_zone_size(1, ZoneType::Hand, 0);
    s.assert_zone_size(1, ZoneType::Graveyard, 2);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 0);
}

#[test]
fn depths_of_desire_bounces_a_creature_and_creates_a_treasure() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Depths of Desire", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Depths of Desire");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Regisaur Alpha's Dinosaur token has haste immediately; Alpha does not.
#[test]
fn regisaur_alpha_gives_other_dinosaurs_haste() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, permanent_named},
        play::enter_and_settle,
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Regisaur Alpha"]);
    enter_and_settle(&mut s, "Regisaur Alpha");
    let token = s.battlefield_permanents_named(0, "Dinosaur Token");
    assert_eq!(token.len(), 1);
    let k = keywords(&s, token[0]);
    assert!(k.has(Keyword::Haste) && k.has(Keyword::Trample));
    assert!(!keywords(&s, permanent_named(&s, "Regisaur Alpha")).has(Keyword::Haste));
}

/// Raid: with an attack declared this turn, Heartless Pillage also makes a
/// Treasure after the opponent discards two.
#[test]
fn heartless_pillage_makes_a_treasure_after_attacking() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{attack_with, cast, resolve_everything, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Heartless Pillage", "Lightning Bolt", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Heartless Pillage");
    crate::support::play::target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s.assert_zone_size(1, ZoneType::Graveyard, 2);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Raid checks only that you attacked: the Treasure arrives even when the
/// target opponent discards one card or none (2020-08-07 ruling).
#[test]
fn heartless_pillage_raid_makes_a_treasure_when_the_opponent_discards_fewer_than_two() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{attack_with, cast, resolve_everything, spend_colorless, target_opponent},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    for cards in [0usize, 1] {
        let mut s = five_color_setup(&["Heartless Pillage", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        for _ in 0..cards {
            force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "20BBBB");
        cast(&mut s, "Heartless Pillage");
        target_opponent(&mut s);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        s.assert_zone_size(1, ZoneType::Hand, 0);
        s.assert_zone_size(1, ZoneType::Graveyard, cards);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }
}

/// Treasure Map: each activation scries 1 and adds a landmark counter; the
/// third removes them, transforms it and makes three Treasures (XMage
/// `TreasureCoveTest`).
#[test]
fn treasure_map_transforms_on_the_third_landmark_into_treasure_cove() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, counters_of},
        play::{activate, resolve_top, settle},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    let mut s = five_color_setup(&["Treasure Map", "Forest"]);
    let map = s.force_permanent_on_battlefield(0, "Treasure Map");
    let card = card_of(&s, map);
    for round in 1..=3 {
        s.set_player_mana_pool(0, "1");
        activate(&mut s, map, 0);
        resolve_top(&mut s);
        settle(&mut s);
        if round < 3 {
            assert_eq!(counters_of(&s, map, CounterKind::Landmark), round);
            s.advance_to_active_step(1, StepKind::Main);
            s.advance_to_active_step(0, StepKind::Main);
        }
    }
    assert_eq!(s.game().state[card].name, "Treasure Cove");
    assert_eq!(counters_of(&s, map, CounterKind::Landmark), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// Treasure Map ruling: if it leaves the battlefield before its ability
/// resolves, it can't receive a landmark counter and nothing is created.
#[test]
fn treasure_map_leaving_before_its_ability_resolves_gets_no_landmark_counter() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{activate, cast, choose_mode, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Treasure Map", "Abrade", "Forest"]);
    let map = s.force_permanent_on_battlefield(0, "Treasure Map");
    let card = card_of(&s, map);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, map, 0);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Abrade");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(map)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 0);
}

/// XMage `TreasureCoveTest::test_CanDrawAfterSacrifice`: the transformed
/// Treasure Cove sacrifices a Treasure to draw a card.
#[test]
fn treasure_cove_sacrifices_a_treasure_to_draw_a_card() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, resolve_top, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Treasure Map", "Forest", "Forest"]);
    let map = s.force_permanent_on_battlefield(0, "Treasure Map");
    crate::support::game::set_counters(&mut s, map, CounterKind::Landmark, 2);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, map, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let before = hand(&s, 0).len();
    activate(&mut s, map, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Treasure Map ruling: a third landmark counter put there by anything but the
/// ability's resolution does not transform it; the next resolution then does.
#[test]
fn treasure_map_with_an_external_third_counter_waits_for_its_ability() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, counters_of},
        play::{activate, resolve_top, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Treasure Map", "Forest"]);
    let map = s.force_permanent_on_battlefield(0, "Treasure Map");
    let card = card_of(&s, map);
    set_counters(&mut s, map, CounterKind::Landmark, 3);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Treasure Map");
    assert_eq!(counters_of(&s, map, CounterKind::Landmark), 3);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, map, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state[card].name, "Treasure Cove");
    assert_eq!(counters_of(&s, map, CounterKind::Landmark), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// Treasure Map ruling: if it is destroyed with three landmark counters while
/// its ability is on the stack, the ability still finishes using last-known
/// information and makes three Treasures without transforming.
#[test]
fn treasure_map_destroyed_in_response_with_three_counters_still_makes_treasures() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, zone_of},
        play::{activate, cast, choose_mode, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&["Treasure Map", "Abrade", "Forest"]);
    let map = s.force_permanent_on_battlefield(0, "Treasure Map");
    let card = card_of(&s, map);
    set_counters(&mut s, map, CounterKind::Landmark, 3);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, map, 0);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Abrade");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(map)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// Hostage Taker exiles another creature or artifact until it leaves, and
/// its controller may cast that card with mana of any type.
#[test]
fn hostage_taker_exiles_a_creature_and_it_returns_when_the_taker_leaves() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, now, zone_of};
    use crate::support::play::{cast, castable, pay_rest, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Hostage Taker", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Hostage Taker");
    pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Exile));
    let exiled = now(&s, ogre_card);
    assert!(castable(&mut s, exiled));
    let taker = crate::support::inspect::permanent_named(&s, "Hostage Taker");
    crate::support::play::bolt(&mut s, taker);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, ogre_card)),
        Some(ZoneType::Battlefield),
        "the exiled creature returns when the Taker leaves"
    );
}

/// XMage `test_HostageTaker_CastFromExileAllParts`: an exiled Adventurer
/// may be cast as the Adventure or as the creature, with mana of any type
/// (CR 716.2a).
#[test]
fn hostage_taker_exiled_adventurer_casts_either_face_with_any_mana() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{can_cast, card_of, now, zone_of};
    use crate::support::play::{cast, cast_profile, pay_rest, resolve_top, settle};
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};

    for profile in [SpellProfile::Front, SpellProfile::Adventure] {
        let mut s = five_color_setup(&["Hostage Taker", "Faerie Guidemother", "Gray Ogre"]);
        let adventurer = s.force_permanent_on_battlefield(1, "Faerie Guidemother");
        let own_ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, adventurer);
        cast(&mut s, "Hostage Taker");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(adventurer)));
        settle(&mut s);
        let exiled = now(&s, card);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "RRR");
        assert!(can_cast(&s, exiled), "off-color mana pays for either face");
        cast_profile(&mut s, exiled, profile);
        if profile == SpellProfile::Adventure {
            assert!(s.choose_target(Target::Permanent(own_ogre)));
        }
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Stack));
    }
}

/// Hostage Taker's exile is tied to the Taker: the exiled card comes back
/// immediately when the Taker leaves, a token ceases to exist, and the
/// Taker cannot target itself.
#[test]
fn hostage_taker_exiled_token_ceases_and_the_taker_cannot_target_itself() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::offered_targets;
    use crate::support::play::{cast, pay_rest, resolve_top, settle};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Hostage Taker", "Cat Collector"]);
    crate::support::play::enter_and_settle(&mut s, "Cat Collector");
    let token = s.battlefield_permanents_named(0, "Food Token")[0];
    cast(&mut s, "Hostage Taker");
    pay_rest(&mut s);
    resolve_top(&mut s);
    let taker = crate::support::inspect::permanent_named(&s, "Hostage Taker");
    let targets = offered_targets(&s);
    assert!(!targets.contains(&Target::Permanent(taker)));
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);
    assert!(s.game().state.permanents[token].is_none());
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
}

/// If Hostage Taker leaves before its enters trigger resolves, the target
/// is not exiled (CR 603.10a does not apply; the card is simply not exiled).
#[test]
fn hostage_taker_leaving_before_its_trigger_resolves_exiles_nothing() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, now, zone_of};
    use crate::support::play::{bolt, cast, pay_rest, resolve_top, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Hostage Taker", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Hostage Taker");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let taker = crate::support::inspect::permanent_named(&s, "Hostage Taker");
    bolt(&mut s, taker);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, ogre_card)),
        Some(ZoneType::Battlefield),
        "the target stays because the Taker left first"
    );
}

/// Once its controller begins to cast the exiled card it is a new object:
/// they control the spell and permanent even after the Taker leaves.
#[test]
fn hostage_taker_cast_card_stays_under_its_casters_control_after_the_taker_leaves() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, now, permanent_of, zone_of};
    use crate::support::play::{bolt, cast, cast_card, pay_rest, resolve_top, settle};
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Hostage Taker", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Hostage Taker");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let exiled = now(&s, ogre_card);
    assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
    cast_card(&mut s, exiled);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Stack));
    let taker = crate::support::inspect::permanent_named(&s, "Hostage Taker");
    s.set_player_mana_pool(0, "R");
    bolt(&mut s, taker);
    settle(&mut s);
    let cast_ogre = permanent_of(&s, now(&s, ogre_card)).expect("the cast creature entered");
    assert_eq!(
        s.game().state.permanents[cast_ogre]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
}

/// An Aura on the exiled permanent goes to its owner's graveyard and its
/// counters cease to exist; the card returns as a new object.
#[test]
fn hostage_taker_exile_removes_auras_and_counters_from_the_returning_card() {
    use crate::support::game::{five_color_setup, set_counters};
    use crate::support::inspect::{card_of, counters_of, now, permanent_of, zone_of};
    use crate::support::play::{bolt, cast, pay_rest, resolve_top, settle};
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Hostage Taker", "Gray Ogre", "Pacifism", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let pacifism = cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(zone_of(&s, now(&s, pacifism)), Some(ZoneType::Battlefield));
    cast(&mut s, "Hostage Taker");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, pacifism)), Some(ZoneType::Graveyard));
    let taker = crate::support::inspect::permanent_named(&s, "Hostage Taker");
    bolt(&mut s, taker);
    settle(&mut s);
    let back = permanent_of(&s, now(&s, ogre_card)).expect("the creature returned");
    assert_eq!(counters_of(&s, back, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(zone_of(&s, now(&s, pacifism)), Some(ZoneType::Graveyard));
}

mod kitesail_freebooter {
    //! The Freebooter reveals the hand and takes a noncreature, nonland card
    //! until it leaves the battlefield.
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::{now, zone_of},
        play::{enter_until_target, select_card, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    #[test]
    fn exiles_only_a_noncreature_nonland_card_until_it_leaves() {
        let mut s = five_color_setup(&["Kitesail Freebooter", "Gray Ogre", "Shock", "Forest"]);
        let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let forest = force_new_card_in_hand(&mut s, 1, "Forest");
        let shock = force_new_card_in_hand(&mut s, 1, "Shock");
        let freebooter = enter_until_target(&mut s, "Kitesail Freebooter");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.pass_priority();
        s.pass_priority();
        // Only Shock is eligible, so it is the only card offered.
        assert_eq!(crate::support::inspect::offered_cards(&s), vec![shock]);
        select_card(&mut s, shock);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, shock)), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
        let current = now(&s, freebooter);
        move_card(&mut s, current, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, shock)), Some(ZoneType::Hand));
    }

    /// Ruling 2017-09-29: if it leaves first, the hand is still revealed but
    /// nothing is exiled.
    #[test]
    fn exiles_nothing_when_it_left_before_the_ability_resolved() {
        let mut s = five_color_setup(&["Kitesail Freebooter", "Shock"]);
        let shock = force_new_card_in_hand(&mut s, 1, "Shock");
        let freebooter = enter_until_target(&mut s, "Kitesail Freebooter");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let current = now(&s, freebooter);
        move_card(&mut s, current, ZoneType::Graveyard);
        s.pass_priority();
        s.pass_priority();
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
            select_card(&mut s, shock);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, shock), Some(ZoneType::Hand));
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }
}

mod rampaging_ferocidon {
    use crate::support::{
        game::{clear_hand, five_color_setup},
        play::{enter_and_settle, settle},
    };

    /// Life gain is prevented, but the rest of the entering creature's ETB
    /// still resolves, and Ferocidon pings the creature's controller.
    #[test]
    fn prevents_life_gain_and_pings_entering_creatures_controller() {
        let mut s = five_color_setup(&["Rampaging Ferocidon", "Kitchen Finks"]);
        s.force_permanent_on_battlefield(0, "Rampaging Ferocidon");
        clear_hand(&mut s, 0);
        enter_and_settle(&mut s, "Kitchen Finks");
        settle(&mut s);
        s.assert_life(0, 19);
    }

    /// It does not trigger for itself ("another creature").
    #[test]
    fn does_not_ping_for_its_own_entry() {
        let mut s = five_color_setup(&["Rampaging Ferocidon"]);
        enter_and_settle(&mut s, "Rampaging Ferocidon");
        s.assert_life(0, 20);
    }

    /// Persist returning Finks is another creature entering: a second ping.
    #[test]
    fn a_returning_persist_creature_pings_again() {
        let mut s = five_color_setup(&["Rampaging Ferocidon", "Kitchen Finks", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Rampaging Ferocidon");
        let finks = s.force_permanent_on_battlefield(0, "Kitchen Finks");
        crate::support::play::bolt(&mut s, finks);
        settle(&mut s);
        s.assert_life(0, 19);
    }

    /// Gaining life is prevented, but the drain's life loss still happens.
    #[test]
    fn a_drain_still_makes_the_opponent_lose_life() {
        let mut s = five_color_setup(&["Rampaging Ferocidon", "Siege Rhino"]);
        s.force_permanent_on_battlefield(0, "Rampaging Ferocidon");
        clear_hand(&mut s, 0);
        enter_and_settle(&mut s, "Siege Rhino");
        settle(&mut s);
        s.assert_life(1, 17);
        s.assert_life(0, 19);
    }

    /// Ruling 2017-09-29: setting life higher than the current total is a life gain, so it does nothing.
    #[test]
    fn setting_life_higher_does_not_change_it() {
        use crate::support::play::{cast, spend_colorless};
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Rampaging Ferocidon", "Providence"]);
        s.force_permanent_on_battlefield(0, "Rampaging Ferocidon");
        s.game_mut().scenario_set_life(PlayerId(0), 4);
        cast(&mut s, "Providence");
        spend_colorless(&mut s);
        settle(&mut s);
        s.assert_life(0, 4);
    }

    /// Ruling 2017-09-29: a creature entering simultaneously with Ferocidon still triggers it.
    #[test]
    fn a_creature_entering_with_it_triggers_it() {
        let mut s = five_color_setup(&["Genesis Wave", "Rampaging Ferocidon", "Gray Ogre"]);
        crate::support::cards::resolve_genesis_wave_into(
            &mut s,
            &["Rampaging Ferocidon", "Gray Ogre"],
            4,
        );
        settle(&mut s);
        s.assert_life(0, 19);
    }
}

/// CR 603.2, 701.27: attacking with three creatures transforms Legion's Landing
/// into Adanto; two attackers do not.
#[test]
fn legions_landing_transforms_when_you_attack_with_three_creatures() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::{card_of, permanent_named},
        play::{attack_with_group, enter_and_settle, settle},
    };
    use managym::flow::turn::StepKind;
    for (count, transformed) in [(2, false), (3, true)] {
        let mut s = combat_priority_setup(&["Legion's Landing", "Gray Ogre"]);
        enter_and_settle(&mut s, "Legion's Landing");
        let landing = permanent_named(&s, "Legion's Landing");
        let ogres: Vec<_> = (0..count)
            .map(|_| {
                let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
                clear_summoning_sickness(&mut s, ogre);
                ogre
            })
            .collect();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &ogres);
        settle(&mut s);
        assert_eq!(
            s.game().state[card_of(&s, landing)].is_transformed(),
            transformed,
            "attackers={count}"
        );
    }
}

/// Ruling 2017-09-29: the trigger is already on the stack once three creatures
/// are declared, so losing one of them before it resolves changes nothing.
#[test]
fn legions_landing_transforms_even_if_an_attacker_leaves_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup, move_card},
        inspect::{card_of, permanent_named},
        play::{attack_with_group, enter_and_settle, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = combat_priority_setup(&["Legion's Landing", "Gray Ogre"]);
    enter_and_settle(&mut s, "Legion's Landing");
    let landing = permanent_named(&s, "Legion's Landing");
    let ogres: Vec<_> = (0..3)
        .map(|_| {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            ogre
        })
        .collect();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &ogres);
    assert!(!s.game().state.stack_objects.is_empty(), "trigger waiting");
    let gone = card_of(&s, ogres[0]);
    move_card(&mut s, gone, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.game().state[card_of(&s, landing)].is_transformed());
}

/// Ruling 2017-09-29 (CR 508.4): creatures put onto the battlefield attacking
/// were never declared, so Hero of Bladehold's two Soldiers leave two declared
/// attackers (Hero and one Ogre) short of three.
#[test]
fn legions_landing_does_not_count_attackers_that_enter_attacking() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        inspect::{card_of, permanent_named},
        play::{attack_with_group, enter_and_settle, settle_targeting_opponent},
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&["Legion's Landing", "Hero of Bladehold", "Gray Ogre"]);
    enter_and_settle(&mut s, "Legion's Landing");
    let landing = permanent_named(&s, "Legion's Landing");
    let hero = s.force_permanent_on_battlefield(0, "Hero of Bladehold");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, hero);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[hero, ogre]);
    settle_targeting_opponent(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 2);
    assert!(!s.game().state[card_of(&s, landing)].is_transformed());
}

/// CR 111.1: Legion's Landing enters with a 1/1 lifelink Vampire.
#[test]
fn legions_landing_creates_a_lifelink_vampire() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Legion's Landing"]);
    enter_and_settle(&mut s, "Legion's Landing");
    assert_eq!(s.battlefield_permanents_named(0, "Vampire Token").len(), 1);
}

/// CR 712.8, 701.27: Search for Azcanta transforms into Azcanta, the Sunken
/// Ruin, a land that is no longer an enchantment.
#[test]
fn search_for_azcanta_transforms_into_a_land() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::enter_and_settle,
    };
    use managym::state::card::CardType;
    let mut s = five_color_setup(&["Search for Azcanta"]);
    enter_and_settle(&mut s, "Search for Azcanta");
    let permanent = permanent_named(&s, "Search for Azcanta");
    s.game_mut()
        .transform_permanent(permanent, managym::flow::zones::TransformCause::Instruction);
    let object = card_of(&s, permanent);
    assert_eq!(s.game().state[object].name, "Azcanta, the Sunken Ruin");
    let characteristics = s.game().characteristics(permanent);
    assert!(characteristics.types.types.contains(&CardType::Land));
    assert!(!characteristics.types.types.contains(&CardType::Enchantment));
}

/// Rulings 2017-09-29: Search for Azcanta's threshold is checked as its upkeep
/// trigger resolves, and the surveil that precedes it is optional.
mod search_for_azcanta {
    use crate::support::{
        game::{five_color_setup, pin_library_top, plant_in_graveyard, Scenario},
        inspect::zone_of,
        play::{pass_until, select_card},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::ObjectId, zone::ZoneType},
    };

    /// Azcanta in play with `graveyard` cards below it, stopped at its surveil.
    fn at_surveil(graveyard: usize) -> (Scenario, ObjectId) {
        let mut s = five_color_setup(&["Search for Azcanta"]);
        s.force_permanent_on_battlefield(0, "Search for Azcanta");
        for _ in 0..graveyard {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        let top = pin_library_top(&mut s, 0, &["Forest"])[0];
        s.game_mut().skip_trivial = false;
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        (s, top)
    }

    fn transformed(s: &Scenario) -> bool {
        !s.battlefield_permanents_named(0, "Azcanta, the Sunken Ruin")
            .is_empty()
    }

    fn decline(s: &mut Scenario) {
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("decline offered");
        s.step_action(index);
    }

    fn transform_is_offered(s: &Scenario) -> bool {
        s.action_space().kind == ActionSpaceKind::PayOrNot
    }

    /// A seventh card arriving outside the trigger transforms nothing; the
    /// count is read when the next trigger resolves.
    #[test]
    fn a_seventh_card_from_elsewhere_does_not_transform_it_yet() {
        let mut s = five_color_setup(&["Search for Azcanta"]);
        s.force_permanent_on_battlefield(0, "Search for Azcanta");
        for _ in 0..7 {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!transformed(&s));
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 7);

        let (mut s, top) = at_surveil(5);
        select_card(&mut s, top);
        assert!(!transform_is_offered(&s), "six cards: no transform choice");
        assert!(!transformed(&s));
    }

    #[test]
    fn surveiling_the_seventh_card_offers_the_transform() {
        let (mut s, top) = at_surveil(6);
        select_card(&mut s, top);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
        assert!(transform_is_offered(&s));
        let pay = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. }))
            .unwrap();
        s.step_action(pay);
        assert!(transformed(&s));
    }

    #[test]
    fn declining_the_surveil_leaves_the_card_on_top() {
        let (mut s, top) = at_surveil(5);
        decline(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
        assert_eq!(crate::support::inspect::library_top(&s, 0), top);
        assert!(!transformed(&s));
    }

    #[test]
    fn seven_cards_already_there_transform_without_milling() {
        let (mut s, top) = at_surveil(7);
        decline(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
        assert!(transform_is_offered(&s));
        let pay = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PayCost { .. }))
            .unwrap();
        s.step_action(pay);
        assert!(transformed(&s));
    }
}

mod skulduggery {
    use crate::support::{
        game::five_color_setup,
        inspect::observed,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Both targets are chosen on cast; each gets its own half of the effect.
    #[test]
    fn pumps_one_creature_and_shrinks_another() {
        let mut s = five_color_setup(&["Skulduggery", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Skulduggery");
        assert!(!s.choose_target(Target::Permanent(theirs)));
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(!s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        settle(&mut s);
        assert_eq!(observed(&s, mine).power, 3);
        assert_eq!(observed(&s, theirs).power, 1);
    }

    /// CR 601.2c: without a creature you control and one you don't, there is no
    /// legal pair of targets, so the spell cannot be cast.
    #[test]
    fn requires_both_targets_to_cast() {
        use crate::support::play::castable;
        for (mine, theirs) in [(true, false), (false, true), (false, false), (true, true)] {
            let mut s = five_color_setup(&["Skulduggery", "Gray Ogre"]);
            if mine {
                s.force_permanent_on_battlefield(0, "Gray Ogre");
            }
            if theirs {
                s.force_permanent_on_battlefield(1, "Gray Ogre");
            }
            let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Skulduggery");
            assert_eq!(castable(&mut s, spell), mine && theirs, "{mine} {theirs}");
        }
    }

    /// CR 608.2b: when one target is gone on resolution the spell still affects
    /// the other.
    #[test]
    fn resolves_for_the_surviving_target() {
        for mine_leaves in [false, true] {
            let mut s = five_color_setup(&["Skulduggery", "Gray Ogre"]);
            let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
            cast(&mut s, "Skulduggery");
            assert!(s.choose_target(Target::Permanent(mine)));
            assert!(s.choose_target(Target::Permanent(theirs)));
            let gone = if mine_leaves { mine } else { theirs };
            let object = s.game().permanent_object(gone).unwrap();
            crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
            settle(&mut s);
            if mine_leaves {
                assert_eq!(observed(&s, theirs).power, 1);
            } else {
                assert_eq!(observed(&s, mine).power, 3);
            }
        }
    }
}

mod growing_rites {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, pin_top, put_onto_battlefield, Scenario},
        inspect::{card_of, permanent_named, zone_of},
        play::{pass_until, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::PermanentId, zone::ZoneType},
    };

    const ITLIMOC: &str = "Itlimoc, Cradle of the Sun";

    #[test]
    fn growing_rites_of_itlimoc_finds_a_creature_and_flips_with_four_creatures() {
        let mut s = five_color_setup(&["Growing Rites of Itlimoc", "Gray Ogre", "Forest"]);
        let ids = pin_top(&mut s, &["Forest", "Gray Ogre"]);
        let rites = enter_battlefield(&mut s, "Growing Rites of Itlimoc");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, ids[1]);
        settle(&mut s);
        assert_eq!(zone_of(&s, ids[1]), Some(ZoneType::Hand));
        for _ in 0..4 {
            put_onto_battlefield(&mut s, 0, "Gray Ogre");
        }
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.game().characteristics(rites).name, ITLIMOC);
    }

    fn rites_with_creatures(count: usize) -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&[
            "Growing Rites of Itlimoc",
            "Gray Ogre",
            "Scrapwork Mutt",
            "Mishra's Factory",
        ]);
        let rites = s.force_permanent_on_battlefield(0, "Growing Rites of Itlimoc");
        for _ in 0..count {
            put_onto_battlefield(&mut s, 0, "Gray Ogre");
        }
        (s, rites)
    }

    #[test]
    fn growing_rites_does_not_trigger_below_four_creatures_at_end_step() {
        let (mut s, rites) = rites_with_creatures(3);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(rites).name,
            "Growing Rites of Itlimoc"
        );
    }

    #[test]
    fn growing_rites_does_nothing_if_below_four_creatures_on_resolution() {
        let (mut s, rites) = rites_with_creatures(4);
        s.advance_to_step(StepKind::End);
        assert!(
            !s.game().state.stack_objects.is_empty(),
            "the end-step trigger should be on the stack"
        );
        let victim = card_of(&s, permanent_named(&s, "Gray Ogre"));
        s.game_mut().move_object(victim, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(
            s.game().characteristics(rites).name,
            "Growing Rites of Itlimoc"
        );
    }

    /// Ruling 2017-09-29: a noncreature permanent that became a creature until
    /// end of turn is still a creature through the entire end step, so it counts
    /// toward the four creatures when the trigger checks and resolves.
    #[test]
    fn growing_rites_counts_a_land_animated_until_end_of_turn_through_the_end_step() {
        use crate::support::{game::clear_summoning_sickness, play::animate_land};
        let (mut s, rites) = rites_with_creatures(3);
        let factory = s.force_permanent_on_battlefield(0, "Mishra's Factory");
        clear_summoning_sickness(&mut s, factory);
        animate_land(&mut s, factory, 0, "1");
        s.advance_to_step(StepKind::End);
        assert!(
            !s.game().state.stack_objects.is_empty(),
            "three Ogres plus the animated land trigger Growing Rites"
        );
        settle(&mut s);
        assert_eq!(s.game().characteristics(rites).name, ITLIMOC);
    }

    /// Ruling 2017-09-29: when a creature will leave at the beginning of the
    /// next end step, its controller can order Growing Rites to resolve first,
    /// while that creature still counts; the other order loses the count.
    #[test]
    fn growing_rites_resolves_before_a_next_end_step_removal_when_ordered_first() {
        use crate::support::{
            game::plant_in_graveyard,
            play::{activate_card, choose_mode},
        };
        let outcome = |choice: usize| {
            let (mut s, rites) = rites_with_creatures(3);
            let mutt = plant_in_graveyard(&mut s, 0, "Scrapwork Mutt");
            s.set_player_mana_pool(0, "1R");
            activate_card(&mut s, mutt, 0);
            if s.action_space().kind == ActionSpaceKind::Modal {
                choose_mode(&mut s, 1);
            }
            settle(&mut s);
            s.advance_to_step(StepKind::End);
            assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
            s.step_action(choice);
            settle(&mut s);
            s.game().characteristics(rites).name == ITLIMOC
        };
        assert_ne!(
            outcome(0),
            outcome(1),
            "only one trigger order keeps the fourth creature"
        );
    }
}

mod gishath {
    use crate::support::{
        game::{five_color_setup, move_card, pin_top},
        inspect::{library, now, offered_cards, zone_of},
        play::{attack_with, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    /// CR 510.2: reveals as many cards as combat damage dealt; chosen
    /// Dinosaur creature cards enter, the rest go to the library's bottom.
    #[test]
    fn gishath_reveals_one_card_per_damage_and_puts_dinosaurs_onto_the_battlefield() {
        let mut s = five_color_setup(&[
            "Gishath, Sun's Avatar",
            "Hulking Raptor",
            "Gray Ogre",
            "Forest",
        ]);
        let gishath = s.force_permanent_on_battlefield(0, "Gishath, Sun's Avatar");
        let ids = pin_top(&mut s, &["Hulking Raptor", "Gray Ogre", "Forest"]);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, gishath);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = offered_cards(&s);
        assert!(offered.contains(&ids[0]), "the Dinosaur is offered");
        assert!(
            !offered.contains(&ids[1]) && !offered.contains(&ids[2]),
            "non-Dinosaurs are not offered"
        );
        select_card(&mut s, ids[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, ids[0])), Some(ZoneType::Battlefield));
        for id in &ids[1..] {
            assert_eq!(zone_of(&s, now(&s, *id)), Some(ZoneType::Library));
        }
    }

    #[test]
    fn gishath_with_a_short_library_reveals_what_remains_and_does_not_lose() {
        let mut s = five_color_setup(&["Gishath, Sun's Avatar", "Hulking Raptor", "Gray Ogre"]);
        let gishath = s.force_permanent_on_battlefield(0, "Gishath, Sun's Avatar");
        let ids = pin_top(&mut s, &["Gray Ogre", "Hulking Raptor"]);
        for card in library(&s, 0) {
            if !ids.contains(&card) {
                move_card(&mut s, card, ZoneType::Graveyard);
            }
        }
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, gishath);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(offered_cards(&s), [ids[1]]);
        select_card(&mut s, ids[1]);
        settle(&mut s);
        assert_eq!(s.life(1), 13);
        assert!(!s.game().is_game_over());
        assert_eq!(s.zone_size(0, ZoneType::Library), 1);
        assert_eq!(zone_of(&s, now(&s, ids[1])), Some(ZoneType::Battlefield));
    }
}
