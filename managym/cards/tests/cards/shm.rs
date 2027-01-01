//! Tests for cards filed in `src/shm.rs`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup},
    play::{activate, settle},
};
use managym::agent::observation::{Observation, PermanentData};

/// The first ability makes a green-white Elf Warrior; the second copies each
/// creature token its controller has, and only tokens.
#[test]
fn rhys_the_redeemed_makes_elf_warriors_and_copies_each_creature_token() {
    let mut s = five_color_setup(&["Rhys the Redeemed", "Gray Ogre"]);
    let rhys = s.force_permanent_on_battlefield(0, "Rhys the Redeemed");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, rhys);
    activate(&mut s, rhys, 0);
    settle(&mut s);
    let elves = s.battlefield_permanents_named(0, "Elf Warrior Token");
    assert_eq!(elves.len(), 1);
    let elf = s.game().state.permanents[elves[0]].as_ref().unwrap().object;
    let colors = s.game().characteristics(elves[0]).colors.len();
    assert!(!s.game().state[elf].is_card());
    assert_eq!(colors, 2);

    s.game_mut().state.permanents[rhys].as_mut().unwrap().tapped = false;
    activate(&mut s, rhys, 1);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Elf Warrior Token").len(),
        2
    );
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Rhys the Redeemed").len(),
        1
    );
}

#[test]
fn wilt_leaf_liege_enters_on_opposing_discard_and_both_anthems_apply() {
    use crate::support::{
        game::move_from_library,
        inspect::zone_of,
        play::{cast, pass_until, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Wilt-Leaf Liege",
        "Tinybones, Bauble Burglar",
        "Dryad Militant",
        "Seize the Spoils",
    ]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let tiny = s.force_permanent_on_battlefield(0, "Tinybones, Bauble Burglar");
    clear_summoning_sickness(&mut s, tiny);
    let dryad = s.force_permanent_on_battlefield(1, "Dryad Militant");
    let liege = move_from_library(&mut s, 1, "Wilt-Leaf Liege", ZoneType::Hand);
    activate(&mut s, tiny, 0);
    pass_until(&mut s, ActionSpaceKind::Discard);
    select_card(&mut s, liege);
    assert_eq!(zone_of(&s, liege), Some(ZoneType::Battlefield));
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "Tinybones triggered on the discard"
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, liege), Some(ZoneType::Battlefield));
    assert_eq!(s.game().characteristics(dryad).pt(), (4, 3));

    let mine = crate::support::game::move_to_hand(&mut s, "Wilt-Leaf Liege");
    cast(&mut s, "Seize the Spoils");
    select_card(&mut s, mine);
    settle(&mut s);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
}

#[test]
fn wilt_leaf_stays_in_the_graveyard_after_looting_or_cleanup() {
    use crate::support::{
        game::move_to_hand,
        inspect::zone_of,
        play::{cast, pass_until, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    for cleanup in [false, true] {
        let mut s = five_color_setup(&["Wilt-Leaf Liege", "Dreadwing Scavenger"]);
        let liege = move_to_hand(&mut s, "Wilt-Leaf Liege");
        if cleanup {
            for _ in 0..7 {
                move_to_hand(&mut s, "Forest");
            }
            s.advance_to_active_step(0, managym::flow::turn::StepKind::Cleanup);
        } else {
            s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
            cast(&mut s, "Dreadwing Scavenger");
            pass_until(&mut s, ActionSpaceKind::Discard);
        }
        select_card(&mut s, liege);
        assert_eq!(zone_of(&s, liege), Some(ZoneType::Graveyard));
    }
}

#[test]
fn wilt_leaf_enters_when_paying_an_opponents_ward_discard() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent, zone_of},
        play::{cast, select_card},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Wilt-Leaf Liege", "Scavenger Regent", "Lightning Bolt"]);
    let dragon = s.force_permanent_on_battlefield(1, "Scavenger Regent");
    let liege = move_to_hand(&mut s, "Wilt-Leaf Liege");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(dragon)));
    s.pass_priority();
    s.pass_priority();
    select_card(&mut s, liege);
    settle(&mut s);
    assert_eq!(zone_of(&s, liege), Some(ZoneType::Battlefield));
    assert_eq!(permanent(&s, dragon).damage, 3);
}

#[test]
fn dawnglow_infusion_counts_colors_in_the_whole_payment_as_one_life_gain() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters, top_spell},
        play::{cast, choose_mode, resolve_top},
    };
    use managym::state::mana::Mana;

    for (pool, life) in [("GGGRR", 24), ("GWWRR", 28)] {
        let mut s = five_color_unfunded_setup(&["Dawnglow Infusion", "Ajani's Pridemate"]);
        let pridemate = s.force_permanent_on_battlefield(0, "Ajani's Pridemate");
        s.set_player_mana_pool(0, pool);
        cast(&mut s, "Dawnglow Infusion");
        choose_mode(&mut s, 4);
        assert_eq!(top_spell(&s).x, 4);
        assert_eq!(top_spell(&s).spent.amounts(), Mana::parse(pool).mana);
        resolve_top(&mut s);
        s.assert_life(0, life);
        settle(&mut s);
        assert_eq!(
            counters(&s, pridemate),
            1,
            "one life-gain trigger for {pool}"
        );
    }
}

