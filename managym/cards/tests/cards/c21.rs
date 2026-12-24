//! Tests for cards filed in `src/c21.rs`, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::zone_of,
    play::{cast_owned, settle, spend_colorless},
};
use managym::state::zone::ZoneType;

/// Adrix and Nev doubles tokens its controller creates, and only theirs.
#[test]
fn adrix_and_nev_doubles_your_tokens() {
    let mut s = five_color_setup(&["Adrix and Nev, Twincasters", "Deduce"]);
    s.force_permanent_on_battlefield(0, "Adrix and Nev, Twincasters");
    cast_owned(&mut s, "Deduce");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 2);
}

/// Additional tokens copy everything the creating effect specified, counters included.
#[test]
fn adrix_and_nev_extra_tokens_carry_the_original_counters() {
    use crate::support::{game::five_color_unfunded_setup, inspect::counters};
    let mut s = five_color_unfunded_setup(&["Adrix and Nev, Twincasters", "Snarl Song"]);
    s.force_permanent_on_battlefield(0, "Adrix and Nev, Twincasters");
    s.set_player_mana_pool(0, "CCCCCG");
    cast_owned(&mut s, "Snarl Song");
    settle(&mut s);
    let fractals = s.battlefield_permanents_named(0, "Fractal Token");
    assert_eq!(fractals.len(), 4);
    for fractal in fractals {
        assert_eq!(counters(&s, fractal), 1);
    }
}

/// Alibou grants haste to other artifact creatures only; two artifact
/// attackers fire one trigger whose X counts every tapped artifact, including
/// a tapped non-attacker, for both the damage and the scry.
#[test]
fn alibou_counts_tapped_artifacts_for_damage_and_scry() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{attack_with_group, choose, target_opponent},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[
        "Alibou, Ancient Witness",
        "Darksteel Colossus",
        "Banner of Kinship",
    ]);
    let alibou = s.force_permanent_on_battlefield(0, "Alibou, Ancient Witness");
    clear_summoning_sickness(&mut s, alibou);
    // Hasty only through Alibou: never cleared of summoning sickness.
    let colossus = s.force_permanent_on_battlefield(0, "Darksteel Colossus");
    let banner = s.force_permanent_on_battlefield(0, "Banner of Kinship");
    s.game_mut().state.permanents[banner]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[alibou, colossus]);
    let (mut targets, mut scries) = (0, 0);
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::ChooseTarget => {
                targets += 1;
                target_opponent(&mut s);
            }
            ActionSpaceKind::Scry => {
                scries += 1;
                choose(&mut s, |a| {
                    matches!(
                        a,
                        Action::ScryCard {
                            to_bottom: false,
                            ..
                        }
                    )
                });
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ if s.game().state.stack_objects.is_empty() => break,
            _ => s.pass_priority(),
        }
    }
    assert_eq!(targets, 1, "one trigger for the whole attack");
    assert_eq!(scries, 3, "Alibou, Colossus and the tapped Banner");
    s.assert_life(1, 17);
}

#[test]
fn alibou_checks_target_legality_and_counts_tapped_artifacts_on_resolution() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card},
        play::attack_with,
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    for remove_target in [false, true] {
        let mut s = five_color_setup(&["Alibou, Ancient Witness", "Gray Ogre"]);
        let alibou = s.force_permanent_on_battlefield(0, "Alibou, Ancient Witness");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, alibou);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, alibou);
        assert!(s.choose_target(Target::Permanent(ogre)));

        let removed = if remove_target { ogre } else { alibou };
        let object = s.game().permanent_object(removed).unwrap();
        move_card(&mut s, object, ZoneType::Graveyard);

        assert_eq!(s.game().state.stack_objects.len(), 1);
        // A scry choice here would show that the trigger used a stale count
        // or resolved with an illegal target.
        s.pass_priority();
        s.pass_priority();
        assert!(s.game().state.stack_objects.is_empty());
        assert_ne!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::Scry
        );
        if !remove_target {
            assert_eq!(s.game().state.permanents[ogre].as_ref().unwrap().damage, 0);
        }
    }
}

#[test]
fn alibou_losing_haste_cannot_undo_a_declared_attack() {
    use crate::support::{
        game::move_card,
        inspect::keywords,
        play::{attack_with, offers_attack},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, zone::ZoneType},
    };

    for already_attacking in [false, true] {
        let mut s = five_color_setup(&["Alibou, Ancient Witness", "Darksteel Colossus"]);
        let alibou = s.force_permanent_on_battlefield(0, "Alibou, Ancient Witness");
        let colossus = s.force_permanent_on_battlefield(0, "Darksteel Colossus");
        let object = s.game().permanent_object(alibou).unwrap();
        assert!(keywords(&s, colossus).has(Keyword::Haste));
        assert!(!keywords(&s, alibou).has(Keyword::Haste));
        if already_attacking {
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, colossus);
        }
        move_card(&mut s, object, ZoneType::Graveyard);
        assert!(!keywords(&s, colossus).has(Keyword::Haste));

        if already_attacking {
            assert!(
                s.game().state.permanents[colossus]
                    .as_ref()
                    .unwrap()
                    .attacking
            );
        } else {
            assert!(!offers_attack(&mut s, colossus));
        }
    }
}

