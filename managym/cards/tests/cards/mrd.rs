//! Tests for cards filed in `src/mrd.rs`, in card order.

#[test]
fn seething_song_turns_three_mana_into_five_red() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle, spend_colorless},
    };
    use managym::state::mana::Mana;

    let mut s = five_color_setup(&["Seething Song"]);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Seething Song");
    spend_colorless(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    settle(&mut s);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("RRRRR")
    );
}

/// Gilded Lotus adds three mana of one chosen color: alone it casts a spell
/// with two pips of one color, and never one that needs three colors.
#[test]
fn gilded_lotus_adds_three_mana_of_one_color() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_lands, force_new_card_in_hand},
        inspect::tapped,
        play::{cast_card, castable, settle},
    };
    use managym::state::player::ManaPayment;
    let mut s =
        five_color_unfunded_setup(&["Gilded Lotus", "Wall of Stone", "Teval, Arbiter of Virtue"]);
    let lotus = s.force_permanent_on_battlefield(0, "Gilded Lotus");
    force_lands(&mut s, 0, "Plains", 1);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    // {1}{R}{R} from the Lotus alone; {2}{B}{G}{U} needs three colors.
    let wall = force_new_card_in_hand(&mut s, 0, "Wall of Stone");
    let teval = force_new_card_in_hand(&mut s, 0, "Teval, Arbiter of Virtue");
    assert!(castable(&mut s, wall));
    assert!(!castable(&mut s, teval));
    cast_card(&mut s, wall);
    settle(&mut s);
    assert!(tapped(&s, lotus));
    assert_eq!(s.battlefield_permanents_named(0, "Wall of Stone").len(), 1);
    assert_eq!(s.untapped_permanents_named(0, "Plains"), 1);
}

#[test]
fn printed_creature_leonin_skyhunter() {
    use managym::state::card::Keyword;
    crate::printed_creature_combat("Leonin Skyhunter", 2, 2, &[Keyword::Flying]);
}

#[test]
fn foundations_grant_fireshrieker() {
    use managym::state::card::Keyword;
    crate::check_attachment_grant("Fireshrieker", Some("2"), (2, 2), &[Keyword::DoubleStrike]);
}

#[test]
fn foundations_5d_solemn_simulacrum() {
    use crate::support::game::{five_color_setup, move_card, put_onto_battlefield};
    use crate::support::inspect::{
        card_of, library, library_card, library_top, offered_cards, permanent_of, tapped, zone_of,
    };
    use crate::support::play::{choose_mode, pass_until, select_card, settle};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Solemn Simulacrum", "Gray Ogre"]);
    let golem = put_onto_battlefield(&mut s, 0, "Solemn Simulacrum");
    pass_until(&mut s, ActionSpaceKind::Modal);
    let order = library(&s, 0);
    assert_eq!(
        crate::support::inspect::mode_labels(&s),
        ["Search your library", "Decline"]
    );
    let mut decline = s.clone();
    choose_mode(&mut decline, 1);
    settle(&mut decline);
    assert_eq!(library(&decline, 0), order);
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    let forest = library_card(&s, 0, "Forest");
    let ogre = library_card(&s, 0, "Gray Ogre");
    assert!(!offered_cards(&s).contains(&ogre));
    select_card(&mut s, forest);
    settle(&mut s);
    assert!(tapped(&s, permanent_of(&s, forest).unwrap()));
    let card = card_of(&s, golem);
    move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Modal);
    let top = library_top(&s, 0);
    assert_eq!(
        crate::support::inspect::mode_labels(&s),
        ["Draw a card", "Decline"]
    );
    let mut keep = s.clone();
    choose_mode(&mut keep, 1);
    settle(&mut keep);
    assert_eq!(library_top(&keep, 0), top);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Hand));
}