#[test]
fn cr_707_10_dawnglow_infusion_copy_spent_no_mana() {
    use crate::support::{
        inspect::counters,
        play::{cast, choose_mode, resolve_top, spend_named},
    };
    use managym::state::stack_object::StackObject;

    let mut s = five_color_setup(&["Dawnglow Infusion", "Fork", "Ajani's Pridemate"]);
    let pridemate = s.force_permanent_on_battlefield(0, "Ajani's Pridemate");
    s.set_player_mana_pool(0, "GW");
    cast(&mut s, "Dawnglow Infusion");
    choose_mode(&mut s, 1);
    if matches!(
        s.game()
            .state
            .suspended_decision
            .as_ref()
            .map(|pending| &pending.decision),
        Some(managym::flow::decision::Decision::ManaSpend { .. })
    ) {
        spend_named(&mut s, |label| label.starts_with("Spend {G}"));
    }
    let original = s.game().state.stack_objects.last().unwrap().as_target();

    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Fork");
    assert!(s.choose_target(original));
    resolve_top(&mut s);
    let [StackObject::Spell(infusion), StackObject::Spell(copy)] =
        s.game().state.stack_objects.as_slice()
    else {
        panic!("expected Dawnglow Infusion and its copy");
    };
    assert_eq!(infusion.spent.total(), 2);
    assert_eq!(copy.x, 1);
    assert!(copy.spent.mana().is_empty());

    resolve_top(&mut s);
    s.assert_life(0, 20);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "no life-gain trigger for the copy"
    );
    resolve_top(&mut s);
    s.assert_life(0, 22);
    settle(&mut s);
    assert_eq!(counters(&s, pridemate), 1);
}

#[test]
fn wilt_leaf_lieges_owner_chooses_between_discard_replacements() {
    use crate::support::{
        game::move_from_library,
        inspect::zone_of,
        play::{choose_mode, pass_until, select_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = five_color_setup(&[
        "Wilt-Leaf Liege",
        "Necrodominance",
        "Tinybones, Bauble Burglar",
    ]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let tiny = s.force_permanent_on_battlefield(0, "Tinybones, Bauble Burglar");
    clear_summoning_sickness(&mut s, tiny);
    s.force_permanent_on_battlefield(1, "Necrodominance");
    let liege = move_from_library(&mut s, 1, "Wilt-Leaf Liege", ZoneType::Hand);
    activate(&mut s, tiny, 0);
    pass_until(&mut s, ActionSpaceKind::Discard);
    select_card(&mut s, liege);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.action_space().actions.len(), 2);
    assert_eq!(zone_of(&s, liege), Some(ZoneType::Hand));

    let destinations = [0, 1].map(|mode| {
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        settle(&mut branch);
        zone_of(&branch, liege).unwrap()
    });
    assert!(destinations.contains(&ZoneType::Battlefield));
    assert!(destinations.contains(&ZoneType::Exile));
}

/// Bidding starts with the caster and goes around until everyone passes in a
/// row: paying resets the round, so a player who passed may pay later. Rats
/// arrive only at the end, for every player at once (rulings 4 and 5).
#[test]
fn plague_of_vermin_bids_until_a_full_round_passes() {
    use crate::support::play::{cast, resolve_top};

    for (bids, rats) in [
        (&[2, 0, 0][..], [2, 0]),
        (&[0, 3, 4, 0, 0], [4, 3]),
        (&[0, 0], [0, 0]),
    ] {
        let mut s = five_color_setup(&["Plague of Vermin"]);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        cast(&mut s, "Plague of Vermin");
        resolve_top(&mut s);
        assert_plague_bids(&mut s, bids, rats);
    }
}

#[test]
fn plague_of_vermin_cast_with_flash_on_opponents_turn_starts_bidding_with_controller() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, castable, resolve_top},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, player::ManaPayment},
    };

    let mut s = five_color_unfunded_setup(&["Plague of Vermin", "High Fae Trickster"]);
    let spell = move_to_hand(&mut s, "Plague of Vermin");
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "6B");
    assert!(!castable(&mut s, spell), "sorcery timing without Trickster");
    s.force_permanent_on_battlefield(0, "High Fae Trickster");
    cast_card(&mut s, spell);
    resolve_top(&mut s);

    assert_eq!(s.active_player(), 1);
    assert_plague_bids(&mut s, &[2, 3, 0, 0], [2, 3]);
}

fn assert_plague_bids(s: &mut crate::support::game::Scenario, bids: &[u32], rats: [usize; 2]) {
    use crate::support::play::pay_life;
    use managym::state::game_object::PlayerId;

    for (turn, &bid) in bids.iter().enumerate() {
        assert_eq!(s.action_space().player, Some(PlayerId(turn % 2)));
        for seat in 0..2 {
            assert!(s.battlefield_permanents_named(seat, "Rat Token").is_empty());
        }
        pay_life(s, bid);
    }
    settle(s);
    for (seat, count) in rats.into_iter().enumerate() {
        assert_eq!(
            s.battlefield_permanents_named(seat, "Rat Token").len(),
            count
        );
        assert_eq!(s.life(seat), 20 - count as i32);
    }
}

/// CR 119.8: a player whose life total can't change can't pay life, so the
/// only offer is 0; the other player may still pay. A fork taken in the middle
/// of the bid finishes with the same Rats as the original.
#[test]
fn plague_of_vermin_locked_bidder_pays_zero_and_forks_mid_bid() {
    use crate::support::play::{cast, pay_life, resolve_top};
    use managym::state::effect::{Affected, EffectDuration, Modification};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Plague of Vermin"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Player(PlayerId(0))],
        Modification::LifeTotalCantChange,
        EffectDuration::UntilYourNextTurn,
    );
    cast(&mut s, "Plague of Vermin");
    resolve_top(&mut s);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    let offers = s.game().semantic_decision_frame().unwrap().offers;
    assert!(
        offers
            .iter()
            .all(|o| !o.label.starts_with("Pay") || o.label == "Pay 0 life"),
        "a locked life total offers no payment"
    );
    pay_life(&mut s, 0);
    pay_life(&mut s, 3);

    let mut fork = s.clone();
    for branch in [&mut s, &mut fork] {
        pay_life(branch, 0);
        pay_life(branch, 0);
        settle(branch);
        assert_eq!(branch.battlefield_permanents_named(0, "Rat Token").len(), 0);
        assert_eq!(branch.battlefield_permanents_named(1, "Rat Token").len(), 3);
        assert_eq!((branch.life(0), branch.life(1)), (20, 17));
    }
}

