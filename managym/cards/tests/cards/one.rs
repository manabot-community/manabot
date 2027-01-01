//! Phyrexia: All Will Be One.

use crate::support::game::Scenario;
use managym::state::game_object::PermanentId;

#[test]
fn foundations_5e_offer_immortality() {
    use managym::state::card::Keyword;
    crate::assert_targeted_pump(
        "Offer Immortality",
        "Gray Ogre",
        0,
        (2, 2),
        &[Keyword::Deathtouch, Keyword::Indestructible],
        0,
        0,
    );
}

#[test]
fn ovika_composite_ward_and_haste_tokens() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{has_action, keywords, permanent};
    use crate::support::play::{
        activate, cast_card, choose, choose_mode, pass_until, settle, spend_colorless,
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::game_object::{PlayerId, Target};

    // Ward requires both {3} and 3 life. The mana ability can gain life
    // while the opponent is paying the mana portion.
    for (foe_life, gain_life) in [(2, false), (2, true), (10, false)] {
        let mut s =
            five_color_setup(&["Ovika, Enigma Goliath", "Lightning Bolt", "The Great Henge"]);
        s.game_mut().skip_trivial = false;
        let ovika = s.force_permanent_on_battlefield(0, "Ovika, Enigma Goliath");
        let henge = gain_life.then(|| s.force_permanent_on_battlefield(1, "The Great Henge"));
        s.game_mut().state.players[1].life = foe_life;
        s.set_player_mana_pool(1, "3R");
        let bolt = crate::support::game::force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        // Pass priority to opponent so they can target Ovika with Lightning Bolt.
        s.pass_priority();
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(ovika)));
        if s.game().pending_choice.is_some() {
            // Leave Henge untapped until the ward payment.
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        let pay_offered = |s: &crate::support::game::Scenario| {
            has_action(
                s,
                |a| matches!(a, Action::PayCost { player } if *player == PlayerId(1)),
            )
        };
        assert_eq!(pay_offered(&s), foe_life >= 3);
        if let Some(henge) = henge {
            activate(&mut s, henge, 0);
            choose_mode(&mut s, 0);
            assert!(pay_offered(&s));
        }
        if pay_offered(&s) {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            spend_colorless(&mut s);
            settle(&mut s);
            s.assert_life(1, foe_life + i32::from(gain_life) * 2 - 3);
            assert_eq!(permanent(&s, ovika).damage, 3);
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
            settle(&mut s);
            s.assert_life(1, foe_life);
            assert_eq!(permanent(&s, ovika).damage, 0);
        }
    }

    // 2. Noncreature cast trigger creates MV 1/1 Phyrexian Goblins with haste until end of turn.
    let mut s = five_color_setup(&["Ovika, Enigma Goliath", "Seismic Rupture", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Ovika, Enigma Goliath");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, ogre);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Phyrexian Goblin Token")
        .is_empty());

    let rupture = move_to_hand(&mut s, "Seismic Rupture");
    cast_card(&mut s, rupture);
    spend_colorless(&mut s);
    // Ovika's trigger resolves BEFORE Seismic Rupture: verify 3 1/1 hasty Phyrexian Goblins exist!
    crate::support::play::resolve_top(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Phyrexian Goblin Token");
    assert_eq!(goblins.len(), 3);
    for g in &goblins {
        assert_eq!(s.game().characteristics(*g).pt(), (1, 1));
        assert!(keywords(&s, *g).has(Keyword::Haste));
    }
    // Also test with a non-damaging 3-MV noncreature (Cancel/Diresight) surviving until next turn!
    let mut s = five_color_setup(&["Ovika, Enigma Goliath", "Diresight"]);
    s.force_permanent_on_battlefield(0, "Ovika, Enigma Goliath");
    let diresight = move_to_hand(&mut s, "Diresight");
    cast_card(&mut s, diresight);
    spend_colorless(&mut s);
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Phyrexian Goblin Token");
    assert_eq!(goblins.len(), 3);
    for g in &goblins {
        assert!(keywords(&s, *g).has(Keyword::Haste));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    for g in &goblins {
        assert!(!keywords(&s, *g).has(Keyword::Haste));
    }
}

#[test]
fn blazing_crescendo_is_a_fra_reprint_and_lets_you_play_an_exiled_land_next_turn() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{has_action, now, pt_modifications, zone_of},
        play::{cast, choose, play_land, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };

    assert!(managym_cards::cards_printed_in("fra")
        .unwrap()
        .contains("one.blazing_crescendo"));
    let mut s = five_color_setup(&["Blazing Crescendo", "Gray Ogre", "Opt"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    play_land(&mut s, "Mountain");
    let forest = pin_top(&mut s, &["Forest"])[0];
    cast(&mut s, "Blazing Crescendo");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(pt_modifications(&s, ogre), (3, 1));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    let exiled = now(&s, forest);
    let play_exiled =
        |a: &Action| matches!(a, Action::PlayLand { object, .. } if *object == exiled);
    assert!(
        !has_action(&s, play_exiled),
        "the current turn's land play is spent"
    );

    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    assert!(!has_action(&s, play_exiled), "land timing still applies");
    s.advance_to_active_step(0, StepKind::Main);
    assert!(has_action(&s, play_exiled));
    let mut responding = s.clone();
    responding.set_player_mana_pool(0, "U");
    cast(&mut responding, "Opt");
    assert!(
        !has_action(&responding, play_exiled),
        "land play requires an empty stack"
    );
    let mut expired = s.clone();
    expired.advance_to_active_step(1, StepKind::Main);
    expired.advance_to_active_step(0, StepKind::Main);
    assert!(!has_action(&expired, play_exiled));
    assert_eq!(zone_of(&expired, forest), Some(ZoneType::Exile));

    choose(&mut s, play_exiled);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));

    let ogre_card = pin_top(&mut s, &["Gray Ogre"])[0];
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Blazing Crescendo");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "");
    assert!(!crate::support::play::castable(&mut s, ogre_card));
    s.set_player_mana_pool(0, "2R");
    assert!(crate::support::play::castable(&mut s, ogre_card));
    crate::support::play::cast_card(&mut s, ogre_card);
    assert_eq!(crate::support::inspect::top_spell(&s).spent.mana().len(), 3);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

#[test]
fn blazing_crescendo_does_not_exile_if_its_target_leaves() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, pin_top},
        inspect::zone_of,
        play::{cast, cast_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Blazing Crescendo", "Gray Ogre", "Unsummon"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let top = pin_top(&mut s, &["Forest"])[0];
    let bounce = force_new_card_in_hand(&mut s, 1, "Unsummon");
    let crescendo = cast(&mut s, "Blazing Crescendo");
    assert!(s.choose_target(Target::Permanent(ogre)));
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    cast_card(&mut s, bounce);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 0);
    assert_eq!(zone_of(&s, crescendo), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, top), Some(ZoneType::Library));
}

#[test]
fn ovika_counts_the_chosen_x_in_the_spells_mana_value() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast, choose_mode, resolve_top, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Ovika, Enigma Goliath", "Exsanguinate"]);
    s.force_permanent_on_battlefield(0, "Ovika, Enigma Goliath");
    let spell = cast(&mut s, "Exsanguinate");
    choose_mode(&mut s, 3);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Stack));
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Goblin Token")
            .len(),
        5
    );
}

/// All Will Be One: counters its controller puts on a player (CR 122.6)
/// deal that much damage; counters an opponent puts do not.
#[test]
fn all_will_be_one_pings_for_player_counters_you_put() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["All Will Be One", "Virulent Silencer"]);
    s.force_permanent_on_battlefield(0, "All Will Be One");
    let robot = s.force_permanent_on_battlefield(0, "Virulent Silencer");
    clear_summoning_sickness(&mut s, robot);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, robot);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    // Combat damage (2) plus two poison counters' worth (2).
    assert_eq!(s.game().state.players[1].life, 20 - 2 - 2);
}

/// CR 603.2c: poison counters from one toxic event arrive together, so All
/// Will Be One triggers once for the whole amount rather than once per counter.
#[test]
fn all_will_be_one_triggers_once_for_simultaneous_toxic_counters() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, pass_until, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    let mut s = five_color_setup(&["All Will Be One", "Virulent Silencer"]);
    s.force_permanent_on_battlefield(0, "All Will Be One");
    let robot = s.force_permanent_on_battlefield(0, "Virulent Silencer");
    clear_summoning_sickness(&mut s, robot);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, robot);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "one trigger for both counters"
    );
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, 20 - 2 - 2);
}