/// Pest Infestation with X = 2 destroys up to two artifacts or enchantments
/// and creates four Pests, each gaining 1 life when it dies.
#[test]
fn pest_infestation_creates_twice_x_pests_that_gain_life_when_they_die() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent_named,
        play::{bolt, cast, choose_mode},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Pest Infestation", "Sol Ring", "Lightning Bolt"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "4G");
    cast(&mut s, "Pest Infestation");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ring)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Pest Token").len(), 4);
    let pest = permanent_named(&s, "Pest Token");
    bolt(&mut s, pest);
    settle(&mut s);
    s.assert_life(0, 21);
    assert_eq!(s.battlefield_permanents_named(0, "Pest Token").len(), 3);
}

/// If every chosen artifact or enchantment is an illegal target, Pest
/// Infestation does not resolve and makes no Pests.
#[test]
fn pest_infestation_with_every_target_illegal_makes_no_pests() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_card},
        inspect::card_of,
        play::{cast, choose_mode},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Pest Infestation", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "4G");
    cast(&mut s, "Pest Infestation");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ring)));
    let card = card_of(&s, ring);
    move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Pest Token").is_empty());
}

/// Laelia's attack exiles the top card, which can be played that turn, and the
/// exile itself grows Laelia.
#[test]
fn laelia_attack_exiles_the_top_card_and_grows() {
    use crate::support::{
        game::clear_summoning_sickness,
        inspect::{counters_of, library_top, zone_of},
        play::{attack_with, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Laelia, the Blade Reforged"]);
    let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
    clear_summoning_sickness(&mut s, laelia);
    let top = library_top(&s, 0);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, laelia);
    settle(&mut s);
    assert_ne!(
        zone_of(&s, crate::support::inspect::now(&s, top)),
        Some(ZoneType::Library)
    );
    assert_eq!(counters_of(&s, laelia, CounterKind::PlusOnePlusOne), 1);
}

/// Cascade exiles one card at a time, so Laelia grows once per exiled card
/// even though the exile is a single instruction (ruling 2024-06-07).
#[test]
fn laelia_grows_once_per_card_a_cascade_exiles_one_at_a_time() {
    use crate::support::{
        game::{move_to_hand, pin_top},
        inspect::counters_of,
        play::{cast_card, choose},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::permanent::CounterKind,
    };
    let mut s = five_color_setup(&[
        "Laelia, the Blade Reforged",
        "Volcanic Torrent",
        "Hill Giant",
    ]);
    let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
    let torrent = move_to_hand(&mut s, "Volcanic Torrent");
    let pinned = pin_top(&mut s, &["Forest", "Volcanic Torrent", "Hill Giant"]);
    cast_card(&mut s, torrent);
    spend_colorless(&mut s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let hit = crate::support::inspect::now(&s, pinned[2]);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == hit),
    );
    settle(&mut s);
    assert_eq!(
        counters_of(&s, laelia, CounterKind::PlusOnePlusOne),
        3,
        "three cards were exiled one at a time"
    );
}

/// Exiling a whole graveyard at once is one occurrence: one counter however
/// many cards. The exiler's controller does not matter, only whose library or
/// graveyard the cards came from (ruling 2024-06-07).
#[test]
fn laelia_grows_once_when_a_graveyard_is_exiled_at_once_whoever_exiles_it() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::counters_of,
        play::{cast, pass_until},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };
    let mut s = five_color_setup(&[
        "Laelia, the Blade Reforged",
        "Angel of Finality",
        "Gray Ogre",
    ]);
    let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
    let other = s.force_permanent_on_battlefield(1, "Laelia, the Blade Reforged");
    for _ in 0..3 {
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
    }
    cast(&mut s, "Angel of Finality");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    let mut opponents = s.clone();
    assert!(opponents.choose_target(Target::Player(PlayerId(1))));
    settle(&mut opponents);
    assert_eq!(
        counters_of(&opponents, other, CounterKind::PlusOnePlusOne),
        1
    );
    assert_eq!(
        counters_of(&opponents, laelia, CounterKind::PlusOnePlusOne),
        0,
        "you exiled only your opponent's cards"
    );
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    settle(&mut s);
    assert_eq!(counters_of(&s, other, CounterKind::PlusOnePlusOne), 0);
    assert_eq!(
        counters_of(&s, laelia, CounterKind::PlusOnePlusOne),
        1,
        "three cards left your graveyard in one batch"
    );
}