/// A bid may not exceed the bidder's life total (CR 119.4): at 3 life the
/// largest offer is 3, and a bidder who already holds 1 less is offered less.
#[test]
fn plague_of_vermin_bid_is_capped_at_the_bidders_life_total() {
    use crate::support::play::{cast, pay_life, resolve_top};
    use managym::state::game_object::PlayerId;

    let mut s = five_color_setup(&["Plague of Vermin"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_set_life(PlayerId(0), 3);
    cast(&mut s, "Plague of Vermin");
    resolve_top(&mut s);
    let largest = |s: &crate::support::game::Scenario| {
        s.game()
            .semantic_decision_frame()
            .unwrap()
            .offers
            .iter()
            .filter_map(|o| {
                o.label
                    .strip_prefix("Pay ")?
                    .strip_suffix(" life")?
                    .parse::<u32>()
                    .ok()
            })
            .max()
    };
    assert_eq!(largest(&s), Some(3), "capped at the caster's 3 life");
    pay_life(&mut s, 2);
    pay_life(&mut s, 0);
    assert_eq!(largest(&s), Some(1), "only 1 life left to bid");
}

/// Devoted Druid taps for green, and its -1/-1 counter cost untaps it.
#[test]
fn devoted_druid_untaps_by_taking_a_minus_one_counter() {
    use crate::support::game::five_color_setup;
    use crate::support::{
        game::ready,
        inspect::{counters_of, tapped},
        play::{activate, choose, settle},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Devoted Druid"]);
    let druid = s.force_permanent_on_battlefield(0, "Devoted Druid");
    ready(&mut s, "Devoted Druid");
    s.allow_priority_floats();
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::TapForMana { permanent, .. } if *permanent == druid),
    );
    assert!(tapped(&s, druid));
    activate(&mut s, druid, 0);
    settle(&mut s);
    assert!(!tapped(&s, druid));
    assert_eq!(counters_of(&s, druid, CounterKind::MinusOneMinusOne), 1);
}

/// The -1/-1 counter is a cost, so a Druid that already has one dies to 0
/// toughness before the untap half resolves (it never untaps).
#[test]
fn devoted_druid_with_a_counter_dies_as_the_cost_is_paid() {
    use crate::support::{game::ready, inspect::zone_of};
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Devoted Druid"]);
    let druid = s.force_permanent_on_battlefield(0, "Devoted Druid");
    ready(&mut s, "Devoted Druid");
    crate::support::game::set_counters(&mut s, druid, CounterKind::MinusOneMinusOne, 1);
    s.game_mut().state.permanents[druid]
        .as_mut()
        .unwrap()
        .tapped = true;
    let object = crate::support::inspect::card_of(&s, druid);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, druid, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
}

/// Manamorphose adds two mana of any colors and draws a card.
#[test]
fn manamorphose_draws_a_card() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Manamorphose"]);
    let before = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Manamorphose");
    settle(&mut s);
    // The spell leaves the hand and its draw replaces it.
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 1);
}

/// The colors are chosen before the draw: while the first color choice is
/// pending the card has not been drawn yet.
#[test]
fn manamorphose_chooses_colors_before_drawing() {
    use crate::support::play::cast;
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Manamorphose"]);
    let before = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Manamorphose");
    let mut choice_before_draw = false;
    for _ in 0..100 {
        if s.game().state.stack_objects.is_empty() && s.zone_size(0, ZoneType::Hand) > before {
            break;
        }
        let picks_color = s.game().state.suspended_decision.is_some();
        if picks_color && s.zone_size(0, ZoneType::Hand) == before {
            choice_before_draw = true;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. } | Action::Decline { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    assert!(choice_before_draw, "a color choice precedes the draw");
}

/// Faerie Macabre is a flying creature whose discard ability works from hand.
#[test]
fn faerie_macabre_discards_itself_to_exile_graveyard_cards() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::can_activate_card,
    };

    let mut s = five_color_setup(&["Faerie Macabre"]);
    let card = move_to_hand(&mut s, "Faerie Macabre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate_card(&s, card));
}

/// The two targets may be cards in different graveyards.
#[test]
fn faerie_macabre_exiles_cards_from_two_graveyards() {
    use crate::support::{
        game::{move_from_library, move_to_hand},
        inspect::{now, zone_of},
        play::{activate_card, settle},
    };
    use managym::state::{target::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Faerie Macabre", "Gray Ogre"]);
    let mine = move_from_library(&mut s, 0, "Gray Ogre", ZoneType::Graveyard);
    let theirs = move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Graveyard);
    let card = move_to_hand(&mut s, "Faerie Macabre");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_card(&mut s, card, 0);
    assert!(s.choose_target(Target::GraveyardCard(mine)));
    assert!(s.choose_target(Target::GraveyardCard(theirs)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, mine)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, theirs)), Some(ZoneType::Exile));
}

fn observed_permanent<'a>(rows: &'a [PermanentData], name: &str) -> &'a PermanentData {
    rows.iter()
        .find(|p| p.characteristics.name == name)
        .unwrap()
}

fn set_chosen_color(
    s: &mut crate::support::game::Scenario,
    source: managym::state::game_object::PermanentId,
    color: managym::state::mana::Color,
) {
    use managym::state::permanent::ValueChoice;
    s.game_mut().state.permanents[source]
        .as_mut()
        .unwrap()
        .chosen = Some(ValueChoice::Color(color).into());
}