#[test]
fn cr_107_1b_viridian_joiner_negative_power_adds_no_mana() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, until_end_of_turn},
        inspect::tapped,
        play::tap_for_mana,
    };
    use managym::state::{effect::Modification, mana::Mana};

    let mut s = five_color_unfunded_setup(&["Viridian Joiner"]);
    let joiner = s.force_permanent_on_battlefield(0, "Viridian Joiner");
    clear_summoning_sickness(&mut s, joiner);
    s.allow_priority_floats();
    s.game_mut().scenario_refresh_priority().unwrap();

    let mut unmodified = s.clone();
    tap_for_mana(&mut unmodified, joiner);
    assert_eq!(
        unmodified.game().state.players[0].mana_pool.mana(),
        &Mana::parse("G")
    );

    until_end_of_turn(
        &mut s,
        joiner,
        Modification::ModifyPt {
            power: -2,
            toughness: 0,
        },
    );
    assert_eq!(s.game().characteristics(joiner).pt(), (-1, 2));
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, joiner);
    assert!(tapped(&s, joiner));
    assert!(
        s.game().state.stack_objects.is_empty(),
        "mana ability resolves immediately"
    );
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// Viridian Joiner's mana reads its power as the ability resolves: a Giant
/// Growth makes it tap for four green (CR 605.3).
#[test]
fn viridian_joiner_adds_green_equal_to_its_pumped_power() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, until_end_of_turn},
        play::tap_for_mana,
    };
    use managym::state::{effect::Modification, mana::Mana};

    let mut s = five_color_unfunded_setup(&["Viridian Joiner"]);
    let joiner = s.force_permanent_on_battlefield(0, "Viridian Joiner");
    clear_summoning_sickness(&mut s, joiner);
    s.allow_priority_floats();
    until_end_of_turn(&mut s, joiner, Modification::pump(3, 3));
    assert_eq!(s.game().characteristics(joiner).pt(), (4, 5));
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, joiner);
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &Mana::parse("GGGG")
    );
}

/// Thirst for Knowledge draws three, then discards one artifact card or two
/// cards, which may both be artifacts (WotC ruling 2020-11-10).
#[test]
fn thirst_for_knowledge_discards_one_artifact_or_two_cards_including_two_artifacts() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{hand, zone_of},
        play::{cast, choose, resolve_top, settle, spend_colorless},
    };
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;
    // (top three, pay with an artifact, expected hand size)
    for (top, pay, kept) in [
        (["Glider Staff", "Gray Ogre", "Hill Giant"], true, 2),
        (["Glider Staff", "Gray Ogre", "Hill Giant"], false, 1),
        (["Gray Ogre", "Hill Giant", "Gray Ogre"], false, 1),
    ] {
        let mut s = five_color_setup(&[
            "Thirst for Knowledge",
            "Glider Staff",
            "Gray Ogre",
            "Hill Giant",
        ]);
        pin_top(&mut s, &top);
        cast(&mut s, "Thirst for Knowledge");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        if top[0] == "Glider Staff" {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }) != pay);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), kept, "{top:?} {pay}");
    }
    // Two artifact cards may be discarded as the two cards.
    let mut s = five_color_setup(&["Thirst for Knowledge", "Glider Staff"]);
    let drawn = pin_top(&mut s, &["Glider Staff", "Glider Staff", "Glider Staff"]);
    cast(&mut s, "Thirst for Knowledge");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 1);
    let gone = drawn
        .iter()
        .filter(|o| zone_of(&s, crate::support::inspect::now(&s, **o)) == Some(ZoneType::Graveyard))
        .count();
    assert_eq!(gone, 2);
}

/// Imprint: Chrome Mox exiles a nonartifact, nonland card from hand, and `{T}`
/// adds a color of the exiled card (CR 607.2a). A multicolor card offers each
/// of its colors.
#[test]
fn chrome_mox_adds_a_color_of_the_imprinted_card() {
    use crate::support::{
        game::{
            clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup,
            force_new_card_in_hand,
        },
        inspect::{tapped, zone_of},
        play::{select_card, settle, tap_for_mana},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Chrome Mox", "Gray Ogre", "Plains", "Serra Angel"]);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    force_new_card_in_hand(&mut s, 0, "Chrome Mox");
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Plains");
    force_new_card_in_hand(&mut s, 0, "Serra Angel");
    let mox = enters_battlefield_with_triggers(&mut s, 0, "Chrome Mox");
    for _ in 0..4 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    let ogre = crate::support::inspect::find_owned_card_off_battlefield(&s, 0, "Gray Ogre");
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, ogre)),
        Some(ZoneType::Exile)
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    tap_for_mana(&mut s, mox);
    assert!(tapped(&s, mox));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana(),
        &managym::state::mana::Mana::parse("R")
    );
}