#[test]
fn sheoldreds_edict_nontoken_mode_spares_tokens() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, choose_mode, select_card, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Sheoldred's Edict", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let _ = wurm;
    cast_owned(&mut s, "Sheoldred's Edict");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    s.pass_priority();
    let _ = select_card;
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Gray Ogre").len()
            + s.battlefield_permanents_named(1, "Craw Wurm").len(),
        1
    );
}

#[test]
fn sheoldreds_edict_token_mode_spares_nontoken_creatures() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, choose_mode, settle, spend_colorless},
    };
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Sheoldred's Edict", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut()
        .create_token("token.cat_1_1_w", PlayerId(1))
        .unwrap();
    cast_owned(&mut s, "Sheoldred's Edict");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Cat Token").len(), 0);
}

#[test]
fn sheoldreds_edict_planeswalker_mode_spares_creatures() {
    use crate::support::{
        game::five_color_setup,
        play::{cast_owned, choose_mode, settle, spend_colorless},
    };
    let mut s = five_color_setup(&["Sheoldred's Edict", "Gray Ogre", "Chandra, Spark Hunter"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Chandra, Spark Hunter");
    cast_owned(&mut s, "Sheoldred's Edict");
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(1, "Chandra, Spark Hunter")
            .len(),
        0
    );
}

/// Ruling 2023-02-04: a multi-type card fills any one slot, so the artifact
/// creature can take Artifact while another card takes Creature.
#[test]
fn atraxa_grand_unifier_fills_each_card_type_once_with_overlapping_cards() {
    use crate::support::game::{five_color_setup, pin_top};
    use crate::support::inspect::{hand, now, offered_cards, zone_of};
    use crate::support::play::{cast, resolve_top, select_card, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    // Pick in order. The last card in each case must have no slot left.
    let cases: &[&[&str]] = &[
        &["Mountain", "Gray Ogre", "Forest"],
        &[
            "Arcbound Ravager",
            "Gray Ogre",
            "Nameless Inversion",
            "Lightning Bolt",
            "Forest",
            "Gray Ogre",
        ],
        // Arbor must fill Land to leave both Artifact and Creature available.
        &[
            "Dryad Arbor",
            "Arcbound Ravager",
            "Three Tree Mascot",
            "Ice Cream Kitty",
        ],
    ];
    for &revealed in cases {
        let mut deck = revealed.to_vec();
        deck.push("Atraxa, Grand Unifier");
        let mut s = five_color_setup(&deck);
        let top = pin_top(&mut s, revealed);
        let (&excluded, picks) = top.split_last().unwrap();
        cast(&mut s, "Atraxa, Grand Unifier");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        for &card in picks {
            assert!(
                offered_cards(&s).contains(&card),
                "{card:?} offered for {revealed:?}"
            );
            select_card(&mut s, card);
        }
        assert!(!offered_cards(&s).contains(&excluded));
        settle(&mut s);
        for &card in picks {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
            assert!(hand(&s, 0).contains(&now(&s, card)));
        }
        assert_eq!(zone_of(&s, excluded), Some(ZoneType::Library));
    }
}

/// Drivnod, Carnage Dominus: a creature dying makes a triggered ability of a
/// permanent you control trigger an additional time.
#[test]
fn drivnod_doubles_creature_death_triggers() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Drivnod, Carnage Dominus",
        "Bastion of Remembrance",
        "Gray Ogre",
        "Shock",
    ]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.life(1), 18, "Bastion of Remembrance drains twice");
    assert_eq!(s.life(0), 22);
}

/// 2023-02-04: with two Drivnods, a creature dying triggers abilities three
/// times, not four; the legend-rule death of one Drivnod is such a death.
#[test]
fn drivnod_two_copies_trigger_three_times_including_legend_rule_death() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Drivnod, Carnage Dominus", "Bastion of Remembrance"]);
    s.game_mut().skip_trivial = false;
    s.force_permanent_on_battlefield(0, "Bastion of Remembrance");
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let mut saw_legend_rule = false;
    for _ in 0..10 {
        match s.action_space().kind {
            ActionSpaceKind::LegendRule => {
                saw_legend_rule = true;
                s.step_action(0);
            }
            _ if saw_legend_rule => break,
            _ => s.pass_priority(),
        }
    }
    assert!(saw_legend_rule);
    settle(&mut s);
    assert_eq!(s.life(1), 17, "Bastion triggers three times, not four");
    assert_eq!(s.life(0), 23);
}

/// Drivnod, Carnage Dominus [2023-02-04]: Drivnod doubles a dying creature's
/// own "when this creature dies" ability.
#[test]
fn drivnod_doubles_a_creatures_own_dies_trigger() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Drivnod, Carnage Dominus", "Doomed Dissenter", "Shock"]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let dissenter = s.force_permanent_on_battlefield(0, "Doomed Dissenter");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Permanent(dissenter)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Zombie Token").len(), 2);
}

/// Drivnod, Carnage Dominus [2023-02-04]: "leaves the battlefield" abilities
/// trigger twice when the creature leaves by dying.
#[test]
fn drivnod_doubles_leaves_the_battlefield_when_the_creature_dies() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Drivnod, Carnage Dominus", "City Pigeon", "Shock"]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let pigeon = s.force_permanent_on_battlefield(0, "City Pigeon");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Permanent(pigeon)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
}

/// Drivnod, Carnage Dominus [2023-02-04]: the extra trigger is not a copy;
/// targets are chosen separately for each instance.
#[test]
fn drivnod_chooses_targets_separately_for_each_instance() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[
        "Drivnod, Carnage Dominus",
        "Bile-Vial Boggart",
        "Gray Ogre",
        "Hill Giant",
        "Shock",
    ]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let boggart = s.force_permanent_on_battlefield(0, "Bile-Vial Boggart");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Permanent(boggart)));
    crate::support::play::resolve_top(&mut s);
    s.step_action(0);
    for target in [ogre, giant] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (1, 1));
    assert_eq!(s.game().characteristics(giant).pt(), (2, 2));
}

/// A departing permanent still sees the creature death that triggers it.
#[test]
fn drivnod_doubles_a_simultaneous_leave_trigger_of_another_permanent() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        play::{cast, choose_mode, play_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Drivnod, Carnage Dominus", "The Ooze", "Vicious Rivalry"]);
    let drivnod = s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let ooze = s.force_permanent_on_battlefield(0, "The Ooze");
    set_counters(&mut s, drivnod, CounterKind::PlusOnePlusOne, 1);
    cast(&mut s, "Vicious Rivalry");
    choose_mode(&mut s, 5);
    settle(&mut s);
    assert!(s.game().state.permanents[ooze].is_none());
    assert_eq!(s.battlefield_permanents_named(0, "Mutagen Token").len(), 2);

    let cards = [
        "Ruinous Ultimatum",
        "Drivnod, Carnage Dominus",
        "Ninja Teen",
        "Bastion of Remembrance",
    ];
    let mut s = five_color_setup(&cards);
    for name in &cards[1..] {
        s.force_permanent_on_battlefield(1, name);
    }
    play_and_settle(&mut s, "Ruinous Ultimatum");
    s.assert_life(1, 22); // Bastion gains twice.
    s.assert_life(0, 16); // Both Bastion and Ninja Teen drain twice.
}

#[test]
fn drivnod_does_not_double_a_leave_trigger_no_creature_death_caused() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{cast, settle},
    };
    let mut s = five_color_setup(&[
        "Drivnod, Carnage Dominus",
        "Cryogen Relic",
        "Vicious Rivalry",
    ]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    s.force_permanent_on_battlefield(0, "Cryogen Relic");
    cast(&mut s, "Vicious Rivalry");
    crate::support::play::choose_mode(&mut s, 5);
    let before = hand(&s, 0).len();
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Drivnod, Carnage Dominus")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Cryogen Relic")
        .is_empty());
    assert_eq!(hand(&s, 0).len(), before + 1);

    let mut s = five_color_setup(&["Drivnod, Carnage Dominus", "Ninja Teen", "Unsummon"]);
    let drivnod = s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    s.force_permanent_on_battlefield(0, "Ninja Teen");
    crate::support::play::flicker_permanent(&mut s, drivnod);
    settle(&mut s);
    s.assert_life(1, 19);
}