/// A normally colorless permanent becomes only the new color, a token is
/// colored, and a card keeps the color after changing zones (a new object
/// the effect applies to from scratch).
#[test]
fn painters_servant_makes_colorless_things_only_the_new_color() {
    use crate::support::game::move_to_hand;
    use managym::state::{mana::Color, zone::ZoneType};

    let mut s = five_color_setup(&["Painter's Servant", "Rhys the Redeemed", "Gray Ogre"]);
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    let land = s.force_permanent_on_battlefield(1, "Mountain");
    let rhys = s.force_permanent_on_battlefield(0, "Rhys the Redeemed");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    clear_summoning_sickness(&mut s, rhys);
    activate(&mut s, rhys, 0);
    settle(&mut s);
    set_chosen_color(&mut s, servant, Color::Blue);
    s.game_mut().scenario_refresh_priority().unwrap();

    assert_eq!(
        s.game().characteristics(land).colors,
        [Color::Blue].into(),
        "colorless land"
    );
    let token = s.battlefield_permanents_named(0, "Elf Warrior Token")[0];
    assert!(
        s.game()
            .characteristics(token)
            .colors
            .contains(&Color::Blue),
        "token"
    );

    let hand_colors = |s: &crate::support::game::Scenario| {
        Observation::new(s.game(), [])
            .agent_cards
            .iter()
            .find(|card| card.name == "Gray Ogre")
            .map(|card| (card.zone, card.colors.clone()))
    };
    let expected = Some(vec!["Blue".to_string(), "Red".to_string()]);
    assert_eq!(hand_colors(&s), Some((ZoneType::Hand, expected.clone())));
    let ogre = crate::support::inspect::now(&s, ogre);
    s.game_mut().move_object(ogre, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(hand_colors(&s), Some((ZoneType::Graveyard, expected)));
}

/// Painter's Servant adds its chosen color to every permanent (keeping the
/// colors it has, CR 613.1e) and to itself, and stops when it leaves.
#[test]
fn painters_servant_adds_its_chosen_color_to_permanents_and_leaves_with_it() {
    use crate::support::inspect::card_of;
    use managym::state::{mana::Color, zone::ZoneType};
    let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    set_chosen_color(&mut s, servant, Color::Blue);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(
        s.game().characteristics(ogre).colors,
        [Color::Red, Color::Blue].into()
    );
    assert_eq!(
        s.game().characteristics(servant).colors,
        [Color::Blue].into()
    );

    let object = card_of(&s, servant);
    s.game_mut().move_object(object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert_eq!(s.game().characteristics(ogre).colors, [Color::Red].into());
}

/// Cards outside the battlefield are the chosen color too: a prohibition on
/// casting blue spells stops a red spell in hand, and only while the Servant
/// is out (CR 611.3a).
#[test]
fn painters_servant_colors_cards_in_hand_for_cast_prohibitions() {
    use crate::support::{game::move_to_hand, inspect::card_of, play::castable_with_pool};
    use managym::state::{
        ability::Actor, card::StaticAbility, effect::Modification, mana::Color,
        predicate::CardPredicate, zone::ZoneType,
    };
    let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre", "Rolling Thunder"]);
    let warden = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let warden_card = card_of(&s, warden);
    s.game_mut().state[warden_card].statics = vec![StaticAbility::PlayerHas {
        who: Actor::Opponent,
        modification: Box::new(Modification::CantCast(Box::new(
            CardPredicate::default()
                .with(|fields| fields.colors_any = [Color::Blue].into_iter().collect()),
        ))),
        condition: None,
        enchanted: false,
    }];
    let thunder = move_to_hand(&mut s, "Rolling Thunder");
    assert!(castable_with_pool(&mut s, "1RR", thunder));

    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    set_chosen_color(&mut s, servant, Color::Blue);
    assert!(!castable_with_pool(&mut s, "1RR", thunder));

    let observation = Observation::new(s.game(), []);
    let hand_card = observation
        .agent_cards
        .iter()
        .find(|card| card.zone == ZoneType::Hand)
        .expect("Rolling Thunder in hand");
    assert_eq!(
        hand_card.colors.as_deref(),
        Some(["Blue".to_string(), "Red".to_string()].as_slice())
    );

    let object = card_of(&s, servant);
    s.game_mut().move_object(object, ZoneType::Graveyard);
    assert!(castable_with_pool(&mut s, "1RR", thunder));
    let observation = Observation::new(s.game(), []);
    assert!(observation
        .agent_cards
        .iter()
        .all(|card| card.colors.is_none()));
}

/// Two Servants each add their own chosen color. A later-layer ability loss
/// (Layer 6) does not undo the Layer 5 addition (CR 613.6), so both persist.
#[test]
fn painters_servant_stacks_and_survives_later_layer_ability_loss() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{effect::Modification, mana::Color};
    let mut s = five_color_setup(&["Painter's Servant", "Painter's Servant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let blue = s.force_permanent_on_battlefield(0, "Painter's Servant");
    let green = s.force_permanent_on_battlefield(0, "Painter's Servant");
    for (id, color) in [(blue, Color::Blue), (green, Color::Green)] {
        set_chosen_color(&mut s, id, color);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let has = |s: &crate::support::game::Scenario, id, color| {
        s.game().characteristics(id).colors.contains(&color)
    };
    assert!(has(&s, ogre, Color::Blue) && has(&s, ogre, Color::Green) && has(&s, ogre, Color::Red));

    until_end_of_turn(&mut s, blue, Modification::LoseAllAbilities);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        has(&s, ogre, Color::Blue),
        "Layer 6 loss keeps the Layer 5 color"
    );
    assert!(has(&s, ogre, Color::Green) && has(&s, ogre, Color::Red));
    let observed = Observation::new(s.game(), []);
    let painted = observed_permanent(&observed.opponent_permanents, "Gray Ogre");
    assert_eq!(painted.color_sources, ["Painter's Servant"]);
}

#[test]
fn painters_servant_color_loses_to_a_later_set_colors_effect() {
    use crate::support::game::until_end_of_turn;
    use managym::state::{effect::Modification, mana::Color};
    let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    set_chosen_color(&mut s, servant, Color::Blue);
    until_end_of_turn(&mut s, ogre, Modification::SetColors([Color::Green].into()));
    s.game_mut().scenario_refresh_priority().unwrap();
    let observed = Observation::new(s.game(), []);
    let painted = observed_permanent(&observed.opponent_permanents, "Gray Ogre");
    assert!(painted.color_sources.is_empty());
    let colors = s.game().characteristics(ogre).colors.clone();
    assert!(colors.contains(&Color::Green));
    assert!(
        !colors.contains(&Color::Blue),
        "a later Layer 5 set-colors effect overwrites the earlier Servant color (CR 613.7): {colors:?}"
    );
}

#[test]
fn painter_is_superseded_by_a_static_setting_the_same_color_or_colorless() {
    use crate::support::inspect::card_of;
    use managym::state::{game_object::AttachmentTarget, mana::Color};

    for (host, aura, expected) in [
        ("Mountain", "Shimmerwilds Growth", vec!["Blue"]),
        ("Gray Ogre", "Noggle the Mind", vec![]),
    ] {
        let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre", aura]);
        let target = s.force_permanent_on_battlefield(0, host);
        let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
        set_chosen_color(&mut s, servant, Color::Blue);
        let object = card_of(&s, target);
        let attachment = s.force_permanent_on_battlefield(0, aura);
        s.game_mut().state.permanents[attachment]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(object));
        if aura == "Shimmerwilds Growth" {
            set_chosen_color(&mut s, attachment, Color::Blue);
        }
        s.game_mut().scenario_refresh_priority().unwrap();

        let observed = Observation::new(s.game(), []);
        let mut permanent = observed_permanent(&observed.agent_permanents, host).clone();
        let wire = serde_json::to_value(&permanent).unwrap();
        assert_eq!(wire["colors"], serde_json::json!(expected));
        assert_eq!(wire["color_sources"], serde_json::json!([aura]));

        permanent.colors = None;
        let wire = serde_json::to_value(&permanent).unwrap();
        assert!(wire.get("color_sources").is_none());
    }
}

#[test]
fn painter_scoped_static_and_record_from_the_same_source_have_distinct_provenance() {
    use crate::support::{game::until_end_of_turn, inspect::card_of};
    use managym::state::{
        card::{StaticAbility, StaticScope},
        effect::{EffectDuration, Modification},
        game_object::PlayerId,
        mana::Color,
    };
    let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre"]);
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let source = card_of(&s, servant);
    let blue = [Color::Blue];
    s.game_mut().state[source].statics = vec![StaticAbility::continuous(
        StaticScope::This,
        None,
        vec![Modification::AddColors(blue.into())],
    )];
    let target = s.game().affected_permanent(ogre).unwrap();
    s.game_mut().apply_continuous(
        Some(source),
        PlayerId(0),
        [target],
        Modification::AddColors(blue.into()),
        EffectDuration::EndOfTurn,
    );
    s.game_mut().scenario_refresh_priority().unwrap();

    let observed = Observation::new(s.game(), []);
    assert_eq!(
        s.game().characteristics(servant).color_origins,
        [managym::state::ability::AbilityOrigin::Own]
    );
    assert_eq!(
        observed_permanent(&observed.agent_permanents, "Painter's Servant").color_sources,
        ["Painter's Servant"]
    );
    let other = observed_permanent(&observed.agent_permanents, "Gray Ogre");
    assert_eq!(other.colors.as_ref().unwrap(), &["Blue", "Red"]);
    assert!(other.color_sources.is_empty());

    // Setting the same color still supersedes the static.
    until_end_of_turn(
        &mut s,
        servant,
        Modification::SetColors([Color::Blue].into()),
    );
    s.game_mut().scenario_refresh_priority().unwrap();
    let observed = Observation::new(s.game(), []);
    assert!(observed
        .agent_permanents
        .iter()
        .all(|p| p.color_sources.is_empty()));
}

/// XMage #6487: a spell on the stack is the chosen color only while the
/// Servant is out; with it gone in response, the spell is its printed red
/// again (CR 611.3a).
#[test]
fn painters_servant_spell_on_the_stack_loses_its_color_when_the_servant_leaves() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::card_of,
        play::{cast, cast_card, choose_entry_value, resolve_top, target_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Painter's Servant", "Lightning Bolt", "Raging Goblin"]);
    s.force_permanent_on_battlefield(0, "Mountain");
    s.force_permanent_on_battlefield(0, "Raging Goblin");
    s.set_player_mana_pool(0, "2");
    cast(&mut s, "Painter's Servant");
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Blue");
    settle(&mut s);
    let servant = s.battlefield_permanents_named(0, "Painter's Servant")[0];
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    let observed: Observation =
        managym::agent::observation_json::parse(&Observation::new(s.game(), []).to_json()).unwrap();
    for name in ["Mountain", "Raging Goblin", "Painter's Servant"] {
        let permanent = observed_permanent(&observed.agent_permanents, name);
        assert_eq!(permanent.color_sources, ["Painter's Servant"]);
    }
    let hand = observed
        .agent_cards
        .iter()
        .find(|card| card.name == "Lightning Bolt")
        .unwrap();
    assert_eq!(hand.color_sources, ["Painter's Servant"]);
    cast_card(&mut s, bolt);
    target_opponent(&mut s);

    let stacked: Observation =
        managym::agent::observation_json::parse(&Observation::new(s.game(), []).to_json()).unwrap();
    assert_eq!(stacked.stack_objects.len(), 1);
    let spell = &stacked.stack_objects[0];
    assert_eq!(spell.colors.as_ref().unwrap(), &["Blue", "Red"]);
    assert_eq!(spell.color_sources, ["Painter's Servant"]);

    let object = card_of(&s, servant);
    s.game_mut().move_object(object, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    let after = Observation::new(s.game(), []);
    assert_eq!(after.stack_objects[0].colors, None);
    assert!(after.stack_objects[0].color_sources.is_empty());
    assert!(after
        .agent_permanents
        .iter()
        .chain(&after.opponent_permanents)
        .all(|p| p.color_sources.is_empty()));
    assert!(after
        .agent_cards
        .iter()
        .chain(&after.opponent_cards)
        .all(|c| c.color_sources.is_empty()));
}

/// Ruling: Blossombind stops the -1/-1 counter cost, so a tapped Devoted
/// Druid enchanted by it cannot untap itself (CR 122.6, 118.3).
#[test]
fn devoted_druid_cannot_untap_under_blossombind() {
    use crate::support::{
        game::{force_new_card_in_hand, ready},
        inspect::{can_activate, counters_of, tapped},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup(&["Devoted Druid", "Blossombind"]);
    let druid = s.force_permanent_on_battlefield(0, "Devoted Druid");
    ready(&mut s, "Devoted Druid");
    let aura = force_new_card_in_hand(&mut s, 0, "Blossombind");
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(druid)));
    resolve_everything(&mut s);
    assert!(tapped(&s, druid));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, druid), "the counter cost cannot be paid");
    assert_eq!(counters_of(&s, druid, CounterKind::MinusOneMinusOne), 0);
}