/// Delve exiles every card it pays with at once, so Laelia grows once
/// (CR 702.66a, 603.2c, ruling 2024-06-07). Forge's CostAdjustment.adjust
/// likewise reports the delved cards through one CardZoneTable.
#[test]
fn laelia_grows_once_for_a_delve_that_exiles_seven_cards() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{counters_of, now, offered_cards_with_aliases},
        play::{cast_card, select_card},
    };
    use managym::state::{game_object::PlayerId, permanent::CounterKind, player::ManaPayment};
    let mut s = five_color_unfunded_setup(&[
        "Laelia, the Blade Reforged",
        "Treasure Cruise",
        "Hill Giant",
        "Forest",
    ]);
    let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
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
    for (index, &card) in graveyard.iter().enumerate() {
        let offered = offered_cards_with_aliases(&s);
        assert_eq!(offered.len(), graveyard.len() - index);
        assert!(graveyard[index..].iter().all(|id| offered.contains(id)));
        s.assert_zone_size(0, ZoneType::Graveyard, 7);
        assert_eq!(counters_of(&s, laelia, CounterKind::PlusOnePlusOne), 0);
        if index == 1 {
            let context = s.game().decision_context(PlayerId(0)).unwrap();
            assert_eq!(
                context.paid[0].phrase,
                "Hill Giant, chosen for exile to delve"
            );
        }
        select_card(&mut s, card);
    }
    s.assert_zone_size(0, ZoneType::Exile, 7);
    settle(&mut s);
    assert_eq!(counters_of(&s, laelia, CounterKind::PlusOnePlusOne), 1);
}

/// The card Laelia exiles is played under normal timing: not during combat,
/// a land only with a land play left in a main phase; it is exiled face up
/// (ruling 2024-06-07).
#[test]
fn laelia_exiled_land_needs_a_land_play_and_is_face_up() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_top},
        inspect::{can_play_land, now},
        play::{attack_with, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::PhaseKind};
    for lands_played in [1, 0] {
        let mut s = five_color_setup(&["Laelia, the Blade Reforged", "Forest"]);
        let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
        clear_summoning_sickness(&mut s, laelia);
        let land = pin_top(&mut s, &["Forest"])[0];
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, laelia);
        settle(&mut s);
        let land = now(&s, land);
        assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
        assert!(!s.game().state[land].is_face_down());
        assert!(!can_play_land(&s, land), "not during combat");
        s.advance_to_phase(PhaseKind::PostcombatMain);
        s.game_mut().state.turn.lands_played = lands_played;
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_play_land(&s, land), lands_played == 0);
    }
}

/// A card played from Laelia's exile becomes a new object: sent back to exile
/// it carries no permission to play it again (ruling 2024-06-07).
#[test]
fn laelia_permission_ends_when_the_played_card_returns_to_exile() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card, pin_top},
        inspect::{can_cast, now},
        play::{attack_with, cast_card, pass_until},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::PhaseKind};
    let mut s = five_color_setup(&["Laelia, the Blade Reforged", "Hill Giant"]);
    let laelia = s.force_permanent_on_battlefield(0, "Laelia, the Blade Reforged");
    clear_summoning_sickness(&mut s, laelia);
    let giant = pin_top(&mut s, &["Hill Giant"])[0];
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, laelia);
    settle(&mut s);
    s.advance_to_phase(PhaseKind::PostcombatMain);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    s.game_mut().scenario_refresh_priority().unwrap();
    let giant = now(&s, giant);
    assert!(can_cast(&s, giant));
    cast_card(&mut s, giant);
    spend_colorless(&mut s);
    settle(&mut s);
    let giant = now(&s, giant);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
    let giant = move_card(&mut s, giant, ZoneType::Exile);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, giant));
}

/// Triplicate Titan dying leaves three distinct 3/3 Golems: flying, vigilance, trample.
#[test]
fn triplicate_titan_leaves_three_distinct_golems() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, resolve_top, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};
    let mut s = five_color_setup(&["Triplicate Titan", "Disenchant"]);
    let titan = s.force_permanent_on_battlefield(0, "Triplicate Titan");
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(titan)));
    settle(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let golems = s.battlefield_permanents_named(0, "Golem Token");
    assert_eq!(golems.len(), 3);
    for kw in [Keyword::Flying, Keyword::Vigilance, Keyword::Trample] {
        assert_eq!(
            golems.iter().filter(|g| keywords(&s, **g).has(kw)).count(),
            1
        );
    }
}