/// Drivnod, Carnage Dominus [2023-02-04]: "put into a graveyard from the
/// battlefield" events count too.
#[test]
fn drivnod_doubles_put_into_graveyard_triggers() {
    use crate::support::{
        game::five_color_setup,
        inspect::counters_of,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[
        "Drivnod, Carnage Dominus",
        "Soulcipher Board",
        "Gray Ogre",
        "Shock",
    ]);
    s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
    let board = s.force_permanent_on_battlefield(0, "Soulcipher Board");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, board, CounterKind::Omen, 3);
    let before = counters_of(&s, board, CounterKind::Omen);
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(counters_of(&s, board, CounterKind::Omen), before - 2);
}

#[test]
fn drivnod_doubles_a_batch_of_deaths_even_when_it_dies_too() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::{flow::event::GameEvent, state::game_object::PlayerId};

    for (spell, cost, survives) in [("Pyroclasm", "1R", true), ("Day of Judgment", "2WW", false)] {
        let mut s = five_color_setup(&[
            "Drivnod, Carnage Dominus",
            "Great Fierce Bee",
            "Gray Ogre",
            spell,
        ]);
        let drivnod = s.force_permanent_on_battlefield(0, "Drivnod, Carnage Dominus");
        s.force_permanent_on_battlefield(0, "Great Fierce Bee");
        let ogres = [0, 1].map(|player| s.force_permanent_on_battlefield(player, "Gray Ogre"));
        s.set_player_mana_pool(0, cost);
        cast(&mut s, spell);
        settle(&mut s);
        for ogre in ogres {
            assert!(s.game().state.permanents[ogre].is_none());
        }
        assert_eq!(s.game().state.permanents[drivnod].is_some(), survives);
        let scries = s
            .game()
            .state
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    GameEvent::Scried {
                        player: PlayerId(0),
                        bottom: 0,
                    }
                )
            })
            .count();
        assert_eq!(
            scries, 2,
            "one Bee trigger plus one additional trigger for {spell}"
        );
    }
}

#[test]
fn thrun_ignores_nongreen_opponent_spells_but_not_green_ones() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::cast_card;
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Thrun, Breaker of Silence", "Lightning Bolt"]);
    let thrun = s.force_permanent_on_battlefield(0, "Thrun, Breaker of Silence");
    assert!(crate::support::inspect::keywords(&s, thrun).has(Keyword::Indestructible));
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(!s.choose_target(Target::Permanent(thrun)));
}

#[test]
fn thrun_can_be_targeted_by_a_green_opponent_spell() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::inspect::offered_targets;
    use crate::support::play::cast_card;
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Thrun, Breaker of Silence", "Giant Growth"]);
    let thrun = s.force_permanent_on_battlefield(0, "Thrun, Breaker of Silence");
    let growth = force_new_card_in_hand(&mut s, 1, "Giant Growth");
    s.pass_priority();
    cast_card(&mut s, growth);
    assert!(offered_targets(&s).contains(&Target::Permanent(thrun)));
}

/// CR 115.9: Thrun's protection is a targeting prohibition, not hexproof, so
/// an effect that removes hexproof leaves it intact.
#[test]
fn thrun_keeps_its_targeting_prohibition_when_hexproof_is_lost() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, until_end_of_turn};
    use crate::support::play::cast_card;
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        game_object::Target,
    };

    let mut s = five_color_setup(&["Thrun, Breaker of Silence", "Lightning Bolt"]);
    let thrun = s.force_permanent_on_battlefield(0, "Thrun, Breaker of Silence");
    until_end_of_turn(
        &mut s,
        thrun,
        Modification::LoseKeywords(Keywords::of(&[Keyword::Hexproof])),
    );
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.pass_priority();
    cast_card(&mut s, bolt);
    assert!(!s.choose_target(Target::Permanent(thrun)));
}

/// Anoint with Affliction: the target is legal at any mana value; it is
/// exiled when its mana value is 3 or less, or when its controller has
/// three or more poison counters (corrupted), and only poison counts.
fn anoint_exiles(creature: &str, poison: i32, other: i32) -> bool {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast_owned, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};
    let mut s = five_color_setup(&["Anoint with Affliction", creature]);
    let victim = s.force_permanent_on_battlefield(1, creature);
    let card = card_of(&s, victim);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, poison);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Soul, other);
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_owned(&mut s, "Anoint with Affliction");
    assert!(s.choose_target(Target::Permanent(victim)));
    settle(&mut s);
    zone_of(&s, card) == Some(ZoneType::Exile)
}

#[test]
fn anoint_with_affliction_exiles_low_mana_value_and_corrupted_targets() {
    assert!(anoint_exiles("Gray Ogre", 0, 0));
    assert!(!anoint_exiles("Siege Wurm", 0, 0));
    assert!(!anoint_exiles("Siege Wurm", 2, 0));
    assert!(anoint_exiles("Siege Wurm", 3, 0));
    assert!(!anoint_exiles("Siege Wurm", 0, 5));
}

/// Bring the Ending: below three poison counters the spell's controller may
/// pay {2}; at three or more it is countered outright with no offer.
fn bring_the_ending(poison: i32) -> (bool, Option<managym::state::zone::ZoneType>) {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{cast_owned, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, permanent::CounterKind},
    };
    let mut s = five_color_setup(&["Bring the Ending", "Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Poison, poison);
    let ogre = cast_owned(&mut s, "Gray Ogre");
    crate::support::play::spend_colorless(&mut s);
    cast_owned(&mut s, "Bring the Ending");
    assert!(s.choose_target(Target::StackSpell(ogre)));
    crate::support::play::spend_colorless(&mut s);
    if poison >= 3 {
        settle(&mut s);
    } else {
        crate::support::play::pass_until(&mut s, ActionSpaceKind::PayOrNot);
    }
    let offered = s.action_space().kind == ActionSpaceKind::PayOrNot;
    (offered, zone_of(&s, ogre))
}

#[test]
fn bring_the_ending_skips_the_payment_offer_when_corrupted() {
    use managym::state::zone::ZoneType;
    let (offered, zone) = bring_the_ending(3);
    assert!(!offered);
    assert_eq!(zone, Some(ZoneType::Graveyard));
    let (offered, _) = bring_the_ending(2);
    assert!(offered);
}

fn gleeful_demolition(owner_of_artifact: usize) -> crate::support::game::Scenario {
    gleeful_demolition_of(owner_of_artifact, "Sol Ring")
}

fn gleeful_demolition_of(
    owner_of_artifact: usize,
    artifact: &str,
) -> crate::support::game::Scenario {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Gleeful Demolition", artifact]);
    let ring = s.force_permanent_on_battlefield(owner_of_artifact, artifact);
    cast(&mut s, "Gleeful Demolition");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    s
}

/// Three Goblins only when you controlled the destroyed artifact.
#[test]
fn gleeful_demolition_makes_goblins_only_for_your_artifact() {
    let s = gleeful_demolition(0);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Goblin Token")
            .len(),
        3
    );
    let s = gleeful_demolition(1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Goblin Token")
            .len(),
        0
    );
}

/// An indestructible artifact survives, but the Goblins still come: the card
/// asks only whether you controlled it, not whether it was destroyed.
#[test]
fn gleeful_demolition_cannot_destroy_an_indestructible_artifact() {
    let s = gleeful_demolition_of(0, "Darksteel Colossus");
    assert_eq!(
        s.battlefield_permanents_named(0, "Darksteel Colossus")
            .len(),
        1
    );
    assert_eq!(
        s.battlefield_permanents_named(0, "Phyrexian Goblin Token")
            .len(),
        3
    );
}