/// CR 613.6: a Servant that loses its abilities still paints hand cards, and
/// the opponent's hidden hand shows no colors to the viewer.
#[test]
fn painters_servant_keeps_hand_colors_after_ability_loss_and_hides_the_opponents() {
    use crate::support::game::{force_new_card_in_hand, until_end_of_turn};
    use managym::state::{effect::Modification, mana::Color, zone::ZoneType};

    let mut s = five_color_setup(&["Painter's Servant", "Gray Ogre"]);
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    set_chosen_color(&mut s, servant, Color::Blue);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    until_end_of_turn(&mut s, servant, Modification::LoseAllAbilities);
    s.game_mut().scenario_refresh_priority().unwrap();
    let observation = Observation::new(s.game(), []);
    let mine: Vec<_> = observation
        .agent_cards
        .iter()
        .filter(|card| card.zone == ZoneType::Hand)
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(
        mine[0].colors.as_deref(),
        Some(["Blue".to_string(), "Red".to_string()].as_slice())
    );
    assert!(observation
        .opponent_cards
        .iter()
        .all(|card| card.zone != ZoneType::Hand || card.colors.is_none()));
}

/// CR 702.16b, 613.1e: Painter's Servant makes a red Lightning Bolt blue as it
/// is cast, so a creature with protection from blue is no longer a legal
/// target, and is again once the Servant is gone.
#[test]
fn painters_servant_makes_a_spell_a_source_of_the_chosen_color_for_protection() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{card_of, offered_targets},
        play::cast_card,
    };
    use managym::state::{
        card::{SourceQuality, StaticAbility},
        game_object::Target,
        mana::Color,
    };
    for painted in [false, true] {
        let mut s = five_color_setup(&["Painter's Servant", "Lightning Bolt", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre_card = card_of(&s, ogre);
        s.game_mut().state[ogre_card]
            .statics
            .push(StaticAbility::Protection(SourceQuality::Color(Color::Blue)));
        if painted {
            let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
            set_chosen_color(&mut s, servant, Color::Blue);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "R");
        cast_card(&mut s, bolt);
        assert_eq!(
            offered_targets(&s).contains(&Target::Permanent(ogre)),
            !painted
        );
    }
}

#[test]
fn painters_servant_colors_both_players_cards_until_it_leaves() {
    use crate::support::{
        game::{move_from_library, pin_library_top},
        inspect::card_of,
    };
    use managym::state::{game_object::PlayerId, mana::Color, zone::ZoneType};

    let mut s = five_color_setup(&["Painter's Servant", "Melek, Izzet Paragon", "Gray Ogre"]);
    let ogres = [0, 1].map(|player| {
        s.force_permanent_on_battlefield(player, "Melek, Izzet Paragon");
        let ogre = s.force_permanent_on_battlefield(player, "Gray Ogre");
        move_from_library(&mut s, player, "Gray Ogre", ZoneType::Hand);
        move_from_library(&mut s, player, "Gray Ogre", ZoneType::Graveyard);
        pin_library_top(&mut s, player, &["Gray Ogre"]);
        ogre
    });
    let servant = s.force_permanent_on_battlefield(0, "Painter's Servant");
    set_chosen_color(&mut s, servant, Color::Blue);
    for painted in [true, false] {
        if !painted {
            let object = card_of(&s, servant);
            s.game_mut().move_object(object, ZoneType::Graveyard);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        for (player, ogre) in ogres.iter().enumerate() {
            let colors = s.game().characteristics(*ogre).colors.clone();
            assert!(colors.contains(&Color::Red));
            assert_eq!(colors.contains(&Color::Blue), painted);
            let seen = Observation::for_player(s.game(), PlayerId(player));
            for zone in [ZoneType::Hand, ZoneType::Graveyard, ZoneType::Library] {
                let card = seen
                    .agent_cards
                    .iter()
                    .find(|c| c.name == "Gray Ogre" && c.zone == zone)
                    .unwrap();
                assert_eq!(
                    card.colors,
                    painted.then(|| vec!["Blue".to_string(), "Red".to_string()])
                );
            }
        }
    }
}

#[test]
fn crucible_kitchen_finks_gains_life_again_when_persist_returns_it() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::permanent_of;
    use crate::support::play::{cast, pay_rest, settle};

    let mut s = five_color_setup(&["Kitchen Finks", "Pyroclasm"]);
    let card = cast(&mut s, "Kitchen Finks");
    pay_rest(&mut s);
    settle(&mut s);
    s.assert_life(0, 22);
    cast(&mut s, "Pyroclasm");
    settle(&mut s);
    s.assert_life(0, 24);
    assert_eq!(
        s.game()
            .characteristics(permanent_of(&s, card).unwrap())
            .pt(),
        (2, 1)
    );
}

#[test]
fn crucible_kitchen_finks_persists_when_destroyed_as_an_enchantment() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use crate::support::inspect::{card_of, permanent_of};
    use crate::support::play::{cast, settle};
    use managym::state::{card::CardType, effect::Modification, game_object::Target};

    let mut s = five_color_setup(&["Kitchen Finks", "Disenchant"]);
    let finks = s.force_permanent_on_battlefield(0, "Kitchen Finks");
    let card = card_of(&s, finks);
    until_end_of_turn(
        &mut s,
        finks,
        Modification::SetTypes {
            types: vec![CardType::Enchantment],
            subtypes: Default::default(),
        },
    );
    cast(&mut s, "Disenchant");
    assert!(s.choose_target(Target::Permanent(finks)));
    settle(&mut s);
    assert_eq!(
        s.game()
            .characteristics(permanent_of(&s, card).unwrap())
            .pt(),
        (2, 1)
    );
}