/// Declining the imprint leaves Chrome Mox with nothing to add, and it never
/// adds `{C}` (rulings 2025-02-07).
#[test]
fn chrome_mox_without_an_imprint_adds_no_mana() {
    use crate::support::{
        game::{clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup},
        play::settle,
    };
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&["Chrome Mox", "Gray Ogre"]);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    let mox = enters_battlefield_with_triggers(&mut s, 0, "Chrome Mox");
    settle(&mut s);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::TapForMana { permanent, .. } | Action::ActivateAbility { permanent, .. } if *permanent == mox)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// Chrome Mox on the battlefield imprinting `imprint`, with one spell of each
/// color in hand; report which of `spells` the Mox alone can pay for.
fn chrome_mox_pays_for(imprint: &str, spells: &[&str]) -> Vec<bool> {
    use crate::support::{
        game::{
            clear_hand, enters_battlefield_with_triggers, five_color_unfunded_setup,
            force_new_card_in_hand,
        },
        inspect::find_owned_card_off_battlefield,
        play::{castable, select_card, settle},
    };

    let mut names = vec!["Chrome Mox", imprint];
    names.extend_from_slice(spells);
    let mut s = five_color_unfunded_setup(&names);
    s.allow_priority_floats();
    clear_hand(&mut s, 0);
    force_new_card_in_hand(&mut s, 0, "Chrome Mox");
    force_new_card_in_hand(&mut s, 0, imprint);
    for spell in spells {
        force_new_card_in_hand(&mut s, 0, spell);
    }
    enters_battlefield_with_triggers(&mut s, 0, "Chrome Mox");
    for _ in 0..4 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    let card = find_owned_card_off_battlefield(&s, 0, imprint);
    select_card(&mut s, card);
    settle(&mut s);
    spells
        .iter()
        .map(|spell| {
            let id = find_owned_card_off_battlefield(&s, 0, spell);
            castable(&mut s, id)
        })
        .collect()
}

/// A multicolored imprint lets the Mox pay for either of its colors, one color
/// per activation, and no other (ruling 2025-02-07).
#[test]
fn chrome_mox_multicolor_imprint_pays_for_each_of_its_colors() {
    let spells = ["Lightning Bolt", "Savannah Lions", "Giant Growth"];
    assert_eq!(
        chrome_mox_pays_for("Swiftblade Vindicator", &spells),
        [true, true, false]
    );
}

/// A colorless imprint gives the Mox no color to add, and it never adds {C}
/// to pay even a generic cost (ruling 2025-02-07).
#[test]
fn chrome_mox_colorless_imprint_never_adds_colorless_mana() {
    let spells = ["Lightning Bolt", "Sol Ring"];
    assert_eq!(
        chrome_mox_pays_for("Changeling Wayfinder", &spells),
        [false, false]
    );
}

/// Affinity for artifacts reduces only generic mana: {U} always remains.
#[test]
fn thoughtcast_costs_one_less_per_artifact_but_never_less_than_blue() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable_with_pool,
    };

    for (artifacts, pool, castable) in [
        (0, "3U", false),
        (0, "4U", true),
        (2, "1U", false),
        (2, "2U", true),
        (4, "U", true),
        (6, "U", true),
        (6, "", false),
    ] {
        let mut s = five_color_unfunded_setup(&["Thoughtcast", "Sol Ring"]);
        for _ in 0..artifacts {
            let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
            s.game_mut().state.permanents[ring].as_mut().unwrap().tapped = true;
        }
        let card = force_new_card_in_hand(&mut s, 0, "Thoughtcast");
        assert_eq!(
            castable_with_pool(&mut s, pool, card),
            castable,
            "{artifacts} artifacts, pool {pool:?}"
        );
    }
}