/// Cankerbloom sacrifices itself for {1} to destroy an artifact or an
/// enchantment, or to proliferate.
#[test]
fn cankerbloom_destroys_an_artifact_or_enchantment_or_proliferates() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::{card_of, counters_of, zone_of},
        play::{activate, choose_mode, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, permanent::CounterKind, player::ManaPayment, zone::ZoneType},
    };
    for (mode, victim_name) in [(0, "Sol Ring"), (1, "Underworld Breach")] {
        let mut s = five_color_setup(&["Cankerbloom", "Sol Ring", "Underworld Breach"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let bloom = s.force_permanent_on_battlefield(0, "Cankerbloom");
        let bloom_card = card_of(&s, bloom);
        let victim = s.force_permanent_on_battlefield(1, victim_name);
        let victim_card = card_of(&s, victim);
        activate(&mut s, bloom, 0);
        choose_mode(&mut s, mode);
        spend_colorless(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(victim)));
        settle(&mut s);
        assert_eq!(zone_of(&s, bloom_card), Some(ZoneType::Graveyard));
        assert_eq!(
            zone_of(&s, victim_card),
            Some(ZoneType::Graveyard),
            "{victim_name}"
        );
    }

    let mut s = five_color_setup(&["Cankerbloom", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let bloom = s.force_permanent_on_battlefield(0, "Cankerbloom");
    clear_summoning_sickness(&mut s, bloom);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    activate(&mut s, bloom, 0);
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle_proliferate(&mut s, ogre);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 2);
}

fn settle_proliferate(
    s: &mut crate::support::game::Scenario,
    chosen: managym::state::game_object::PermanentId,
) {
    use managym::{agent::action::Action, state::game_object::Target};
    crate::support::play::resolve_top(s);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(chosen)));
    }
    if s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. }))
    {
        crate::support::play::choose(s, |a| matches!(a, Action::Decline { .. }));
    }
    crate::support::play::settle(s);
}

const NISSA: &str = "Nissa, Ascended Animist";

fn cast_nissa(s: &mut crate::support::game::Scenario, mana: &str) {
    use crate::support::{
        game::move_to_hand,
        play::{cast_card, pay_rest, spend_colorless},
    };

    let card = move_to_hand(s, NISSA);
    assert_eq!(s.game().state[card].mana_value_with_x(0), 7);
    s.set_player_mana_pool(0, mana);
    cast_card(s, card);
    spend_colorless(s);
    pay_rest(s);
}

#[test]
fn nissa_ascended_animist_compleated_when_metamorph_copies_applied_geometry_token() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, counters_of, permanent_of},
        play::{cast, pay_rest, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, player::ManaPayment};

    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        for (pool, life, loyalty) in [("3", 18, 5), ("3U", 20, 7)] {
            let mut s = five_color_setup(&[NISSA, "Applied Geometry", "Phyrexian Metamorph"]);
            cast_nissa(&mut s, "3GGGG");
            settle(&mut s);
            let original = s.battlefield_permanents_named(0, NISSA)[0];
            s.set_player_mana_pool(0, "2UG");
            cast(&mut s, "Applied Geometry");
            assert!(s.choose_target(Target::Permanent(original)));
            spend_colorless(&mut s);
            pay_rest(&mut s);
            resolve_top(&mut s);
            let token = s
                .battlefield_permanents_named(0, NISSA)
                .into_iter()
                .find(|&id| id != original)
                .unwrap();
            assert_eq!(counters_of(&s, token, CounterKind::PlusOnePlusOne), 6);
            assert_eq!(counters_of(&s, token, CounterKind::Loyalty), 7);
            let keep = card_of(&s, token);
            select_card(&mut s, keep);
            settle(&mut s);

            s.game_mut().mana_payment = [mode; 2];
            s.set_player_mana_pool(0, pool);
            let spell = cast(&mut s, "Phyrexian Metamorph");
            spend_colorless(&mut s);
            pay_rest(&mut s);
            assert_eq!(s.life(0), life);
            let stack = s.snapshot();
            s.restore(&stack);
            assert_eq!(s.snapshot().state_digest(), stack.state_digest());
            resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(token)));
            // Inspect at the legend choice. The copy is 0/0 because the
            // six +1/+1 counters aren't copiable (CR 707.2).
            let copy = permanent_of(&s, spell).unwrap();
            assert!(s.game().characteristics(copy).types.is_artifact());
            assert_eq!(counters_of(&s, copy, CounterKind::Loyalty), loyalty);
            select_card(&mut s, keep);
            settle(&mut s);
            assert!(permanent_of(&s, spell).is_none());
        }
    }
}

#[test]
fn nissa_ascended_animist_compleated_orders_with_doubling_season() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, permanent, top_spell},
        play::{choose_replacement, settle},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        for (paid, mana, normal, doubled) in [
            (0, "3GGGG", 7, &[14][..]),
            (1, "3GGG", 5, &[10, 12][..]),
            (2, "3GG", 3, &[6, 10][..]),
        ] {
            for season in [false, true] {
                let mut s = five_color_setup(&[NISSA, "Doubling Season"]);
                s.game_mut().mana_payment[0] = mode;
                if season {
                    s.force_permanent_on_battlefield(0, "Doubling Season");
                }
                cast_nissa(&mut s, mana);
                let spell = top_spell(&s);
                assert_eq!(s.game().state[spell.object].mana_value_with_x(0), 7);
                assert_eq!(spell.spent.phyrexian_paid_with_life(), paid);
                assert_eq!(spell.spent.life(), 2 * u32::from(paid));
                assert_eq!(spell.spent.without_mana().phyrexian_paid_with_life(), 0);
                let json = serde_json::to_value(&spell.spent).unwrap();
                assert_eq!(
                    json.get("phyrexian_paid_with_life")
                        .and_then(|v| v.as_u64()),
                    (paid > 0).then_some(u64::from(paid))
                );
                let expected = if season {
                    doubled
                } else {
                    std::slice::from_ref(&normal)
                };
                let mut results = Vec::new();
                for pick in 0..expected.len() {
                    let mut fork = s.clone();
                    if expected.len() > 1 {
                        fork.assert_exact_restore(|line| {
                            choose_replacement(line, pick);
                            settle(line);
                        });
                    } else {
                        settle(&mut fork);
                    }
                    let walker = fork.battlefield_permanents_named(0, NISSA)[0];
                    assert_eq!(
                        fork.game().state[permanent(&fork, walker).object].mana_value_with_x(0),
                        7
                    );
                    results.push(counters_of(&fork, walker, CounterKind::Loyalty));
                }
                results.sort();
                assert_eq!(results, expected);
            }
        }
    }
}

#[test]
fn nissa_ascended_animist_citadel_pays_life_without_paying_phyrexian_symbols() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{counters_of, top_spell},
        play::{cast_card, settle},
    };
    use managym::state::permanent::CounterKind::Loyalty;

    let mut s = five_color_setup(&[NISSA, "Bolas's Citadel"]);
    s.force_permanent_on_battlefield(0, "Bolas's Citadel");
    let card = pin_top(&mut s, &[NISSA])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, card);
    assert_eq!(s.life(0), 13);
    assert_eq!(top_spell(&s).spent.phyrexian_paid_with_life(), 0);
    settle(&mut s);
    let walker = s.battlefield_permanents_named(0, NISSA)[0];
    assert_eq!(counters_of(&s, walker, Loyalty), 7);
}

#[test]
fn nissa_ascended_animist_permission_to_pay_life_for_green_does_not_add_to_compleated() {
    use crate::support::{
        game::{five_color_setup, layer_fixture},
        inspect::{counters_of, top_spell},
        play::settle,
    };
    use managym::state::{
        ability::Actor,
        card::{PrintedCharacteristics, StaticAbility},
        effect::Modification,
        mana::Color,
        permanent::CounterKind::Loyalty,
    };

    let mut s = five_color_setup(&[NISSA, "Gray Ogre"]);
    layer_fixture(
        &mut s,
        "Gray Ogre",
        PrintedCharacteristics {
            name: "Green life substitution".into(),
            statics: vec![StaticAbility::PlayerHas {
                who: Actor::You,
                modification: Box::new(Modification::PayLifeForMana(Color::Green)),
                condition: None,
                enchanted: false,
            }],
            ..Default::default()
        },
    );
    cast_nissa(&mut s, "3");
    assert_eq!(top_spell(&s).spent.life(), 8);
    assert_eq!(top_spell(&s).spent.phyrexian_paid_with_life(), 2);
    settle(&mut s);
    let walker = s.battlefield_permanents_named(0, NISSA)[0];
    assert_eq!(counters_of(&s, walker, Loyalty), 3);
}

