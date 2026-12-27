//! Tests for cards filed in `src/gpt.rs`, in card order.

use managym::{
    agent::action::{Action, ActionSpaceKind},
    state::game_object::Target,
};

use crate::support::{
    game::five_color_setup,
    play::{cast, choose_mode, pass_until, settle},
};

/// The replicate count is announced like X and limited by red mana (four
/// red: the spell and up to three payments). Paying twice copies the spell
/// twice, each copy taking a new artifact target.
#[test]
fn shattering_spree_replicated_twice_destroys_three_artifacts() {
    let mut s = five_color_setup(&["Shattering Spree", "Sundial of the Infinite"]);
    let sundials: Vec<_> = (0..4)
        .map(|_| s.force_permanent_on_battlefield(1, "Sundial of the Infinite"))
        .collect();
    cast(&mut s, "Shattering Spree");
    let counts: Vec<usize> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(counts, vec![0, 1, 2, 3]);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(sundials[0])));
    for sundial in &sundials[1..3] {
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(*sundial)), "a new target");
    }
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Sundial of the Infinite"),
        vec![sundials[3]]
    );
    assert_eq!(s.game().state.turn.casts.this_turn[0].len(), 1);
}

#[test]
fn shattering_spree_replicates_even_after_the_original_is_countered() {
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Shattering Spree",
        "Sundial of the Infinite",
        "Counterspell",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let first = s.force_permanent_on_battlefield(1, "Sundial of the Infinite");
    let second = s.force_permanent_on_battlefield(1, "Sundial of the Infinite");
    let spree = cast(&mut s, "Shattering Spree");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(first)));
    crate::counter_pending_spell(&mut s, spree, 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(second)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Sundial of the Infinite"),
        vec![first]
    );
}

/// Without a replicate payment the spell is not copied.
#[test]
fn shattering_spree_unreplicated_destroys_one_artifact() {
    let mut s = five_color_setup(&["Shattering Spree", "Sundial of the Infinite"]);
    let first = s.force_permanent_on_battlefield(1, "Sundial of the Infinite");
    let second = s.force_permanent_on_battlefield(1, "Sundial of the Infinite");
    cast(&mut s, "Shattering Spree");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(first)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(1, "Sundial of the Infinite"),
        vec![second]
    );
}

#[test]
fn foundations_spell_mortify() {
    use managym::state::zone::ZoneType;
    crate::check_targeted_removal("Mortify", "Gray Ogre", "Sol Ring", ZoneType::Graveyard);
}

#[test]
fn mortify_does_not_lock_in_the_targets_card_type() {
    use crate::support::{
        game::until_end_of_turn,
        inspect::{card_of, zone_of},
    };
    use managym::state::{card::CardType, effect::Modification, zone::ZoneType};
    for (start, end) in [
        ("Gray Ogre", CardType::Enchantment),
        ("Impact Tremors", CardType::Creature),
    ] {
        let mut s = five_color_setup(&["Mortify", start]);
        let target = s.force_permanent_on_battlefield(1, start);
        let card = card_of(&s, target);
        cast(&mut s, "Mortify");
        assert!(s.choose_target(Target::Permanent(target)));
        until_end_of_turn(
            &mut s,
            target,
            Modification::SetTypes {
                types: vec![end],
                subtypes: vec![],
            },
        );
        if end == CardType::Creature {
            until_end_of_turn(
                &mut s,
                target,
                Modification::SetBasePt {
                    power: Some(2.into()),
                    toughness: Some(2.into()),
                },
            );
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

#[test]
fn steam_vents_pays_life_or_enters_tapped() {
    crate::support::play::shockland_pays_life_or_enters_tapped(
        "Steam Vents",
        ["Island", "Mountain"],
        "UR",
    );
}

#[test]
fn steam_vents_put_onto_the_battlefield_tapped_stays_tapped() {
    crate::support::play::shockland_put_tapped_stays_tapped_when_paid("Steam Vents");
}

#[test]
fn godless_shrine_pays_life_or_enters_tapped() {
    crate::support::play::shockland_pays_life_or_enters_tapped(
        "Godless Shrine",
        ["Plains", "Swamp"],
        "WB",
    );
}

#[test]
fn godless_shrine_put_onto_the_battlefield_tapped_stays_tapped() {
    crate::support::play::shockland_put_tapped_stays_tapped_when_paid("Godless Shrine");
}

#[test]
fn stomping_ground_pays_life_or_enters_tapped() {
    crate::support::play::shockland_pays_life_or_enters_tapped(
        "Stomping Ground",
        ["Mountain", "Forest"],
        "RG",
    );
}

#[test]
fn stomping_ground_put_onto_the_battlefield_tapped_stays_tapped() {
    crate::support::play::shockland_put_tapped_stays_tapped_when_paid("Stomping Ground");
}

#[test]
fn leyline_of_lifeforce_protects_both_players_creatures() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, zone_of},
        play::cast_card,
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    for controller in [0, 1] {
        let mut s = five_color_setup(&["Leyline of Lifeforce", "Gray Ogre", "Counterspell"]);
        s.force_permanent_on_battlefield(controller, "Leyline of Lifeforce");
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
        let creature = cast(&mut s, "Gray Ogre");
        s.pass_priority();
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(now(&s, creature))));
        settle(&mut s);
        assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
    }
}