/// Platinum Angel (CR 104.3b/704.5a): a player at zero or less life
/// does not lose while she is controlled, and loses once she is gone;
/// her controller's opponents cannot win meanwhile.
#[test]
fn platinum_angel_prevents_the_life_loss_until_she_leaves() {
    use crate::support::{game::five_color_setup, inspect::card_of, play::settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Platinum Angel"]);
    let angel = s.force_permanent_on_battlefield(0, "Platinum Angel");
    s.game_mut().state.players[0].life = -3;
    settle(&mut s);
    assert!(!s.game().is_game_over());
    let card = card_of(&s, angel);
    s.game_mut().move_object(card, ZoneType::Graveyard);
    s.pass_priority();
    s.assert_winner(1);
}

/// Platinum Angel (CR 704.5b/704.5c): ten poison counters and a draw from
/// an empty library also fail to make her controller lose the game.
#[test]
fn platinum_angel_ignores_poison_and_empty_library_draws() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::state::permanent::CounterKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Platinum Angel"]);
    s.force_permanent_on_battlefield(0, "Platinum Angel");
    let library: Vec<_> = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, managym::state::game_object::PlayerId(0))
        .iter()
        .copied()
        .collect();
    for object in library {
        s.game_mut().move_object(object, ZoneType::Graveyard);
    }
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Poison, 10);
    s.game_mut()
        .draw_cards(managym::state::game_object::PlayerId(0), 1);
    settle(&mut s);
    assert!(!s.game().is_game_over());
}

/// Platinum Angel (CR 104.3e): "you lose the game" instructions and an
/// opponent's "you win the game" both do nothing while she is controlled;
/// the Angel's controller can still win.
#[test]
fn platinum_angel_blocks_instructed_loss_and_opposing_wins() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Platinum Angel"]);
    s.force_permanent_on_battlefield(0, "Platinum Angel");
    s.game_mut().lose_game(PlayerId(0));
    settle(&mut s);
    assert!(!s.game().is_game_over());
    s.game_mut().win_game(PlayerId(1));
    settle(&mut s);
    assert!(!s.game().is_game_over());
    s.game_mut().win_game(PlayerId(0));
    s.assert_winner(0);
}

/// Myr Retriever returns *another* artifact card, so it never offers itself
/// when it dies alone (CR 400.7: its graveyard card is a new object).
#[test]
fn myr_retriever_returns_another_artifact_card() {
    use crate::support::game::five_color_setup;
    use crate::support::{
        game::{move_card, plant_in_graveyard},
        inspect::{card_of, now, offered_targets, zone_of},
        play::settle,
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Myr Retriever", "Sol Ring", "Gray Ogre"]);
    let retriever = s.force_permanent_on_battlefield(0, "Myr Retriever");
    let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let retriever = card_of(&s, retriever);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, retriever, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    let offered = offered_targets(&s);
    assert_eq!(offered, vec![Target::GraveyardCard(now(&s, ring))]);
    assert!(s.choose_target(offered[0]));
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, retriever), Some(ZoneType::Graveyard));
}

/// Myr Retriever dying at the same time as another artifact you own can
/// target that artifact card, which is already in the graveyard when the
/// trigger is put on the stack (CR 603.3, CR 700.4).
#[test]
fn myr_retriever_dying_with_another_artifact_can_target_it() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, now, offered_targets, zone_of},
        play::{cast, pass_until, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Day of Judgment", "Myr Retriever", "Wurmcoil Engine"]);
    let retriever = s.force_permanent_on_battlefield(0, "Myr Retriever");
    let wurmcoil = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    let (retriever, wurmcoil) = (card_of(&s, retriever), card_of(&s, wurmcoil));
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::GraveyardCard(now(&s, wurmcoil))));
    assert!(!offered.contains(&Target::GraveyardCard(now(&s, retriever))));
    assert!(s.choose_target(Target::GraveyardCard(now(&s, wurmcoil))));
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(zone_of(&s, wurmcoil), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, retriever), Some(ZoneType::Graveyard));
}