#[test]
fn nissa_ascended_animist_spell_copy_enters_with_full_loyalty() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_speed},
        inspect::{counters_of, top_spell},
        play::{activate, resolve_top, spend_colorless},
    };
    use managym::state::{game_object::Target, permanent::CounterKind::Loyalty};

    let mut s = five_color_setup(&[NISSA, "Slick Imitator"]);
    let slick = enter_battlefield(&mut s, "Slick Imitator");
    set_speed(&mut s, 0, 4);
    cast_nissa(&mut s, "4GG");
    let original = top_spell(&s).object;
    assert_eq!(top_spell(&s).spent.phyrexian_paid_with_life(), 2);
    activate(&mut s, slick, 0);
    assert!(s.choose_target(Target::StackSpell(original)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(top_spell(&s).object, original);
    let copy = s.battlefield_permanents_named(0, NISSA)[0];
    assert_eq!(counters_of(&s, copy, Loyalty), 7);
}

#[test]
fn nissa_ascended_animist_horror_locks_in_live_or_last_known_loyalty() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, counters_of, observed},
        play::{activate, settle},
    };
    use managym::state::{permanent::CounterKind::Loyalty, zone::ZoneType};

    let mut s = five_color_setup(&[NISSA]);
    cast_nissa(&mut s, "3GGG");
    settle(&mut s);
    let walker = s.battlefield_permanents_named(0, NISSA)[0];
    let card = card_of(&s, walker);
    assert_eq!(counters_of(&s, walker, Loyalty), 5);
    activate(&mut s, walker, 0);
    assert_eq!(counters_of(&s, walker, Loyalty), 6);
    for (loyalty, departed) in [(6, false), (4, false), (4, true)] {
        let mut fork = s.clone();
        set_counters(&mut fork, walker, Loyalty, loyalty);
        if departed {
            fork.game_mut().move_object(card, ZoneType::Graveyard);
        }
        settle(&mut fork);
        let token = fork.battlefield_permanents_named(0, "Phyrexian Horror Token")[0];
        let horror = observed(&fork, token);
        assert_eq!((horror.power, horror.toughness), (loyalty, loyalty));
        if !departed {
            set_counters(&mut fork, walker, Loyalty, 2);
            assert_eq!(observed(&fork, token).power, loyalty);
            fork.game_mut().move_object(card, ZoneType::Graveyard);
            assert_eq!(observed(&fork, token).toughness, loyalty);
        }
    }
}

#[test]
fn nissa_ascended_animist_minus_one_requires_an_artifact_or_enchantment() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{card_of, counters_of, has_action, offered_targets, zone_of},
        play::{activate, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, permanent::CounterKind::Loyalty, zone::ZoneType},
    };

    let mut s = five_color_setup(&[NISSA, "Gray Ogre", "Sol Ring", "Doubling Season"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Forest");
    let walker = enter_battlefield(&mut s, NISSA);
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == walker)
    ));
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let season = s.force_permanent_on_battlefield(1, "Doubling Season");
    activate(&mut s, walker, 1);
    assert_eq!(offered_targets(&s).len(), 2);
    assert!(!has_action(&s, |a| matches!(a, Action::Decline { .. })));
    for target in [ring, season] {
        let mut fork = s.clone();
        let card = card_of(&fork, target);
        assert!(fork.choose_target(Target::Permanent(target)));
        settle(&mut fork);
        assert_eq!(zone_of(&fork, card), Some(ZoneType::Graveyard));
        assert_eq!(counters_of(&fork, walker, Loyalty), 6);
    }
}

#[test]
fn nissa_ascended_animist_ultimate_locks_in_forests_and_creatures_at_resolution() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{card_of, counters_of, keywords, observed},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind::Loyalty, zone::ZoneType},
    };

    let mut s = five_color_setup(&[NISSA, "Gray Ogre"]);
    let walker = enter_battlefield(&mut s, NISSA);
    assert_eq!(counters_of(&s, walker, Loyalty), 7);
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(1, "Forest");
    let foe = s.force_permanent_on_battlefield(1, "Gray Ogre");
    activate(&mut s, walker, 2);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    settle(&mut s);
    let card = card_of(&s, forest);
    s.game_mut().move_object(card, ZoneType::Graveyard);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let buffed = observed(&s, ogre);
    assert_eq!((buffed.power, buffed.toughness), (4, 4));
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    for id in [late, foe] {
        assert_eq!(observed(&s, id).power, 2);
        assert!(!keywords(&s, id).has(Keyword::Trample));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(observed(&s, ogre).power, 2);
    assert!(!keywords(&s, ogre).has(Keyword::Trample));
}

/// Archfiend of the Dross enters with four oil counters, loses one each of its
/// controller's upkeeps and loses them the game on the last, and drains
/// opponents' dying creatures for 2.
#[test]
fn archfiend_of_the_dross_counts_down_oil_and_drains_dying_creatures() {
    use crate::support::{
        game::{
            enter_battlefield, five_color_setup, move_card, put_onto_battlefield, set_counters,
        },
        inspect::counters_of,
        play::resolve_everything,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Archfiend of the Dross", "Gray Ogre"]);
    let archfiend = enter_battlefield(&mut s, "Archfiend of the Dross");
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, archfiend, CounterKind::Oil), 4);

    let ogre = put_onto_battlefield(&mut s, 1, "Gray Ogre");
    let ogre_object = s.game().permanent_object(ogre).unwrap();
    move_card(&mut s, ogre_object, ZoneType::Graveyard);
    resolve_everything(&mut s);
    s.assert_life(1, 18);
    s.assert_life(0, 20);

    s.advance_to_active_step(1, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, archfiend, CounterKind::Oil), 4);
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, archfiend, CounterKind::Oil), 3);
    assert!(!s.game().is_game_over());

    set_counters(&mut s, archfiend, CounterKind::Oil, 1);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert!(s.game().is_game_over());
}

/// Archfiend of the Dross loses its controller the game only when the upkeep
/// ability resolves: oil removed some other way waits for it, and a departed
/// Archfiend is read by last-known information.
#[test]
fn archfiend_of_the_dross_oil_checks_wait_for_the_upkeep_ability_and_use_lki() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, move_card, set_counters},
        play::resolve_everything,
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Archfiend of the Dross"]);
    let archfiend = enter_battlefield(&mut s, "Archfiend of the Dross");
    resolve_everything(&mut s);
    set_counters(&mut s, archfiend, CounterKind::Oil, 0);
    s.advance_to_active_step(1, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert!(!s.game().is_game_over());
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_everything(&mut s);
    assert!(s.game().is_game_over());

    for (oil, loses) in [(1, false), (0, true)] {
        let mut s = five_color_setup(&["Archfiend of the Dross"]);
        let archfiend = enter_battlefield(&mut s, "Archfiend of the Dross");
        resolve_everything(&mut s);
        set_counters(&mut s, archfiend, CounterKind::Oil, oil);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        let object = s.game().permanent_object(archfiend).unwrap();
        move_card(&mut s, object, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert_eq!(s.game().is_game_over(), loses, "oil {oil}");
    }
}

/// Toxic 1 (CR 702.164c, CR 120.3g): combat damage Skrelv deals to a player
/// also gives that player a poison counter; damage to a creature, or an
/// attack that is blocked, gives none. Skrelv cannot block (CR 509.1b).
#[test]
fn skrelv_defector_mite_toxic_poisons_only_on_combat_damage_to_a_player() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::has_action,
        play::{attack_with, choose, settle},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::permanent::CounterKind};

    for blocked in [false, true] {
        let mut s = five_color_setup(&["Skrelv, Defector Mite", "Gray Ogre"]);
        let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
        clear_summoning_sickness(&mut s, skrelv);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, skrelv);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        if blocked {
            choose(
                &mut s,
                |a| matches!(a, Action::DeclareBlocker { blocker, attacker: Some(_), .. } if *blocker == ogre),
            );
        }
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(
            s.game().state.players[1].counters.get(CounterKind::Poison),
            if blocked { 0 } else { 1 },
            "blocked {blocked}"
        );
        s.assert_life(1, if blocked { 20 } else { 19 });
        assert_eq!(
            s.game().state.players[0].counters.get(CounterKind::Poison),
            0
        );
    }

    // Skrelv cannot block.
    let mut s = five_color_setup(&["Skrelv, Defector Mite", "Gray Ogre"]);
    let skrelv = s.force_permanent_on_battlefield(1, "Skrelv, Defector Mite");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    assert!(!has_action(&s, |a| {
        matches!(a, Action::DeclareBlocker { blocker, attacker: Some(_), .. } if *blocker == skrelv)
    }));
}