#[test]
fn leyline_of_lifeforce_leaves_noncreature_spells_counterable() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{now, zone_of},
        play::{cast_card, target_opponent},
    };
    use managym::state::{player::ManaPayment, zone::ZoneType};

    let mut s = five_color_setup(&["Leyline of Lifeforce", "Lightning Bolt", "Counterspell"]);
    s.force_permanent_on_battlefield(0, "Leyline of Lifeforce");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(now(&s, bolt))));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 20);
}

/// Repeal returns a nonland permanent with mana value X and draws a card.
#[test]
fn repeal_bounces_a_permanent_with_mana_value_x() {
    use crate::support::inspect::{card_of, hand, zone_of};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Repeal", "Gray Ogre", "Plains"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Plains");
    let card = card_of(&s, ogre);
    let before = hand(&s, 0).len();
    cast(&mut s, "Repeal");
    choose_mode(&mut s, 3);
    crate::support::play::spend_colorless(&mut s);
    // The land (mana value 0) is not a legal target, so the Ogre is chosen for us.
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Repeal whose only target left the battlefield does not resolve: no draw.
#[test]
fn repeal_fizzles_without_drawing_when_its_target_is_gone() {
    use crate::support::inspect::{card_of, hand, zone_of};
    use crate::support::play::{move_and_settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Repeal", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    let before = hand(&s, 0).len();
    cast(&mut s, "Repeal");
    choose_mode(&mut s, 3);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    move_and_settle(&mut s, card, ZoneType::Exile);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn leyline_of_the_void_exiles_opponent_cards_but_not_your_own() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::bolt,
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Leyline of the Void", "Gray Ogre", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Leyline of the Void");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs_card = card_of(&s, theirs);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine_card = card_of(&s, mine);
    bolt(&mut s, theirs);
    assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Exile));
    bolt(&mut s, mine);
    assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Graveyard));
}

/// Ruling 2024-09-20: Leyline of the Void exiles only cards, so a token that
/// dies still ceases to exist as usual.
#[test]
fn leyline_of_the_void_lets_an_opponents_token_die() {
    use crate::support::{
        inspect::permanent_named,
        play::{bolt, cast, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Leyline of the Void", "Glimmerlight", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(1, "Leyline of the Void");
    s.set_player_mana_pool(0, "2");
    cast(&mut s, "Glimmerlight");
    settle(&mut s);
    let token = permanent_named(&s, "Glimmer Token");
    bolt(&mut s, token);
    assert!(s.game().state.permanents[token].is_none(), "the token died");
    // Only the spent Lightning Bolt is exiled; the token leaves no card.
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
}

/// XMage `LeylineOfTheVoidTest.testMorbidAbility`: a creature exiled instead
/// of dying did not die, so morbid stays off at the end step.
/// XMage `testMorbidAbilityWithAwakeningZoneTokens`: a token still dies
/// (CR 704.5d), so morbid turns on.
#[test]
fn leyline_of_the_void_only_enables_morbid_for_creatures_that_die() {
    use crate::support::{
        inspect::{counters_of, permanent_named},
        play::{bolt, cast},
    };
    use managym::{flow::turn::StepKind, state::permanent::CounterKind};
    for token in [false, true] {
        let mut s = five_color_setup(&[
            "Leyline of the Void",
            "Cackling Prowler",
            "Gray Ogre",
            "Glimmerlight",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(1, "Leyline of the Void");
        let prowler = s.force_permanent_on_battlefield(0, "Cackling Prowler");
        let victim = if token {
            s.set_player_mana_pool(0, "2");
            cast(&mut s, "Glimmerlight");
            settle(&mut s);
            permanent_named(&s, "Glimmer Token")
        } else {
            s.force_permanent_on_battlefield(0, "Gray Ogre")
        };
        bolt(&mut s, victim);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        let counters = counters_of(&s, prowler, CounterKind::PlusOnePlusOne);
        assert_eq!(counters, i32::from(token), "token: {token}");
    }
}

/// Ruling 2024-09-20: an ability that checks for a discard still triggers
/// when Leyline of the Void exiles the card instead of binning it.
#[test]
fn leyline_of_the_void_still_lets_discard_triggers_fire() {
    use crate::support::{
        inspect::zone_of,
        play::{choose, settle},
    };
    use managym::state::{game_object::PlayerId, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Leyline of the Void",
        "Marauding Mako",
        "Gray Ogre",
        "Hostile Investigator",
    ]);
    s.force_permanent_on_battlefield(0, "Leyline of the Void");
    let mako = s.force_permanent_on_battlefield(1, "Marauding Mako");
    let card = crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    s.set_player_mana_pool(0, "3B");
    crate::support::play::cast(&mut s, "Hostile Investigator");
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    choose(&mut s, |a| {
        matches!(
            a,
            managym::agent::action::Action::ChooseTarget {
                target: managym::state::game_object::Target::Player(PlayerId(1)),
                ..
            }
        )
    });
    settle(&mut s);
    let _ = card;
    assert_eq!(
        zone_of(&s, card),
        Some(ZoneType::Exile),
        "the discard was exiled"
    );
    assert_eq!(
        crate::support::inspect::counters(&s, mako),
        1,
        "the discard trigger fired"
    );
}