#[test]
fn crucible_duplicate_persist_triggers_only_return_kitchen_finks_once() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use crate::support::play::{cast, pay_rest, resolve_top, settle};
    use managym::state::{ability::TriggeredAbility, effect::Modification};

    let mut s = five_color_setup(&["Kitchen Finks", "Pyroclasm"]);
    let finks = s.force_permanent_on_battlefield(0, "Kitchen Finks");
    until_end_of_turn(
        &mut s,
        finks,
        Modification::GrantTriggered(Box::new(TriggeredAbility::persist())),
    );
    cast(&mut s, "Pyroclasm");
    pay_rest(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind == managym::agent::action::ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Kitchen Finks").len(), 1);
    s.assert_life(0, 22);
}

#[test]
fn crucible_persist_returns_the_nonactive_players_finks_first() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, pay_rest, resolve_top, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Kitchen Finks", "Pyroclasm"]);
    let active = s.force_permanent_on_battlefield(0, "Kitchen Finks");
    let nonactive = s.force_permanent_on_battlefield(1, "Kitchen Finks");
    let active = card_of(&s, active);
    let nonactive = card_of(&s, nonactive);
    cast(&mut s, "Pyroclasm");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, nonactive), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, active), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, active), Some(ZoneType::Battlefield));
}

/// Elsewhere Flask (CR 305.7, CR 611.2c): each land its controller has when
/// the ability resolves becomes the chosen basic type — losing its other
/// land types and abilities — until end of turn.
#[test]
fn elsewhere_flask_turns_each_land_you_control_into_the_chosen_basic_until_end_of_turn() {
    use crate::support::{game::five_color_setup, play::choose_entry_value};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Elsewhere Flask", "Island", "Forest", "Plains"]);
    let island = s.force_permanent_on_battlefield(0, "Island");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Plains");
    let flask = s.force_permanent_on_battlefield(0, "Elsewhere Flask");
    activate(&mut s, flask, 0);
    crate::support::play::resolve_top(&mut s);
    choose_entry_value(&mut s, "Swamp");
    settle(&mut s);
    for land in [island, forest] {
        let view = s.game().characteristics(land);
        assert!(view.has_subtype("Swamp"));
        assert!(!view.has_subtype("Island") && !view.has_subtype("Forest"));
    }
    assert!(s.game().characteristics(theirs).has_subtype("Plains"));
    s.advance_to_step(StepKind::Cleanup);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(s.game().characteristics(island).has_subtype("Island"));
    assert!(s.game().characteristics(forest).has_subtype("Forest"));
}