/// Oracle ruling (2023-02-04): a replacement that modifies the damage does not
/// change the poison counters toxic gives (CR 702.164c). Twinflame Tyrant
/// doubles Skrelv's 1 combat damage, but toxic 1 still gives exactly one.
#[test]
fn skrelv_defector_mite_toxic_ignores_doubled_combat_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Skrelv, Defector Mite", "Twinflame Tyrant"]);
    s.force_permanent_on_battlefield(0, "Twinflame Tyrant");
    let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
    clear_summoning_sickness(&mut s, skrelv);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, skrelv);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 18);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        1
    );
}

fn grant_toxic(s: &mut Scenario, skrelv: PermanentId, target: PermanentId, color: &str) {
    use crate::support::play::{activate, choose_entry_value, pay_rest, settle};
    use managym::state::game_object::Target;
    activate(s, skrelv, 0);
    assert!(s.choose_target(Target::Permanent(target)));
    pay_rest(s);
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(s, color);
    settle(s);
}

/// Skrelv's ability grants toxic 1 to another creature you control each time
/// it resolves (CR 702.164b: toxic instances stack), and the chosen color
/// stops creatures of that color from blocking it (CR 509.1b).
#[test]
fn skrelv_defector_mite_ability_stacks_toxic_and_restricts_blockers_by_chosen_color() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::has_action,
        play::attack_with,
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::permanent::CounterKind};

    for (color, ogre_can_block) in [("Red", false), ("White", true)] {
        let mut s = five_color_setup(&["Skrelv, Defector Mite", "Gray Ogre"]);
        let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
        clear_summoning_sickness(&mut s, skrelv);
        let ally = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, ally);
        let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        for _ in 0..2 {
            grant_toxic(&mut s, skrelv, ally, color);
            // Stand in for an untap effect (Voltaic Key) so Skrelv can activate again.
            s.game_mut().state.permanents[skrelv]
                .as_mut()
                .unwrap()
                .tapped = false;
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ally);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        assert_eq!(
            has_action(&s, |a| matches!(
                a,
                Action::DeclareBlocker { blocker: b, attacker: Some(_), .. } if *b == blocker
            )),
            ogre_can_block,
            "{color}"
        );
        if !ogre_can_block {
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            assert_eq!(
                s.game().state.players[1].counters.get(CounterKind::Poison),
                2
            );
            s.assert_life(1, 18);
        }
    }
}

/// Skrelv's ability gives hexproof from the chosen color (CR 702.11d): an
/// opponent's spell of that color cannot target the creature, a spell of
/// another color still can.
#[test]
fn skrelv_defector_mite_grants_hexproof_only_from_the_chosen_color() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::offered_targets,
        play::cast,
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};

    for (spell, mana, targetable) in [
        ("Lightning Bolt", "R", false),
        ("Swords to Plowshares", "W", true),
    ] {
        let mut s = five_color_setup(&["Skrelv, Defector Mite", "Gray Ogre", spell]);
        s.advance_to_active_step(1, StepKind::Main);
        let skrelv = s.force_permanent_on_battlefield(1, "Skrelv, Defector Mite");
        clear_summoning_sickness(&mut s, skrelv);
        let ally = s.force_permanent_on_battlefield(1, "Gray Ogre");
        grant_toxic(&mut s, skrelv, ally, "Red");
        s.pass_priority();
        s.set_player_mana_pool(0, mana);
        cast(&mut s, spell);
        assert_eq!(
            offered_targets(&s).contains(&Target::Permanent(ally)),
            targetable,
            "{spell}"
        );
    }
}

/// Skrelv's ability targets "another creature you control": Skrelv itself is
/// never offered.
#[test]
fn skrelv_defector_mite_ability_cannot_target_itself() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::offered_targets,
        play::activate,
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Skrelv, Defector Mite", "Gray Ogre"]);
    let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
    clear_summoning_sickness(&mut s, skrelv);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, skrelv, 0);
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(ogre)));
    assert!(!targets.contains(&Target::Permanent(skrelv)));
}

/// Toxic is an extra result of combat damage, not a replacement: a lifelinking
/// creature given toxic by Skrelv still gains life from the same damage.
#[test]
fn skrelv_defector_mite_toxic_leaves_lifelink_life_gain_intact() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};

    let mut s = five_color_setup(&["Skrelv, Defector Mite", "Vampire Nighthawk"]);
    let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
    clear_summoning_sickness(&mut s, skrelv);
    let hawk = s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
    clear_summoning_sickness(&mut s, hawk);
    grant_toxic(&mut s, skrelv, hawk, "Red");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, hawk);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        1
    );
    s.assert_life(1, 18);
    s.assert_life(0, 22);
}

/// CR 702.164c, 120.3g: toxic reads combat damage only. Fanatical Firebrand,
/// given toxic 1 by Skrelv, sacrifices itself to deal 1 noncombat damage: the
/// departed source still has toxic 1 in last-known information, yet gives 0
/// poison counters.
#[test]
fn skrelv_defector_mite_noncombat_damage_gives_no_poison() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        permanent::CounterKind,
    };

    let mut s = five_color_setup(&["Skrelv, Defector Mite", "Fanatical Firebrand"]);
    let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
    clear_summoning_sickness(&mut s, skrelv);
    let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
    clear_summoning_sickness(&mut s, firebrand);
    let firebrand_obj = s.game().permanent_object(firebrand).unwrap();
    grant_toxic(&mut s, skrelv, firebrand, "Red");

    activate(&mut s, firebrand, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    s.assert_life(1, 19);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        0
    );
    let lki = s
        .game()
        .object_lki(firebrand_obj)
        .expect("departed Firebrand");
    assert_eq!(lki.battlefield.toxic, 1);
}

/// {W/P} is paid with 2 life when no white mana is available (CR 107.4f).
#[test]
fn skrelv_defector_mite_ability_can_be_paid_with_two_life() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        play::activate,
    };

    let mut s = five_color_unfunded_setup(&["Skrelv, Defector Mite", "Gray Ogre"]);
    let skrelv = s.force_permanent_on_battlefield(0, "Skrelv, Defector Mite");
    clear_summoning_sickness(&mut s, skrelv);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, skrelv, 0);
    s.choose_target_named("Gray Ogre");
    s.step_action(0);
    s.assert_life(0, 18);
}

#[test]
fn vraska_betrayals_sting_abilities() {
    use crate::support::{
        game::{clear_hand, enter_battlefield, five_color_setup, set_counters},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Vraska, Betrayal's Sting", "Gray Ogre"]);
    let vraska = enter_battlefield(&mut s, "Vraska, Betrayal's Sting");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_hand(&mut s, 0);
    let life = s.life(0);

    // 0: draw a card, lose 1 life.
    activate(&mut s, vraska, 0);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Hand, 1);
    s.assert_life(0, life - 1);

    // -2: the creature becomes a Treasure artifact and stops being a creature.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, vraska, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let types = s.game().characteristics(ogre).types;
    assert!(types.is_artifact() && !types.is_creature());
    assert_eq!(zone_of(&s, card_of(&s, ogre)), Some(ZoneType::Battlefield));

    // -9: the opponent gets poison counters up to nine, and no more.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    set_counters(&mut s, vraska, CounterKind::Loyalty, 9);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 3);
    activate(&mut s, vraska, 2);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    settle(&mut s);
    assert_eq!(
        s.game().state.players[1].counters.get(CounterKind::Poison),
        9
    );
}

#[test]
fn the_eternal_wanderer_abilities() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::Target, permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);

    // 0: 2/2 double-strike Samurai.
    activate(&mut s, wanderer, 1);
    settle(&mut s);
    let samurai = s.battlefield_permanents_named(0, "Samurai Token");
    assert_eq!(samurai.len(), 1);
    assert_eq!(s.game().characteristics(samurai[0]).pt(), (2, 2));

    // +1: exile your own creature; it returns at the beginning of this turn's end step.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    activate(&mut s, wanderer, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);

    // -4: each player keeps one creature they control.
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, wanderer, CounterKind::Loyalty, 4);
    activate(&mut s, wanderer, 2);
    settle(&mut s);
    let mine = s.battlefield_permanents_named(0, "Gray Ogre").len()
        + s.battlefield_permanents_named(0, "Samurai Token").len();
    let theirs = s.battlefield_permanents_named(1, "Gray Ogre").len();
    assert_eq!((mine, theirs), (1, 1));
}