/// Talisman of Dominance: {C} costs nothing, {U} or {B} deals 1 damage to you.
#[test]
fn talisman_of_dominance_pings_only_for_colored_mana() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Talisman of Dominance"]);
    s.allow_priority_floats();
    let talisman = s.force_permanent_on_battlefield(0, "Talisman of Dominance");
    activate(&mut s, talisman, 0);
    choose_mode(&mut s, 1);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("B"));
    assert_eq!(s.life(0), 19);
}

#[test]
fn talisman_of_progress_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana("Talisman of Progress", ["W", "U"]);
}

mod spellbombs {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{hand, zone_of},
        play::{activate, resolve_top, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    /// Aether Spellbomb: the bounce mode needs a target and {U}; the draw
    /// mode needs only {1}. Both sacrifice the artifact as a cost.
    #[test]
    fn aether_spellbomb_bounces_or_draws() {
        let mut s = five_color_unfunded_setup(&["Aether Spellbomb", "Gray Ogre"]);
        let bomb = s.force_permanent_on_battlefield(0, "Aether Spellbomb");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = crate::support::inspect::card_of(&s, ogre);
        s.set_player_mana_pool(0, "U");
        activate(&mut s, bomb, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s
            .battlefield_permanents_named(0, "Aether Spellbomb")
            .is_empty());
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));

        let mut s = five_color_unfunded_setup(&["Aether Spellbomb"]);
        let bomb = s.force_permanent_on_battlefield(0, "Aether Spellbomb");
        let cards = hand(&s, 0).len();
        s.set_player_mana_pool(0, "1");
        activate(&mut s, bomb, 1);
        resolve_top(&mut s);
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }

    /// Pyrite Spellbomb: 2 damage to any target for {R}, or draw for {1}.
    #[test]
    fn pyrite_spellbomb_burns_or_draws() {
        let mut s = five_color_unfunded_setup(&["Pyrite Spellbomb"]);
        let bomb = s.force_permanent_on_battlefield(0, "Pyrite Spellbomb");
        s.set_player_mana_pool(0, "R");
        activate(&mut s, bomb, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        resolve_top(&mut s);
        settle(&mut s);
        s.assert_life(1, 18);

        let mut s = five_color_unfunded_setup(&["Pyrite Spellbomb"]);
        let bomb = s.force_permanent_on_battlefield(0, "Pyrite Spellbomb");
        let cards = hand(&s, 0).len();
        s.set_player_mana_pool(0, "1");
        activate(&mut s, bomb, 1);
        resolve_top(&mut s);
        assert_eq!(hand(&s, 0).len(), cards + 1);
    }
}

/// Lightning Greaves: equip {0} grants haste and shroud (CR 702.18), and
/// shroud stops even its controller from targeting the equipped creature.
#[test]
fn lightning_greaves_equips_for_free_and_grants_haste_and_shroud() {
    use crate::support::{game::five_color_setup, play::settle};
    use crate::support::{inspect::keywords, play::activate};
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Lightning Greaves", "Llanowar Elves"]);
    let greaves = s.force_permanent_on_battlefield(0, "Lightning Greaves");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    activate(&mut s, greaves, 0);
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    let kw = keywords(&s, elves);
    assert!(kw.has(Keyword::Haste) && kw.has(Keyword::Shroud));
}