/// Elsewhere Flask on a nonbasic utility land: Mutavault loses its animation
/// ability and becomes a Swamp (CR 305.7); a land that enters afterwards is
/// outside the affected set (CR 611.2c).
#[test]
fn elsewhere_flask_strips_mutavaults_ability_but_not_later_lands() {
    use crate::support::{
        inspect::can_activate,
        play::{choose_entry_value, resolve_top},
    };
    let mut s = five_color_setup(&["Elsewhere Flask", "Mutavault", "Forest"]);
    let vault = s.force_permanent_on_battlefield(0, "Mutavault");
    let flask = s.force_permanent_on_battlefield(0, "Elsewhere Flask");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.set_player_mana_pool(0, "1");
    assert!(
        can_activate(&s, vault),
        "Mutavault animates before the Flask"
    );
    activate(&mut s, flask, 0);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Swamp");
    settle(&mut s);
    assert!(s.game().characteristics(vault).has_subtype("Swamp"));
    s.set_player_mana_pool(0, "1");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, vault), "the animation ability is gone");
    let later = s.force_permanent_on_battlefield(0, "Forest");
    assert!(s.game().characteristics(later).has_subtype("Forest"));
    assert!(!s.game().characteristics(later).has_subtype("Swamp"));
}

/// Ruling 2008-05-01: becoming a Swamp changes the land type only; the land
/// keeps its name (CR 305.7).
#[test]
fn elsewhere_flask_keeps_each_land_name() {
    use crate::support::play::{choose_entry_value, resolve_top};
    let mut s = five_color_setup(&["Elsewhere Flask", "Island"]);
    let island = s.force_permanent_on_battlefield(0, "Island");
    let flask = s.force_permanent_on_battlefield(0, "Elsewhere Flask");
    activate(&mut s, flask, 0);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Swamp");
    settle(&mut s);
    assert!(s.game().characteristics(island).has_subtype("Swamp"));
    assert_eq!(s.battlefield_permanents_named(0, "Island"), vec![island]);
    assert!(!s.game().characteristics(island).name_set);
}

mod woodfall_primus {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, permanent_of},
        play::{bolt, enter_until_target, settle},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};

    /// The ETB destroys a noncreature permanent only (creatures are not
    /// offered), and persist returns Primus once with a -1/-1 counter.
    #[test]
    fn destroys_a_noncreature_permanent_and_persists_once() {
        let mut s = five_color_setup(&["Woodfall Primus", "Gray Ogre", "Forest", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let land = s.force_permanent_on_battlefield(1, "Forest");
        let primus = enter_until_target(&mut s, "Woodfall Primus");
        assert!(!s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(land)));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
        let id = s.battlefield_permanents_named(0, "Woodfall Primus")[0];
        bolt(&mut s, id);
        settle(&mut s);
        bolt(&mut s, id);
        settle(&mut s);
        let back = permanent_of(&s, crate::support::inspect::now(&s, primus)).expect("persisted");
        assert_eq!(counters_of(&s, back, CounterKind::MinusOneMinusOne), 1);
    }
}