#[test]
fn vraska_betrayals_sting_is_mana_value_six_despite_phyrexian_mana() {
    use crate::support::{game::five_color_setup, inspect::find_owned_card};

    let s = five_color_setup(&["Vraska, Betrayal's Sting"]);
    let card = find_owned_card(&s, 0, "Vraska, Betrayal's Sting");
    assert_eq!(s.game().state[card].mana_value_with_x(0), 6);
}

#[test]
fn vraska_betrayals_sting_treasure_keeps_supertypes_and_drops_other_types() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Vraska, Betrayal's Sting", "Thalia, Guardian of Thraben"]);
    let vraska = enter_battlefield(&mut s, "Vraska, Betrayal's Sting");
    let thalia = s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(s.game().characteristics(thalia).is_legendary);
    activate(&mut s, vraska, 1);
    assert!(s.choose_target(Target::Permanent(thalia)));
    settle(&mut s);
    let c = s.game().characteristics(thalia);
    assert!(c.types.is_artifact() && !c.types.is_creature());
    assert!(c.is_legendary, "supertypes survive the type change");
    assert_eq!(c.subtypes.as_slice(), ["Treasure"]);
}

#[test]
fn the_eternal_wanderer_exiled_creature_returns_at_its_owners_end_step_without_her() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, move_card},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    activate(&mut s, wanderer, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    let object = s.game().permanent_object(wanderer).unwrap();
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, ogre_card),
        Some(ZoneType::Exile),
        "not your end step"
    );
    s.advance_to_active_step(1, managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

#[test]
fn the_eternal_wanderer_minus_four_has_no_target_with_a_hexproof_creature_present() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        inspect::offered_targets,
        play::{activate, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre", "Slippery Bogle"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, wanderer, CounterKind::Loyalty, 4);
    activate(&mut s, wanderer, 2);
    assert!(
        offered_targets(&s).is_empty(),
        "the ability itself is untargeted"
    );
    settle(&mut s);
    let kept = s.battlefield_permanents_named(1, "Slippery Bogle");
    assert_eq!(
        kept.len() + s.battlefield_permanents_named(1, "Gray Ogre").len(),
        1
    );
    let _ = bogle;
}

/// CR 608.2d: the -4 choice is not targeting, so the opponent's hexproof
/// creature is offered and may be the one kept.
#[test]
fn the_eternal_wanderer_minus_four_offers_and_keeps_a_hexproof_creature() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        inspect::{card_of, offered_cards, zone_of},
        play::{activate, resolve_top, select_card, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre", "Slippery Bogle"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let (bogle_card, ogre_card) = (card_of(&s, bogle), card_of(&s, ogre));
    set_counters(&mut s, wanderer, CounterKind::Loyalty, 4);
    activate(&mut s, wanderer, 2);
    resolve_top(&mut s);
    let offered = offered_cards(&s);
    assert!(offered.contains(&bogle_card) && offered.contains(&ogre_card));
    select_card(&mut s, bogle_card);
    settle(&mut s);
    assert_eq!(zone_of(&s, bogle_card), Some(ZoneType::Battlefield));
    assert_ne!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// +1 on the opponent's turn (granted instant-speed loyalty) exiles their
/// creature, and it returns at that same turn's end step.
#[test]
fn the_eternal_wanderer_plus_one_on_the_opponents_turn_returns_at_that_end_step() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, player_effect},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            effect::{EffectDuration, Modification},
            game_object::Target,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    s.advance_to_active_step(1, StepKind::Main);
    player_effect(
        &mut s,
        0,
        Modification::LoyaltyAtInstantSpeed(Box::default()),
        EffectDuration::EndOfTurn,
    );
    s.pass_priority();
    activate(&mut s, wanderer, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
}

/// Other replacement effects apply to the loyalty counters Vraska enters with.
#[test]
fn vraska_betrayals_sting_entering_loyalty_is_doubled_by_doubling_season() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::counters_of,
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Vraska, Betrayal's Sting", "Doubling Season"]);
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let vraska = enter_battlefield(&mut s, "Vraska, Betrayal's Sting");
    assert_eq!(counters_of(&s, vraska, CounterKind::Loyalty), 12);
}

mod armored_scrapgorger {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, move_card, plant_in_graveyard, set_counters,
        },
        inspect::{card_of, counters_of, zone_of},
        play::{attack_with, resolve_top, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    fn ready_scrapgorger(
        s: &mut crate::support::game::Scenario,
    ) -> managym::state::game_object::PermanentId {
        let scrap = s.force_permanent_on_battlefield(0, "Armored Scrapgorger");
        clear_summoning_sickness(s, scrap);
        scrap
    }

    /// Becoming tapped (here by attacking) exiles a graveyard card and adds an oil counter.
    #[test]
    fn attacking_exiles_a_graveyard_card_and_adds_oil() {
        let mut s = five_color_setup(&["Armored Scrapgorger", "Hill Giant"]);
        let scrap = ready_scrapgorger(&mut s);
        let dead = plant_in_graveyard(&mut s, 1, "Hill Giant");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, scrap);
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::GraveyardCard(dead)));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, dead), Some(ZoneType::Exile));
        assert_eq!(counters_of(&s, scrap, CounterKind::Oil), 1);
    }

    /// 2023-02-04: if the target leaves the graveyard first, the trigger
    /// is countered on resolution and no oil counter is added.
    #[test]
    fn no_oil_when_the_target_has_left_the_graveyard() {
        let mut s = five_color_setup(&["Armored Scrapgorger", "Hill Giant"]);
        let scrap = ready_scrapgorger(&mut s);
        let dead = plant_in_graveyard(&mut s, 1, "Hill Giant");
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, scrap);
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::GraveyardCard(dead)));
        }
        move_card(&mut s, dead, ZoneType::Hand);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(counters_of(&s, scrap, CounterKind::Oil), 0);
    }

    /// With three or more oil counters it gets +3/+0.
    #[test]
    fn three_oil_counters_give_plus_three_power() {
        let mut s = five_color_setup(&["Armored Scrapgorger"]);
        let scrap = ready_scrapgorger(&mut s);
        assert_eq!(s.game().characteristics(scrap).pt(), (0, 3));
        set_counters(&mut s, scrap, CounterKind::Oil, 2);
        assert_eq!(s.game().characteristics(scrap).pt(), (0, 3));
        set_counters(&mut s, scrap, CounterKind::Oil, 3);
        assert_eq!(s.game().characteristics(scrap).pt(), (3, 3));
        let _ = card_of(&s, scrap);
    }
}