/// Greaves' shroud keeps even its controller from re-targeting its sole
/// creature with other Equipment (Lightning Greaves ruling 2020-08-07).
#[test]
fn lightning_greaves_on_the_only_creature_blocks_other_equip_targets() {
    use crate::support::{
        game::five_color_setup,
        inspect::can_activate,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Lightning Greaves", "Skullclamp", "Llanowar Elves"]);
    let greaves = s.force_permanent_on_battlefield(0, "Lightning Greaves");
    let clamp = s.force_permanent_on_battlefield(0, "Skullclamp");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    activate(&mut s, greaves, 0);
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    s.set_player_mana_pool(0, "1");
    assert!(
        !can_activate(&s, clamp),
        "shroud leaves no legal equip target"
    );
}

/// Haste from Greaves ends when Greaves moves, so one Greaves can't let two
/// new creatures attack (Lightning Greaves ruling 2020-08-07).
#[test]
fn lightning_greaves_moving_away_removes_haste_from_the_first_creature() {
    use crate::support::play::{activate, settle};
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = crate::support::game::five_color_setup(&[
        "Lightning Greaves",
        "Llanowar Elves",
        "Gray Ogre",
    ]);
    let greaves = s.force_permanent_on_battlefield(0, "Lightning Greaves");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, greaves, 0);
    assert!(s.choose_target(Target::Permanent(elves)));
    settle(&mut s);
    activate(&mut s, greaves, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!s.game().characteristics(elves).keywords.has(Keyword::Haste));
    assert!(s.game().characteristics(ogre).keywords.has(Keyword::Haste));
}

#[test]
fn talisman_of_indulgence_pings_only_for_colored_mana() {
    crate::support::cards::talisman_pings_only_for_colored_mana(
        "Talisman of Indulgence",
        ["B", "R"],
    );
}

mod trash_for_treasure {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{card_of, now, zone_of},
        play::{cast_card, castable, pay_rest, resolve_top, select_card},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// The sacrificed artifact is not yet in the graveyard when targets are
    /// chosen (CR 601.2c), so with no other artifact card there is no cast.
    #[test]
    fn sacrificed_artifact_is_not_a_legal_target() {
        let mut s = five_color_setup(&["Trash for Treasure", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let _ = ring;
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Trash for Treasure");
        assert!(!castable(&mut s, spell));
    }

    #[test]
    fn sacrifices_an_artifact_and_returns_an_artifact_card() {
        let mut s = five_color_setup(&["Trash for Treasure", "Sol Ring", "Mox Pearl"]);
        let mox = s.force_permanent_on_battlefield(0, "Mox Pearl");
        let mox_card = card_of(&s, mox);
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Trash for Treasure");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(ring)));
        select_card(&mut s, mox_card);
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, mox_card), Some(ZoneType::Graveyard));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    }

    /// The Fire Crystal makes the spell cost {1} less, and it is sacrificed
    /// only after the total cost is determined (CR 601.2f–h), so the
    /// sacrificed artifact's own reduction still applies.
    #[test]
    fn sacrificed_cost_reducer_still_reduces_the_total_cost() {
        let mut s = five_color_setup(&["Trash for Treasure", "Sol Ring", "The Fire Crystal"]);
        let crystal = s.force_permanent_on_battlefield(0, "The Fire Crystal");
        let crystal_card = card_of(&s, crystal);
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Trash for Treasure");
        s.set_player_mana_pool(0, "1R");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(ring)));
        select_card(&mut s, crystal_card);
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, crystal_card), Some(ZoneType::Graveyard));
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, now(&s, ring)), Some(ZoneType::Battlefield));
    }

    /// One artifact cannot pay both mana and the additional cost: Lotus Petal
    /// as the only artifact leaves {1}{R} short, but {2}{R} in the pool casts
    /// it by sacrificing the Petal.
    #[test]
    fn one_artifact_cannot_pay_mana_and_the_sacrifice() {
        let mut s = five_color_setup(&["Trash for Treasure", "Sol Ring", "Lotus Petal"]);
        let petal = s.force_permanent_on_battlefield(0, "Lotus Petal");
        let petal_card = card_of(&s, petal);
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        let spell = crate::support::game::force_new_card_in_hand(&mut s, 0, "Trash for Treasure");
        s.set_player_mana_pool(0, "1R");
        assert!(!castable(&mut s, spell));
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, spell));
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::GraveyardCard(ring)));
        select_card(&mut s, petal_card);
        pay_rest(&mut s);
        assert_eq!(zone_of(&s, petal_card), Some(ZoneType::Graveyard));
    }
}

#[test]
fn red_green_and_green_white_talismans_ping_only_for_colored_mana() {
    use crate::support::cards::talisman_pings_only_for_colored_mana;
    talisman_pings_only_for_colored_mana("Talisman of Impulse", ["R", "G"]);
    talisman_pings_only_for_colored_mana("Talisman of Unity", ["G", "W"]);
}