/// CR 608.2b, 608.2h. Oracle rules out damage when the sole artifact target is illegal.
#[test]
fn smash_to_smithereens_checks_the_artifact_then_uses_its_last_controller() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{card_of, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Smash to Smithereens", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let card = card_of(&s, ring);
    cast(&mut s, "Smash to Smithereens");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    let mut gone = s.clone();
    move_card(&mut gone, card, ZoneType::Hand);
    settle(&mut gone);
    assert_eq!(gone.life(1), 20);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 17);
}

/// CR 605.3c: a Sunken Ruins's fee may be paid with another Ruins's output, so
/// Swamp + two Ruins pay {1}{B}{B}, while two Ruins alone cannot start the chain.
#[test]
fn sunken_ruins_chain_through_a_second_ruins() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::castable,
    };
    use managym::state::player::ManaPayment;

    for (extra, expected) in [
        (Some("Swamp"), true),
        (Some("Mountain"), false),
        (None, false),
    ] {
        let mut s = five_color_unfunded_setup(&["Sunken Ruins", "Sunken Ruins", "Phyrexian Arena"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Sunken Ruins");
        s.force_permanent_on_battlefield(0, "Sunken Ruins");
        if let Some(land) = extra {
            s.force_permanent_on_battlefield(0, land);
        }
        let arena = move_to_hand(&mut s, "Phyrexian Arena");
        assert_eq!(castable(&mut s, arena), expected, "{extra:?} + two Ruins");
    }
}

/// CR 605.3c: Sunken Ruins's {U/B} filter must be paid by another source, and
/// its two mana then pay a {B}{B} cost whichever color paid the fee.
#[test]
fn sunken_ruins_filters_hybrid_fee_into_two_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::castable,
    };
    use managym::state::player::ManaPayment;

    for (basic, expected) in [("Swamp", true), ("Island", true), ("Mountain", false)] {
        let mut s = five_color_unfunded_setup(&["Sunken Ruins", basic, "Timeline Culler"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Sunken Ruins");
        let culler = move_to_hand(&mut s, "Timeline Culler");
        assert!(!castable(&mut s, culler), "Ruins alone pays {{C}}");
        s.force_permanent_on_battlefield(0, basic);
        assert_eq!(castable(&mut s, culler), expected, "{basic} + Ruins for BB");
    }
}

mod murderous_redcap {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{counters_of, permanent_of, zone_of},
        play::{bolt, cast, pass_until, pay_rest, resolve_top, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    /// The enter trigger deals damage equal to its power to any target.
    #[test]
    fn enters_dealing_its_power_to_any_target() {
        let mut s = five_color_setup(&["Murderous Redcap"]);
        cast(&mut s, "Murderous Redcap");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 18);
    }

    /// Persist returns it once with a -1/-1 counter (so the ETB reads power 1),
    /// and the second death sticks.
    #[test]
    fn persists_once_with_a_minus_counter_and_then_stays_dead() {
        let mut s = five_color_setup(&["Murderous Redcap", "Lightning Bolt"]);
        let redcap = s.force_permanent_on_battlefield(0, "Murderous Redcap");
        let card = crate::support::inspect::card_of(&s, redcap);
        bolt(&mut s, redcap);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 19);
        let back = permanent_of(&s, card).expect("persisted");
        assert_eq!(counters_of(&s, back, CounterKind::MinusOneMinusOne), 1);
        assert_eq!(s.game().characteristics(back).pt(), (1, 1));
        bolt(&mut s, back);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );
        assert!(permanent_of(&s, card).is_none());
    }

    /// Ruling 2008-05-01: with the enter trigger on the stack, killing the
    /// Redcap does not shrink the damage; it uses the power it last had (2),
    /// not the 1/1 that persist returns.
    #[test]
    fn damage_uses_last_known_power_when_it_dies_in_response() {
        let mut s = five_color_setup(&["Murderous Redcap", "Lightning Bolt"]);
        cast(&mut s, "Murderous Redcap");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let redcap = crate::support::inspect::permanent_named(&s, "Murderous Redcap");
        bolt(&mut s, redcap);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        // 2 from the original (last-known power) trigger, 1 from the persisted copy.
        s.assert_life(1, 17);
    }

    /// A creature that already carries a -1/-1 counter does not persist.
    #[test]
    fn a_minus_counter_stops_persist() {
        let mut s = five_color_setup(&["Murderous Redcap", "Lightning Bolt"]);
        let redcap = s.force_permanent_on_battlefield(0, "Murderous Redcap");
        let card = crate::support::inspect::card_of(&s, redcap);
        set_counters(&mut s, redcap, CounterKind::MinusOneMinusOne, 1);
        bolt(&mut s, redcap);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, crate::support::inspect::now(&s, card)),
            Some(ZoneType::Graveyard)
        );
    }
}

#[test]
fn wurmcoil_lifelink_precedes_kitchen_finks_persist_and_entry() {
    use crate::support::{
        game::{clear_summoning_sickness, response_priority_setup},
        inspect::{card_of, permanent_of, zone_of},
        play::{attack_with, pass_until, resolve_top},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = response_priority_setup(&["Kitchen Finks", "Wurmcoil Engine"]);
    let wurm = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    let finks = s.force_permanent_on_battlefield(1, "Kitchen Finks");
    let card = card_of(&s, finks);
    clear_summoning_sickness(&mut s, wurm);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, wurm);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::CombatDamage);
    s.assert_life(0, 26);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    let returned = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(returned).pt(), (2, 1));
    s.assert_life(1, 20);
    resolve_top(&mut s);
    s.assert_life(1, 22);
}