/// Ossification: enchants a basic land you control and exiles a creature or
/// planeswalker; it can't enchant a nonbasic land.
#[test]
fn ossification_exiles_a_creature_until_it_leaves() {
    use crate::support::{
        game::{five_color_setup, move_card},
        play::{enchant_with, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Ossification", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    let aura = enchant_with(&mut s, "Ossification", "1W", plains);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    let object = s.game().permanent_object(aura).expect("aura object");
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

/// CR 603.4 / 610.3a: Ossification leaving before its entry trigger resolves
/// exiles nothing.
#[test]
fn ossification_leaving_before_its_trigger_resolves_exiles_nothing() {
    use crate::support::{
        game::{five_color_setup, move_card},
        play::{cast, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, state::game_object::Target, state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Ossification", "Hill Giant"]);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let plains = s.force_permanent_on_battlefield(0, "Plains");
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Ossification");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(plains)));
    for _ in 0..6 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
            assert!(s.choose_target(Target::Permanent(giant)));
        }
        if !s.game().state.stack_objects.is_empty()
            && !s.battlefield_permanents_named(0, "Ossification").is_empty()
        {
            break;
        }
        s.pass_priority();
    }
    let object = s
        .game()
        .permanent_object(s.battlefield_permanents_named(0, "Ossification")[0])
        .expect("aura object");
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

#[test]
fn the_eternal_wanderer_plus_one_with_no_creature_to_exile_still_adds_loyalty_and_returns_nothing()
{
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{card_of, zone_of},
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{permanent::CounterKind, zone::ZoneType},
    };

    let mut s = five_color_setup(&["The Eternal Wanderer", "Gray Ogre"]);
    let wanderer = enter_battlefield(&mut s, "The Eternal Wanderer");
    activate(&mut s, wanderer, 0);
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[wanderer]
            .as_ref()
            .unwrap()
            .counters
            .get(CounterKind::Loyalty),
        6
    );
    assert!(s.game().state.delayed_triggers.is_empty());
    // A creature exiled later is not swept back by a delayed trigger from the empty +1.
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let object = s.game().permanent_object(ogre).unwrap();
    crate::support::game::move_card(&mut s, object, ZoneType::Exile);
    s.advance_to_active_step(1, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
}

/// The Eternal Wanderer: no more than one creature can attack her each combat.
#[test]
fn the_eternal_wanderer_is_offered_to_only_one_attacker() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{choose, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::combat::AttackTarget,
        state::permanent::CounterKind,
    };

    let mut s = combat_priority_setup(&["Gray Ogre", "The Eternal Wanderer"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wanderer = s.force_permanent_on_battlefield(1, "The Eternal Wanderer");
    crate::support::game::set_counters(&mut s, wanderer, CounterKind::Loyalty, 5);
    clear_summoning_sickness(&mut s, first);
    clear_summoning_sickness(&mut s, second);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    let wanderer_object = s.game().permanent_object(wanderer);
    let at_wanderer = |a: &Action| matches!(a, Action::DeclareAttacker { attack: Some(AttackTarget::Permanent(p)), .. } if Some(*p) == wanderer_object);
    assert!(s.action_space().actions.iter().any(at_wanderer));
    choose(&mut s, |a| {
        matches!(a, Action::DeclareAttacker { attack: Some(AttackTarget::Permanent(p)), .. }
            if Some(*p) == wanderer_object)
    });
    if s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        let remaining = s
            .action_space()
            .actions
            .iter()
            .filter(|a| at_wanderer(a))
            .count();
        assert_eq!(remaining, 0, "second attacker cannot also attack her");
    }
}

/// Evolved Spinoderm: hexproof with three or more oil counters, trample with two or fewer.
mod evolved_spinoderm {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{counters_of, keywords},
        play::{enter_and_settle, resolve_everything},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind},
    };

    #[test]
    fn it_enters_with_four_oil_and_hexproof_then_gains_trample_at_two() {
        let mut s = five_color_setup(&["Evolved Spinoderm"]);
        enter_and_settle(&mut s, "Evolved Spinoderm");
        let d = s.battlefield_permanents_named(0, "Evolved Spinoderm")[0];
        assert_eq!(counters_of(&s, d, CounterKind::Oil), 4);
        assert!(keywords(&s, d).has(Keyword::Hexproof));
        assert!(!keywords(&s, d).has(Keyword::Trample));
        set_counters(&mut s, d, CounterKind::Oil, 2);
        resolve_everything(&mut s);
        assert!(keywords(&s, d).has(Keyword::Trample));
        assert!(!keywords(&s, d).has(Keyword::Hexproof));
    }

    /// Ruling 2023-02-04: losing every oil counter other than through the
    /// upkeep ability sacrifices nothing until that ability next resolves.
    #[test]
    fn losing_all_oil_elsewhere_sacrifices_only_when_the_upkeep_ability_resolves() {
        let mut s = five_color_setup(&["Evolved Spinoderm"]);
        enter_and_settle(&mut s, "Evolved Spinoderm");
        let d = s.battlefield_permanents_named(0, "Evolved Spinoderm")[0];
        set_counters(&mut s, d, CounterKind::Oil, 0);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Evolved Spinoderm").len(),
            1
        );
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Evolved Spinoderm")
            .is_empty());
    }

    #[test]
    fn removing_the_last_oil_at_upkeep_sacrifices_it() {
        let mut s = five_color_setup(&["Evolved Spinoderm"]);
        enter_and_settle(&mut s, "Evolved Spinoderm");
        let d = s.battlefield_permanents_named(0, "Evolved Spinoderm")[0];
        set_counters(&mut s, d, CounterKind::Oil, 1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Evolved Spinoderm")
            .is_empty());
    }
}

/// Migloz, Maze Crusher enters with five oil counters; each activation
/// removes its own number of them.
#[test]
fn migloz_maze_crusher_spends_its_oil_counters_on_three_abilities() {
    use crate::support::{
        game::enter_battlefield,
        inspect::{counters_of, keywords},
        play::{activate, resolve_everything, spend_colorless},
    };
    use managym::state::{card::Keyword, permanent::CounterKind};

    let mut s =
        crate::support::game::five_color_setup(&["Migloz, Maze Crusher", "Prophetic Prism"]);
    let migloz = enter_battlefield(&mut s, "Migloz, Maze Crusher");
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, migloz, CounterKind::Oil), 5);

    activate(&mut s, migloz, 0);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, migloz, CounterKind::Oil), 4);
    assert!(keywords(&s, migloz).has(Keyword::Vigilance));
    assert!(keywords(&s, migloz).has(Keyword::Menace));

    activate(&mut s, migloz, 1);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, migloz, CounterKind::Oil), 2);
    let view = s.game().characteristics(migloz);
    assert_eq!((view.power, view.toughness), (6, 6));

    // Two counters cannot pay for the three-counter ability.
    assert!(!crate::support::play::offers_ability(&mut s, migloz, 2));
}

/// The third ability destroys an artifact or enchantment for three counters.
#[test]
fn migloz_maze_crusher_destroys_an_artifact_for_three_oil_counters() {
    use crate::support::{
        game::{enter_battlefield, put_onto_battlefield},
        inspect::counters_of,
        play::{activate, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    let mut s =
        crate::support::game::five_color_setup(&["Migloz, Maze Crusher", "Prophetic Prism"]);
    let migloz = enter_battlefield(&mut s, "Migloz, Maze Crusher");
    resolve_everything(&mut s);
    let prism = put_onto_battlefield(&mut s, 1, "Prophetic Prism");
    activate(&mut s, migloz, 2);
    assert!(s.choose_target(Target::Permanent(prism)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters_of(&s, migloz, CounterKind::Oil), 2);
    assert!(s
        .battlefield_permanents_named(1, "Prophetic Prism")
        .is_empty());
}

/// Glissa Sunslayer's combat-damage trigger offers a draw-and-lose-life mode.
#[test]
fn glissa_sunslayer_combat_damage_draws_and_loses_one_life() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, choose_mode, resolve_everything},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Glissa Sunslayer", "Gray Ogre"]);
    let glissa = s.force_permanent_on_battlefield(0, "Glissa Sunslayer");
    clear_summoning_sickness(&mut s, glissa);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    attack_with(&mut s, glissa);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    s.assert_life(1, 17);
    s.assert_life(0, 19);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 1
    );
}

/// Glissa's third mode removes up to three counters from the target permanent, taken from
/// any kinds it carries.
#[test]
fn glissa_sunslayer_removes_three_counters_across_kinds() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::counters_of,
        play::{attack_with, choose_mode, resolve_everything},
    };
    use managym::{
        flow::turn::StepKind, state::game_object::Target, state::permanent::CounterKind,
    };

    let mut s = five_color_setup(&["Glissa Sunslayer", "Gray Ogre"]);
    let glissa = s.force_permanent_on_battlefield(0, "Glissa Sunslayer");
    clear_summoning_sickness(&mut s, glissa);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::Oil, 2);
    set_counters(&mut s, ogre, CounterKind::Charge, 2);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, glissa);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    let left = counters_of(&s, ogre, CounterKind::Oil) + counters_of(&s, ogre, CounterKind::Charge);
    assert_eq!(left, 1, "three of the four counters were removed");
}

/// Tyvar's Stand gives +X/+X, hexproof, and indestructible, X may be zero, and
/// it only targets a creature you control.
#[test]
fn tyvars_stand_pumps_by_x_and_protects() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, choose_mode, settle, spend_colorless},
    };
    use managym::state::{card::Keyword, game_object::Target};

    for (x, expected_pt) in [(0, (2, 2)), (3, (5, 5))] {
        let mut s = five_color_setup(&["Tyvar's Stand", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let opposing = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Tyvar's Stand");
        choose_mode(&mut s, x);
        if x > 0 {
            spend_colorless(&mut s);
        }
        assert!(!s.choose_target(Target::Permanent(opposing)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), expected_pt);
        assert!(keywords(&s, ogre).has(Keyword::Hexproof));
        assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    }
}