/// Bonesplitter: equip {1} gives +2/+0.
#[test]
fn bonesplitter_equips_for_one_and_gives_plus_two_power() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Bonesplitter", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let bone = s.force_permanent_on_battlefield(0, "Bonesplitter");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, bone, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
}

/// Shrapnel Blast sacrifices an artifact as a cost and deals five damage.
#[test]
fn shrapnel_blast_sacrifices_an_artifact_and_deals_five() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Shrapnel Blast", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    cast(&mut s, "Shrapnel Blast");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 15);
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
}

/// Sylvan Scrying finds any land, nonbasic included, and reveals it.
#[test]
fn sylvan_scrying_fetches_a_nonbasic_land_and_reveals_it() {
    use crate::support::{
        game::five_color_setup,
        inspect::{offered_cards, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Sylvan Scrying", "Stomping Ground", "Gray Ogre"]);
    cast(&mut s, "Sylvan Scrying");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    let ground = *offered
        .iter()
        .find(|id| s.game().state[**id].name == "Stomping Ground")
        .expect("a nonbasic land is offered");
    assert!(offered
        .iter()
        .all(|id| s.game().state[*id].name != "Gray Ogre"));
    select_card(&mut s, ground);
    settle(&mut s);
    assert_eq!(zone_of(&s, ground), Some(ZoneType::Hand));
}

/// Shrapnel Blast's artifact is sacrificed as a cost: it is gone before the
/// opponent can respond, and the spell is not castable without one.
#[test]
fn shrapnel_blast_sacrifices_its_artifact_before_anyone_can_respond() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, castable_with_pool, select_cost_cards},
    };
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["Shrapnel Blast", "Sol Ring", "Sol Ring"]);
    let blast = force_new_card_in_hand(&mut s, 0, "Shrapnel Blast");
    assert!(!castable_with_pool(&mut s, "1R", blast));
    s.force_permanent_on_battlefield(0, "Sol Ring");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    cast(&mut s, "Shrapnel Blast");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_cost_cards(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
}

/// Molten Rain destroys a land; a nonbasic one also costs its controller 2.
#[test]
fn molten_rain_damages_only_for_nonbasic_lands() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, pay_rest, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Molten Rain", "Stomping Ground"]);
    let basic = s.force_permanent_on_battlefield(1, "Forest");
    let nonbasic = s.force_permanent_on_battlefield(1, "Stomping Ground");
    let life = s.life(1);
    cast(&mut s, "Molten Rain");
    assert!(s.choose_target(Target::Permanent(basic)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[basic].is_none());
    assert_eq!(s.life(1), life);
    s.set_player_mana_pool(0, "1RR");
    cast(&mut s, "Molten Rain");
    assert!(s.choose_target(Target::Permanent(nonbasic)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[nonbasic].is_none());
    assert_eq!(s.life(1), life - 2);
}

/// Ruling 2021-03-19: a legal but undestroyed nonbasic land still costs its
/// controller 2; an illegal target deals no damage.
#[test]
fn molten_rain_damages_for_an_indestructible_land_and_not_for_an_illegal_target() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::card_of,
        play::{cast, pay_rest, settle},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
        zone::ZoneType,
    };
    let mut s = five_color_setup(&["Molten Rain", "Stomping Ground"]);
    let tough = s.force_permanent_on_battlefield(1, "Stomping Ground");
    until_end_of_turn(
        &mut s,
        tough,
        Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
    );
    let life = s.life(1);
    cast(&mut s, "Molten Rain");
    assert!(s.choose_target(Target::Permanent(tough)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[tough].is_some());
    assert_eq!(s.life(1), life - 2);

    let gone = s.force_permanent_on_battlefield(1, "Stomping Ground");
    s.set_player_mana_pool(0, "1RR");
    cast(&mut s, "Molten Rain");
    assert!(s.choose_target(Target::Permanent(gone)));
    let card = card_of(&s, gone);
    move_card(&mut s, card, ZoneType::Hand);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), life - 2);
}
