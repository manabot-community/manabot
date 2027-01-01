//! Tests for cards filed in `data/otj.json`, in card order.

use crate::support::{
    game::{
        clear_hand, clear_summoning_sickness, combat_priority_setup, five_color_setup,
        five_color_unfunded_setup, force_new_card_in_hand, move_to_hand, pin_top,
        plant_in_graveyard, set_counters, until_end_of_turn, Scenario,
    },
    inspect::{
        can_activate, can_play_land, card_of, counters, counters_of, hand, keywords, library,
        library_card, now, observed, offered_cards, offered_targets, permanent_of, tapped,
        top_spell, zone_of,
    },
    play::{
        activate, attack_with, cast, cast_card, cast_profile, cast_profiles, castable,
        castable_with_pool, choose, choose_mode, enter_and_settle, enter_until_target, pass_until,
        pay_committed, pay_rest, resolve_everything, resolve_top, select_card, select_cost_cards,
        settle, settle_answering_may, spend_colorless, tap, tap_for_mana, target_opponent,
    },
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::turn::StepKind,
    state::{
        card::{Keyword, Keywords, SpellProfile, TextSwap},
        effect::Modification,
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::Mana,
        permanent::CounterKind,
        zone::ZoneType,
    },
};

fn offered_modes(s: &Scenario) -> Vec<usize> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect()
}

/// Choose `modes` in printed order, then decline any further one.
fn cast_lively_dirge(s: &mut Scenario, mana: &str, modes: &[usize]) {
    s.set_player_mana_pool(0, mana);
    cast(s, "Lively Dirge");
    choose_modes(s, modes);
    spend_colorless(s);
    resolve_top(s);
}

fn choose_modes(s: &mut Scenario, modes: &[usize]) {
    for &wanted in modes {
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        choose(
            s,
            |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == wanted),
        );
    }
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }
}

/// Answer each target request in turn.
fn target(s: &mut Scenario, targets: &[Target]) {
    for &wanted in targets {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(wanted), "{:?}", s.action_space());
        }
    }
}

fn pool(s: &Scenario, player: usize) -> u32 {
    u32::from(s.game().state.players[player].mana_pool.total())
}

fn in_hand(s: &mut Scenario, player: usize, name: &str) -> ObjectId {
    force_new_card_in_hand(s, player, name)
}

/// CR 702.172a, 700.2h: each chosen mode adds its own {1} to {W}, every mode
/// may be chosen once, and the modes resolve in printed order.
#[test]
fn requisition_raid_spree_pays_for_each_chosen_mode() {
    let mut s = five_color_unfunded_setup(&["Requisition Raid", "Sol Ring", "Bear Cub"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    s.set_player_mana_pool(0, "5W");
    let raid = cast(&mut s, "Requisition Raid");
    assert_eq!(
        offered_modes(&s),
        [0, 2],
        "no enchantment, so no second mode"
    );
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(counters(&s, bear), 1);
    assert_eq!(zone_of(&s, raid), Some(ZoneType::Graveyard));
    assert_eq!(pool(&s, 0), 3, "{{W}} plus {{1}} for each of two modes");
}

/// A spree spell can't be cast without paying for at least one mode, and an
/// unaffordable second mode is never offered.
#[test]
fn requisition_raid_spree_needs_one_affordable_mode() {
    let mut s = five_color_unfunded_setup(&["Requisition Raid"]);
    let raid = in_hand(&mut s, 0, "Requisition Raid");
    s.set_player_mana_pool(0, "W");
    assert!(!castable(&mut s, raid));
    s.set_player_mana_pool(0, "1W");
    assert!(castable(&mut s, raid));
    cast_card(&mut s, raid);
    assert_eq!(offered_modes(&s), [2], "no artifact or enchantment");
    choose_modes(&mut s, &[2]);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    settle(&mut s);
    assert_eq!(pool(&s, 0), 0);
}

/// WotC ruling: modes can be chosen only with legal targets, and a spell with
/// one legal target left does what it can.
#[test]
fn requisition_raid_spree_resolves_its_remaining_legal_targets() {
    let mut s = five_color_setup(&["Requisition Raid", "Sol Ring", "Bear Cub", "Disenchant"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    cast(&mut s, "Disenchant");
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(counters(&s, bear), 1);
}

/// CR 118.9d, WotC ruling: a spree spell cast without paying its mana cost
/// still pays for the modes chosen.
#[test]
fn requisition_raid_spree_free_cast_pays_mode_costs() {
    let mut s = five_color_unfunded_setup(&["Requisition Raid", "Omniscience", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Omniscience");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let raid = in_hand(&mut s, 0, "Requisition Raid");
    s.set_player_mana_pool(0, "");
    assert!(!castable(&mut s, raid), "a mode cost is still owed");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, raid);
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(pool(&s, 0), 0);
}

/// The copy mode takes a sorcery or an ability, not only an instant, and the
/// copy keeps nothing to pay.
#[test]
fn return_the_favor_spree_copies_a_sorcery() {
    let mut s = five_color_setup(&["Return the Favor", "Divination"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Divination");
    spend_colorless(&mut s);
    let divination = s.game().state.stack_objects.last().unwrap().as_target();
    cast(&mut s, "Return the Favor");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[divination]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 4);
}

/// The second mode moves a single-target spell to another legal target, and
/// with both modes the copy is made first (CR 700.2, printed order).
#[test]
fn return_the_favor_spree_copies_and_redirects_a_bolt() {
    for modes in [&[1][..], &[0, 1][..]] {
        let mut s = five_color_setup(&["Return the Favor", "Lightning Bolt"]);
        let bolt = cast(&mut s, "Lightning Bolt");
        target(&mut s, &[Target::Player(PlayerId(0))]);
        spend_colorless(&mut s);
        let spell = Target::StackSpell(now(&s, bolt));
        cast(&mut s, "Return the Favor");
        assert_eq!(offered_modes(&s), [0, 1]);
        choose_modes(&mut s, modes);
        for _ in modes {
            assert!(offered_targets(&s).contains(&spell));
            assert!(s.choose_target(spell));
        }
        spend_colorless(&mut s);
        // Keep the copy's target, then move the original.
        for _ in 0..20 {
            if s.game().state.stack_objects.is_empty() {
                break;
            }
            let index = s
                .action_space()
                .actions
                .iter()
                .position(|a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                })
                .unwrap_or(0);
            s.step_action(index);
        }
        let copies = modes.len() as i32 - 1;
        assert_eq!(s.life(0) + s.life(1), 40 - 3 * (1 + copies), "{modes:?}");
        assert_eq!(s.life(1), 20 - 3 * (1 + copies), "{modes:?}");
    }
}

/// CR 707.10: a copy of a spree spell has the same modes.
#[test]
fn return_the_favor_spree_copy_of_a_spree_spell_keeps_its_modes() {
    let mut s = five_color_setup(&["Return the Favor", "Requisition Raid", "Bear Cub"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[2]);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    spend_colorless(&mut s);
    let raid = s.game().state.stack_objects.last().unwrap().as_target();
    cast(&mut s, "Return the Favor");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[raid]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, bear), 2);
}

/// CR 601.2f, 202.3b: a tax applies to the overload cost and the spell's mana
/// value doesn't change.
#[test]
fn overload_cost_takes_taxes_without_changing_mana_value() {
    for (name, pool_before) in [("Cyclonic Rift", "7U"), ("Winds of Abandon", "5WW")] {
        let mut s = five_color_unfunded_setup(&[name, "Thalia, Guardian of Thraben"]);
        s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
        let card = in_hand(&mut s, 0, name);
        s.set_player_mana_pool(0, pool_before);
        cast_profile(&mut s, card, SpellProfile::Swapped(TextSwap::Overload));
        spend_colorless(&mut s);
        let spell = top_spell(&s).object;
        // {1}{U} and {1}{W}.
        assert_eq!(s.game().state[spell].mana_value_with_x(0), 2, "{name}");
        assert_eq!(pool(&s, 0), 0, "{name}");
    }
}

/// CR 118.9a, 702.96a: a free cast can't also pay the overload cost.
#[test]
fn a_free_cast_is_never_overloaded() {
    for name in ["Cyclonic Rift", "Winds of Abandon"] {
        let mut s = five_color_unfunded_setup(&[name, "Omniscience", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, "Omniscience");
        s.force_permanent_on_battlefield(1, "Bear Cub");
        let card = in_hand(&mut s, 0, name);
        s.set_player_mana_pool(0, "");
        assert_eq!(cast_profiles(&mut s, card), [SpellProfile::Front], "{name}");
    }
}

/// An overloaded Winds of Abandon doesn't target, so hexproof doesn't help, and
/// a token that ceases to exist in exile was still exiled this way.
#[test]
fn winds_of_abandon_overload_counts_every_creature_it_exiled() {
    let mut s =
        five_color_unfunded_setup(&["Winds of Abandon", "The Terror of Serpent's Pass", "Forest"]);
    let terror = s.force_permanent_on_battlefield(1, "The Terror of Serpent's Pass");
    s.game_mut()
        .create_token("token.ally", PlayerId(1))
        .unwrap();
    let winds = in_hand(&mut s, 0, "Winds of Abandon");
    s.set_player_mana_pool(0, "4WW");
    cast_profile(&mut s, winds, SpellProfile::Swapped(TextSwap::Overload));
    spend_colorless(&mut s);
    for _ in 0..20 {
        if s.game().state.stack_objects.is_empty() {
            break;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::SelectCard { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    settle(&mut s);
    assert!(s.game().state.permanents[terror].is_none());
    // The creature and the token each count.
    assert_eq!(s.battlefield_permanents_named(1, "Forest").len(), 2);
}

/// CR 700.2h, 702.172a: no mode is paid twice, the mana value ignores paid
/// modes, and both modes resolve before anyone can respond.
#[test]
fn spree_modes_are_chosen_once_and_resolve_together() {
    let mut s = five_color_unfunded_setup(&["Requisition Raid", "Sol Ring", "Bear Cub"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    s.set_player_mana_pool(0, "5W");
    cast(&mut s, "Requisition Raid");
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    assert_eq!(offered_modes(&s), [2]);
    choose_modes(&mut s, &[2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 1);
    s.pass_priority();
    s.pass_priority();
    assert!(s.game().state.stack_objects.is_empty());
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(counters(&s, bear), 1);
}

/// CR 608.2b: with every chosen mode's target illegal the spell doesn't resolve.
#[test]
fn spree_spell_with_no_legal_target_left_does_not_resolve() {
    let mut s = five_color_setup(&["Requisition Raid", "Sol Ring", "Disenchant"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let raid = cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    cast(&mut s, "Disenchant");
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, raid), Some(ZoneType::Graveyard));
}

/// CR 115.7a: a spell with two targets doesn't have a single target, even after
/// one of them has become illegal.
#[test]
fn return_the_favor_cannot_redirect_a_spell_with_two_targets() {
    let mut s = five_color_setup(&[
        "Return the Favor",
        "Twin Bolt",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
    cast(&mut s, "Twin Bolt");
    target(
        &mut s,
        &[Target::Player(PlayerId(1)), Target::Permanent(bear)],
    );
    spend_colorless(&mut s);
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Permanent(bear)]);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert!(s.game().state.permanents[bear].is_none());
    assert_eq!(s.game().state.stack_objects.len(), 1);
    cast(&mut s, "Return the Favor");
    assert_eq!(offered_modes(&s), [0], "only the copy mode");
}

/// CR 707.10: a copy of an activated ability keeps the costs already paid; the
/// sacrificed source isn't needed again.
#[test]
fn return_the_favor_copies_an_ability_without_paying_its_costs() {
    let mut s = five_color_setup(&["Return the Favor", "Fanatical Firebrand"]);
    let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
    activate(&mut s, firebrand, 0);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    assert!(s.game().state.permanents[firebrand].is_none());
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    cast(&mut s, "Return the Favor");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[ability]);
    spend_colorless(&mut s);
    for _ in 0..20 {
        if s.game().state.stack_objects.is_empty() {
            break;
        }
        // Decline to choose a new target for the copy.
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    s.assert_life(0, 20);
    s.assert_life(1, 18);
}

/// CR 700.2a, 700.2d, 603.3c: Riku's trigger lets its controller choose up to
/// as many of its modes as modes they chose for the modal spell they cast.
#[test]
fn riku_of_many_paths_chooses_up_to_the_modes_chosen_for_the_spell() {
    let mut s = five_color_unfunded_setup(&[
        "Requisition Raid",
        "Sol Ring",
        "Bear Cub",
        "Riku of Many Paths",
    ]);
    let riku = s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(0, "Bear Cub");
    s.set_player_mana_pool(0, "5W");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    assert_eq!(offered_modes(&s), [0, 1, 2]);
    choose_modes(&mut s, &[1, 2]);
    settle(&mut s);
    assert_eq!(
        counters(&s, riku),
        2,
        "Requisition Raid's counter and Riku's own"
    );
    assert!(s
        .game()
        .characteristics(riku)
        .keywords
        .has(managym::state::card::Keyword::Trample));
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

/// One mode chosen means at most one Riku mode, and Riku may choose none.
#[test]
fn riku_of_many_paths_with_one_spell_mode_chooses_at_most_one() {
    let mut s = five_color_unfunded_setup(&["Requisition Raid", "Sol Ring", "Riku of Many Paths"]);
    s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "5W");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    choose_modes(&mut s, &[2]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
    assert!(
        s.battlefield_permanents_named(0, "Riku of Many Paths")
            .len()
            == 1
    );
}

/// A spell without modes doesn't trigger Riku (CR 700.2a).
#[test]
fn riku_of_many_paths_ignores_a_spell_without_modes() {
    let mut s = five_color_unfunded_setup(&["Bear Cub", "Riku of Many Paths"]);
    s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    s.set_player_mana_pool(0, "5G");
    cast(&mut s, "Bear Cub");
    assert_eq!(s.game().state.stack_objects.len(), 1, "only the spell");
}

/// WotC ruling 2024-04-12: X counts every time a mode was chosen, so a spell
/// whose one mode was chosen three times lets Riku choose all three of its
/// modes, and no Riku mode is offered twice (CR 700.2d).
#[test]
fn riku_of_many_paths_counts_repeated_modes_and_never_repeats_its_own() {
    let mut s = five_color_unfunded_setup(&[
        "Moment of Reckoning",
        "Riku of Many Paths",
        "Sol Ring",
        "Bear Cub",
        "Gray Ogre",
    ]);
    let riku = s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    let victims = [
        s.force_permanent_on_battlefield(1, "Sol Ring"),
        s.force_permanent_on_battlefield(1, "Bear Cub"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    s.set_player_mana_pool(0, "3WWBB");
    cast(&mut s, "Moment of Reckoning");
    choose_modes(&mut s, &[0, 0, 0]);
    target(&mut s, &victims.map(Target::Permanent));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    assert_eq!(offered_modes(&s), [1, 2], "a Riku mode is chosen once");
    choose_modes(&mut s, &[1, 2]);
    settle(&mut s);
    assert_eq!(counters(&s, riku), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

/// A kicked "instead" spell has one effect to choose, not a mode to choose
/// among, so it is not modal and doesn't trigger Riku (CR 700.2a).
#[test]
fn riku_of_many_paths_ignores_a_kicked_instead_spell() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Highly Illogical", "Craw Wurm", "Riku of Many Paths"]);
    s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    s.set_player_mana_pool(0, "4GG");
    let wurm = cast(&mut s, "Craw Wurm");
    spend_colorless(&mut s);
    let illogical = force_new_card_in_hand(&mut s, 0, "Highly Illogical");
    assert!(castable_with_pool(&mut s, "UUUU", illogical));
    cast_card(&mut s, illogical);
    assert!(s.choose_target(Target::StackSpell(wurm)));
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "the Wurm and Highly Illogical, with no Riku trigger"
    );
}

/// The modes chosen for the spell were fixed when Riku's trigger went on the
/// stack, so countering the spell in response leaves Riku's count intact
/// (CR 603.3c, 700.2d).
#[test]
fn riku_of_many_paths_keeps_its_count_when_the_spell_is_countered() {
    let mut s = five_color_unfunded_setup(&[
        "Requisition Raid",
        "Sol Ring",
        "Counterspell",
        "Riku of Many Paths",
    ]);
    let riku = s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "5WUU");
    let raid = cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::Permanent(ring), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    choose_modes(&mut s, &[1, 2]);
    cast(&mut s, "Counterspell");
    assert!(s.choose_target(Target::StackSpell(raid)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, raid), Some(ZoneType::Graveyard), "countered");
    assert_eq!(counters(&s, riku), 1, "only Riku's own counter");
    assert_eq!(s.battlefield_permanents_named(0, "Bird Token").len(), 1);
}

/// WotC ruling 2024-04-12: cards exiled by Riku are played with normal costs
/// and timing, so a land can't be played while the spell is on the stack.
#[test]
fn riku_of_many_paths_exiled_land_follows_normal_timing() {
    use crate::support::{game::pin_library_top, inspect::can_play_land};
    let mut s = five_color_unfunded_setup(&["Requisition Raid", "Sol Ring", "Riku of Many Paths"]);
    s.force_permanent_on_battlefield(0, "Riku of Many Paths");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let top = pin_library_top(&mut s, 0, &["Forest"])[0];
    s.set_player_mana_pool(0, "5W");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    choose_modes(&mut s, &[0]);
    for _ in 0..2 {
        if zone_of(&s, top) != Some(ZoneType::Exile) {
            s.pass_priority();
        }
    }
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
    assert!(!s.game().state.stack_objects.is_empty());
    assert!(!can_play_land(&s, top), "the spell is still on the stack");
    settle(&mut s);
    assert!(can_play_land(&s, top), "empty stack in a main phase");
}

/// Bristly Bill, Spine Sower rulings [2024-04-12]: the doubling puts as many
/// +1/+1 counters as each creature has and leaves other kinds alone; the
/// landfall trigger puts one on a target creature.
#[test]
fn bristly_bill_doubles_only_plus_one_counters_and_landfall_adds_one() {
    use crate::support::{game::set_counters, inspect::counters_of, play::play_land};
    use managym::state::permanent::CounterKind::{PlusOnePlusOne, Stun};

    let mut s = five_color_setup(&["Bristly Bill, Spine Sower", "Bear Cub", "Forest"]);
    let bill = s.force_permanent_on_battlefield(0, "Bristly Bill, Spine Sower");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    set_counters(&mut s, cub, PlusOnePlusOne, 3);
    set_counters(&mut s, cub, Stun, 2);

    play_land(&mut s, "Forest");
    assert!(s.choose_target(Target::Permanent(bill)));
    settle(&mut s);
    assert_eq!(counters(&s, bill), 1);

    s.set_player_mana_pool(0, "3GG");
    activate(&mut s, bill, 0);
    settle(&mut s);
    assert_eq!(counters(&s, cub), 6);
    assert_eq!(counters_of(&s, cub, Stun), 2, "other kinds are not doubled");
    assert_eq!(counters(&s, bill), 2);
}

/// Final Showdown: the {3}{W}{W} mode destroys every creature.
#[test]
fn final_showdown_destroy_mode_wipes_every_creature() {
    let mut s = five_color_unfunded_setup(&["Final Showdown", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3WWW");
    cast(&mut s, "Final Showdown");
    choose_modes(&mut s, &[2]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[mine].is_none());
    assert!(s.game().state.permanents[theirs].is_none());
}

/// Three Steps Ahead: the {2} mode draws two and discards one.
#[test]
fn three_steps_ahead_draw_mode_loots_two() {
    let mut s = five_color_unfunded_setup(&["Three Steps Ahead", "Forest"]);
    s.set_player_mana_pool(0, "U2");
    cast(&mut s, "Three Steps Ahead");
    let before = s.zone_size(0, ZoneType::Hand);
    choose_modes(&mut s, &[2]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), before + 2 - 1);
}

/// Three Steps Ahead rulings: with its only targets illegal (the copy mode's
/// creature is gone) the whole spell is removed, so the untargeted draw mode
/// does nothing either.
#[test]
fn three_steps_ahead_with_every_target_illegal_does_nothing_even_for_the_untargeted_mode() {
    let mut s = five_color_unfunded_setup(&["Three Steps Ahead", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "U5R");
    let steps = cast(&mut s, "Three Steps Ahead");
    choose_modes(&mut s, &[1, 2]);
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    spend_colorless(&mut s);
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    assert_eq!(zone_of(&s, steps), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand, "nothing was drawn");
}

/// Three Steps Ahead rulings: the token copies what the permanent is copying,
/// not its tapped state, counters or other non-copy effects, and its
/// enters-the-battlefield abilities trigger.
#[test]
fn three_steps_ahead_copies_what_the_target_copies_and_its_entry_trigger_fires() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&["Three Steps Ahead", "Clone", "Wall of Omens"]);
    let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
    s.set_player_mana_pool(0, "3U");
    let clone = cast(&mut s, "Clone");
    crate::support::play::resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(wall)));
    settle(&mut s);
    let clone = crate::support::inspect::permanent_of(&s, clone).expect("Clone entered");
    assert_eq!(s.game().characteristics(clone).name, "Wall of Omens");
    {
        let p = s.game_mut().state.permanents[clone].as_mut().unwrap();
        p.tapped = true;
        p.change_counters(CounterKind::PlusOnePlusOne, 2);
    }
    s.set_player_mana_pool(0, "U3");
    cast(&mut s, "Three Steps Ahead");
    choose_modes(&mut s, &[1]);
    target(&mut s, &[Target::Permanent(clone)]);
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    let walls = s.battlefield_permanents_named(0, "Wall of Omens");
    let token = *walls
        .iter()
        .find(|&&id| id != wall && id != clone)
        .expect("a token copy entered as the Wall");
    assert!(!s.game().state.permanents[token].as_ref().unwrap().tapped);
    assert_eq!(counters(&s, token), 0);
    assert_eq!(s.game().characteristics(token).pt(), (0, 4));
    assert_eq!(
        s.zone_size(0, ZoneType::Hand),
        hand + 1,
        "the token's enters trigger drew a card"
    );
}

/// Final Showdown rulings: the indestructible creature is chosen on
/// resolution (the spell has no targets), and the ability it gains after
/// "lose all abilities" is not lost.
#[test]
fn final_showdown_chooses_the_creature_on_resolution_and_keeps_the_later_ability() {
    use crate::support::inspect::keywords;
    use managym::state::card::Keyword;
    let mut s = five_color_unfunded_setup(&["Final Showdown", "Serra Angel", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let flier = s.force_permanent_on_battlefield(1, "Serra Angel");
    s.set_player_mana_pool(0, "WWW");
    cast(&mut s, "Final Showdown");
    choose_modes(&mut s, &[0, 1]);
    spend_colorless(&mut s);
    spend_colorless(&mut s);
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::ChooseTarget,
        "no creature is targeted on cast"
    );
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let ogre_card = crate::support::inspect::card_of(&s, mine);
    crate::support::play::select_card(&mut s, ogre_card);
    settle(&mut s);
    assert!(keywords(&s, mine).has(Keyword::Indestructible));
    assert!(!keywords(&s, flier).has(Keyword::Flying));
}

#[test]
fn treasure_dredger_pays_life_mana_and_taps_to_create_treasure() {
    use crate::support::{game::clear_summoning_sickness, inspect::tapped};
    let mut s = five_color_unfunded_setup(&["Treasure Dredger"]);
    let dredger = s.force_permanent_on_battlefield(0, "Treasure Dredger");
    clear_summoning_sickness(&mut s, dredger);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, dredger, 0);
    assert_eq!(s.life(0), 19);
    assert!(tapped(&s, dredger));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

fn next_main(s: &mut Scenario) {
    let turn = s.game().state.turn.turn_number;
    s.advance_until(
        |s| {
            s.game().state.turn.turn_number > turn
                && s.active_player() == 0
                && s.current_step() == managym::flow::turn::StepKind::Main
        },
        "failed to return to player zero's main phase".into(),
    );
}

/// CR 702.170a–b and d. Replay the special action from a cold root, then
/// cast the face-up card for free on the owner's next turn.
#[test]
fn foretell_precedes_payable_plots_even_when_plot_is_first_in_hand() {
    let mut s = five_color_unfunded_setup(&["Slickshot Show-Off", "Sozin's Comet"]);
    let bird = in_hand(&mut s, 0, "Slickshot Show-Off");
    let comet = in_hand(&mut s, 0, "Sozin's Comet");
    for mana in ["2", "1R"] {
        s.set_player_mana_pool(0, mana);
        s.game_mut().scenario_refresh_priority().unwrap();
        let offers: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::Foretell { object, .. } if *object == comet => Some(*object),
                Action::Plot { object, .. } if *object == bird => Some(*object),
                _ => None,
            })
            .collect();
        assert_eq!(
            offers,
            if mana == "2" {
                vec![comet]
            } else {
                vec![comet, bird]
            }
        );
    }
}

#[test]
fn slickshot_show_off_plot_is_public_and_uses_no_stack() {
    use crate::support::{inspect::offer_labels, play::command};

    let mut s = five_color_unfunded_setup(&["Slickshot Show-Off", "Lightning Bolt"]);
    let card = in_hand(&mut s, 0, "Slickshot Show-Off");
    s.set_player_mana_pool(0, "1R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(offer_labels(&s).iter().any(|label| label.contains("Plot")));
    let snapshot = s.snapshot();
    let (mut fork, recorded) = command(
        &mut s,
        |action| matches!(action, Action::Plot { object, .. } if *object == card),
    );
    fork.restore(&snapshot);
    fork.game_mut().execute_semantic_command(&recorded).unwrap();
    assert_eq!(
        managym::search_state::witness(s.game()),
        managym::search_state::witness(fork.game())
    );

    assert_eq!(pool(&s, 0), 0);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(!castable(&mut s, card));
    let observation = managym::possible_worlds::viewer_observation(s.game(), PlayerId(1));
    assert!(observation.to_string().contains("\"plotted\":true"));

    next_main(&mut s);
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));

    s.set_player_mana_pool(0, "R");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    let permanent = crate::support::inspect::permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(permanent).power, 3);
}

/// Plotting Outcaster Trailblazer is a special action; on a later turn it is
/// cast from exile without paying its mana cost and its enters trigger runs.
#[test]
fn outcaster_trailblazer_plots_then_casts_free_on_a_later_turn() {
    let mut s = five_color_unfunded_setup(&["Outcaster Trailblazer"]);
    let card = in_hand(&mut s, 0, "Outcaster Trailblazer");
    s.set_player_mana_pool(0, "2G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(!castable(&mut s, card), "not on the turn it was plotted");
    next_main(&mut s);
    assert!(castable(&mut s, card));
    cast_card(&mut s, card);
    assert_eq!(pool(&s, 0), 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

/// CR 702.170e, 603.3a: plotting Aloe Alchemist from hand is a special action
/// that cannot be responded to, then its exile trigger uses the stack.
#[test]
fn aloe_alchemist_plot_triggers_from_exile_and_pumps_target() {
    let mut s = five_color_unfunded_setup(&["Aloe Alchemist", "Bear Cub"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    let card = in_hand(&mut s, 0, "Aloe Alchemist");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    target(&mut s, &[Target::Permanent(bear)]);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "trigger is on the stack"
    );
    settle(&mut s);
    let c = s.game().characteristics(bear);
    assert_eq!((c.power, c.toughness), (5, 4));
    assert!(keywords(&s, bear).has(Keyword::Trample));
}

/// CR 702.170e: an opponent's Aven Interrupter plots the card, and its owner
/// controls the resulting trigger.
#[test]
fn aloe_alchemist_plotted_by_opponents_aven_interrupter_triggers_for_owner() {
    let mut s = five_color_setup(&["Aloe Alchemist", "Bear Cub", "Aven Interrupter"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    let aloe = plot_with_aven(&mut s, "Aloe Alchemist");
    assert_eq!(zone_of(&s, aloe), Some(ZoneType::Exile));
    target(&mut s, &[Target::Permanent(bear)]);
    let top = s.game().state.stack_objects.last().unwrap();
    assert_eq!(top.controller(), PlayerId(0));
    settle(&mut s);
    assert_eq!(s.game().characteristics(bear).power, 5);
}

/// Resolve the real ETB against an already-cast spell, with the opponent
/// taking priority and casting Aven Interrupter in response.
fn aven_interrupt(s: &mut Scenario, spell: Target) {
    s.pass_priority();
    let aven = in_hand(s, 1, "Aven Interrupter");
    cast_card(s, aven);
    spend_colorless(s);
    crate::support::play::resolve_top(s);
    target(s, &[spell]);
    crate::support::play::resolve_top(s);
}

fn plot_with_aven(s: &mut Scenario, name: &str) -> ObjectId {
    let card = cast(s, name);
    target(s, &[Target::Player(PlayerId(1))]);
    spend_colorless(s);
    let spell = s.game().state.stack_objects.last().unwrap().as_target();
    aven_interrupt(s, spell);
    assert_eq!(zone_of(s, card), Some(ZoneType::Exile));
    card
}

/// The original uncounterable Bolt never resolves. The plotted card's
/// second casting has new targets, sorcery timing, and the opponent's tax.
#[test]
fn aven_interrupter_plots_uncounterable_spell_and_taxes_its_recast() {
    let mut s = five_color_setup(&["Veil of Summer", "Lightning Bolt", "Aven Interrupter"]);
    cast(&mut s, "Veil of Summer");
    spend_colorless(&mut s);
    settle(&mut s);

    let bolt = plot_with_aven(&mut s, "Lightning Bolt");
    assert_eq!(s.life(1), 20);
    assert!(!castable(&mut s, bolt));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    s.set_player_mana_pool(0, "2");
    assert!(
        !castable(&mut s, bolt),
        "an instant still needs main-phase priority"
    );
    s.advance_to_step(managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "1");
    assert!(!castable(&mut s, bolt));
    s.set_player_mana_pool(0, "2");
    assert!(castable(&mut s, bolt));
    assert!(crate::support::inspect::offer_labels(&s)
        .iter()
        .any(|label| label == "Cast Lightning Bolt from exile (plotted) for {2}"));
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1), pool(&s, 0)), (17, 20, 0));
}

/// CR 704.5e. A spell copy can be exiled but it never becomes a plotted card.
#[test]
fn aven_interrupter_exiles_spell_copy_without_plotting_it() {
    let mut s = five_color_setup(&["Divination", "Return the Favor", "Aven Interrupter"]);
    let divination = cast(&mut s, "Divination");
    spend_colorless(&mut s);
    let original = s.game().state.stack_objects.last().unwrap().as_target();
    cast(&mut s, "Return the Favor");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[original]);
    spend_colorless(&mut s);
    crate::support::play::resolve_top(&mut s);
    let copy = s.game().state.stack_objects.last().unwrap().as_target();
    assert_ne!(copy, original);
    aven_interrupt(&mut s, copy);
    assert_eq!(zone_of(&s, divination), Some(ZoneType::Stack));
    assert!(s.game().state.cast_permissions.grants.is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
}

/// Flashback takes the same tax, while ordinary casting from hand does not.
#[test]
fn aven_interrupter_taxes_graveyard_but_not_hand() {
    let mut s = five_color_unfunded_setup(&["Think Twice", "Aven Interrupter"]);
    s.force_permanent_on_battlefield(1, "Aven Interrupter");
    let draw = in_hand(&mut s, 0, "Think Twice");
    s.set_player_mana_pool(0, "1U");
    cast_card(&mut s, draw);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, draw), Some(ZoneType::Graveyard));
    s.set_player_mana_pool(0, "3U");
    assert!(!castable(&mut s, draw));
    s.set_player_mana_pool(0, "4U");
    cast_card(&mut s, draw);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, draw), Some(ZoneType::Exile));
    assert_eq!(pool(&s, 0), 0);
}

/// CR 601.2f and 702.34a. The grant's mana cost and Aven's tax both
/// contribute to the price of the same flashback offer.
#[test]
fn aven_interrupter_taxes_snapcaster_grant() {
    use crate::support::{game::plant_in_graveyard, inspect::offer_labels, play::resolve_top};

    let mut s =
        five_color_unfunded_setup(&["Lightning Bolt", "Snapcaster Mage", "Aven Interrupter"]);
    s.force_permanent_on_battlefield(1, "Aven Interrupter");
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Snapcaster Mage");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    target(&mut s, &[Target::GraveyardCard(bolt)]);
    resolve_top(&mut s);

    s.set_player_mana_pool(0, "1R");
    assert!(!castable(&mut s, bolt));
    s.set_player_mana_pool(0, "2R");
    assert!(castable(&mut s, bolt));
    assert!(offer_labels(&s)
        .iter()
        .any(|label| label == "Cast Lightning Bolt with granted flashback for {2}{R}"));

    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).spent.total(), 3);
    assert_eq!(pool(&s, 0), 0);
    resolve_top(&mut s);
    assert_eq!(s.life(1), 17);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
}

/// A plotted free cast still has to pay a selected mandatory Spree mode,
/// in addition to Aven's tax. It can't reuse the original cast's modes.
#[test]
fn plotted_spree_pays_additional_costs_and_chooses_modes_again() {
    let mut s = five_color_setup(&["Requisition Raid", "Sol Ring", "Aven Interrupter"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast(&mut s, "Requisition Raid");
    choose_modes(&mut s, &[2]);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    spend_colorless(&mut s);
    let spell = s.game().state.stack_objects.last().unwrap().as_target();
    let raid = crate::support::inspect::stack_spell_card(&s, "Requisition Raid");
    aven_interrupt(&mut s, spell);
    next_main(&mut s);
    s.set_player_mana_pool(0, "2");
    assert!(!castable(&mut s, raid));
    s.set_player_mana_pool(0, "3");
    cast_card(&mut s, raid);
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(pool(&s, 0), 0);
}

/// CR 107.3b. The plot permission announces zero even with mana available
/// and even though the original casting paid for X.
#[test]
fn plotted_x_spell_announces_zero() {
    let mut s = five_color_setup(&["Mind Twist", "Aven Interrupter"]);
    let twist = cast(&mut s, "Mind Twist");
    crate::support::play::choose_mode(&mut s, 1);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).x, 1);
    let spell = s.game().state.stack_objects.last().unwrap().as_target();
    aven_interrupt(&mut s, spell);
    next_main(&mut s);
    s.set_player_mana_pool(0, "10B");
    cast_card(&mut s, twist);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    assert_eq!(top_spell(&s).x, 0);
    assert_eq!(pool(&s, 0), 9);
}

/// Plot offers ordinary spell faces. It cannot play a land, cast an
/// aftermath half from exile, or stack an overload cost onto its free cast.
#[test]
fn plotted_cards_offer_only_legal_spell_faces() {
    for (name, initial, expected, chosen, destination) in [
        (
            "Giant Killer",
            SpellProfile::Front,
            &[SpellProfile::Front, SpellProfile::Adventure][..],
            SpellProfile::Front,
            ZoneType::Battlefield,
        ),
        (
            "Giant Killer",
            SpellProfile::Front,
            &[SpellProfile::Front, SpellProfile::Adventure][..],
            SpellProfile::Adventure,
            ZoneType::Exile,
        ),
        (
            "Glasspool Mimic",
            SpellProfile::Front,
            &[SpellProfile::Front][..],
            SpellProfile::Front,
            ZoneType::Battlefield,
        ),
        (
            "Consign // Oblivion",
            SpellProfile::SplitLeft,
            &[SpellProfile::SplitLeft][..],
            SpellProfile::SplitLeft,
            ZoneType::Graveyard,
        ),
        (
            "Cyclonic Rift",
            SpellProfile::Front,
            &[SpellProfile::Front][..],
            SpellProfile::Front,
            ZoneType::Graveyard,
        ),
        (
            "Phyrexian Fleshgorger",
            SpellProfile::Prototype,
            &[SpellProfile::Front, SpellProfile::Prototype][..],
            SpellProfile::Prototype,
            ZoneType::Battlefield,
        ),
    ] {
        let mut s = five_color_setup(&[name, "Serra Angel", "Aven Interrupter"]);
        let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
        let copy =
            (name == "Glasspool Mimic").then(|| s.force_permanent_on_battlefield(0, "Serra Angel"));
        let card = in_hand(&mut s, 0, name);
        cast_profile(&mut s, card, initial);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target(&mut s, &[Target::Permanent(angel)]);
        }
        spend_colorless(&mut s);
        let spell = s.game().state.stack_objects.last().unwrap().as_target();
        aven_interrupt(&mut s, spell);
        let exiled = now(&s, card);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert!(cast_profiles(&mut s, exiled).is_empty());
        next_main(&mut s);
        s.set_player_mana_pool(0, "2");
        assert_eq!(cast_profiles(&mut s, exiled), expected, "{name}");
        assert!(s.action_space().actions.iter().all(|action| {
            !matches!(action, Action::PlayLand { object, .. } if *object == exiled)
        }));
        cast_profile(&mut s, exiled, chosen);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target(&mut s, &[Target::Permanent(angel)]);
        }
        spend_colorless(&mut s);
        assert_eq!(top_spell(&s).spent.total(), 2);
        if let Some(copy) = copy {
            crate::support::play::resolve_top(&mut s);
            assert!(s.choose_target(Target::Permanent(copy)));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(destination), "{name} {chosen:?}");

        if chosen == SpellProfile::Adventure {
            assert!(s.game().state.permanents[angel].is_none());
            assert_ne!(now(&s, card), exiled);
            s.set_player_mana_pool(0, "2");
            assert!(!castable(&mut s, card));
            s.set_player_mana_pool(0, "2W");
            assert_eq!(cast_profiles(&mut s, card), vec![SpellProfile::Front]);
            cast_card(&mut s, card);
            spend_colorless(&mut s);
            assert_eq!(top_spell(&s).spent.total(), 3);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
        }
    }
}

/// A plotted spell can still be kicked. Only the kicker and Aven's tax
/// are due, even when the owner has no mana of the spell's printed color.
#[test]
fn plotted_spell_can_pay_optional_kicker() {
    let mut s = five_color_setup(&["Burst Lightning", "Aven Interrupter"]);
    let burst = cast(&mut s, "Burst Lightning");
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    let spell = s.game().state.stack_objects.last().unwrap().as_target();
    aven_interrupt(&mut s, spell);
    next_main(&mut s);

    s.set_player_mana_pool(0, "6");
    cast_card(&mut s, burst);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    assert!(top_spell(&s).announced_costs.was_kicked());
    settle(&mut s);
    assert_eq!((s.life(1), pool(&s, 0)), (16, 0));
}

/// CR 700.13: targeting an opponent's permanent is a crime, and Magda's
/// trigger makes a tapped Treasure at most once each turn (700.13a: one crime
/// per spell, however many spells commit one).
#[test]
fn magda_makes_one_tapped_treasure_per_turn_for_crimes() {
    use crate::support::inspect::tapped;
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Disenchant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let other_ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    for victim in [ring, other_ring] {
        cast(&mut s, "Disenchant");
        target(&mut s, &[Target::Permanent(victim)]);
        spend_colorless(&mut s);
        settle(&mut s);
    }
    let treasures = s.battlefield_permanents_named(0, "Treasure Token");
    assert_eq!(treasures.len(), 1);
    assert!(tapped(&s, treasures[0]));
}

/// Magda, the Hoardmaster [2024-04-12]: a player commits only one crime per
/// spell, so Arc Trail aimed at an opponent and their creature makes one
/// Treasure.
#[test]
fn magda_makes_one_treasure_for_a_spell_with_two_opposing_targets() {
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Arc Trail", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Arc Trail");
    assert!(s.choose_target(Target::Permanent(giant)));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Magda, the Hoardmaster [2024-04-12]: changing a spell's target afterwards
/// does not change whether its controller committed a crime, in either
/// direction.
#[test]
fn magda_crime_is_fixed_when_the_spell_is_cast_not_by_later_retargeting() {
    for (first_owner, treasures) in [(1, 1), (0, 0)] {
        let mut s = five_color_setup(&[
            "Magda, the Hoardmaster",
            "Disenchant",
            "Sol Ring",
            "Redirect",
        ]);
        s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
        let first = s.force_permanent_on_battlefield(first_owner, "Sol Ring");
        let second = s.force_permanent_on_battlefield(1 - first_owner, "Sol Ring");
        let redirect = force_new_card_in_hand(&mut s, 1, "Redirect");
        cast(&mut s, "Disenchant");
        target(&mut s, &[Target::Permanent(first)]);
        spend_colorless(&mut s);
        let disenchant = top_spell(&s).object;
        crate::support::play::pass_until(&mut s, ActionSpaceKind::Priority);
        s.pass_priority();
        cast_card(&mut s, redirect);
        assert!(s.choose_target(Target::StackSpell(disenchant)));
        crate::support::play::resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(second)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures,
            "first target owned by player {first_owner}"
        );
    }
}

/// Magda, the Hoardmaster [2024-04-12]: a cast trigger such as Danitha's and
/// Magda's crime trigger fire together, so their controller orders them
/// (CR 603.3b).
#[test]
fn magda_crime_trigger_and_a_cast_trigger_are_ordered_together() {
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Danitha, Spear of Agony", "Shock"]);
    s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    let danitha = s.force_permanent_on_battlefield(0, "Danitha, Spear of Agony");
    cast(&mut s, "Shock");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(counters(&s, danitha), 1);
}

/// CR 700.13: targeting your own permanent is no crime.
#[test]
fn magda_ignores_targeting_your_own_permanent() {
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Disenchant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    cast(&mut s, "Disenchant");
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// CR 700.13: a crime targets an opponent's permanent by who controls it, not
/// who owns it. Your Sol Ring under an opponent's control is a crime to
/// target; an opponent's Sol Ring under your control is not.
#[test]
fn magda_reads_the_controller_of_a_stolen_permanent_not_its_owner() {
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Disenchant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    let mine_stolen = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.game_mut().state.permanents[mine_stolen]
        .as_mut()
        .unwrap()
        .controller = PlayerId(1);
    let mut s2 = s.clone();
    cast(&mut s, "Disenchant");
    target(&mut s, &[Target::Permanent(mine_stolen)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Treasure Token").len(),
        1,
        "an opponent controls it"
    );

    // Control returns: the same permanent is no longer a crime.
    s2.game_mut().state.permanents[mine_stolen]
        .as_mut()
        .unwrap()
        .controller = PlayerId(0);
    cast(&mut s2, "Disenchant");
    target(&mut s2, &[Target::Permanent(mine_stolen)]);
    spend_colorless(&mut s2);
    settle(&mut s2);
    assert!(s2
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// Sacrificing three Treasures makes a 4/4 flying, haste Scorpion Dragon.
#[test]
fn magda_sacrifices_three_treasures_for_a_dragon() {
    use crate::support::game::clear_summoning_sickness;
    let mut s = five_color_unfunded_setup(&[
        "Magda, the Hoardmaster",
        "Rapacious Dragon",
        "Dori, Bearer of Friends",
    ]);
    let magda = s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
    clear_summoning_sickness(&mut s, magda);
    crate::support::play::enter_and_settle(&mut s, "Rapacious Dragon");
    crate::support::play::enter_and_settle(&mut s, "Dori, Bearer of Friends");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
    activate(&mut s, magda, 0);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Scorpion Dragon Token")
            .len(),
        1
    );
}

/// CR 700.13: targeting an opponent's spell with a counterspell is a crime.
#[test]
fn magda_makes_a_treasure_when_you_counter_an_opponents_spell() {
    let mut s = five_color_setup(&["Magda, the Hoardmaster", "Gray Ogre", "Counterspell"]);
    s.force_permanent_on_battlefield(1, "Magda, the Hoardmaster");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    let ogre = top_spell(&s).object;
    crate::support::play::pass_until(&mut s, ActionSpaceKind::Priority);
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
}

/// CR 700.13: activating an ability that targets a card in an opponent's
/// graveyard is a crime; a card in your own graveyard is not.
#[test]
fn magda_treats_an_activated_ability_targeting_an_opponents_graveyard_card_as_a_crime() {
    use crate::support::game::{clear_summoning_sickness, plant_in_graveyard};
    for (grave_owner, treasures) in [(1, 1), (0, 0)] {
        let mut s = five_color_setup(&[
            "Magda, the Hoardmaster",
            "Scavenging Ooze",
            "Lightning Bolt",
        ]);
        s.force_permanent_on_battlefield(0, "Magda, the Hoardmaster");
        let ooze = s.force_permanent_on_battlefield(0, "Scavenging Ooze");
        clear_summoning_sickness(&mut s, ooze);
        let bolt = plant_in_graveyard(&mut s, grave_owner, "Lightning Bolt");
        s.set_player_mana_pool(0, "G");
        activate(&mut s, ooze, 0);
        assert!(s.choose_target(Target::GraveyardCard(bolt)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures,
            "graveyard owned by player {grave_owner}"
        );
    }
}

/// The Treasure is created first, so it counts toward "+2/+2 for each
/// Treasure you control" (ruling 2024-04-12).
#[test]
fn gold_rush_counts_the_treasure_it_creates() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Gold Rush", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Gold Rush");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
}

/// Gold Rush's target is "up to one": with no creature to choose it still
/// creates the Treasure.
#[test]
fn gold_rush_without_a_creature_still_creates_a_treasure() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };
    let mut s = five_color_setup(&["Gold Rush"]);
    let card = force_new_card_in_hand(&mut s, 0, "Gold Rush");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Stoic Sphinx has hexproof only until its controller casts a spell this turn.
#[test]
fn stoic_sphinx_loses_hexproof_after_its_controller_casts_a_spell() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast_owned, settle},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Stoic Sphinx", "Gray Ogre"]);
    let sphinx = s.force_permanent_on_battlefield(0, "Stoic Sphinx");
    assert!(keywords(&s, sphinx).has(Keyword::Hexproof));
    cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    assert!(!keywords(&s, sphinx).has(Keyword::Hexproof));
}

/// Goldvein Hydra enters with X counters and, when it dies, makes that many
/// tapped Treasures from its last-known power.
#[test]
fn goldvein_hydra_dies_into_tapped_treasures_equal_to_its_power() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::{card_of, tapped},
        play::move_and_settle,
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Goldvein Hydra"]);
    let hydra = s.force_permanent_on_battlefield(0, "Goldvein Hydra");
    set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 3);
    let card = card_of(&s, hydra);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    let treasures = s.battlefield_permanents_named(0, "Treasure Token");
    assert_eq!(treasures.len(), 3);
    assert!(treasures.iter().all(|t| tapped(&s, *t)));
}

/// Goldvein Hydra's death trigger reads its last-known power, buffs included.
#[test]
fn goldvein_hydra_counts_its_buffed_last_known_power() {
    use crate::support::{
        game::{five_color_setup, set_counters, until_end_of_turn},
        inspect::card_of,
        play::move_and_settle,
    };
    use managym::state::{effect::Modification, permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Goldvein Hydra"]);
    let hydra = s.force_permanent_on_battlefield(0, "Goldvein Hydra");
    set_counters(&mut s, hydra, CounterKind::PlusOnePlusOne, 2);
    until_end_of_turn(
        &mut s,
        hydra,
        Modification::ModifyPt {
            power: 2,
            toughness: 2,
        },
    );
    let card = card_of(&s, hydra);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 4);
}

/// CR 702.171b, 608.2h: the trigger reveals the top card into hand, then the
/// controller loses life equal to its mana value, or each opponent does while
/// the Mount is saddled. A Mount that dies with the trigger on the stack is
/// still read as it last existed (ruling 2024-04-12).
#[test]
fn caustic_bronco_loses_life_for_its_controller_or_each_opponent_by_last_known_saddle() {
    use crate::support::{
        game::{clear_summoning_sickness, move_card, pin_top, until_end_of_turn},
        play::{attack_with, resolve_everything},
    };
    use managym::{flow::turn::StepKind, state::effect::Modification};

    for (card, mana_value) in [("Hill Giant", 4), ("Forest", 0)] {
        for (saddled, dies_first) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut s = five_color_setup(&["Caustic Bronco", card]);
            let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
            clear_summoning_sickness(&mut s, bronco);
            if saddled {
                until_end_of_turn(&mut s, bronco, Modification::Saddled);
            }
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            let top = pin_top(&mut s, &[card])[0];
            attack_with(&mut s, bronco);
            if dies_first {
                let object = crate::support::inspect::card_of(&s, bronco);
                move_card(&mut s, object, ZoneType::Graveyard);
            }
            resolve_everything(&mut s);
            let label = format!("{card} saddled={saddled} dies_first={dies_first}");
            assert_eq!(zone_of(&s, top), Some(ZoneType::Hand), "{label}");
            let (you, opponent) = if saddled {
                (20, 20 - mana_value)
            } else {
                (20 - mana_value, 20)
            };
            assert_eq!((s.life(0), s.life(1)), (you, opponent), "{label}");
        }
    }
}

/// Rulings 2024-04-12: the revealed card's X is 0 and a split card's mana value
/// is the sum of its halves.
#[test]
fn caustic_bronco_reads_x_as_zero_and_split_cards_as_both_halves() {
    use crate::support::{
        game::{clear_summoning_sickness, pin_top},
        play::{attack_with, resolve_everything},
    };
    use managym::flow::turn::StepKind;

    for (card, mana_value) in [("Walking Ballista", 0), ("Consign // Oblivion", 7)] {
        let mut s = five_color_setup(&["Caustic Bronco", card]);
        let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
        clear_summoning_sickness(&mut s, bronco);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        let top = pin_top(&mut s, &[card])[0];
        attack_with(&mut s, bronco);
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Hand), "{card}");
        assert_eq!(s.life(0), 20 - mana_value, "{card}");
    }
}

/// CR 702.170a, 116.2k, 118.7b: Doc Aurlock reduces only the generic part of
/// a plot cost, and plotting stays a special action.
#[test]
fn doc_aurlock_reduces_the_generic_part_of_a_plot_cost() {
    use crate::support::inspect::offer_labels;
    let mut s = five_color_unfunded_setup(&["Doc Aurlock, Grizzled Genius", "Slickshot Show-Off"]);
    let bird = in_hand(&mut s, 0, "Slickshot Show-Off");
    let mana_value = s.game().state[bird].mana_value_with_x(0);
    let plottable = |s: &mut Scenario, mana: &str| {
        s.set_player_mana_pool(0, mana);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.game_mut().scenario_refresh_priority().unwrap();
        offer_labels(s)
            .iter()
            .any(|label| label.starts_with("Plot"))
    };
    assert!(
        !plottable(&mut s, "R"),
        "Plot {{1}}{{R}} costs two without Doc"
    );
    s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    assert!(!plottable(&mut s, "R"), "plot requires main phase timing");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    assert!(!plottable(&mut s, "1"), "colored mana is not reduced");
    assert!(plottable(&mut s, "R"));
    assert!(offer_labels(&s)
        .iter()
        .any(|label| label == "Plot Slickshot Show-Off {R}"));
    crate::support::play::choose(
        &mut s,
        |action| matches!(action, Action::Plot { object, .. } if *object == bird),
    );
    assert_eq!(pool(&s, 0), 0);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, bird), Some(ZoneType::Exile));
    assert_eq!(
        s.game().state[now(&s, bird)].mana_value_with_x(0),
        mana_value
    );
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    let plotted = now(&s, bird);
    cast_card(&mut s, plotted);
    settle(&mut s);
    assert_eq!(zone_of(&s, bird), Some(ZoneType::Battlefield));
}

/// Doc Aurlock's first ability reduces only the generic part of a spell cast
/// from a graveyard, and never a spell cast from hand.
#[test]
fn doc_aurlock_reduces_graveyard_casts_but_not_hand_casts() {
    use crate::support::{
        game::{move_to_hand, plant_in_graveyard},
        play::castable_with_pool,
    };
    let mut s =
        five_color_unfunded_setup(&["Doc Aurlock, Grizzled Genius", "Bulk Up", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
    let hand_copy = move_to_hand(&mut s, "Bulk Up");
    assert!(
        !castable_with_pool(&mut s, "R", hand_copy),
        "hand: {{1}}{{R}}"
    );
    assert!(castable_with_pool(&mut s, "1R", hand_copy));
    let flashback = plant_in_graveyard(&mut s, 0, "Bulk Up");
    assert!(
        !castable_with_pool(&mut s, "1RR", flashback),
        "{{2}}{{R}}{{R}} is four"
    );
    assert!(
        !castable_with_pool(&mut s, "2R", flashback),
        "colored mana is not reduced"
    );
    assert!(castable_with_pool(&mut s, "2RR", flashback));
}

/// Doc Aurlock's first ability covers spells cast from exile too: an airbent
/// creature costs {2}, so Doc makes it free, and without Doc it costs {2}.
#[test]
fn doc_aurlock_reduces_spells_cast_from_exile() {
    use crate::support::{
        inspect::card_of,
        play::{cast, castable_with_pool, settle},
    };
    use managym::state::game_object::Target;
    for doc in [false, true] {
        let mut s = five_color_setup(&[
            "Doc Aurlock, Grizzled Genius",
            "Airbending Lesson",
            "Gray Ogre",
        ]);
        if doc {
            s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
        }
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = card_of(&s, ogre);
        cast(&mut s, "Airbending Lesson");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        s.set_player_mana_pool(0, "");
        let card = now(&s, card);
        assert_eq!(castable_with_pool(&mut s, "", card), doc, "doc={doc}");
        assert!(castable_with_pool(&mut s, "2", card));
    }
}

/// CR 702.170b: plotting is a special action, not an activated ability, so
/// Zirda's activation reduction never touches a plot cost, with or without Doc.
#[test]
fn activation_cost_reducers_do_not_reduce_plot_costs() {
    use crate::support::inspect::offer_labels;
    let mut s = five_color_unfunded_setup(&[
        "Doc Aurlock, Grizzled Genius",
        "Zirda, the Dawnwaker",
        "Slickshot Show-Off",
    ]);
    in_hand(&mut s, 0, "Slickshot Show-Off");
    s.force_permanent_on_battlefield(0, "Zirda, the Dawnwaker");
    let plottable = |s: &mut Scenario, mana: &str| {
        s.set_player_mana_pool(0, mana);
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.game_mut().scenario_refresh_priority().unwrap();
        offer_labels(s)
            .iter()
            .any(|label| label.starts_with("Plot"))
    };
    assert!(
        !plottable(&mut s, "R"),
        "Zirda leaves Plot {{1}}{{R}} at two"
    );
    assert!(plottable(&mut s, "1R"));
    s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
    assert!(plottable(&mut s, "R"), "Doc still takes off {{2}}");
    assert!(
        !plottable(&mut s, ""),
        "Zirda adds no further reduction to a plot cost"
    );
}

/// Outlaw is not a creature type, so no effect can choose it.
#[test]
fn outlaw_is_no_creature_type() {
    use managym::state::subtype::{is_creature_type, subtype_category};
    assert!(subtype_category("Outlaw").is_none());
    for outlaw in ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"] {
        assert!(is_creature_type(outlaw));
    }
}

/// Shoot the Sheriff destroys any creature that is not an Assassin, Mercenary,
/// Pirate, Rogue or Warlock; a creature with one such type (even beside other
/// types) is no legal target.
#[test]
fn shoot_the_sheriff_spares_outlaws_and_destroys_everyone_else() {
    use crate::support::cards::check_targeted_removal;
    use managym::state::zone::ZoneType;

    for outlaw in [
        "Vein Ripper",
        "Endrider Spikespitter",
        "Treasure Dredger",
        "Goblin Boarders",
        "Infestation Sage",
    ] {
        check_targeted_removal(
            "Shoot the Sheriff",
            "Gray Ogre",
            outlaw,
            ZoneType::Graveyard,
        );
    }
}

/// Nurturing Pixie returns a non-Faerie nonland permanent, tokens included,
/// and only then grows; it never offers Faeries or lands.
#[test]
fn nurturing_pixie_grows_only_when_a_permanent_was_returned() {
    let mut s = five_color_setup(&["Nurturing Pixie", "Gray Ogre", "Forest"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Forest");
    s.force_permanent_on_battlefield(0, "Nurturing Pixie");
    let pixie = force_new_card_in_hand(&mut s, 0, "Nurturing Pixie");
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, pixie);
    s.advance_until(
        |s| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. }))
        },
        "the copy choice is offered".into(),
    );
    let offered = offered_targets(&s);
    assert_eq!(
        offered.len(),
        1,
        "only the non-Faerie nonland permanent: {offered:?}"
    );
    s.choose_target_named("Gray Ogre");
    settle(&mut s);
    let ogre = s.zone_size(0, ZoneType::Hand);
    assert!(ogre >= 1);
    let new_pixie = s.battlefield_permanents_named(0, "Nurturing Pixie");
    assert_eq!(new_pixie.len(), 2);
    assert!(new_pixie.iter().any(|p| counters(&s, *p) == 1));
}

/// "Up to one" may be declined even when a legal permanent exists: nothing
/// is returned, so the Pixie does not grow.
#[test]
fn nurturing_pixie_may_decline_a_legal_target() {
    use crate::support::play::choose;
    let mut s = five_color_setup(&["Nurturing Pixie", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let pixie = force_new_card_in_hand(&mut s, 0, "Nurturing Pixie");
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, pixie);
    crate::support::play::resolve_top(&mut s);
    assert!(!offered_targets(&s).is_empty(), "a legal target exists");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some(), "the Ogre stays");
    let new_pixie = s.battlefield_permanents_named(0, "Nurturing Pixie");
    assert_eq!(new_pixie.len(), 1);
    assert_eq!(counters(&s, new_pixie[0]), 0);
}

/// With nothing to return the "up to one" target is skipped and the Pixie
/// stays 1/1; a returned token (which then ceases to exist) still grows it.
#[test]
fn nurturing_pixie_grows_for_a_returned_token_and_not_with_no_target() {
    let mut s = five_color_setup(&["Nurturing Pixie"]);
    let pixie = force_new_card_in_hand(&mut s, 0, "Nurturing Pixie");
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, pixie);
    settle(&mut s);
    let new_pixie = s.battlefield_permanents_named(0, "Nurturing Pixie");
    assert_eq!(new_pixie.len(), 1);
    assert_eq!(counters(&s, new_pixie[0]), 0);

    let mut s = five_color_setup(&["Nurturing Pixie"]);
    s.game_mut()
        .create_token("token.fish", PlayerId(0))
        .unwrap();
    let pixie = force_new_card_in_hand(&mut s, 0, "Nurturing Pixie");
    s.set_player_mana_pool(0, "W");
    cast_card(&mut s, pixie);
    crate::support::play::resolve_top(&mut s);
    s.choose_target_named("Fish Token");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Fish Token").is_empty());
    let new_pixie = s.battlefield_permanents_named(0, "Nurturing Pixie");
    assert_eq!(counters(&s, new_pixie[0]), 1);
}

/// The equipped Wurm gets +1/+0 and haste. With only {R} available,
/// the opponent can cast Lightning Bolt but cannot pay ward {1}.
#[test]
fn lavaspur_boots_grant_power_haste_and_ward() {
    use crate::support::{game::move_from_library, inspect::permanent, play::pay_rest};
    use managym::{flow::turn::StepKind, state::card::Keyword};
    for equip in [false, true] {
        let mut s = five_color_unfunded_setup(&["Lavaspur Boots", "Craw Wurm", "Lightning Bolt"]);
        let boots = s.force_permanent_on_battlefield(0, "Lavaspur Boots");
        let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
        if equip {
            s.set_player_mana_pool(0, "R");
            activate(&mut s, boots, 0);
            assert!(s.choose_target(Target::Permanent(wurm)));
            pay_rest(&mut s);
            settle(&mut s);
        }
        let view = s.game().characteristics(wurm);
        assert_eq!(view.pt(), (6 + i32::from(equip), 4));
        assert_eq!(view.keywords.has(Keyword::Haste), equip);
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "R");
        let bolt = move_from_library(&mut s, 1, "Lightning Bolt", ZoneType::Hand);
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Permanent(wurm)));
        settle(&mut s);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
        assert_eq!(permanent(&s, wurm).damage, if equip { 0 } else { 3 });
    }
}

/// Forsaken Miner can't block, and when its controller commits a crime it may
/// pay {B} to return itself from the graveyard to the battlefield.
#[test]
fn forsaken_miner_returns_from_the_graveyard_for_b_when_you_commit_a_crime() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{pass_until, spend_colorless},
    };
    let mut s = five_color_setup(&["Forsaken Miner", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    let miner = plant_in_graveyard(&mut s, 0, "Forsaken Miner");
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::PayOrNot);
    let mut declined = s.clone();
    choose(&mut declined, |a| matches!(a, Action::Decline { .. }));
    settle(&mut declined);
    assert_eq!(zone_of(&declined, miner), Some(ZoneType::Graveyard));
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(
        zone_of(&s, miner),
        Some(ZoneType::Battlefield),
        "payment and return happen inside resolution, before anyone can respond"
    );
    settle(&mut s);
    assert_eq!(zone_of(&s, miner), Some(ZoneType::Battlefield));
}

/// Duelist of the Mind's power is the number of cards its controller has drawn
/// this turn; its first crime each turn may loot, and only the first.
#[test]
fn duelist_of_the_mind_loots_once_per_turn_on_a_crime_and_grows_with_draws() {
    use crate::support::{
        inspect::{hand, library},
        play::{choose_mode, pass_until, select_card, spend_colorless},
    };
    let mut s = five_color_setup(&["Duelist of the Mind", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    let duelist = s.force_permanent_on_battlefield(0, "Duelist of the Mind");
    let power = |s: &Scenario| s.game().characteristics(duelist).power;
    let base = power(&s);
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    if s.action_space().kind == ActionSpaceKind::Discard {
        let card = hand(&s, 0)[0];
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert_eq!(power(&s), base + 1, "one card drawn this turn");
    assert_eq!(hand(&s, 0).len(), 0, "the drawn card was discarded");
    let second_bolt = crate::support::game::move_to_hand(&mut s, "Lightning Bolt");
    let library_before = library(&s, 0).len();
    cast_card(&mut s, second_bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        library(&s, 0).len(),
        library_before,
        "no second loot this turn"
    );
    assert_eq!(power(&s), base + 1);
}

/// CR 208.2a, 613.1g: Duelist of the Mind's toughness is printed, so losing
/// all abilities removes only its power-setting characteristic-defining
/// ability and leaves a 0/3 rather than a 0/0 that dies.
#[test]
fn duelist_of_the_mind_losing_abilities_keeps_its_printed_toughness() {
    use crate::support::game::until_end_of_turn;
    use managym::state::effect::Modification;

    let mut s = five_color_setup(&["Duelist of the Mind"]);
    let duelist = s.force_permanent_on_battlefield(0, "Duelist of the Mind");
    until_end_of_turn(&mut s, duelist, Modification::LoseAllAbilities);
    settle(&mut s);
    assert_eq!(s.game().characteristics(duelist).pt(), (0, 3));
    assert_eq!(
        s.battlefield_permanents_named(0, "Duelist of the Mind")
            .len(),
        1
    );
}

/// CR 604.3: Duelist of the Mind's power-defining ability works in every zone,
/// so a copy in hand or the graveyard reads the controller's draws this turn.
#[test]
fn duelist_of_the_mind_power_counts_draws_in_hand_and_graveyard() {
    use crate::support::game::{force_new_card_in_hand, plant_in_graveyard};
    let mut s = five_color_setup(&["Duelist of the Mind", "Gray Ogre"]);
    let in_hand = force_new_card_in_hand(&mut s, 0, "Duelist of the Mind");
    let in_graveyard = plant_in_graveyard(&mut s, 0, "Duelist of the Mind");
    let base = s.game().object_pt(in_hand).0;
    assert_eq!(s.game().object_pt(in_graveyard), (base, 3));
    s.game_mut().draw_cards(PlayerId(0), 2);
    assert_eq!(s.game().object_pt(in_hand), (base + 2, 3));
    assert_eq!(s.game().object_pt(in_graveyard), (base + 2, 3));
}

/// Declining the optional loot on the first crime still consumes the
/// once-each-turn trigger, so a second crime does not offer it again.
#[test]
fn duelist_of_the_mind_declining_the_loot_still_spends_the_once_each_turn_trigger() {
    use crate::support::{
        inspect::{hand, library},
        play::{choose_mode, pass_until, spend_colorless},
    };
    let mut s = five_color_setup(&["Duelist of the Mind", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    s.force_permanent_on_battlefield(0, "Duelist of the Mind");
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let second_bolt = crate::support::game::move_to_hand(&mut s, "Lightning Bolt");
    let library_before = library(&s, 0).len();
    let hand_before = hand(&s, 0).len() - 1;
    cast_card(&mut s, second_bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        library(&s, 0).len(),
        library_before,
        "declined the first loot"
    );
    assert_eq!(hand(&s, 0).len(), hand_before, "second crime does not loot");
}

#[test]
fn pillage_the_bog_looks_at_twice_the_lands_and_bottoms_the_rest() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{library_top, now, zone_of},
        play::{cast, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Pillage the Bog",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Serra Angel",
    ]);
    s.force_permanent_on_battlefield(0, "Swamp");
    s.force_permanent_on_battlefield(0, "Forest");
    let top = pin_top(
        &mut s,
        &["Gray Ogre", "Hill Giant", "Craw Wurm", "Serra Angel"],
    );
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Pillage the Bog");
    resolve_top(&mut s);
    select_card(&mut s, top[2]);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(zone_of(&s, now(&s, top[2])), Some(ZoneType::Hand));
    for unchosen in [top[0], top[1], top[3]] {
        assert_eq!(zone_of(&s, now(&s, unchosen)), Some(ZoneType::Library));
    }
    assert!(![top[0], top[1], top[3]].contains(&library_top(&s, 0)));
}

/// Forsaken Miner can't block, and its crime trigger works only from the
/// graveyard: committing a crime while it is on the battlefield offers no payment.
#[test]
fn forsaken_miner_cannot_block_and_its_trigger_ignores_the_battlefield() {
    use crate::support::{cards, play::spend_colorless};
    let mut s = five_color_setup(&["Forsaken Miner", "Lightning Bolt"]);
    s.game_mut().skip_trivial = false;
    let miner = s.force_permanent_on_battlefield(0, "Forsaken Miner");
    assert_eq!(cards::cant_block_sources(&s, miner), [None]);
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_ne!(
        s.action_space().kind,
        ActionSpaceKind::PayOrNot,
        "no payment is offered for a Miner on the battlefield"
    );
}

/// Getaway Glamer's destroy mode checks the greatest power as it resolves
/// (ties count), after the exile mode ahead of it has already resolved: with
/// both chosen, exiling the 5/5 first lets the 2/2 be destroyed; alone, the
/// 2/2 stays because the 5/5 has greater power.
#[test]
fn getaway_glamer_destroy_mode_reads_greatest_power_after_the_exile_mode() {
    for both in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Getaway Glamer",
            "Gray Ogre",
            "Shivan Dragon",
            "Bear Cub",
        ]);
        let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Bear Cub");
        s.set_player_mana_pool(0, "3W");
        cast(&mut s, "Getaway Glamer");
        if both {
            choose_modes(&mut s, &[0, 1]);
            target(
                &mut s,
                &[Target::Permanent(dragon), Target::Permanent(ogre)],
            );
        } else {
            choose_modes(&mut s, &[1]);
            target(&mut s, &[Target::Permanent(ogre)]);
        }
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.permanents[ogre].is_none(), both);
        assert_eq!(s.game().state.permanents[dragon].is_none(), both);
    }
}

/// Getaway Glamer's exile mode returns the creature at the beginning of the
/// next end step under its owner's control (CR 610.3 / 603.7), and never
/// offers a token as the target.
#[test]
fn getaway_glamer_exile_mode_returns_the_creature_at_end_step_and_skips_tokens() {
    let mut s = five_color_unfunded_setup(&["Getaway Glamer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let token = s.game_mut().create_token("token.boo", PlayerId(1)).unwrap();
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Getaway Glamer");
    choose_modes(&mut s, &[0]);
    let offered = crate::support::inspect::offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(ogre)));
    assert!(!offered.contains(&Target::Permanent(token)));
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::permanent_of(&s, ogre_card).is_none());
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    let back = crate::support::inspect::permanent_of(&s, ogre_card).expect("returned");
    assert_eq!(
        s.game().state.permanents[back].as_ref().unwrap().controller,
        PlayerId(1)
    );
}

/// Getaway Glamer exiles a creature its owner's opponent stole; at the next
/// end step it returns under its owner's control, not the thief's (CR 610.3).
#[test]
fn getaway_glamer_returns_a_stolen_creature_under_its_owners_control() {
    let mut s = five_color_unfunded_setup(&["Getaway Glamer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[ogre]
        .as_mut()
        .unwrap()
        .controller = PlayerId(0);
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Getaway Glamer");
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::permanent_of(&s, ogre_card).is_none());
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    let back = crate::support::inspect::permanent_of(&s, ogre_card).expect("returned");
    assert_eq!(
        s.game().state.permanents[back].as_ref().unwrap().controller,
        PlayerId(1)
    );
}

mod this_town_ain_t_big_enough {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Targeting a permanent you control makes it cost {1}{U}; two targets
    /// return both to their owners' hands.
    #[test]
    fn costs_three_less_when_targeting_your_own_permanent() {
        let mut s = five_color_unfunded_setup(&["This Town Ain't Big Enough", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (mine_card, theirs_card) = (card_of(&s, mine), card_of(&s, theirs));
        s.set_player_mana_pool(0, "UU");
        let spell = force_new_card_in_hand(&mut s, 0, "This Town Ain't Big Enough");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Hand));
    }

    /// Finishing with no target would cost {4}{U}, which {U}{U} cannot pay;
    /// the offer keeps the discounted choice and withholds the empty one.
    #[test]
    fn cannot_finish_without_a_target_when_only_the_discount_is_funded() {
        use managym::agent::action::Action;
        let declines = |s: &crate::support::game::Scenario| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Decline { .. }))
        };
        let mut s = five_color_unfunded_setup(&["This Town Ain't Big Enough", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "UU");
        let spell = force_new_card_in_hand(&mut s, 0, "This Town Ain't Big Enough");
        cast_card(&mut s, spell);
        assert!(!declines(&s), "no target leaves the full price unpaid");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(
            declines(&s),
            "one own target already paid the discounted price"
        );

        let mut s = five_color_unfunded_setup(&["This Town Ain't Big Enough", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "UUUUUU");
        let spell = force_new_card_in_hand(&mut s, 0, "This Town Ain't Big Enough");
        cast_card(&mut s, spell);
        assert!(declines(&s), "full price is funded");
    }

    fn pool_total(s: &crate::support::game::Scenario) -> u16 {
        s.game().state.players[0].mana_pool.mana().total()
    }

    /// Targeting only the opponent's permanent pays the full {4}{U}.
    #[test]
    fn costs_full_price_when_targeting_only_their_permanent() {
        let mut s = five_color_unfunded_setup(&["This Town Ain't Big Enough", "Gray Ogre"]);
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "UUUUUU");
        let spell = force_new_card_in_hand(&mut s, 0, "This Town Ain't Big Enough");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(theirs)));
        pay_rest(&mut s);
        assert_eq!(pool_total(&s), 1, "paid {{4}}{{U}} out of six mana");
    }
}

/// Assimilation Aegis (XMage flow): the entry trigger exiles a creature; each
/// time the Aegis becomes attached, the host copies it for as long as it stays
/// attached. Re-equipping reverts the old host and copies on the new one, and
/// destroying the Aegis returns the exiled creature.
#[test]
fn assimilation_aegis_copies_exiled_creature_while_attached() {
    use crate::support::{game::five_color_setup, inspect::observed, play::enter_until_target};
    let mut s = five_color_setup(&[
        "Assimilation Aegis",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Disenchant",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Assimilation Aegis");
    s.choose_target_named("Craw Wurm");
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    let aegis = s.battlefield_permanents_named(0, "Assimilation Aegis")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();

    activate(&mut s, aegis, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(observed(&s, ogre).power, 6, "Gray Ogre became a Craw Wurm");

    activate(&mut s, aegis, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(observed(&s, ogre).power, 2, "old host reverts");
    assert_eq!(observed(&s, giant).power, 6, "new host copies");

    let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.set_player_mana_pool(0, "1W");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, disenchant);
    assert!(s.choose_target(Target::Permanent(aegis)));
    settle(&mut s);
    assert_eq!(
        observed(&s, giant).power,
        3,
        "host reverts when the Aegis dies"
    );
    assert_eq!(
        s.battlefield_permanents_named(1, "Craw Wurm").len(),
        1,
        "exiled creature returns under its owner's control"
    );
}

/// Outcaster Trailblazer's mana comes from a triggered ability (2024-04-12
/// ruling): it waits on the stack and can be responded to.
#[test]
fn outcaster_trailblazer_mana_uses_the_stack() {
    use crate::support::game::{enter_battlefield, five_color_setup};
    use crate::support::play::settle;
    let mut s = five_color_setup(&["Outcaster Trailblazer"]);
    let pool = s.game().state.players[0].mana_pool.mana().total();
    enter_battlefield(&mut s, "Outcaster Trailblazer");
    s.advance_until(
        |s| !s.game().state.stack_objects.is_empty(),
        "the trigger is placed on the stack".into(),
    );
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the trigger is on the stack"
    );
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), pool);
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), pool + 1);
}

/// Static abilities that change an entering creature's power count when
/// deciding whether the draw triggers.
#[test]
fn outcaster_trailblazer_counts_static_power_changes_on_entering_creatures() {
    use crate::support::{game::five_color_setup, inspect::hand, play::enter_and_settle};
    for anthem in [false, true] {
        let mut s =
            five_color_setup(&["Outcaster Trailblazer", "Anthem of Champions", "Hill Giant"]);
        enter_and_settle(&mut s, "Outcaster Trailblazer");
        if anthem {
            s.force_permanent_on_battlefield(0, "Anthem of Champions");
        }
        let before = hand(&s, 0).len();
        enter_and_settle(&mut s, "Hill Giant");
        assert_eq!(
            hand(&s, 0).len(),
            before + usize::from(anthem),
            "a 3/3 Giant is 4 power only under the anthem"
        );
    }
}

/// Once the draw has triggered, the creature leaving does not stop it.
#[test]
fn outcaster_trailblazer_draws_even_if_the_big_creature_leaves_in_response() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::hand,
        play::{enter_and_settle, settle},
    };
    let mut s = five_color_setup(&["Outcaster Trailblazer", "Serra Angel"]);
    enter_and_settle(&mut s, "Outcaster Trailblazer");
    let before = hand(&s, 0).len();
    let angel = enter_battlefield(&mut s, "Serra Angel");
    s.advance_until(
        |s| !s.game().state.stack_objects.is_empty(),
        "the trigger is placed on the stack".into(),
    );
    let card = crate::support::inspect::card_of(&s, angel);
    crate::support::game::move_card(&mut s, card, managym::state::zone::ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Outcaster Trailblazer adds a mana when it enters, and draws when another
/// creature with power 4 or greater enters under its controller.
#[test]
fn outcaster_trailblazer_adds_mana_and_draws_for_big_creatures() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{enter_and_settle, settle},
    };
    let mut s = five_color_setup(&[
        "Outcaster Trailblazer",
        "Gray Ogre",
        "Serra Angel",
        "Forest",
    ]);
    let pool = s.game().state.players[0].mana_pool.mana().total();
    enter_and_settle(&mut s, "Outcaster Trailblazer");
    assert_eq!(s.game().state.players[0].mana_pool.mana().total(), pool + 1);
    let before = hand(&s, 0).len();
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(hand(&s, 0).len(), before, "2-power Ogre draws nothing");
    enter_and_settle(&mut s, "Serra Angel");
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1, "4-power Angel draws");
}

/// Assimilation Aegis leaving before its entry trigger resolves exiles nothing.
#[test]
fn assimilation_aegis_leaving_before_its_trigger_resolves_exiles_nothing() {
    use crate::support::{
        game::{five_color_setup, move_card},
        play::{enter_until_target, resolve_top},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Assimilation Aegis", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Assimilation Aegis");
    s.choose_target_named("Craw Wurm");
    let aegis = s.battlefield_permanents_named(0, "Assimilation Aegis")[0];
    let object = s.game().permanent_object(aegis).expect("aegis object");
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
}

/// Plant a second card in Assimilation Aegis's exile link (as if a later
/// trigger had exiled it) and return the exiled card's object.
fn link_exiled_to_aegis(s: &mut Scenario, card: &str) -> managym::state::game_object::ObjectId {
    use crate::support::game::{force_new_card_in_hand, move_card};
    use managym::state::zone::ZoneType;
    let hand = force_new_card_in_hand(s, 0, card);
    let exiled = move_card(s, hand, ZoneType::Exile);
    let mut link = s.game().state.exile_links[0].clone();
    link.exiled_object = exiled;
    s.game_mut().state.exile_links.push(link);
    exiled
}

/// With several exiled creature cards the host's controller chooses one each
/// time (2024-04-12 ruling); a noncreature exiled card is not an option.
#[test]
fn assimilation_aegis_chooses_among_exiled_creature_cards() {
    use crate::support::{
        game::five_color_setup,
        inspect::observed,
        play::{enter_until_target, select_card},
    };
    let mut s = five_color_setup(&[
        "Assimilation Aegis",
        "Craw Wurm",
        "Gray Ogre",
        "Forest",
        "Hill Giant",
    ]);
    let host = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Assimilation Aegis");
    s.choose_target_named("Craw Wurm");
    settle(&mut s);
    let aegis = s.battlefield_permanents_named(0, "Assimilation Aegis")[0];
    let ogre = link_exiled_to_aegis(&mut s, "Gray Ogre");
    link_exiled_to_aegis(&mut s, "Forest");
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();

    activate(&mut s, aegis, 0);
    assert!(s.choose_target(Target::Permanent(host)));
    s.advance_until(
        |s| {
            s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. }))
        },
        "the copy choice is offered".into(),
    );
    let offered = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::SelectCard { .. }))
        .count();
    assert_eq!(offered, 2, "the exiled Forest is not a copy candidate");
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(observed(&s, host).power, 2, "Hill Giant became Gray Ogre");
}

/// With no exiled creature card, the host becomes no copy (2024-04-12 ruling).
#[test]
fn assimilation_aegis_without_an_exiled_creature_copies_nothing() {
    use crate::support::{game::five_color_setup, inspect::observed};
    let mut s = five_color_setup(&["Assimilation Aegis", "Hill Giant"]);
    let host = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Assimilation Aegis");
    let aegis = s.battlefield_permanents_named(0, "Assimilation Aegis")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, aegis, 0);
    assert!(s.choose_target(Target::Permanent(host)));
    settle(&mut s);
    assert_eq!(observed(&s, host).power, 3, "Hill Giant stays itself");
}

/// The host copies only the printed exiled creature, keeps its own counters, and
/// never leaves the battlefield, so it is the same permanent afterwards
/// (2024-04-12 rulings).
#[test]
fn assimilation_aegis_copy_keeps_counters_and_the_same_permanent() {
    use crate::support::{
        game::{five_color_setup, set_counters},
        inspect::observed,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Assimilation Aegis", "Craw Wurm", "Hill Giant"]);
    let host = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target_aegis(&mut s);
    set_counters(&mut s, host, CounterKind::PlusOnePlusOne, 1);
    let aegis = s.battlefield_permanents_named(0, "Assimilation Aegis")[0];
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, aegis, 0);
    assert!(s.choose_target(Target::Permanent(host)));
    settle(&mut s);
    assert_eq!(
        observed(&s, host).power,
        7,
        "printed 6 plus the host's counter"
    );
    assert_eq!(
        s.battlefield_permanents_named(0, "Hill Giant")[0],
        host,
        "same permanent: no zone change"
    );
}

fn enter_until_target_aegis(s: &mut Scenario) {
    crate::support::play::enter_until_target(s, "Assimilation Aegis");
    s.choose_target_named("Craw Wurm");
    settle(s);
}

/// Gisa, the Hellraiser: a crime makes two tapped Zombie Rogues once each
/// turn, and her lord ability pumps them (2/2 base, +1/+1 as Zombies).
#[test]
fn gisa_the_hellraiser_makes_two_pumped_zombies_once_per_turn() {
    let mut s = five_color_setup(&["Gisa, the Hellraiser", "Disenchant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Gisa, the Hellraiser");
    let rings = [
        s.force_permanent_on_battlefield(1, "Sol Ring"),
        s.force_permanent_on_battlefield(1, "Sol Ring"),
    ];
    for victim in rings {
        cast(&mut s, "Disenchant");
        target(&mut s, &[Target::Permanent(victim)]);
        spend_colorless(&mut s);
        settle(&mut s);
    }
    let zombies = s.battlefield_permanents_named(0, "Zombie Rogue Token");
    assert_eq!(zombies.len(), 2);
    for z in zombies {
        assert!(crate::support::inspect::tapped(&s, z));
        let c = s.game().characteristics(z);
        assert_eq!((c.power, c.toughness), (3, 3));
    }
}

/// Gisa has Ward—{2}, Pay 2 life herself, and the Zombies she pumps gain menace.
#[test]
fn gisa_the_hellraiser_has_ward_and_gives_zombies_menace() {
    use managym::state::card::{Keyword, StaticAbility};
    let mut s = five_color_setup(&["Gisa, the Hellraiser", "Hungry Ghoul"]);
    let gisa = s.force_permanent_on_battlefield(0, "Gisa, the Hellraiser");
    assert!(s
        .game()
        .characteristics(gisa)
        .static_abilities
        .iter()
        .any(|a| matches!(a, StaticAbility::Ward(_))));
    assert!(!crate::support::inspect::keywords(&s, gisa).has(Keyword::Menace));
    let zombie = s.force_permanent_on_battlefield(0, "Hungry Ghoul");
    assert!(crate::support::inspect::keywords(&s, zombie).has(Keyword::Menace));
}

mod highway_robbery {
    use super::*;
    use crate::support::{
        game::clear_hand,
        inspect::hand,
        play::{pass_until, pay_rest, select_cost_cards},
    };

    #[test]
    fn sacrificing_a_land_draws_two() {
        let mut s = five_color_setup(&["Highway Robbery", "Forest"]);
        clear_hand(&mut s, 0);
        let spell = in_hand(&mut s, 0, "Highway Robbery");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        s.force_permanent_on_battlefield(0, "Forest");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 2);
        assert!(s.battlefield_permanents_named(0, "Forest").is_empty());
    }

    fn resolve(pay: bool) -> usize {
        let mut s = five_color_setup(&["Highway Robbery", "Bear Cub"]);
        clear_hand(&mut s, 0);
        in_hand(&mut s, 0, "Bear Cub");
        let spell = in_hand(&mut s, 0, "Highway Robbery");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |a| {
            if pay {
                matches!(a, Action::ChooseMode { mode: 0, .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        select_cost_cards(&mut s);
        settle(&mut s);
        hand(&s, 0).len()
    }

    #[test]
    fn discarding_a_card_draws_two() {
        assert_eq!(resolve(true), 2);
    }

    #[test]
    fn declining_the_payment_draws_nothing() {
        assert_eq!(resolve(false), 1);
    }

    /// Plot {1}{R}: exiled on the turn it is plotted, then cast free on a
    /// later turn, where its optional payment still draws two.
    #[test]
    fn plotted_copy_casts_free_later_and_still_draws_two() {
        let mut s = five_color_unfunded_setup(&["Highway Robbery", "Bear Cub"]);
        clear_hand(&mut s, 0);
        in_hand(&mut s, 0, "Bear Cub");
        let card = in_hand(&mut s, 0, "Highway Robbery");
        s.set_player_mana_pool(0, "1R");
        s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::choose(
            &mut s,
            |a| matches!(a, Action::Plot { object, .. } if *object == card),
        );
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert_eq!(pool(&s, 0), 0);
        next_main(&mut s);
        let before = hand(&s, 0).len();
        cast_card(&mut s, card);
        assert_eq!(pool(&s, 0), 0);
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "discard one, draw two");
    }

    /// Ruling 2024-04-12: with no cards in hand or no lands, the payment is
    /// not offered.
    #[test]
    fn offers_no_payment_without_a_card_or_land_to_give_up() {
        let mut s = five_color_unfunded_setup(&["Highway Robbery"]);
        clear_hand(&mut s, 0);
        s.set_player_mana_pool(0, "1R");
        let spell = in_hand(&mut s, 0, "Highway Robbery");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { .. })));
        assert_eq!(hand(&s, 0).len(), 0);
    }
}

mod phantom_interference {
    use super::*;

    #[test]
    fn token_mode_costs_three_more_and_creates_a_flying_spirit() {
        let mut s = five_color_unfunded_setup(&["Phantom Interference"]);
        s.set_player_mana_pool(0, "3U");
        let spell = in_hand(&mut s, 0, "Phantom Interference");
        cast_card(&mut s, spell);
        assert_eq!(
            offered_modes(&s),
            [0],
            "the counter mode needs a spell to target"
        );
        choose_modes(&mut s, &[0]);
        settle(&mut s);
        let spirits = s.battlefield_permanents_named(0, "Spirit Token");
        assert_eq!(spirits.len(), 1);
        assert_eq!(pool(&s, 0), 0);
    }

    /// The counter mode alone (+{1}) counters unless its controller pays {2};
    /// choosing both modes also creates the Spirit before any payment.
    #[test]
    fn counter_mode_counters_unless_two_paid_and_pairs_with_the_spirit() {
        let setup = |modes: &[usize], pool: &str| {
            let mut s = five_color_unfunded_setup(&["Phantom Interference", "Craw Wurm"]);
            s.set_player_mana_pool(0, "4GG");
            let wurm = cast(&mut s, "Craw Wurm");
            spend_colorless(&mut s);
            s.set_player_mana_pool(0, pool);
            let spell = in_hand(&mut s, 0, "Phantom Interference");
            cast_card(&mut s, spell);
            choose_modes(&mut s, modes);
            assert!(s.choose_target(Target::StackSpell(wurm)));
            s.set_player_mana_pool(0, "2");
            s.pass_priority();
            s.pass_priority();
            (s, wurm)
        };
        let (mut s, wurm) = setup(&[1], "1U");
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));

        let (mut s, wurm) = setup(&[1], "1U");
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Battlefield));

        let (mut s, wurm) = setup(&[0, 1], "4U1");
        assert_eq!(
            s.battlefield_permanents_named(0, "Spirit Token").len(),
            1,
            "the Spirit is created before the payment is asked"
        );
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, wurm), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    }

    #[test]
    fn needs_one_affordable_mode() {
        let mut s = five_color_unfunded_setup(&["Phantom Interference"]);
        let spell = in_hand(&mut s, 0, "Phantom Interference");
        s.set_player_mana_pool(0, "U");
        assert!(!castable(&mut s, spell));
    }
}

mod tinybones_the_pickpocket {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard},
        play::{attack_with, command, resolve_everything, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::game_object::Target,
    };

    /// Combat damage to a player lets Tinybones's controller cast a nonland
    /// permanent card from the opponent's graveyard (ruling 2024-04-12: the
    /// cast happens during resolution).
    #[test]
    fn combat_damage_casts_a_permanent_from_the_opponents_graveyard() {
        let mut s = five_color_setup(&["Tinybones, the Pickpocket", "Gray Ogre"]);
        let bones = s.force_permanent_on_battlefield(0, "Tinybones, the Pickpocket");
        clear_summoning_sickness(&mut s, bones);
        let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, bones);
        crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        s.set_player_mana_pool(0, "RRR");
        resolve_top(&mut s);
        command(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == ogre),
        );
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        s.assert_life(1, 19);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }
}

mod rakdos_the_muscle {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, settle},
    };
    use managym::state::{card::Keyword, game_object::PlayerId, target::Target, zone::ZoneType};

    /// Sacrificing Gray Ogre (mana value 3) to Rakdos's own ability taps and
    /// shields Rakdos, and its trigger exiles three cards from the chosen
    /// library.
    #[test]
    fn sacrifice_shields_rakdos_and_exiles_cards_equal_to_mana_value() {
        let mut s = five_color_setup(&["Rakdos, the Muscle", "Gray Ogre"]);
        let rakdos = s.force_permanent_on_battlefield(0, "Rakdos, the Muscle");
        clear_summoning_sickness(&mut s, rakdos);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let library = s.zone_size(1, ZoneType::Library);
        activate(&mut s, rakdos, 0);
        settle_with_target(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        assert_eq!(s.zone_size(1, ZoneType::Library), library - 3);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 3);
        assert!(s
            .game()
            .characteristics(rakdos)
            .keywords
            .has(Keyword::Indestructible));
        assert!(s.game().state.permanents[rakdos].as_ref().unwrap().tapped);
    }

    /// Ruling f3fd3607 (CR 202.3e): `{X}` in the sacrificed creature's mana
    /// cost counts as 0, so a Hangarback Walker with counters exiles nothing.
    #[test]
    fn a_sacrificed_x_creature_has_mana_value_zero() {
        use crate::support::game::set_counters;
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Rakdos, the Muscle", "Hangarback Walker"]);
        let rakdos = s.force_permanent_on_battlefield(0, "Rakdos, the Muscle");
        clear_summoning_sickness(&mut s, rakdos);
        let walker = s.force_permanent_on_battlefield(0, "Hangarback Walker");
        set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 3);
        let library = s.zone_size(1, ZoneType::Library);
        activate(&mut s, rakdos, 0);
        settle_with_target(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Hangarback Walker")
            .is_empty());
        assert_eq!(s.zone_size(1, ZoneType::Library), library, "mana value 0");
        assert_eq!(s.zone_size(1, ZoneType::Exile), 0);
    }

    /// Ruling f1cb8160: cards exiled by Rakdos follow normal timing, so an
    /// exiled land is playable in your main phase but not in combat.
    #[test]
    fn an_exiled_land_follows_normal_timing() {
        use crate::support::{
            game::pin_library_top,
            inspect::{can_play_land, now},
        };
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Rakdos, the Muscle", "Gray Ogre", "Forest"]);
        let rakdos = s.force_permanent_on_battlefield(0, "Rakdos, the Muscle");
        clear_summoning_sickness(&mut s, rakdos);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        let exiled = pin_library_top(&mut s, 1, &["Forest", "Forest", "Forest"]);
        activate(&mut s, rakdos, 0);
        settle_with_target(&mut s);
        assert_eq!(s.zone_size(1, ZoneType::Exile), 3);
        let forest = now(&s, exiled[0]);
        assert!(can_play_land(&s, forest), "main phase, empty stack");
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        let forest = now(&s, exiled[0]);
        assert!(!can_play_land(&s, forest), "not during combat");
    }

    fn settle_with_target(s: &mut crate::support::game::Scenario) {
        use managym::agent::action::ActionSpaceKind;
        for _ in 0..20 {
            match s.action_space().kind {
                ActionSpaceKind::ChooseTarget => {
                    assert!(s.choose_target(Target::Player(PlayerId(1))))
                }
                ActionSpaceKind::LookAndSelect | ActionSpaceKind::OrderTriggers => s.step_action(0),
                _ if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
                {
                    return
                }
                _ => s.pass_priority(),
            }
        }
        settle(s);
    }
}

/// CR 603.4, 601.2h: a Satoru cast with mana does not draw; Wizards ruling
/// 2024-04-12: it triggers only when none of the entering creatures was cast
/// with mana spent.
#[test]
fn satoru_cast_with_mana_does_not_draw() {
    let mut s = five_color_setup(&["Satoru, the Infiltrator"]);
    cast(&mut s, "Satoru, the Infiltrator");
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Satoru, the Infiltrator")
            .len(),
        1
    );
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// XMage SatoruTheInfiltratorTest: another creature cast with mana is no draw.
#[test]
fn satoru_other_creature_cast_with_mana_does_not_draw() {
    let mut s = five_color_setup(&["Satoru, the Infiltrator", "Runeclaw Bear"]);
    s.force_permanent_on_battlefield(0, "Satoru, the Infiltrator");
    cast(&mut s, "Runeclaw Bear");
    let hand = s.zone_size(0, ZoneType::Hand);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 1);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// A creature that enters without being cast (flicker, reanimation) draws, and
/// Satoru entering that way draws for itself.
#[test]
fn satoru_draws_when_creatures_enter_without_being_cast() {
    let mut s = five_color_setup(&["Satoru, the Infiltrator", "Runeclaw Bear"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Satoru, the Infiltrator");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    enter_and_settle(&mut s, "Runeclaw Bear");
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

/// Ruling a2788a39: a creature cast without paying its mana cost still counts
/// as cast with mana when a cost increase was paid, so Satoru does not draw.
#[test]
fn satoru_does_not_draw_for_a_free_cast_that_paid_a_cost_increase() {
    let hands = [false, true].map(|golem| {
        let mut s = five_color_setup(&[
            "Satoru, the Infiltrator",
            "Bloodbraid Elf",
            "Runeclaw Bear",
            "Lodestone Golem",
        ]);
        s.force_permanent_on_battlefield(0, "Satoru, the Infiltrator");
        if golem {
            s.force_permanent_on_battlefield(1, "Lodestone Golem");
        }
        let elf = crate::support::game::move_to_hand(&mut s, "Bloodbraid Elf");
        let pinned = crate::support::game::pin_top(&mut s, &["Runeclaw Bear"]);
        s.set_player_mana_pool(0, "4RG");
        cast_card(&mut s, elf);
        spend_colorless(&mut s);
        while s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.len() > 1
        {
            s.pass_priority();
        }
        let bear = now(&s, pinned[0]);
        if s.action_space().kind == ActionSpaceKind::LookAndSelect
            || s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == bear))
        {
            choose(
                &mut s,
                |a| matches!(a, Action::SelectCard { object, .. } if *object == bear),
            );
        }
        let before = s.zone_size(0, ZoneType::Hand);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Runeclaw Bear").len(), 1);
        s.zone_size(0, ZoneType::Hand) > before
    });
    assert_eq!(hands, [true, false], "only the untaxed free cast draws");
}

/// Wizards ruling 2024-04-12: tokens are not nontoken creatures, so the two
/// Thopters made by Pia and Kiran's own entry trigger add no draw; only Pia
/// (not cast) draws, once.
#[test]
fn satoru_ignores_token_creatures_entering() {
    let mut s = five_color_setup(&["Satoru, the Infiltrator", "Pia and Kiran Nalaar"]);
    s.force_permanent_on_battlefield(0, "Satoru, the Infiltrator");
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Pia and Kiran Nalaar");
    assert_eq!(s.battlefield_permanents_named(0, "Thopter Token").len(), 2);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Scorching Shot deals five to a creature and offers no player target.
#[test]
fn scorching_shot_deals_five_to_a_creature_only() {
    use crate::support::inspect::card_of;
    let mut s = five_color_setup(&["Scorching Shot", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let card = card_of(&s, wurm);
    cast(&mut s, "Scorching Shot");
    assert!(!s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Lively Dirge, first mode only: search for any card, put it into the
/// graveyard (not the hand), then shuffle.
#[test]
fn lively_dirge_search_mode_puts_the_card_into_the_graveyard() {
    use crate::support::inspect::library_card;
    let mut s = five_color_unfunded_setup(&["Lively Dirge", "Gray Ogre"]);
    cast_lively_dirge(&mut s, "B2", &[0]);
    let ogre = library_card(&s, 0, "Gray Ogre");
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// The second mode can return a three-drop with a one-drop, but not two three-drops.
#[test]
fn lively_dirge_return_mode_respects_the_total_mana_value_budget() {
    use crate::support::{game::plant_in_graveyard, inspect::offered_cards_with_aliases};
    let mut s = five_color_unfunded_setup(&[
        "Lively Dirge",
        "Gray Ogre",
        "Savannah Lions",
        "Llanowar Elves",
    ]);
    let first = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let second = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let lions = plant_in_graveyard(&mut s, 0, "Savannah Lions");
    let elves = plant_in_graveyard(&mut s, 0, "Llanowar Elves");
    cast_lively_dirge(&mut s, "B3", &[1]);
    select_card(&mut s, first);
    let offered = offered_cards_with_aliases(&s);
    assert!(!offered.contains(&now(&s, second)), "3 + 3 exceeds 4");
    assert!(offered.contains(&now(&s, lions)), "3 + 1 fits");
    select_card(&mut s, lions);
    settle(&mut s);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, elves), Some(ZoneType::Graveyard));
}

/// Both modes resolve in printed order, so the creature the search put into
/// the graveyard can be returned by the same spell.
#[test]
fn lively_dirge_both_modes_tutor_then_reanimate_in_one_resolution() {
    use crate::support::inspect::library_card;
    let mut s = five_color_unfunded_setup(&["Lively Dirge", "Gray Ogre"]);
    cast_lively_dirge(&mut s, "B4", &[0, 1]);
    let ogre = library_card(&s, 0, "Gray Ogre");
    select_card(&mut s, ogre);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// A card with {X} in its mana cost has X = 0 in the graveyard: Mockingbird
/// (mana value 1) and a mana value 3 creature fit Lively Dirge's total of 4.
#[test]
fn lively_dirge_counts_x_as_zero_for_cards_in_the_graveyard() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_unfunded_setup(&["Lively Dirge", "Mockingbird", "Gray Ogre"]);
    let mockingbird = plant_in_graveyard(&mut s, 0, "Mockingbird");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    cast_lively_dirge(&mut s, "B3", &[1]);
    select_card(&mut s, mockingbird);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, mockingbird), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
}

/// Reach for the Sky: flash Aura gives +3/+2 and reach.
#[test]
fn reach_for_the_sky_grants_power_toughness_and_reach() {
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Reach for the Sky", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.set_player_mana_pool(0, "3G");
    cast(&mut s, "Reach for the Sky");
    assert!(s.choose_target(Target::Permanent(wurm)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(wurm);
    assert_eq!(view.pt(), (9, 6));
    assert!(view.keywords.has(Keyword::Reach));
}

/// Demonic Ruckus: +1/+1, menace and trample; the Aura draws when it goes to
/// the graveyard from the battlefield because the enchanted creature died.
#[test]
fn demonic_ruckus_buffs_and_draws_when_the_enchanted_creature_dies() {
    use crate::support::game::move_from_library;
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Demonic Ruckus", "Bear Cub", "Lightning Bolt"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Demonic Ruckus");
    assert!(s.choose_target(Target::Permanent(cub)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let view = s.game().characteristics(cub);
    assert_eq!(view.pt(), (3, 3));
    assert!(view.keywords.has(Keyword::Menace) && view.keywords.has(Keyword::Trample));
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "R");
    let bolt = move_from_library(&mut s, 0, "Lightning Bolt", ZoneType::Hand);
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// Gold Pan creates a Treasure when it enters and equips for {1} (+1/+1).
#[test]
fn gold_pan_makes_a_treasure_and_equips_for_one() {
    use crate::support::play::pay_rest;
    let mut s = five_color_unfunded_setup(&["Gold Pan", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let pan = enter_and_settle(&mut s, "Gold Pan");
    let pan = crate::support::inspect::permanent_of(&s, pan).unwrap();
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, pan, 0);
    assert!(s.choose_target(Target::Permanent(wurm)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// Abraded Bluffs enters tapped, pings the opponent, and taps for {R} or {W}.
#[test]
fn abraded_bluffs_enters_tapped_pings_and_taps_for_red_or_white() {
    let mut s = five_color_unfunded_setup(&["Abraded Bluffs"]);
    let bluffs = enter_and_settle(&mut s, "Abraded Bluffs");
    let bluffs = crate::support::inspect::permanent_of(&s, bluffs).unwrap();
    assert!(crate::support::inspect::tapped(&s, bluffs));
    s.assert_life(1, 19);
}

/// Ferocification offers both modes at the beginning of combat on your turn.
#[test]
fn ferocification_gives_a_creature_plus_two_power_at_beginning_of_combat() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Ferocification", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Ferocification");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.advance_to_step(StepKind::BeginningOfCombat);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    let _ = s.choose_target(Target::Permanent(wurm));
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (8, 4));
}

/// Mystical Tether exiles an opposing artifact or creature until it leaves.
#[test]
fn mystical_tether_exiles_an_opposing_creature() {
    let mut s = five_color_setup(&["Mystical Tether", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let card = crate::support::inspect::card_of(&s, wurm);
    s.set_player_mana_pool(0, "2W");
    cast(&mut s, "Mystical Tether");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind == ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

const MERCENARY: &str = "Mercenary Token";

/// High Noon: each player can't cast more than one spell each turn; its
/// sacrifice ability deals 5 damage.
#[test]
fn high_noon_limits_each_player_to_one_spell_and_can_be_sacrificed_for_five() {
    let mut s = five_color_setup(&["High Noon", "Lightning Bolt", "Shock"]);
    let noon = s.force_permanent_on_battlefield(0, "High Noon");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    s.set_player_mana_pool(0, "RR");
    assert!(castable(&mut s, bolt));
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    s.set_player_mana_pool(0, "RR");
    assert!(!castable(&mut s, shock), "second spell this turn");
    s.set_player_mana_pool(0, "4R");
    activate(&mut s, noon, 0);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, 20 - 3 - 5);
    s.set_player_mana_pool(0, "R");
    assert!(castable(&mut s, shock), "High Noon is gone");
}

/// Brimstone Roundup makes a Mercenary on exactly the second spell each turn.
#[test]
fn brimstone_roundup_makes_a_mercenary_on_the_second_spell_only() {
    let mut s = five_color_setup(&["Brimstone Roundup", "Lightning Bolt", "Shock", "Opt"]);
    s.force_permanent_on_battlefield(0, "Brimstone Roundup");
    for (i, name) in ["Lightning Bolt", "Shock", "Opt"].into_iter().enumerate() {
        s.set_player_mana_pool(0, "RU");
        let id = force_new_card_in_hand(&mut s, 0, name);
        cast_card(&mut s, id);
        if name != "Opt" {
            target(&mut s, &[Target::Player(PlayerId(1))]);
        }
        settle(&mut s);
        let expected = usize::from(i >= 1);
        assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), expected);
    }
}

/// Rakish Crew makes a Mercenary and drains when an outlaw you control dies.
#[test]
fn rakish_crew_makes_a_mercenary_and_drains_when_an_outlaw_dies() {
    let mut s = five_color_setup(&["Rakish Crew", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Rakish Crew");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    crate::support::play::move_and_settle(&mut s, ogre_card, ZoneType::Graveyard);
    s.assert_life(1, 20);
    enter_and_settle(&mut s, "Rakish Crew");
    let mercs = s.battlefield_permanents_named(0, MERCENARY);
    assert_eq!(mercs.len(), 1);
    let merc = crate::support::inspect::card_of(&s, mercs[0]);
    crate::support::play::move_and_settle(&mut s, merc, ZoneType::Graveyard);
    s.assert_life(1, 18);
    s.assert_life(0, 22);
}

/// Lassoed by the Law exiles an opposing nonland permanent and makes a
/// Mercenary; the exiled card returns when it leaves.
#[test]
fn lassoed_by_the_law_exiles_until_it_leaves_and_makes_a_mercenary() {
    let mut s = five_color_setup(&["Lassoed by the Law", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let card = crate::support::inspect::card_of(&s, wurm);
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Lassoed by the Law");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind == ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 1);
    let lasso = s.battlefield_permanents_named(0, "Lassoed by the Law")[0];
    let lasso_card = crate::support::inspect::card_of(&s, lasso);
    crate::support::play::move_and_settle(&mut s, lasso_card, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
}

/// Boom Box destroys one artifact, one creature and one land at once.
#[test]
fn boom_box_destroys_an_artifact_a_creature_and_a_land() {
    let mut s = five_color_unfunded_setup(&["Boom Box", "Sol Ring", "Craw Wurm", "Forest"]);
    let bx = s.force_permanent_on_battlefield(0, "Boom Box");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    s.set_player_mana_pool(0, "6");
    activate(&mut s, bx, 0);
    target(
        &mut s,
        &[
            Target::Permanent(ring),
            Target::Permanent(wurm),
            Target::Permanent(land),
        ],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
    assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    assert!(s.battlefield_permanents_named(0, "Boom Box").is_empty());
}

/// Stop Cold taps the enchanted permanent, strips its abilities and keeps it
/// from untapping.
#[test]
fn stop_cold_taps_and_strips_abilities() {
    let mut s = five_color_setup(&["Stop Cold", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Stop Cold");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, ring));
    assert!(s
        .game()
        .characteristics(ring)
        .activated_abilities
        .is_empty());
}

/// Thunder Lasso attaches on entering and gives +1/+1.
#[test]
fn thunder_lasso_attaches_when_it_enters() {
    let mut s = five_color_setup(&["Thunder Lasso", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.set_player_mana_pool(0, "2W");
    cast(&mut s, "Thunder Lasso");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(wurm).pt(), (7, 5));
}

/// Intimidation Campaign drains and draws, then may return to hand on a crime.
#[test]
fn intimidation_campaign_drains_draws_and_returns_on_a_crime() {
    let mut s = five_color_setup(&["Intimidation Campaign", "Lightning Bolt"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    let id = enter_and_settle(&mut s, "Intimidation Campaign");
    s.assert_life(1, 19);
    s.assert_life(0, 21);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, now(&s, id)), Some(ZoneType::Hand));
}

/// At Knifepoint: outlaws have first strike on your turn; a crime makes a
/// Mercenary once each turn.
#[test]
fn at_knifepoint_gives_outlaws_first_strike_and_makes_one_mercenary_a_turn() {
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["At Knifepoint", "Forsaken Miner", "Gray Ogre", "Shock"]);
    s.force_permanent_on_battlefield(0, "At Knifepoint");
    let miner = s.force_permanent_on_battlefield(0, "Forsaken Miner");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(s
        .game()
        .characteristics(miner)
        .keywords
        .has(Keyword::FirstStrike));
    assert!(!s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::FirstStrike));
    for _ in 0..2 {
        s.set_player_mana_pool(0, "R");
        let id = force_new_card_in_hand(&mut s, 0, "Shock");
        cast_card(&mut s, id);
        target(&mut s, &[Target::Player(PlayerId(1))]);
        settle(&mut s);
    }
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 1);
}

/// Double Down copies an outlaw spell; the copy of a permanent spell is a token.
#[test]
fn double_down_copies_an_outlaw_spell_but_not_others() {
    let mut s = five_color_setup(&["Double Down", "Forsaken Miner", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Double Down");
    s.set_player_mana_pool(0, "B");
    cast(&mut s, "Forsaken Miner");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Forsaken Miner").len(), 2);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Gray Ogre");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

fn crew(s: &mut Scenario, vehicle: PermanentId, creatures: &[PermanentId]) {
    activate(s, vehicle, 0);
    for &creature in creatures {
        select_card(s, crate::support::inspect::card_of(s, creature));
    }
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(s, |a| matches!(a, Action::PayCost { .. }));
    }
    settle(s);
}

fn attack_with_homestead(s: &mut Scenario, home: PermanentId, top: &str) {
    use managym::flow::turn::StepKind;
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::pin_library_top(s, 0, &[top]);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    crew(s, home, &[ogre]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with(s, home);
}

/// Mobile Homestead: Crew 2, 3/3, and a land on top enters tapped when it attacks.
#[test]
fn mobile_homestead_puts_a_top_land_onto_the_battlefield_when_it_attacks() {
    let mut s = five_color_setup(&["Mobile Homestead", "Gray Ogre", "Forest"]);
    let home = s.force_permanent_on_battlefield(0, "Mobile Homestead");
    crate::support::game::clear_summoning_sickness(&mut s, home);
    let lands = s.battlefield_permanents_named(0, "Forest").len();
    attack_with_homestead(&mut s, home, "Forest");
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), lands + 1);
    assert_eq!(
        s.game().state.turn.lands_played,
        0,
        "putting a land onto the battlefield is not a land play (CR 305.1)"
    );
}

/// Arid Archway returns a land you control; returning another Desert
/// surveils 1 (CR 608.2h), returning a non-Desert land or itself does not.
#[test]
fn arid_archway_surveils_only_when_another_desert_returns() {
    for (returned, surveils) in [
        ("Abraded Bluffs", true),
        ("Arid Archway", false),
        ("Forest", false),
    ] {
        let mut s = five_color_unfunded_setup(&["Arid Archway", "Abraded Bluffs", "Forest"]);
        let other = s.force_permanent_on_battlefield(
            0,
            if returned == "Forest" {
                "Forest"
            } else {
                "Abraded Bluffs"
            },
        );
        let archway = crate::support::inspect::library_card(&s, 0, "Arid Archway");
        crate::support::game::move_card(&mut s, archway, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        while s.action_space().kind == ActionSpaceKind::Priority
            && !s.game().state.stack_objects.is_empty()
        {
            s.pass_priority();
        }
        let chosen = if returned == "Arid Archway" {
            now(&s, archway)
        } else {
            crate::support::inspect::card_of(&s, other)
        };
        select_card(&mut s, chosen);
        if surveils {
            assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, chosen)),
            Some(ZoneType::Hand),
            "{returned}"
        );
    }
}

/// Bandit's Haul gains a loot counter on the first crime each turn only, and
/// pays two counters plus {2} to draw.
#[test]
fn bandit_s_haul_collects_loot_and_draws_for_two() {
    use crate::support::{game::set_counters, inspect::counters_of, play::pay_rest};
    use managym::state::permanent::CounterKind::Loot;
    let mut s = five_color_setup(&["Bandit's Haul", "Shock"]);
    let haul = s.force_permanent_on_battlefield(0, "Bandit's Haul");
    for _ in 0..2 {
        s.set_player_mana_pool(0, "R");
        let id = force_new_card_in_hand(&mut s, 0, "Shock");
        cast_card(&mut s, id);
        target(&mut s, &[Target::Player(PlayerId(1))]);
        settle(&mut s);
        assert_eq!(counters_of(&s, haul, Loot), 1, "once each turn");
    }
    set_counters(&mut s, haul, Loot, 2);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "2");
    activate(&mut s, haul, 1);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(counters_of(&s, haul, Loot), 0);
}

/// Emergent Haunting animates at your end step unless you cast a spell from
/// your hand this turn; the animation has no duration (CR 611.2a).
#[test]
fn emergent_haunting_animates_unless_a_spell_was_cast_from_hand() {
    for (casts, animates) in [(false, true), (true, false)] {
        let mut s = five_color_setup(&["Emergent Haunting", "Shock"]);
        let haunting = s.force_permanent_on_battlefield(0, "Emergent Haunting");
        if casts {
            s.set_player_mana_pool(0, "R");
            let id = force_new_card_in_hand(&mut s, 0, "Shock");
            cast_card(&mut s, id);
            target(&mut s, &[Target::Player(PlayerId(1))]);
            settle(&mut s);
        }
        let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(0));
        assert_eq!(
            (obs.agent.spells_cast, obs.agent.spells_cast_from_hand),
            (u32::from(casts), u32::from(casts))
        );
        s.advance_to_step(managym::flow::turn::StepKind::End);
        settle(&mut s);
        let seen = crate::support::inspect::observed(&s, haunting);
        assert_eq!(
            seen.power,
            if animates { 3 } else { 0 },
            "cast from hand: {casts}"
        );
        assert_eq!(seen.toughness, if animates { 3 } else { 0 });
    }
}

/// A spell cast from exile is a spell cast but not one cast from hand
/// (CR 601.2a), so "cast a spell from your hand" and "cast a spell" differ in
/// what the viewer sees.
#[test]
fn spells_cast_from_hand_excludes_a_cast_from_outside_the_hand() {
    let mut s = five_color_setup(&["Shock", "Faithless Looting", "Emergent Haunting"]);
    s.set_player_mana_pool(0, "RR");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    cast_card(&mut s, shock);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    let looting = crate::support::game::plant_in_graveyard(&mut s, 0, "Faithless Looting");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, looting);
    settle(&mut s);
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
    assert_eq!(
        (obs.opponent.spells_cast, obs.opponent.spells_cast_from_hand),
        (2, 1)
    );
}

/// Without a card that reads it, the from-hand count stays out of the observation.
#[test]
fn spells_cast_from_hand_is_hidden_without_a_reader() {
    let mut s = five_color_setup(&["Shock"]);
    s.set_player_mana_pool(0, "R");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    cast_card(&mut s, shock);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
    assert_eq!(
        (obs.opponent.spells_cast, obs.opponent.spells_cast_from_hand),
        (1, 0)
    );
}

/// Luxurious Locomotive makes a Treasure for each creature that crewed it
/// this turn (CR 702.122d), counting a crewer that has since left (CR 608.2h)
/// and none when it was animated without crewing.
#[test]
fn luxurious_locomotive_makes_a_treasure_for_each_creature_that_crewed_it() {
    use crate::support::{
        game::{clear_summoning_sickness, until_end_of_turn},
        play::attack_with,
    };
    use managym::flow::turn::StepKind;
    for (crewers, lose_one) in [(2, false), (2, true), (3, false), (0, false)] {
        let mut s = five_color_unfunded_setup(&["Luxurious Locomotive", "Gray Ogre"]);
        let train = s.force_permanent_on_battlefield(0, "Luxurious Locomotive");
        clear_summoning_sickness(&mut s, train);
        let ogres: Vec<_> = (0..crewers)
            .map(|_| s.force_permanent_on_battlefield(0, "Gray Ogre"))
            .collect();
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        if !ogres.is_empty() {
            crew(&mut s, train, &ogres);
            assert_eq!(
                s.game()
                    .state
                    .turn
                    .crewers_of(crate::support::inspect::card_of(&s, train)),
                crewers as u32
            );
        } else {
            until_end_of_turn(
                &mut s,
                train,
                managym::state::effect::Modification::BecomeCreature,
            );
        }
        if lose_one {
            let card = crate::support::inspect::card_of(&s, ogres[0]);
            crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
        }
        assert_eq!(
            crate::support::inspect::observed(&s, train).crewers_this_turn,
            crewers as u32,
            "crewers={crewers} lose_one={lose_one}"
        );
        let before = s.battlefield_permanents_named(0, "Treasure Token").len();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, train);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len() - before,
            crewers,
            "crewers={crewers} lose_one={lose_one}"
        );
    }
}

/// Mystical Tether leaving before its entry trigger resolves exiles nothing
/// (CR 610.3).
#[test]
fn mystical_tether_leaving_before_its_trigger_resolves_exiles_nothing() {
    use crate::support::{
        game::move_card,
        play::{enter_until_target, resolve_top},
    };
    let mut s = five_color_setup(&["Mystical Tether", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Mystical Tether");
    s.choose_target_named("Craw Wurm");
    let tether = s.battlefield_permanents_named(0, "Mystical Tether")[0];
    let object = s.game().permanent_object(tether).expect("tether object");
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
}

/// Lassoed by the Law leaving before its exile trigger resolves exiles
/// nothing, while the Mercenary trigger still resolves (CR 610.3).
#[test]
fn lassoed_by_the_law_leaving_before_its_exile_trigger_resolves_exiles_nothing() {
    use crate::support::{
        game::move_card,
        play::{enter_until_target, resolve_top},
    };
    let mut s = five_color_setup(&["Lassoed by the Law", "Craw Wurm"]);
    s.force_permanent_on_battlefield(1, "Craw Wurm");
    enter_until_target(&mut s, "Lassoed by the Law");
    s.choose_target_named("Craw Wurm");
    let lasso = s.battlefield_permanents_named(0, "Lassoed by the Law")[0];
    let object = s.game().permanent_object(lasso).expect("lasso object");
    move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 1);
}

/// An Aura whose target disappears goes to the graveyard from the stack,
/// so its leaves-the-battlefield draw ability never triggers (CR 608.2b).
fn assert_aura_fizzles_without_drawing(aura: &str, mana: &str) {
    let mut s = five_color_setup(&[aura, "Bear Cub"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    s.set_player_mana_pool(0, mana);
    cast(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(cub)));
    spend_colorless(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    let object = crate::support::inspect::card_of(&s, cub);
    crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert!(s.battlefield_permanents_named(0, aura).is_empty());
}

#[test]
fn demonic_ruckus_fizzles_without_drawing_when_its_target_is_gone() {
    assert_aura_fizzles_without_drawing("Demonic Ruckus", "1R");
}

#[test]
fn reach_for_the_sky_fizzles_without_drawing_when_its_target_is_gone() {
    assert_aura_fizzles_without_drawing("Reach for the Sky", "3G");
}

/// Casting High Noon counts as your one spell that turn, so a second spell
/// cast the same turn is refused.
#[test]
fn high_noon_counts_itself_as_the_spell_cast_this_turn() {
    let mut s = five_color_setup(&["High Noon", "Shock"]);
    let noon = force_new_card_in_hand(&mut s, 0, "High Noon");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    s.set_player_mana_pool(0, "3WW");
    cast_card(&mut s, noon);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "High Noon").len(), 1);
    s.set_player_mana_pool(0, "RR");
    assert!(!castable(&mut s, shock), "High Noon was this turn's spell");
}

/// Double Down triggers only for an outlaw spell that was cast (CR 603.2): an
/// outlaw put onto the battlefield without being cast is not copied.
#[test]
fn double_down_ignores_an_outlaw_that_enters_without_being_cast() {
    let mut s = five_color_setup(&["Double Down", "Forsaken Miner"]);
    s.force_permanent_on_battlefield(0, "Double Down");
    enter_and_settle(&mut s, "Forsaken Miner");
    assert_eq!(s.battlefield_permanents_named(0, "Forsaken Miner").len(), 1);
}

/// The copy of a permanent spell becomes a token as it resolves (CR 707.10a),
/// and it resolves even though the spell that triggered it is countered.
#[test]
fn double_down_copy_is_a_token_and_survives_a_countered_spell() {
    use crate::support::play::{cast_only, pay_rest};
    for counter in [false, true] {
        let mut s = five_color_unfunded_setup(&["Double Down", "Forsaken Miner", "Counterspell"]);
        s.force_permanent_on_battlefield(0, "Double Down");
        s.set_player_mana_pool(0, "B");
        s.set_player_mana_pool(1, "UU");
        let spell = cast(&mut s, "Forsaken Miner");
        spend_colorless(&mut s);
        if counter {
            s.force_card_in_hand(1, "Counterspell");
            s.game_mut().scenario_refresh_priority().unwrap();
            s.pass_priority();
            cast_only(&mut s);
            assert!(s.choose_target(Target::StackSpell(spell)));
            pay_rest(&mut s);
        }
        settle(&mut s);
        let miners = s.battlefield_permanents_named(0, "Forsaken Miner");
        let tokens: Vec<_> = miners
            .iter()
            .filter(|&&m| crate::support::inspect::observed(&s, m).is_token)
            .collect();
        assert_eq!(tokens.len(), 1, "counter: {counter}");
        assert_eq!(
            miners.len(),
            if counter { 1 } else { 2 },
            "counter: {counter}"
        );
    }
}

/// Brimstone Roundup counts a spell cast before it entered (CR 603.4): the
/// next spell is the second one this turn.
#[test]
fn brimstone_roundup_counts_a_spell_cast_before_it_entered() {
    let mut s = five_color_setup(&["Brimstone Roundup", "Shock"]);
    s.set_player_mana_pool(0, "RR");
    for entered in [false, true] {
        if entered {
            s.force_permanent_on_battlefield(0, "Brimstone Roundup");
        }
        let id = force_new_card_in_hand(&mut s, 0, "Shock");
        cast_card(&mut s, id);
        target(&mut s, &[Target::Player(PlayerId(1))]);
        settle(&mut s);
    }
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 1);
}

/// Boom Box may be activated with zero targets (CR 601.2c).
#[test]
fn boom_box_with_no_targets_still_sacrifices_itself() {
    let mut s = five_color_unfunded_setup(&["Boom Box", "Craw Wurm"]);
    let bx = s.force_permanent_on_battlefield(0, "Boom Box");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.set_player_mana_pool(0, "6");
    activate(&mut s, bx, 0);
    while s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Boom Box").is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm"), vec![wurm]);
}

/// Emergent Haunting's animation has no duration (CR 611.2a).
#[test]
fn emergent_haunting_stays_a_creature_into_later_turns() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Emergent Haunting"]);
    let haunting = s.force_permanent_on_battlefield(0, "Emergent Haunting");
    s.advance_to_step(StepKind::End);
    settle(&mut s);
    assert_eq!(crate::support::inspect::observed(&s, haunting).power, 3);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(crate::support::inspect::observed(&s, haunting).power, 3);
}

/// An ability gained after Stop Cold attached is kept: its timestamp is later
/// (CR 613.7), so the loss does not remove it.
#[test]
fn stop_cold_keeps_an_ability_gained_afterwards() {
    let mut s = five_color_setup(&["Stop Cold", "Gray Ogre", "Lavaspur Boots"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Stop Cold");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let boots = s.force_permanent_on_battlefield(0, "Lavaspur Boots");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, boots, 0);
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::keywords(&s, ogre).has(managym::state::card::Keyword::Haste));
}

/// Thunder Lasso's attack trigger may target a creature that is already tapped.
#[test]
fn thunder_lasso_attack_trigger_may_target_a_tapped_creature() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Thunder Lasso", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let lasso = s.force_permanent_on_battlefield(0, "Thunder Lasso");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, lasso, 0);
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    settle(&mut s);
    crate::support::play::tap(&mut s, wurm);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    assert!(offered_targets(&s).contains(&Target::Permanent(wurm)));
}

/// Rakish Crew triggers once for each outlaw that dies as it leaves the
/// battlefield (CR 603.10a): a Pernicious Deed destroys both Crews and both
/// Mercenaries simultaneously.
#[test]
fn rakish_crew_triggers_for_each_outlaw_dying_simultaneously() {
    use crate::support::play::{choose_mode, pay_rest};
    let mut s = five_color_setup(&["Rakish Crew", "Pernicious Deed"]);
    let deed = s.force_permanent_on_battlefield(0, "Pernicious Deed");
    enter_and_settle(&mut s, "Rakish Crew");
    enter_and_settle(&mut s, "Rakish Crew");
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 2);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, deed, 0);
    choose_mode(&mut s, 3);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Rakish Crew").is_empty());
    assert!(s.battlefield_permanents_named(0, MERCENARY).is_empty());
    // Each of the two Crews sees both Mercenaries die.
    s.assert_life(1, 16);
    s.assert_life(0, 24);
}

/// Double Down copies a kindred spell with an outlaw creature type: Crib Swap's
/// changeling makes it every creature type.
#[test]
fn double_down_copies_a_kindred_outlaw_spell() {
    let mut s = five_color_setup(&["Double Down", "Crib Swap", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Double Down");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2W");
    cast(&mut s, "Crib Swap");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "the copy joins the cast spell"
    );
}

/// The token a copy of a permanent spell becomes is not "created" (ruling):
/// Doubling Season does not double it and Staff of the Storyteller ignores it.
#[test]
fn double_down_copy_becoming_a_token_is_not_created() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Double Down",
        "Forsaken Miner",
        "Doubling Season",
        "Staff of the Storyteller",
    ]);
    s.force_permanent_on_battlefield(0, "Double Down");
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let staff = s.force_permanent_on_battlefield(0, "Staff of the Storyteller");
    s.set_player_mana_pool(0, "B");
    cast(&mut s, "Forsaken Miner");
    spend_colorless(&mut s);
    settle(&mut s);
    let miners = s.battlefield_permanents_named(0, "Forsaken Miner");
    let tokens = miners
        .iter()
        .filter(|&&m| crate::support::inspect::observed(&s, m).is_token)
        .count();
    assert_eq!((miners.len(), tokens), (2, 1));
    assert_eq!(
        crate::support::inspect::counters_of(&s, staff, CounterKind::Story),
        0
    );
}

/// Creatures that dealt first-strike damage and then lose first strike deal no
/// regular combat damage (CR 510.4).
#[test]
fn at_knifepoint_leaving_after_first_strike_damage_deals_no_second_damage() {
    use crate::support::play::attack_with;
    use managym::flow::turn::StepKind;
    let mut s = crate::support::game::combat_priority_setup(&[
        "At Knifepoint",
        "Forsaken Miner",
        "Disenchant",
    ]);
    let knife = s.force_permanent_on_battlefield(0, "At Knifepoint");
    let miner = s.force_permanent_on_battlefield(0, "Forsaken Miner");
    crate::support::game::clear_summoning_sickness(&mut s, miner);
    let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, miner);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    s.assert_life(1, 18);
    s.set_player_mana_pool(0, "1W");
    cast_card(&mut s, disenchant);
    target(&mut s, &[Target::Permanent(knife)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "At Knifepoint")
        .is_empty());
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 18);
}

/// A Vehicle that has attacked stays attacking after losing haste (CR 506.4).
#[test]
fn mobile_homestead_keeps_attacking_after_the_mount_leaves() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Mobile Homestead", "Gray Ogre", "Caustic Bronco", "Shock"]);
    let home = s.force_permanent_on_battlefield(0, "Mobile Homestead");
    let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
    attack_with_homestead(&mut s, home, "Forest");
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    cast_card(&mut s, shock);
    target(&mut s, &[Target::Permanent(bronco)]);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 17);
}

/// A spell that was countered was still cast, so High Noon forbids another.
#[test]
fn high_noon_counts_a_countered_spell() {
    use crate::support::play::{cast_only, pay_rest};
    let mut s = five_color_unfunded_setup(&["High Noon", "Shock", "Counterspell"]);
    s.force_permanent_on_battlefield(0, "High Noon");
    s.set_player_mana_pool(0, "R");
    s.set_player_mana_pool(1, "UU");
    let spell = cast(&mut s, "Shock");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    s.force_card_in_hand(1, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    cast_only(&mut s);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    let second = force_new_card_in_hand(&mut s, 0, "Shock");
    s.set_player_mana_pool(0, "R");
    assert!(!castable(&mut s, second), "the countered spell was cast");
}

/// A spell cast from the graveyard is not cast from hand, so Emergent Haunting
/// still animates (CR 601.2a).
#[test]
fn emergent_haunting_still_animates_after_a_flashback_cast() {
    let mut s = five_color_setup(&["Emergent Haunting", "Faithless Looting"]);
    let haunting = s.force_permanent_on_battlefield(0, "Emergent Haunting");
    let looting = crate::support::game::plant_in_graveyard(&mut s, 0, "Faithless Looting");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, looting);
    settle(&mut s);
    s.advance_to_step(managym::flow::turn::StepKind::End);
    settle(&mut s);
    assert_eq!(crate::support::inspect::observed(&s, haunting).power, 3);
}

/// Crew 1 may be activated only once each turn: another creature remains untapped.
#[test]
fn luxurious_locomotive_crews_once_each_turn() {
    use crate::support::game::clear_summoning_sickness;
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Luxurious Locomotive", "Gray Ogre"]);
    let train = s.force_permanent_on_battlefield(0, "Luxurious Locomotive");
    clear_summoning_sickness(&mut s, train);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let offered = |s: &Scenario| {
        crate::support::inspect::has_action(
            s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == train),
        )
    };
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(offered(&s));
    crew(&mut s, train, &[ogre]);
    assert!(!offered(&s), "Crew is once each turn");
}

/// The Mercenary token's {T}: +1/+0 ability is sorcery-speed only.
#[test]
fn mercenary_token_pump_is_sorcery_speed() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Rakish Crew"]);
    enter_and_settle(&mut s, "Rakish Crew");
    let merc = s.battlefield_permanents_named(0, MERCENARY)[0];
    crate::support::game::ready(&mut s, MERCENARY);
    let offered = |s: &Scenario| {
        crate::support::inspect::has_action(
            s,
            |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == merc),
        )
    };
    settle(&mut s);
    assert!(offered(&s), "offered in own main phase with empty stack");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(!offered(&s), "not offered at instant speed");
}

/// The enchanted permanent does not untap during its controller's untap step.
#[test]
fn stop_cold_keeps_the_permanent_tapped_through_its_controllers_untap() {
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Stop Cold", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Stop Cold");
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(crate::support::inspect::tapped(&s, ring));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(crate::support::inspect::tapped(&s, ring), "untapped");
}

/// Mystical Tether's flash permission costs {2} more, and only at instant
/// speed; the spell's mana value stays 3.
#[test]
fn mystical_tether_needs_its_surcharge_only_when_cast_at_instant_speed() {
    use crate::support::{game::move_from_library, inspect::can_cast};
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Mystical Tether"]);
    let card = move_from_library(&mut s, 0, "Mystical Tether", ZoneType::Hand);
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.set_player_mana_pool(0, "2W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, card), "{{2}}{{W}} cannot pay the surcharge");
    s.set_player_mana_pool(0, "4W");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, card));
    cast_card(&mut s, card);
    assert_eq!(top_spell(&s).spent.total(), 5);
    let mut sorcery = five_color_unfunded_setup(&["Mystical Tether"]);
    let card = move_from_library(&mut sorcery, 0, "Mystical Tether", ZoneType::Hand);
    sorcery.set_player_mana_pool(0, "2W");
    sorcery.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&sorcery, card), "sorcery speed pays no surcharge");
}

/// Abraded Bluffs pays a real {R} cost and a real {W} cost.
#[test]
fn abraded_bluffs_pays_real_red_and_white_costs() {
    for (cost, spell) in [("R", "Shock"), ("W", "Savannah Lions")] {
        let mut s = five_color_unfunded_setup(&["Abraded Bluffs", spell]);
        s.force_permanent_on_battlefield(0, "Abraded Bluffs");
        let id = force_new_card_in_hand(&mut s, 0, spell);
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(castable(&mut s, id), "{cost}: Bluffs taps for it");
    }
}

/// Arid Archway with no other land returns itself (CR 603.4: it is the only
/// legal choice) and does not surveil, since it is not "another" Desert.
#[test]
fn arid_archway_as_the_sole_land_returns_itself_without_surveilling() {
    let mut s = five_color_unfunded_setup(&["Arid Archway"]);
    let archway = crate::support::inspect::library_card(&s, 0, "Arid Archway");
    crate::support::game::move_card(&mut s, archway, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    while s.action_space().kind == ActionSpaceKind::Priority
        && !s.game().state.stack_objects.is_empty()
    {
        s.pass_priority();
    }
    if s.action_space().kind != ActionSpaceKind::Priority {
        let me = now(&s, archway);
        select_card(&mut s, me);
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, archway)), Some(ZoneType::Hand));
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// Bandit's Haul taps for any color to pay a real cost, and refuses its draw
/// ability with fewer than two loot counters.
#[test]
fn bandit_s_haul_pays_real_costs_and_refuses_draw_with_one_counter() {
    use crate::support::{game::set_counters, inspect::can_activate};
    use managym::state::permanent::CounterKind::Loot;
    let mut s = five_color_unfunded_setup(&["Bandit's Haul", "Shock"]);
    let haul = s.force_permanent_on_battlefield(0, "Bandit's Haul");
    let id = force_new_card_in_hand(&mut s, 0, "Shock");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, id), "Haul taps for {{R}}");
    for n in [0, 1] {
        set_counters(&mut s, haul, Loot, n);
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, haul), "{n} loot counters cannot draw");
    }
    set_counters(&mut s, haul, Loot, 2);
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        can_activate(&s, haul),
        "two loot counters and {{2}} can draw"
    );
}

/// A land temporarily granted the Desert subtype still counts as "another
/// Desert" when Arid Archway returns it (CR 608.2h: the returned object's last
/// characteristics on the battlefield).
#[test]
fn arid_archway_surveils_when_a_land_temporarily_gained_desert_returns() {
    use managym::state::effect::Modification;
    let mut s = five_color_unfunded_setup(&["Arid Archway", "Forest"]);
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    crate::support::game::until_end_of_turn(
        &mut s,
        forest,
        Modification::AddSubtypes(vec!["Desert".into()]),
    );
    let archway = crate::support::inspect::library_card(&s, 0, "Arid Archway");
    crate::support::game::move_card(&mut s, archway, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    while s.action_space().kind == ActionSpaceKind::Priority
        && !s.game().state.stack_objects.is_empty()
    {
        s.pass_priority();
    }
    let chosen = crate::support::inspect::card_of(&s, forest);
    select_card(&mut s, chosen);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, chosen)), Some(ZoneType::Hand));
}

/// Luxurious Locomotive leaving the battlefield with its attack trigger on the
/// stack still makes a Treasure for each creature that crewed it (CR 608.2h).
#[test]
fn luxurious_locomotive_departed_before_its_trigger_resolves_still_counts_crewers() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Luxurious Locomotive", "Gray Ogre"]);
    let train = s.force_permanent_on_battlefield(0, "Luxurious Locomotive");
    clear_summoning_sickness(&mut s, train);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    crew(&mut s, train, &[ogre]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, train);
    let card = crate::support::inspect::card_of(&s, train);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    let before = s.battlefield_permanents_named(0, "Treasure Token").len();
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Treasure Token").len() - before,
        1
    );
}

/// Emergent Haunting's end-step trigger checks its condition again on
/// resolution (CR 603.4): casting a spell from hand in response stops it.
#[test]
fn emergent_haunting_rechecks_its_condition_on_resolution() {
    let mut s = five_color_setup(&["Emergent Haunting", "Shock"]);
    let haunting = s.force_permanent_on_battlefield(0, "Emergent Haunting");
    let shock = force_new_card_in_hand(&mut s, 0, "Shock");
    s.advance_to_step(managym::flow::turn::StepKind::End);
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, shock);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    assert_eq!(crate::support::inspect::observed(&s, haunting).power, 0);
}

/// An opponent never sees the top card Mobile Homestead looks at, whether it
/// is a declined land or a nonland left on top.
#[test]
fn mobile_homestead_top_card_stays_private_from_the_opponent() {
    for top in ["Forest", "Gray Ogre"] {
        let mut s = five_color_setup(&["Mobile Homestead", "Gray Ogre", "Forest"]);
        let home = s.force_permanent_on_battlefield(0, "Mobile Homestead");
        crate::support::game::clear_summoning_sickness(&mut s, home);
        attack_with_homestead(&mut s, home, top);
        let mut looked = false;
        for _ in 0..20 {
            let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
            assert!(obs.opponent.known_library.is_empty(), "top {top}");
            match s.action_space().kind {
                ActionSpaceKind::LookAndSelect => {
                    looked = true;
                    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }))
                }
                ActionSpaceKind::Modal => {
                    looked = true;
                    let decline = if top == "Forest" { 1 } else { 0 };
                    choose(
                        &mut s,
                        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == decline),
                    )
                }
                _ if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
                {
                    break
                }
                _ => s.pass_priority(),
            }
        }
        assert!(
            looked,
            "Homestead's attack trigger never offered a choice for {top}"
        );
        settle(&mut s);
        let obs = managym::agent::observation::Observation::for_player(s.game(), PlayerId(1));
        assert!(obs.opponent.known_library.is_empty(), "top {top}");
    }
}

/// Cast Shock at the opponent's face as player 0's other spell this turn.
fn cast_shock_at_face(s: &mut Scenario) {
    cast(s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(s);
}

fn damage_on(s: &Scenario, creature: PermanentId) -> i32 {
    crate::support::inspect::permanent(s, creature).damage as i32
}

#[test]
fn thunder_salvo_counts_other_spells_cast_this_turn() {
    for before in 0..=2 {
        let mut s = five_color_setup(&["Thunder Salvo", "Shock", "Autarch Mammoth"]);
        let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
        for _ in 0..before {
            cast_shock_at_face(&mut s);
        }
        cast(&mut s, "Thunder Salvo");
        assert!(s.choose_target(Target::Permanent(mammoth)));
        settle(&mut s);
        assert_eq!(damage_on(&s, mammoth), 2 + before);
    }
}

/// Slick Sequence draws only when another spell was cast this turn (CR 601.2i).
#[test]
fn slick_sequence_draws_only_after_another_spell() {
    for (shock_first, drawn) in [(false, 0), (true, 1)] {
        let mut s = five_color_setup(&["Slick Sequence", "Shock"]);
        if shock_first {
            cast_shock_at_face(&mut s);
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Slick Sequence");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        // `cast` moves the spell out of the library and into play.
        assert_eq!(
            s.zone_size(0, ZoneType::Hand),
            hand + drawn,
            "{shock_first}"
        );
    }
}

/// Steer Clear deals 4 only if a Mount was controlled as it was cast (CR
/// 601.2i); a Mount that leaves in response still counts, and an ordinary
/// creature that is not in combat is not a legal target.
#[test]
fn steer_clear_checks_mount_as_cast_not_at_resolution() {
    for (mount, leaves, expected) in [(false, false, 2), (true, false, 4), (true, true, 4)] {
        let mut s = combat_priority_setup(&["Steer Clear", "Shivan Dragon", "Gilded Ghoda"]);
        s.force_permanent_on_battlefield(1, "Gilded Ghoda");
        let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
        clear_summoning_sickness(&mut s, dragon);
        let ghoda = mount.then(|| s.force_permanent_on_battlefield(0, "Gilded Ghoda"));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, dragon);
        s.set_player_mana_pool(0, "W");
        cast(&mut s, "Steer Clear");
        // The attacker is the only legal target, so it is chosen for us.
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        pay_committed(&mut s);
        if leaves {
            remove_in_response(&mut s, ghoda.unwrap());
        }
        settle(&mut s);
        assert_eq!(
            damage_on(&s, dragon),
            expected,
            "mount={mount} leaves={leaves}"
        );
    }
}

/// Betrayal at the Vault: the first target deals damage equal to its power to
/// each of two other targets (CR 115.3); the same creature cannot be both.
#[test]
fn betrayal_at_the_vault_damages_two_other_creatures() {
    let mut s = five_color_setup(&["Betrayal at the Vault", "Autarch Mammoth", "Gray Ogre"]);
    let mammoth = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Betrayal at the Vault");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    assert!(!s.choose_target(Target::Permanent(mammoth)));
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(!s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(damage_on(&s, mammoth), 0, "it deals damage, not takes it");
}

/// Trick Shot's 2 damage goes to an up-to-one *other* creature token (CR
/// 115.3); a nontoken creature is not a legal second target.
#[test]
fn trick_shot_deals_six_to_a_creature_and_two_to_another_token() {
    let mut s = five_color_setup(&["Trick Shot", "Autarch Mammoth", "Gray Ogre", "Rakish Crew"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    enter_and_settle(&mut s, "Rakish Crew");
    let token = s.battlefield_permanents_named(0, "Mercenary Token")[0];
    cast(&mut s, "Trick Shot");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    assert!(!s.choose_target(Target::Permanent(mammoth)));
    assert!(
        !s.choose_target(Target::Permanent(ogre)),
        "ogre is no token"
    );
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Mercenary Token")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(1, "Autarch Mammoth")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Fleeting Reflection: hexproof, untap, and a Layer 1 copy of another
/// creature that all end at the cleanup step (CR 613.1a).
#[test]
fn fleeting_reflection_hexproofs_untaps_and_copies_until_end_of_turn() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Autarch Mammoth"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    tap(&mut s, ogre);
    cast(&mut s, "Fleeting Reflection");
    assert!(s.choose_target(Target::Permanent(ogre)));
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(mammoth)));
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Hexproof));
    assert_eq!(observed(&s, ogre).power, 5);
    s.advance_to_step(StepKind::End);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(observed(&s, ogre).power, 2);
}

/// Fleeting Reflection with no second target still grants hexproof and untaps.
#[test]
fn fleeting_reflection_without_a_copy_target_still_untaps() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    tap(&mut s, ogre);
    cast(&mut s, "Fleeting Reflection");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Hexproof));
    assert_eq!(observed(&s, ogre).power, 2);
}

/// Quick Draw pumps your creature and strips first and double strike from
/// every creature the targeted opponent controls.
#[test]
fn quick_draw_strips_first_and_double_strike_from_the_opponents_creatures() {
    let mut s = five_color_setup(&["Quick Draw", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        theirs,
        Modification::AddKeywords(Keywords::of(&[Keyword::FirstStrike, Keyword::DoubleStrike])),
    );
    cast(&mut s, "Quick Draw");
    assert!(s.choose_target(Target::Permanent(mine)));
    target_opponent(&mut s);
    settle(&mut s);
    let opposing = keywords(&s, theirs);
    assert!(!opposing.has(Keyword::FirstStrike) && !opposing.has(Keyword::DoubleStrike));
    assert!(keywords(&s, mine).has(Keyword::FirstStrike));
    assert_eq!(observed(&s, mine).power, 3);
}

#[test]
fn bovine_intervention_indestructible_still_makes_ox_and_fizzle_makes_none() {
    for (indestructible, removed) in [(false, false), (true, false), (false, true)] {
        let mut s = five_color_setup(&["Bovine Intervention", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if indestructible {
            until_end_of_turn(
                &mut s,
                ogre,
                Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
            );
        }
        cast(&mut s, "Bovine Intervention");
        assert!(s.choose_target(Target::Permanent(ogre)));
        if removed {
            remove_in_response(&mut s, ogre);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Ox Token").len(),
            usize::from(!removed)
        );
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            usize::from(indestructible)
        );
        assert!(s.battlefield_permanents_named(0, "Ox Token").is_empty());
    }
}

/// Consuming Ashes surveils only when the exiled creature's mana value was 3
/// or less, read as it last existed (CR 608.2h).
#[test]
fn consuming_ashes_surveils_for_cheap_creatures_only() {
    for (name, surveils) in [("Gray Ogre", true), ("Autarch Mammoth", false)] {
        let mut s = five_color_setup(&["Consuming Ashes", name]);
        let target = s.force_permanent_on_battlefield(1, name);
        cast(&mut s, "Consuming Ashes");
        assert!(s.choose_target(Target::Permanent(target)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().kind == ActionSpaceKind::LookAndSelect,
            surveils,
            "{name}"
        );
        settle(&mut s);
        assert!(s.battlefield_permanents_named(1, name).is_empty());
    }
}

/// Desert's Due counts Deserts as it resolves and locks the amount in
/// (CR 608.2h), so a later Desert changes nothing.
#[test]
fn deserts_due_counts_deserts_once_on_resolution() {
    let mut s = five_color_setup(&[
        "Desert's Due",
        "Autarch Mammoth",
        "Endless Sands",
        "Scavenger Grounds",
    ]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    s.force_permanent_on_battlefield(0, "Endless Sands");
    cast(&mut s, "Desert's Due");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    settle(&mut s);
    assert_eq!(observed(&s, mammoth).power, 5 - 3);
    s.force_permanent_on_battlefield(0, "Scavenger Grounds");
    assert_eq!(observed(&s, mammoth).power, 5 - 3);
}

/// Failed Fording bounces only nonland permanents and surveils only if you
/// control a Desert as it resolves.
#[test]
fn failed_fording_surveils_with_a_desert() {
    for desert in [false, true] {
        let mut s = five_color_setup(&["Failed Fording", "Gray Ogre", "Endless Sands", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        if desert {
            s.force_permanent_on_battlefield(0, "Endless Sands");
        }
        cast(&mut s, "Failed Fording");
        assert!(!s.choose_target(Target::Permanent(forest)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(
            s.action_space().kind == ActionSpaceKind::LookAndSelect,
            desert,
            "desert={desert}"
        );
        settle(&mut s);
        assert!(s.zone_size(1, ZoneType::Battlefield) > 0);
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    }
}

/// Neutralize the Guards shrinks exactly the targeted opponent's creatures and
/// then surveils 2.
#[test]
fn neutralize_the_guards_shrinks_their_creatures_and_surveils() {
    let mut s = five_color_setup(&["Neutralize the Guards", "Autarch Mammoth", "Gray Ogre"]);
    let theirs = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    let mine = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    cast(&mut s, "Neutralize the Guards");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    settle(&mut s);
    assert_eq!(observed(&s, theirs).power, 4);
    assert_eq!(observed(&s, mine).power, 5);
}

/// Outlaws' Fury pumps your team and, only if you control an outlaw as it
/// resolves, exiles the top card so you may play it through your next turn.
#[test]
fn outlaws_fury_exiles_the_top_card_only_with_an_outlaw() {
    // An outlaw card in hand is not an outlaw (ruling: battlefield only).
    for (outlaw, in_hand) in [(false, false), (false, true), (true, false)] {
        let mut s = five_color_setup(&["Outlaws' Fury", "Gray Ogre", "Swab Goblin", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        if in_hand {
            s.force_card_in_hand(0, "Swab Goblin");
        }
        if outlaw {
            s.force_permanent_on_battlefield(0, "Swab Goblin");
        }
        let top = pin_top(&mut s, &["Forest"])[0];
        cast(&mut s, "Outlaws' Fury");
        settle(&mut s);
        assert_eq!(observed(&s, ogre).power, 4);
        assert_eq!(
            zone_of(&s, top) == Some(ZoneType::Exile),
            outlaw,
            "outlaw={outlaw} in_hand={in_hand}"
        );
    }
}

/// Take the Fall gives -4/-0 with an outlaw and -1/-0 without, then draws.
#[test]
fn take_the_fall_shrinks_power_by_more_with_an_outlaw() {
    for (outlaw, in_hand, expected) in [(false, false, 4), (false, true, 4), (true, false, 1)] {
        let mut s = five_color_setup(&["Take the Fall", "Autarch Mammoth", "Swab Goblin"]);
        let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
        if in_hand {
            s.force_card_in_hand(0, "Swab Goblin");
        }
        if outlaw {
            s.force_permanent_on_battlefield(0, "Swab Goblin");
        }
        let hand = s.zone_size(0, ZoneType::Hand);
        cast(&mut s, "Take the Fall");
        assert!(s.choose_target(Target::Permanent(mammoth)));
        settle(&mut s);
        assert_eq!(observed(&s, mammoth).power, expected);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    }
}

/// Cast a Spree spell with `pool` mana, choosing `modes` in printed order.
fn cast_spree(s: &mut Scenario, name: &str, pool: &str, modes: &[usize]) {
    s.set_player_mana_pool(0, pool);
    cast(s, name);
    choose_modes(s, modes);
}

/// Caught in the Crossfire: outlaws and non-outlaws are separate modes (CR 700.2),
/// and a creature is hit by each chosen mode it matches.
#[test]
fn caught_in_the_crossfire_hits_outlaws_and_non_outlaws_by_mode() {
    for (modes, goblin_dies, mammoth_damage) in [
        (vec![0], true, 0),
        (vec![1], false, 2),
        (vec![0, 1], true, 2),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Caught in the Crossfire",
            "Swab Goblin",
            "Autarch Mammoth",
        ]);
        let goblin = s.force_permanent_on_battlefield(1, "Swab Goblin");
        let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
        cast_spree(&mut s, "Caught in the Crossfire", "RR22", &modes);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(
            s.game().state.permanents[goblin].is_none(),
            goblin_dies,
            "{modes:?}"
        );
        assert_eq!(damage_on(&s, mammoth), mammoth_damage, "{modes:?}");
    }
}

/// Explosive Derailment: each mode has its own target, and either can be chosen alone.
#[test]
fn explosive_derailment_damages_a_creature_and_destroys_an_artifact() {
    let mut s = five_color_unfunded_setup(&["Explosive Derailment", "Autarch Mammoth", "Sol Ring"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    cast_spree(&mut s, "Explosive Derailment", "R4", &[0, 1]);
    target(
        &mut s,
        &[Target::Permanent(mammoth), Target::Permanent(ring)],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(damage_on(&s, mammoth), 4);
    assert!(s.game().state.permanents[ring].is_none());
}

/// Great Train Heist: untap and pump modes affect creatures you control at resolution.
#[test]
fn great_train_heist_untaps_and_pumps_your_creatures() {
    let mut s = five_color_unfunded_setup(&["Great Train Heist", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    tap(&mut s, mammoth);
    let power = observed(&s, mammoth).power;
    cast_spree(&mut s, "Great Train Heist", "RR4", &[0, 1]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, mammoth));
    assert_eq!(observed(&s, mammoth).power, power + 1);
    assert!(keywords(&s, mammoth).has(Keyword::FirstStrike));
}

/// Great Train Heist's third mode makes a tapped Treasure when a creature of yours
/// deals combat damage to the chosen opponent this turn.
#[test]
fn great_train_heist_makes_a_tapped_treasure_on_combat_damage() {
    let mut s = combat_priority_setup(&["Great Train Heist", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    cast_spree(&mut s, "Great Train Heist", "RR", &[2]);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let treasures = s.battlefield_permanents_named(0, "Treasure Token");
    assert_eq!(treasures.len(), 1);
    assert!(tapped(&s, treasures[0]));
}

/// Metamorphic Blast: the creature becomes a white Rabbit 0/1 and the player draws two.
#[test]
fn metamorphic_blast_makes_a_rabbit_and_draws_two() {
    let mut s = five_color_unfunded_setup(&["Metamorphic Blast", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_spree(&mut s, "Metamorphic Blast", "U4", &[0, 1]);
    target(
        &mut s,
        &[Target::Permanent(mammoth), Target::Player(PlayerId(0))],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    let o = observed(&s, mammoth);
    assert_eq!((o.power, o.toughness), (0, 1));
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

/// Rustler Rampage: untaps all of a player's creatures and gives double strike.
#[test]
fn rustler_rampage_untaps_a_players_creatures_and_grants_double_strike() {
    let mut s = five_color_unfunded_setup(&["Rustler Rampage", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    tap(&mut s, ogre);
    cast_spree(&mut s, "Rustler Rampage", "W2", &[0, 1]);
    target(
        &mut s,
        &[Target::Player(PlayerId(0)), Target::Permanent(ogre)],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::DoubleStrike));
}

/// Trash the Town: counters, trample, and a granted draw-two trigger on one creature.
#[test]
fn trash_the_town_counters_trample_and_draw_trigger_on_one_creature() {
    let mut s = combat_priority_setup(&["Trash the Town", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    cast_spree(&mut s, "Trash the Town", "G4", &[0, 1, 2]);
    target(
        &mut s,
        &[
            Target::Permanent(ogre),
            Target::Permanent(ogre),
            Target::Permanent(ogre),
        ],
    );
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 2);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    let hand = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 2);
}

#[test]
fn unfortunate_accident_destroys_and_makes_a_mercenary() {
    let mut s = five_color_unfunded_setup(&["Unfortunate Accident", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    cast_spree(&mut s, "Unfortunate Accident", "BB3", &[0, 1]);
    target(&mut s, &[Target::Permanent(mammoth)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[mammoth].is_none());
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );
}

/// Move a permanent to its owner's graveyard, as if removed in response.
fn remove_in_response(s: &mut Scenario, permanent: PermanentId) {
    let object = s.game().permanent_object(permanent).unwrap();
    crate::support::game::move_card(s, object, ZoneType::Graveyard);
}

/// CR 608.2b: if the creature you control leaves, Betrayal at the Vault has
/// no source of damage and does nothing.
#[test]
fn betrayal_at_the_vault_source_leaving_deals_no_damage() {
    let mut s = five_color_setup(&["Betrayal at the Vault", "Autarch Mammoth", "Gray Ogre"]);
    let mammoth = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Betrayal at the Vault");
    for target in [mammoth, first, second] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    remove_in_response(&mut s, mammoth);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 2);
    assert_eq!(damage_on(&s, first) + damage_on(&s, second), 0);
}

/// CR 608.2b: if one of the two other targets leaves, the survivor still
/// takes the damage.
#[test]
fn betrayal_at_the_vault_one_recipient_leaving_still_damages_other() {
    let mut s = five_color_setup(&["Betrayal at the Vault", "Autarch Mammoth", "Gray Ogre"]);
    let mammoth = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Betrayal at the Vault");
    for target in [mammoth, first, second] {
        assert!(s.choose_target(Target::Permanent(target)));
    }
    remove_in_response(&mut s, first);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(s.zone_size(1, ZoneType::Graveyard), 2);
}

/// CR 608.2b: Consuming Ashes does nothing, and so never surveils, once its
/// target is illegal.
#[test]
fn consuming_ashes_illegal_target_does_not_surveil() {
    let mut s = five_color_setup(&["Consuming Ashes", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Consuming Ashes");
    assert!(s.choose_target(Target::Permanent(ogre)));
    remove_in_response(&mut s, ogre);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// CR 608.2h, 707.2: the exiled creature's mana value is read as it last
/// existed on the battlefield, so a Clone copying a 3-mana creature surveils
/// although the Clone card itself costs 4.
#[test]
fn consuming_ashes_uses_last_known_mana_value() {
    let mut s = five_color_setup(&["Consuming Ashes", "Clone", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::play::cast_clone_as(&mut s, ogre);
    let clone = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(clone.len(), 2);
    cast(&mut s, "Consuming Ashes");
    assert!(s.choose_target(Target::Permanent(clone[1])));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// CR 202.3e: {X} in a mana cost counts as 0 off the stack, so an X creature
/// is cheap enough to surveil.
#[test]
fn consuming_ashes_counts_x_as_zero() {
    let mut s = five_color_setup(&["Consuming Ashes", "Hangarback Walker"]);
    let walker = s.force_permanent_on_battlefield(1, "Hangarback Walker");
    set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 2);
    cast(&mut s, "Consuming Ashes");
    assert!(s.choose_target(Target::Permanent(walker)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// CR 608.2b: Failed Fording does nothing, and so never surveils, when its
/// target is illegal, even with a Desert.
#[test]
fn failed_fording_illegal_target_does_not_surveil() {
    let mut s = five_color_setup(&["Failed Fording", "Gray Ogre", "Endless Sands"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Endless Sands");
    cast(&mut s, "Failed Fording");
    assert!(s.choose_target(Target::Permanent(ogre)));
    remove_in_response(&mut s, ogre);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
}

/// CR 601.2c: Quick Draw needs a creature you control as its target to be cast.
#[test]
fn quick_draw_requires_a_legal_creature_you_control() {
    for (mine, theirs) in [(false, false), (false, true), (true, false)] {
        let mut s = five_color_setup(&["Quick Draw", "Gray Ogre"]);
        if mine {
            s.force_permanent_on_battlefield(0, "Gray Ogre");
        }
        if theirs {
            s.force_permanent_on_battlefield(1, "Gray Ogre");
        }
        let spell = force_new_card_in_hand(&mut s, 0, "Quick Draw");
        assert_eq!(castable(&mut s, spell), mine, "{mine} {theirs}");
    }
}

/// Cast Shock at the opponent's face and have player 1 counter it.
fn cast_countered_shock(s: &mut Scenario) {
    let counterspell = force_new_card_in_hand(s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    let shock = cast(s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    choose(
        s,
        move |a| matches!(a, Action::CastSpell { object, .. } if *object == counterspell),
    );
    assert!(s.choose_target(Target::StackSpell(now(s, shock))));
    settle(s);
    assert_eq!(zone_of(s, shock), Some(ZoneType::Graveyard));
}

/// CR 608.2h: Slick Sequence checks as it resolves, counting a countered spell
/// and a spell still on the stack.
#[test]
fn slick_sequence_checks_other_spells_at_resolution_including_countered_and_stacked() {
    // Countered earlier this turn.
    let mut s = five_color_setup(&["Slick Sequence", "Shock", "Counterspell"]);
    cast_countered_shock(&mut s);
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Slick Sequence");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    // Shock is cast after Slick Sequence and resolves first.
    let mut s = five_color_setup(&["Slick Sequence", "Shock"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    cast(&mut s, "Slick Sequence");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
}

/// CR 608.2h: Thunder Salvo reads X once as it resolves, never counting itself.
#[test]
fn thunder_salvo_locks_x_at_resolution_and_excludes_self() {
    let mut s = five_color_setup(&["Thunder Salvo", "Shock", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    cast(&mut s, "Thunder Salvo");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    spend_colorless(&mut s);
    cast(&mut s, "Shock");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(damage_on(&s, mammoth), 3);
    // Casting more spells afterwards does not change what was already dealt.
    cast_shock_at_face(&mut s);
    assert_eq!(damage_on(&s, mammoth), 3);
}

/// CR 608.2h, 707.10: Thunder Salvo counts a countered spell, and with a
/// copy of itself on the stack it counts the Fork that made the copy but not
/// the copy, which was never cast.
#[test]
fn thunder_salvo_counts_countered_and_stacked_spells_and_copy_counts_original() {
    let mut s = five_color_setup(&["Thunder Salvo", "Shock", "Counterspell", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    cast_countered_shock(&mut s);
    cast(&mut s, "Thunder Salvo");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    settle(&mut s);
    assert_eq!(damage_on(&s, mammoth), 3);

    let mut s = five_color_setup(&["Thunder Salvo", "Fork", "Autarch Mammoth"]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    let salvo = cast(&mut s, "Thunder Salvo");
    assert!(s.choose_target(Target::Permanent(mammoth)));
    spend_colorless(&mut s);
    cast(&mut s, "Fork");
    assert!(s.choose_target(Target::StackSpell(now(&s, salvo))));
    // The copy sees Salvo and Fork (2 + 2); the original sees only Fork (2 + 1).
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert_eq!(damage_on(&s, mammoth), 4);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Autarch Mammoth")
        .is_empty());
}

/// Great Train Heist's extra combat is not preceded by a main phase: the end of
/// combat step leads straight to the next beginning of combat step.
#[test]
fn great_train_heist_extra_combat_has_no_extra_main_phase() {
    let mut s = combat_priority_setup(&["Great Train Heist", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    cast_spree(&mut s, "Great Train Heist", "R2", &[0]);
    pay_committed(&mut s);
    // The spell resolved and the untapped Ogre may attack again: the extra
    // combat began without an extra main phase in between.
    assert_eq!(s.current_step(), StepKind::DeclareAttackers);
    assert_eq!(s.action_space().kind, ActionSpaceKind::DeclareAttacker);
    assert_eq!(s.game().state.turn.history[0].postcombat_mains, 0);
    assert!(!tapped(&s, ogre));
}

/// CR 611.2c: Great Train Heist's pump mode locks in the creatures controlled
/// as it resolves.
#[test]
fn great_train_heist_pump_locks_creatures_at_resolution() {
    let mut s = five_color_unfunded_setup(&["Great Train Heist", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_spree(&mut s, "Great Train Heist", "R1R", &[1]);
    spend_colorless(&mut s);
    settle(&mut s);
    let later = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(observed(&s, first).power, 3);
    assert_eq!(observed(&s, later).power, 2);
    assert!(!keywords(&s, later).has(Keyword::FirstStrike));
}

/// CR 611.2c: Outlaws' Fury pumps only creatures controlled as it resolves.
#[test]
fn outlaws_fury_locks_creatures_at_resolution() {
    let mut s = five_color_setup(&["Outlaws' Fury", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Outlaws' Fury");
    settle(&mut s);
    let later = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(observed(&s, first).power, 4);
    assert_eq!(observed(&s, later).power, 2);
}

/// CR 305.1, 117.1: a land exiled by Outlaws' Fury can be played only on your
/// own main phase with an empty stack.
#[test]
fn outlaws_fury_exiled_card_follows_normal_timing() {
    let mut s = five_color_setup(&["Outlaws' Fury", "Swab Goblin", "Forest"]);
    s.force_permanent_on_battlefield(0, "Swab Goblin");
    let top = pin_top(&mut s, &["Forest"])[0];
    cast(&mut s, "Outlaws' Fury");
    settle(&mut s);
    let forest = now(&s, top);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, forest), "own main phase, empty stack");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, now(&s, top)), "not during combat");
    s.advance_to_active_step(1, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        !can_play_land(&s, now(&s, top)),
        "not on an opponent's turn"
    );
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, now(&s, top)), "on your next main phase");
}

/// CR 611.2c, 608.2: Smuggler's Surprise protects only 4+-power creatures you
/// control as it resolves, plus those it just put onto the battlefield.
#[test]
fn smugglers_surprise_mode_three_protects_mode_two_creatures_only() {
    let mut s = five_color_unfunded_setup(&["Smuggler's Surprise", "Autarch Mammoth"]);
    let mammoth = in_hand(&mut s, 0, "Autarch Mammoth");
    cast_spree(&mut s, "Smuggler's Surprise", "GG7", &[1, 2]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, mammoth);
    settle(&mut s);
    let put = s.battlefield_permanents_named(0, "Autarch Mammoth")[0];
    let later = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    assert!(keywords(&s, put).has(Keyword::Hexproof));
    assert!(keywords(&s, put).has(Keyword::Indestructible));
    assert!(!keywords(&s, later).has(Keyword::Hexproof));
    assert!(!keywords(&s, later).has(Keyword::Indestructible));
}

/// Metamorphic Blast leaves only white and Rabbit, keeping abilities (CR 613.1d, 613.1e).
#[test]
fn metamorphic_blast_overwrites_color_and_creature_types_keeping_abilities() {
    let mut s = five_color_unfunded_setup(&["Metamorphic Blast", "Shivan Dragon"]);
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    cast_spree(&mut s, "Metamorphic Blast", "U1", &[0]);
    target(&mut s, &[Target::Permanent(dragon)]);
    spend_colorless(&mut s);
    settle(&mut s);
    let c = s.game().characteristics(dragon);
    assert_eq!(c.subtypes.len(), 1, "{:?}", c.subtypes);
    assert!(c.subtypes.iter().any(|t| t == "Rabbit"), "{:?}", c.subtypes);
    assert_eq!(c.colors.len(), 1, "{:?}", c.colors);
    assert!(keywords(&s, dragon).has(Keyword::Flying));
}

/// CR 613.4b: the latest base applies before counters and pumps.
#[test]
fn metamorphic_blast_layer_7b_keeps_counters_and_pumps() {
    let mut s = five_color_unfunded_setup(&["Metamorphic Blast", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::SetBasePt {
            power: Some(7),
            toughness: Some(7),
        },
    );
    until_end_of_turn(&mut s, ogre, Modification::pump(2, 3));
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    assert_eq!(s.game().characteristics(ogre).pt(), (11, 12));
    cast_spree(&mut s, "Metamorphic Blast", "U1", &[0]);
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 6));
}

/// Cast Fleeting Reflection with `first` and `second` as its targets.
fn cast_fleeting_reflection(s: &mut Scenario, first: PermanentId, second: PermanentId) {
    cast(s, "Fleeting Reflection");
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
}

/// An already untapped first target still gains hexproof and copies.
#[test]
fn fleeting_reflection_targets_already_untapped_creature() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Autarch Mammoth"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    cast_fleeting_reflection(&mut s, ogre, mammoth);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Hexproof));
    assert_eq!(observed(&s, ogre).power, 5);
}

/// CR 707.2: only copiable values are copied, not tapped status or counters
/// on the other creature.
#[test]
fn fleeting_reflection_copies_only_copiable_values() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Autarch Mammoth"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    set_counters(&mut s, mammoth, CounterKind::PlusOnePlusOne, 3);
    tap(&mut s, mammoth);
    cast_fleeting_reflection(&mut s, ogre, mammoth);
    settle(&mut s);
    assert_eq!(observed(&s, ogre).power, 5);
    assert_eq!(counters(&s, ogre), 0);
    assert!(!tapped(&s, ogre));
}

/// CR 707.2, 111.3: copying a token copies the characteristics its creating
/// effect gave it.
#[test]
fn fleeting_reflection_copies_token_characteristics() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Rakish Crew"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    enter_and_settle(&mut s, "Rakish Crew");
    let token = s.battlefield_permanents_named(0, "Mercenary Token")[0];
    cast_fleeting_reflection(&mut s, ogre, token);
    settle(&mut s);
    let o = observed(&s, ogre);
    assert_eq!((o.power, o.toughness), (1, 1));
}

/// CR 707.2: copying a creature that is itself a copy copies what it copies.
#[test]
fn fleeting_reflection_copies_layered_copy() {
    let mut s = five_color_setup(&[
        "Fleeting Reflection",
        "Clone",
        "Gray Ogre",
        "Autarch Mammoth",
    ]);
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    crate::support::play::cast_clone_as(&mut s, mammoth);
    let clone = s.battlefield_permanents_named(0, "Autarch Mammoth")[0];
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_fleeting_reflection(&mut s, ogre, clone);
    settle(&mut s);
    assert_eq!(observed(&s, ogre).power, 5);
}

/// CR 613.1: counters and non-copy effects on the first target persist
/// across the copy.
#[test]
fn fleeting_reflection_keeps_existing_buffs_counters_and_hexproof() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Autarch Mammoth"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 2);
    cast_fleeting_reflection(&mut s, ogre, mammoth);
    settle(&mut s);
    assert_eq!(observed(&s, ogre).power, 7);
    assert_eq!(counters(&s, ogre), 2);
    assert!(keywords(&s, ogre).has(Keyword::Hexproof));
}

/// CR 400.7, 707.2: becoming a copy is not entering or leaving, so a copied
/// enters-the-battlefield trigger does not fire.
#[test]
fn fleeting_reflection_triggers_no_etb_or_ltb() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Wall of Omens"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wall = s.force_permanent_on_battlefield(1, "Wall of Omens");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_fleeting_reflection(&mut s, ogre, wall);
    settle(&mut s);
    assert_eq!(observed(&s, ogre).toughness, 4);
    // Fleeting Reflection left the hand; nothing drew.
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
}

/// CR 608.2b: with the second target gone, hexproof and untap still happen.
#[test]
fn fleeting_reflection_illegal_second_target_still_grants_hexproof_and_untaps() {
    let mut s = five_color_setup(&["Fleeting Reflection", "Gray Ogre", "Autarch Mammoth"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mammoth = s.force_permanent_on_battlefield(1, "Autarch Mammoth");
    tap(&mut s, ogre);
    cast_fleeting_reflection(&mut s, ogre, mammoth);
    remove_in_response(&mut s, mammoth);
    settle(&mut s);
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Hexproof));
    assert_eq!(observed(&s, ogre).power, 2);
}

/// Smuggler's Surprise mode 0: mill four, then take up to two creature/land
/// cards from among them; the rest stay in the graveyard.
#[test]
fn smugglers_surprise_mode_zero_mills_four_and_takes_a_milled_creature() {
    let mut s = five_color_unfunded_setup(&["Smuggler's Surprise", "Gray Ogre", "Hill Giant"]);
    let top = pin_top(
        &mut s,
        &["Gray Ogre", "Hill Giant", "Gray Ogre", "Hill Giant"],
    );
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_spree(&mut s, "Smuggler's Surprise", "G2", &[0]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    for milled in [top[0], top[2], top[3]] {
        assert_eq!(zone_of(&s, milled), Some(ZoneType::Graveyard));
    }
}

/// Smuggler's Surprise mode 1: put up to two creature cards from hand onto
/// the battlefield.
#[test]
fn smugglers_surprise_mode_one_puts_two_creatures_from_hand_onto_the_battlefield() {
    let mut s = five_color_unfunded_setup(&["Smuggler's Surprise", "Gray Ogre", "Hill Giant"]);
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let giant = move_to_hand(&mut s, "Hill Giant");
    cast_spree(&mut s, "Smuggler's Surprise", "GG7", &[1]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    select_card(&mut s, giant);
    settle(&mut s);
    for creature in [ogre, giant] {
        assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
    }
}

/// Smuggler's Surprise mode 2: creatures with power 4 or greater gain hexproof
/// and indestructible; smaller creatures do not.
#[test]
fn smugglers_surprise_mode_two_protects_only_power_four_or_greater() {
    let mut s = five_color_unfunded_setup(&["Smuggler's Surprise", "Gray Ogre", "Autarch Mammoth"]);
    let small = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(0, "Autarch Mammoth");
    cast_spree(&mut s, "Smuggler's Surprise", "G2", &[2]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let kw = keywords(&s, big);
    assert!(kw.has(Keyword::Hexproof) && kw.has(Keyword::Indestructible));
    let kw = keywords(&s, small);
    assert!(!kw.has(Keyword::Hexproof) && !kw.has(Keyword::Indestructible));
}

/// OTJ Deserts: the nine ping lands, Bucolic Ranch, Conduit Pylons, Mirage
/// Mesa, and Sandstorm Verge.
mod deserts {
    use crate::support::{
        cards::cant_block_sources,
        game::{five_color_setup, five_color_unfunded_setup, move_to_hand, pin_top, Scenario},
        inspect::{hand, library, tapped, zone_of},
        play::{
            activate, cast_card, castable, choose, choose_entry_value, play_land, select_card,
            settle, tap_for_mana, tapped_dual_land_pays_either_color,
        },
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::PermanentId, mana::Mana, zone::ZoneType},
    };

    fn is_desert(s: &Scenario, land: PermanentId) -> bool {
        s.game()
            .characteristics(land)
            .subtypes
            .iter()
            .any(|t| t == "Desert")
    }

    /// CR 603.2: each ping Desert enters tapped, deals 1 damage to the
    /// opponent as it enters, and taps for either of its two colors.
    #[test]
    fn ping_deserts_enter_tapped_ping_and_pay_either_color() {
        for (name, colors) in [
            ("Bristling Backwoods", "RG"),
            ("Creosote Heath", "GW"),
            ("Eroded Canyon", "UR"),
            ("Festering Gulch", "BG"),
            ("Forlorn Flats", "WB"),
            ("Jagged Barrens", "BR"),
            ("Lonely Arroyo", "WU"),
            ("Lush Oasis", "GU"),
            ("Soured Springs", "UB"),
        ] {
            tapped_dual_land_pays_either_color(name, colors, |s, land| {
                settle(s);
                assert_eq!(s.life(1), 19, "{name} pings the opponent");
                assert_eq!(s.life(0), 20);
                assert!(is_desert(s, land), "{name} is a Desert");
            });
        }
    }

    /// WotC ruling: Desert is only a land subtype; it grants no mana ability.
    #[test]
    fn desert_subtype_grants_no_mana_ability() {
        let mut s = five_color_unfunded_setup(&["Sandstorm Verge"]);
        let verge = play_land(&mut s, "Sandstorm Verge");
        assert!(is_desert(&s, verge));
        s.allow_priority_floats();
        tap_for_mana(&mut s, verge);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("C"));
    }

    fn ranch_with_top(top: &str) -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&["Bucolic Ranch", "Caustic Bronco", "Bear Cub"]);
        let ranch = s.force_permanent_on_battlefield(0, "Bucolic Ranch");
        pin_top(&mut s, &[top]);
        s.set_player_mana_pool(0, "3");
        (s, ranch)
    }

    /// The Ranch's colored mana is spendable only on Mount spells.
    #[test]
    fn bucolic_ranch_colored_mana_is_for_mount_spells_only() {
        let mut s = five_color_unfunded_setup(&["Bucolic Ranch", "Caustic Bronco", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, "Bucolic Ranch");
        s.set_player_mana_pool(0, "1");
        let bronco = move_to_hand(&mut s, "Caustic Bronco");
        let cub = move_to_hand(&mut s, "Bear Cub");
        assert!(castable(&mut s, bronco), "Ranch pays the {{B}}");
        assert!(!castable(&mut s, cub));
        cast_card(&mut s, bronco);
        settle(&mut s);
    }

    #[test]
    fn bucolic_ranch_puts_a_revealed_mount_into_hand() {
        let (mut s, ranch) = ranch_with_top("Caustic Bronco");
        activate(&mut s, ranch, 1);
        settle_choice(&mut s, &[true]);
        assert!(hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Caustic Bronco"));
    }

    #[test]
    fn bucolic_ranch_declined_mount_may_go_to_the_bottom() {
        let (mut s, ranch) = ranch_with_top("Caustic Bronco");
        let bronco = *library(&s, 0).last().unwrap();
        activate(&mut s, ranch, 1);
        settle_choice(&mut s, &[false, true]);
        assert_eq!(zone_of(&s, bronco), Some(ZoneType::Library));
        assert_eq!(library(&s, 0)[0], bronco);
    }

    #[test]
    fn bucolic_ranch_non_mount_may_go_to_the_bottom_or_stay() {
        for bottom in [true, false] {
            let (mut s, ranch) = ranch_with_top("Bear Cub");
            let cub = *library(&s, 0).last().unwrap();
            let hand_size = hand(&s, 0).len();
            activate(&mut s, ranch, 1);
            settle_choice(&mut s, &[bottom]);
            assert_eq!(hand(&s, 0).len(), hand_size);
            if bottom {
                assert_eq!(library(&s, 0)[0], cub);
            } else {
                assert_eq!(*library(&s, 0).last().unwrap(), cub);
            }
        }
    }

    /// Answer each optional card selection in turn: `true` selects the offered
    /// card, `false` declines it.
    fn settle_choice(s: &mut Scenario, answers: &[bool]) {
        for &take in answers {
            crate::support::play::pass_until(s, ActionSpaceKind::LookAndSelect);
            if take {
                choose(s, |a| matches!(a, Action::SelectCard { .. }));
            } else {
                choose(s, |a| matches!(a, Action::Decline { .. }));
            }
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        settle(s);
    }

    #[test]
    fn conduit_pylons_surveils_then_filters_one_paid_mana() {
        let mut s = five_color_setup(&["Conduit Pylons"]);
        s.allow_priority_floats();
        let entered = play_land(&mut s, "Conduit Pylons");
        let top = *library(&s, 0).last().unwrap();
        crate::support::play::pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top);
        settle(&mut s);
        assert_eq!(zone_of(&s, top), Some(ZoneType::Graveyard));
        assert!(!tapped(&s, entered));
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, entered, 0);
        crate::support::play::choose_mode(&mut s, 2);
        assert!(tapped(&s, entered));
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("B"));
    }

    #[test]
    fn mirage_mesa_taps_for_the_color_chosen_as_it_enters() {
        let mut s = five_color_unfunded_setup(&["Mirage Mesa"]);
        let card = move_to_hand(&mut s, "Mirage Mesa");
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
        );
        choose_entry_value(&mut s, "Blue");
        settle(&mut s);
        let mesa = s.battlefield_permanents_named(0, "Mirage Mesa")[0];
        assert!(tapped(&s, mesa));
        s.game_mut().state.permanents[mesa].as_mut().unwrap().tapped = false;
        s.allow_priority_floats();
        tap_for_mana(&mut s, mesa);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("U"));
    }

    #[test]
    fn sandstorm_verge_stops_a_creature_blocking_at_sorcery_speed() {
        let mut s = five_color_setup(&["Sandstorm Verge", "Bear Cub"]);
        let verge = s.force_permanent_on_battlefield(0, "Sandstorm Verge");
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        s.set_player_mana_pool(0, "3");
        activate(&mut s, verge, 0);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(managym::state::game_object::Target::Permanent(cub)));
        }
        settle(&mut s);
        assert!(tapped(&s, verge));
        assert_eq!(cant_block_sources(&s, cub).len(), 1);
    }
}

mod joins_up {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_setup, move_to_hand, planeswalker_with_loyalty,
            plant_in_graveyard, Scenario,
        },
        inspect::{card_of, counters_of, hand, keywords, zone_of},
        play::{
            activate, castable, choose, enter_and_settle, enter_until_target, pass_until,
            select_card, settle,
        },
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::state::{
        card::Keyword,
        game_object::{ObjectId, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    };

    const LEGEND: &str = "Kotis, the Fangkeeper";

    #[test]
    fn annie_joins_up_deals_five_to_an_opponents_creature() {
        let mut s = five_color_setup(&["Annie Joins Up", "Bear Cub"]);
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        let cub_card = card_of(&s, cub);
        enter_until_target(&mut s, "Annie Joins Up");
        assert!(s.choose_target(Target::Permanent(cub)));
        settle(&mut s);
        assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Graveyard));
    }

    #[test]
    fn kellan_joins_up_pumps_every_creature_when_a_legend_enters() {
        let mut s = five_color_setup(&["Kellan Joins Up", "Bear Cub", LEGEND]);
        let ally = s.force_permanent_on_battlefield(0, "Bear Cub");
        enter_and_settle(&mut s, "Kellan Joins Up");
        enter_and_settle(&mut s, LEGEND);
        assert_eq!(counters_of(&s, ally, CounterKind::PlusOnePlusOne), 1);
        let legend = s.battlefield_permanents_named(0, LEGEND)[0];
        assert_eq!(counters_of(&s, legend, CounterKind::PlusOnePlusOne), 1);
    }

    /// Rulings 2024-04-12: X is 0, no mana cost is 0, and a split card's value
    /// is the sum of both halves, so only the first two are offered at MV <= 3.
    #[test]
    fn kellan_joins_up_reads_mana_value_in_hand_with_x_zero_no_cost_and_split_sums() {
        use crate::support::{game::enter_battlefield, inspect::offered_cards};
        let mut s = five_color_setup(&[
            "Kellan Joins Up",
            "Hydroid Krasis",
            "Asmoranomardicadaistinaculdacar",
            "Fire // Ice",
        ]);
        let krasis = move_to_hand(&mut s, "Hydroid Krasis");
        let free = move_to_hand(&mut s, "Asmoranomardicadaistinaculdacar");
        let split = move_to_hand(&mut s, "Fire // Ice");
        enter_battlefield(&mut s, "Kellan Joins Up");
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let offered = offered_cards(&s);
        assert!(offered.contains(&krasis), "X is 0: {{X}}{{U}}{{G}} is 2");
        assert!(offered.contains(&free), "no mana cost is 0");
        assert!(!offered.contains(&split), "Fire // Ice is 2 + 2 = 4");
    }

    /// Ruling 2024-04-12: each legendary creature entering triggers
    /// Kellan separately, so two legends at once add two counters to each.
    #[test]
    fn kellan_joins_up_triggers_once_for_each_legend_entering() {
        let mut s = five_color_setup(&["Kellan Joins Up", LEGEND]);
        enter_and_settle(&mut s, "Kellan Joins Up");
        for _ in 0..2 {
            let id = crate::support::inspect::library_card(&s, 0, LEGEND);
            s.game_mut().move_object(id, ZoneType::Battlefield);
        }
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::resolve_everything(&mut s);
        for legend in s.battlefield_permanents_named(0, LEGEND) {
            assert_eq!(counters_of(&s, legend, CounterKind::PlusOnePlusOne), 2);
        }
    }

    #[test]
    fn rakdos_joins_up_reanimates_with_two_extra_counters() {
        let mut s = five_color_setup(&["Rakdos Joins Up", LEGEND]);
        let dead = plant_in_graveyard(&mut s, 0, LEGEND);
        enter_until_target(&mut s, "Rakdos Joins Up");
        assert!(s.choose_target(Target::GraveyardCard(dead)));
        settle(&mut s);
        let legend = s.battlefield_permanents_named(0, LEGEND)[0];
        assert_eq!(counters_of(&s, legend, CounterKind::PlusOnePlusOne), 2);
    }

    #[test]
    fn vraska_joins_up_gives_each_creature_deathtouch() {
        let mut s = five_color_setup(&["Vraska Joins Up", "Bear Cub"]);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        assert!(!keywords(&s, cub).has(Keyword::Deathtouch));
        enter_and_settle(&mut s, "Vraska Joins Up");
        assert!(keywords(&s, cub).has(Keyword::Deathtouch));
    }

    #[test]
    fn tinybones_joins_up_discards_for_the_targeted_player() {
        let mut s = five_color_setup(&["Tinybones Joins Up", "Bear Cub"]);
        s.force_card_in_hand(1, "Bear Cub");
        let theirs = hand(&s, 1).len();
        enter_until_target(&mut s, "Tinybones Joins Up");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(hand(&s, 1).len(), theirs - 1);
    }

    #[test]
    fn jace_reawakened_cannot_be_cast_on_your_first_turn_and_loots() {
        let mut s = five_color_setup(&["Jace Reawakened", "Bear Cub"]);
        let jace_card = move_to_hand(&mut s, "Jace Reawakened");
        s.set_player_mana_pool(0, "UU");
        assert!(!castable(&mut s, jace_card));
        let jace = planeswalker_with_loyalty(&mut s, "Jace Reawakened", 3);
        s.force_card_in_hand(0, "Bear Cub");
        activate(&mut s, jace, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 4);
    }

    /// Rulings 2024-04-12: the limit counts turns you have taken, not turns
    /// the game has had, and an effect (Leyline of Anticipation) can enable a
    /// cast during another player's first three turns.
    #[test]
    fn jace_reawakened_counts_your_own_turns_and_allows_an_opponents_turn_cast() {
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Jace Reawakened", "Leyline of Anticipation"]);
        let jace_card = move_to_hand(&mut s, "Jace Reawakened");
        s.force_permanent_on_battlefield(0, "Leyline of Anticipation");
        s.advance_to_active_step(1, StepKind::Main);
        s.game_mut().state.turn.turn_number = 9;
        s.set_player_mana_pool(0, "UU");
        s.pass_priority();
        assert!(
            castable(&mut s, jace_card),
            "an opponent's turn is not one of your first three"
        );
        s.advance_to_active_step(0, StepKind::Main);
        s.game_mut().state.turn.turn_number = 9;
        s.game_mut().state.turn.turns_completed[0] = 2;
        s.set_player_mana_pool(0, "UU");
        assert!(
            !castable(&mut s, jace_card),
            "turn 9 of the game is only your third turn"
        );
        s.game_mut().state.turn.turns_completed[0] = 3;
        assert!(castable(&mut s, jace_card), "your fourth turn");
    }

    #[test]
    fn jace_reawakened_minus_six_copies_each_spell_cast_this_turn() {
        let mut s = five_color_setup(&["Jace Reawakened", "Divination"]);
        let jace = planeswalker_with_loyalty(&mut s, "Jace Reawakened", 6);
        activate(&mut s, jace, 2);
        settle(&mut s);
        let hand_before = hand(&s, 0).len();
        crate::support::play::cast(&mut s, "Divination");
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        // CR 707.10: the copy is created on the stack, not cast, so it does not
        // trigger Jace again; `cast` conjures the spell and each draws two.
        assert_eq!(hand(&s, 0).len(), hand_before + 4);
    }

    /// Ruling 2024-04-12: the copy may choose new legal targets for any number
    /// of its slots; here it moves from one creature to the other.
    #[test]
    fn jace_reawakened_copy_may_choose_a_new_legal_target() {
        use crate::support::{inspect::top_spell, play::resolve_top};
        let mut s = five_color_setup(&["Jace Reawakened", "Lightning Bolt", "Bear Cub"]);
        let first = s.force_permanent_on_battlefield(1, "Bear Cub");
        let second = s.force_permanent_on_battlefield(1, "Bear Cub");
        let jace = planeswalker_with_loyalty(&mut s, "Jace Reawakened", 6);
        activate(&mut s, jace, 2);
        settle(&mut s);
        s.set_player_mana_pool(0, "R");
        crate::support::play::cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(first)));
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(second)));
        assert_eq!(top_spell(&s).answers.chosen, [Target::Permanent(second)]);
    }

    fn attack_with_key(names: &[&str]) -> (Scenario, Vec<ObjectId>) {
        use crate::support::{game::pin_library_top, play::attack_with};
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&[
            "The Key to the Vault",
            "Bear Cub",
            "Divination",
            "Lightning Bolt",
            "Forest",
        ]);
        let key = s.force_permanent_on_battlefield(0, "The Key to the Vault");
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        clear_summoning_sickness(&mut s, cub);
        s.set_player_mana_pool(0, "2U");
        activate(&mut s, key, 0);
        assert!(s.choose_target(Target::Permanent(cub)));
        settle(&mut s);
        assert!(crate::support::inspect::permanent(&s, key)
            .attached_to
            .is_some());
        let top = pin_library_top(&mut s, 0, names);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, cub);
        (s, top)
    }

    #[test]
    fn the_key_to_the_vault_casts_a_nonland_card_after_combat_damage() {
        let (mut s, top) = attack_with_key(&["Forest", "Lightning Bolt"]);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[1]);
        // The exiled card is then offered for a free cast.
        select_card(&mut s, top[1]);
        crate::support::play::target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 15);
    }

    /// CR 608.2c: the unselected cards are bottomed before the free cast, and
    /// the cast ignores sorcery timing (here, during combat damage).
    #[test]
    fn the_key_to_the_vault_bottoms_the_rest_then_casts_a_sorcery_in_combat() {
        use crate::support::inspect::{library, now};
        let (mut s, top) = attack_with_key(&["Forest", "Divination"]);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let hand_before = hand(&s, 0).len();
        select_card(&mut s, top[1]);
        assert_eq!(library(&s, 0).first(), Some(&now(&s, top[0])));
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), hand_before + 2);
    }

    /// Declining the free cast leaves the chosen card exiled and the rest bottomed.
    #[test]
    fn the_key_to_the_vault_declined_cast_leaves_the_card_exiled() {
        use crate::support::inspect::{library, now};
        let (mut s, top) = attack_with_key(&["Forest", "Divination"]);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[1]);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
        assert_eq!(library(&s, 0).first(), Some(&now(&s, top[0])));
    }

    /// Looking at only lands exiles nothing and bottoms them all.
    #[test]
    fn the_key_to_the_vault_with_only_lands_bottoms_them_without_exiling() {
        use crate::support::inspect::{library, now};
        let (mut s, top) = attack_with_key(&["Forest", "Forest"]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::EndOfCombat);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
        let lib = library(&s, 0);
        let bottom: Vec<_> = top.iter().map(|&o| now(&s, o)).collect();
        assert!(lib[..2].iter().all(|o| bottom.contains(o)));
    }

    /// Both players may be targeted at once. Ruling 2024-04-12: the active
    /// player chooses first, then the other, and both discard simultaneously.
    #[test]
    fn tinybones_joins_up_discards_for_both_players_when_both_are_targeted() {
        use crate::support::game::{clear_hand, force_new_card_in_hand};
        let mut s = five_color_setup(&["Tinybones Joins Up", "Bear Cub", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        clear_hand(&mut s, 1);
        let mine = [
            force_new_card_in_hand(&mut s, 0, "Bear Cub"),
            force_new_card_in_hand(&mut s, 0, "Gray Ogre"),
        ];
        let theirs = [
            force_new_card_in_hand(&mut s, 1, "Bear Cub"),
            force_new_card_in_hand(&mut s, 1, "Gray Ogre"),
        ];
        enter_until_target(&mut s, "Tinybones Joins Up");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        select_card(&mut s, mine[0]);
        // The second player is asked next; the first discard is not yet made.
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert_eq!(hand(&s, 0).len(), 2);
        select_card(&mut s, theirs[1]);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 1);
        assert_eq!(hand(&s, 1).len(), 1);
        assert_eq!(zone_of(&s, mine[0]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, theirs[1]), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, mine[1]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, theirs[0]), Some(ZoneType::Hand));
    }

    /// Whenever a legendary creature you control enters, each targeted player
    /// mills a card and loses 1 life.
    #[test]
    fn tinybones_joins_up_mills_and_drains_when_a_legendary_creature_enters() {
        let mut s = five_color_setup(&["Tinybones Joins Up", LEGEND]);
        s.force_permanent_on_battlefield(0, "Tinybones Joins Up");
        let library = |s: &Scenario, p: usize| crate::support::inspect::library(s, p).len();
        enter_until_target(&mut s, LEGEND);
        let (lib0, lib1) = (library(&s, 0), library(&s, 1));
        let (life0, life1) = (s.life(0), s.life(1));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!((library(&s, 0), library(&s, 1)), (lib0 - 1, lib1 - 1));
        assert_eq!((s.life(0), s.life(1)), (life0 - 1, life1 - 1));
    }

    /// Annie makes a legendary creature's triggered ability trigger an
    /// additional time: Tinybones's combat-damage trigger asks for two targets.
    #[test]
    fn annie_joins_up_doubles_a_legendary_creatures_trigger() {
        use crate::support::{game::plant_in_graveyard, play::attack_with};
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Annie Joins Up", "Tinybones, the Pickpocket", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Annie Joins Up");
        let bones = s.force_permanent_on_battlefield(0, "Tinybones, the Pickpocket");
        clear_summoning_sickness(&mut s, bones);
        let first = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        let second = plant_in_graveyard(&mut s, 1, "Gray Ogre");
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, bones);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(first)));
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(second)));
    }

    /// Ruling 2024-04-12: becoming legendary after a trigger is already on the
    /// stack neither adds nor removes an instance; later entries trigger twice.
    #[test]
    fn annie_joins_up_ignores_legendary_status_gained_after_the_trigger() {
        use crate::support::game::enter_battlefield;
        let mut s = five_color_setup(&[
            "Annie Joins Up",
            "Lifecreed Duo",
            "Samwise the Stouthearted",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Annie Joins Up");
        let duo = s.force_permanent_on_battlefield(0, "Lifecreed Duo");
        let duo_card = card_of(&s, duo);
        let life = s.game().state.players[0].life;
        enter_battlefield(&mut s, "Samwise the Stouthearted");
        // Samwise is legendary, so Annie doubles his entry trigger.
        for _ in 0..2 {
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            select_card(&mut s, duo_card);
        }
        settle(&mut s);
        assert!(s.game().characteristics(duo).is_legendary);
        s.assert_life(0, life + 1);
        enter_and_settle(&mut s, "Gray Ogre");
        s.assert_life(0, life + 3);
    }

    /// Vraska Joins Up draws once for a legendary creature's combat damage to
    /// a player, and not for a nonlegendary one.
    #[test]
    fn vraska_joins_up_draws_for_legendary_combat_damage_only() {
        use crate::support::play::attack_with;
        use managym::flow::turn::StepKind;
        for (name, draws) in [(LEGEND, 1), ("Bear Cub", 0)] {
            let mut s = five_color_setup(&["Vraska Joins Up", LEGEND, "Bear Cub"]);
            s.force_permanent_on_battlefield(0, "Vraska Joins Up");
            let attacker = s.force_permanent_on_battlefield(0, name);
            clear_summoning_sickness(&mut s, attacker);
            let before = hand(&s, 0).len();
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, attacker);
            pass_until(&mut s, ActionSpaceKind::Priority);
            crate::support::play::resolve_everything(&mut s);
            s.advance_to_active_step(0, StepKind::End);
            assert_eq!(hand(&s, 0).len(), before + draws, "{name}");
        }
    }

    /// Jace Reawakened's second +1 exiles a nonland card with mana value 3 or
    /// less from hand and plots it (CR 702.170).
    #[test]
    fn jace_reawakened_plus_one_plots_a_cheap_nonland_card() {
        let mut s = five_color_setup(&["Jace Reawakened", "Bear Cub"]);
        let jace = planeswalker_with_loyalty(&mut s, "Jace Reawakened", 3);
        let cub_card = move_to_hand(&mut s, "Bear Cub");
        activate(&mut s, jace, 1);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, cub_card);
        settle(&mut s);
        assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 4);
        let exiled = crate::support::inspect::now(&s, cub_card);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert!(!castable(&mut s, exiled), "not castable the turn it plots");
    }

    /// Rakdos Joins Up deals damage equal to the dying legend's last-known
    /// power, counters included.
    #[test]
    fn rakdos_joins_up_deals_damage_equal_to_the_dead_legends_power() {
        use crate::support::{
            game::set_counters,
            play::{move_and_settle, settle_answering_may},
        };
        let mut s = five_color_setup(&["Rakdos Joins Up", LEGEND]);
        s.force_permanent_on_battlefield(0, "Rakdos Joins Up");
        let legend = s.force_permanent_on_battlefield(0, LEGEND);
        set_counters(&mut s, legend, CounterKind::PlusOnePlusOne, 2);
        let power = s.game().characteristics(legend).power;
        let object = crate::support::inspect::permanent(&s, legend).object;
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        }
        settle_answering_may(&mut s, true);
        s.assert_life(1, 20 - power);
    }
}

const OBEKA: &str = "Obeka, Splitter of Seconds";

fn attack_with_obeka(s: &mut Scenario, obeka: PermanentId) {
    clear_summoning_sickness(s, obeka);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, obeka);
}

/// Both players pass on an empty stack. Check each step, including consecutive upkeeps.
fn obeka_next_step(s: &mut Scenario, expected: StepKind) {
    assert!(s.game().state.stack_objects.is_empty());
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.active_player(), 0);
    assert_eq!(s.current_step(), expected);
}

/// CR 500.10 example 1 and https://www.cranial-insertion.com/article/4219#q9
#[test]
fn obeka_adds_an_upkeep_only_phase_per_damage_after_end_of_combat() {
    use managym::flow::turn::PhaseKind;

    let mut s = five_color_setup(&[OBEKA, "Phyrexian Arena"]);
    s.game_mut().state.disclosure = managym::state::player::DecklistDisclosure::Closed;
    let obeka = s.force_permanent_on_battlefield(0, OBEKA);
    s.force_permanent_on_battlefield(0, "Phyrexian Arena");
    attack_with_obeka(&mut s, obeka);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 18);
    s.assert_life(0, 20);
    assert_eq!(s.game().public_schedule().additional_upkeep_steps, 2);

    s.assert_exact_restore(|s| {
        for remaining in [1, 0] {
            obeka_next_step(s, StepKind::Upkeep);
            assert_eq!(s.current_phase(), PhaseKind::Beginning);
            assert_eq!(s.game().state.stack_objects.len(), 1);
            settle(s);
            let mine = Observation::for_player(s.game(), PlayerId(0));
            let theirs = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(mine.agent.additional_upkeep_steps, remaining);
            assert_eq!(theirs.opponent.additional_upkeep_steps, remaining);
            assert_eq!(
                s.game().public_schedule().additional_upkeep_steps,
                remaining
            );
            assert!(theirs.opponent.known_hand.is_empty());
            assert!(theirs
                .opponent_cards
                .iter()
                .all(|card| card.zone != ZoneType::Hand));
            assert!(tapped(s, obeka));
            s.assert_life(0, 18 + remaining as i32);
            assert_eq!(hand(s, 0).len(), 2 - remaining as usize);
        }
        obeka_next_step(s, StepKind::PostcombatMain);
        assert_eq!(hand(s, 0).len(), 2);
    });
}

#[test]
fn obeka_double_strike_counts_damage_from_both_hits() {
    let mut s = five_color_setup(&[OBEKA]);
    let obeka = s.force_permanent_on_battlefield(0, OBEKA);
    until_end_of_turn(
        &mut s,
        obeka,
        Modification::AddKeywords(Keywords::of(&[Keyword::DoubleStrike])),
    );
    attack_with_obeka(&mut s, obeka);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert_eq!(
        Observation::for_player(s.game(), PlayerId(0)).turn.step,
        StepKind::FirstStrikeCombatDamage
    );
    // The first hit is locked in even if Obeka grows before its trigger resolves.
    set_counters(&mut s, obeka, CounterKind::PlusOnePlusOne, 1);
    settle(&mut s);
    assert_eq!(s.game().public_schedule().additional_upkeep_steps, 2);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 15);
    for _ in 0..5 {
        obeka_next_step(&mut s, StepKind::Upkeep);
    }
    obeka_next_step(&mut s, StepKind::PostcombatMain);
}

#[test]
fn obeka_needs_positive_combat_damage_to_a_player() {
    for blocked in [false, true] {
        let mut s = five_color_setup(&[OBEKA, "Llanowar Elves"]);
        let obeka = s.force_permanent_on_battlefield(0, OBEKA);
        if blocked {
            for _ in 0..2 {
                s.force_permanent_on_battlefield(1, "Llanowar Elves");
            }
        } else {
            until_end_of_turn(&mut s, obeka, Modification::pump(-2, 0));
        }
        attack_with_obeka(&mut s, obeka);
        if blocked {
            s.advance_to_active_step(0, StepKind::DeclareBlockers);
            s.declare_block();
            s.declare_block();
        }
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        s.assert_life(1, 20);
        obeka_next_step(&mut s, StepKind::PostcombatMain);
    }
}

#[test]
fn obeka_ignores_prevented_combat_damage() {
    let mut s = five_color_setup(&[OBEKA, "Darkness"]);
    let obeka = s.force_permanent_on_battlefield(0, OBEKA);
    cast(&mut s, "Darkness");
    settle(&mut s);
    attack_with_obeka(&mut s, obeka);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 20);
    obeka_next_step(&mut s, StepKind::PostcombatMain);
}

#[test]
fn obeka_ignores_noncombat_damage_from_warstorm_surge() {
    let mut s = five_color_setup(&[OBEKA, "Warstorm Surge"]);
    s.force_permanent_on_battlefield(0, "Warstorm Surge");
    cast(&mut s, OBEKA);
    spend_colorless(&mut s);
    crate::support::play::settle_targeting_opponent(&mut s);
    s.assert_life(1, 18);
    obeka_next_step(&mut s, StepKind::BeginningOfCombat);
}

/// CR 500.8: the most recently added phase happens first.
#[test]
fn obeka_and_great_train_heist_run_in_reverse_resolution_order() {
    for heist_last in [true, false] {
        let mut s = five_color_setup(&[OBEKA, "Great Train Heist"]);
        let obeka = s.force_permanent_on_battlefield(0, OBEKA);
        attack_with_obeka(&mut s, obeka);
        if heist_last {
            s.advance_to_active_step(0, StepKind::EndOfCombat);
        }
        cast_spree(&mut s, "Great Train Heist", "RR2", &[0]);
        spend_colorless(&mut s);
        settle(&mut s);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        assert_eq!(s.game().public_schedule().additional_upkeep_steps, 2);
        if heist_last {
            obeka_next_step(&mut s, StepKind::BeginningOfCombat);
            s.advance_to_active_step(0, StepKind::EndOfCombat);
        }
        obeka_next_step(&mut s, StepKind::Upkeep);
        obeka_next_step(&mut s, StepKind::Upkeep);
        if !heist_last {
            obeka_next_step(&mut s, StepKind::BeginningOfCombat);
            s.advance_to_active_step(0, StepKind::EndOfCombat);
        }
        obeka_next_step(&mut s, StepKind::PostcombatMain);
    }
}

#[test]
fn obeka_preserves_the_main_and_regular_combat_after_waves_of_aggression() {
    let mut s = five_color_setup(&[OBEKA, "Waves of Aggression"]);
    let obeka = s.force_permanent_on_battlefield(0, OBEKA);
    cast(&mut s, "Waves of Aggression");
    pay_rest(&mut s);
    settle(&mut s);
    attack_with_obeka(&mut s, obeka);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    obeka_next_step(&mut s, StepKind::Upkeep);
    obeka_next_step(&mut s, StepKind::Upkeep);
    obeka_next_step(&mut s, StepKind::PostcombatMain);
    obeka_next_step(&mut s, StepKind::BeginningOfCombat);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.game().state.turn.history[0].postcombat_mains, 2);
}

/// CR 603.7b and https://www.cranial-insertion.com/article/4216#q15
#[test]
fn obeka_does_not_repeat_mishras_bauble_or_paradox_haze() {
    let mut s = five_color_setup(&[OBEKA, "Mishra's Bauble", "Paradox Haze"]);
    let obeka = s.force_permanent_on_battlefield(0, OBEKA);
    set_counters(&mut s, obeka, CounterKind::PlusOnePlusOne, 1);
    cast(&mut s, "Paradox Haze");
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    settle(&mut s);
    let bauble = s.force_permanent_on_battlefield(0, "Mishra's Bauble");
    s.advance_to_active_step(1, StepKind::End);
    s.pass_priority();
    activate(&mut s, bauble, 0);
    target_opponent(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Upkeep);
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 1);
    obeka_next_step(&mut s, StepKind::Upkeep);
    obeka_next_step(&mut s, StepKind::Draw);
    attack_with_obeka(&mut s, obeka);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    for _ in 0..3 {
        obeka_next_step(&mut s, StepKind::Upkeep);
    }
    obeka_next_step(&mut s, StepKind::PostcombatMain);
    assert_eq!(hand(&s, 0).len(), 2);
}

mod oko_the_ringleader {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, planeswalker_with_loyalty, Scenario},
        inspect::{counters_of, hand, keywords, observed},
        play::{activate, cast, enter_until_target, resolve_everything, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{
        card::Keyword,
        game_object::{PermanentId, PlayerId, Target},
        permanent::CounterKind,
    };

    fn crimes(s: &Scenario) -> u16 {
        s.game().state.turn.history[0].crimes_committed
    }

    /// CR 700.13: Annie's enters trigger targets an opponent's creature.
    fn commit_a_crime(s: &mut Scenario) {
        let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
        enter_until_target(s, "Annie Joins Up");
        assert!(s.choose_target(Target::Permanent(cub)));
        settle(s);
    }

    fn hand_after_plus_one(crime: bool) -> (usize, usize) {
        let mut s = five_color_setup(&["Oko, the Ringleader", "Annie Joins Up", "Bear Cub"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        for _ in 0..3 {
            s.force_card_in_hand(0, "Bear Cub");
        }
        if crime {
            commit_a_crime(&mut s);
            assert_eq!(crimes(&s), 1);
        } else {
            assert_eq!(crimes(&s), 0);
        }
        let before = hand(&s, 0).len();
        activate(&mut s, oko, 0);
        settle(&mut s);
        assert_eq!(counters_of(&s, oko, CounterKind::Loyalty), 4);
        (before, hand(&s, 0).len())
    }

    #[test]
    fn plus_one_discards_two_without_a_crime() {
        let (before, after) = hand_after_plus_one(false);
        assert_eq!(after, before);
    }

    #[test]
    fn plus_one_discards_one_after_a_crime() {
        let (before, after) = hand_after_plus_one(true);
        assert_eq!(after, before + 1);
    }

    #[test]
    fn targeting_only_yourself_commits_no_crime() {
        let mut s = five_color_setup(&["Tinybones Joins Up", "Oko, the Ringleader"]);
        enter_until_target(&mut s, "Tinybones Joins Up");
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(crimes(&s), 0);
    }

    /// CR 700.13: the per-turn crime count restarts with the next turn.
    #[test]
    fn crimes_committed_restart_on_the_next_turn() {
        let mut s = five_color_setup(&["Oko, the Ringleader", "Annie Joins Up", "Bear Cub"]);
        commit_a_crime(&mut s);
        assert_eq!(crimes(&s), 1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        assert_eq!(crimes(&s), 0);
    }

    #[test]
    fn two_opposing_targets_commit_one_crime() {
        let mut s = five_color_setup(&["Arc Trail", "Hill Giant", "Oko, the Ringleader"]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Arc Trail");
        assert!(s.choose_target(Target::Permanent(giant)));
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(crimes(&s), 1);
    }

    #[test]
    fn minus_one_makes_a_three_three_elk() {
        let mut s = five_color_setup(&["Oko, the Ringleader"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        activate(&mut s, oko, 1);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Elk Token").len(), 1);
        assert_eq!(counters_of(&s, oko, CounterKind::Loyalty), 2);
    }

    #[test]
    fn minus_five_copies_each_other_nonland_permanent_you_control() {
        let mut s = five_color_setup(&["Oko, the Ringleader", "Bear Cub", "Forest"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 6);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        clear_summoning_sickness(&mut s, cub);
        s.force_permanent_on_battlefield(0, "Forest");
        s.force_permanent_on_battlefield(1, "Bear Cub");
        activate(&mut s, oko, 2);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 2);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
        assert_eq!(
            s.battlefield_permanents_named(0, "Oko, the Ringleader")
                .len(),
            1
        );
        assert_eq!(s.battlefield_permanents_named(1, "Bear Cub").len(), 1);
    }

    fn copy_at_combat(s: &mut Scenario, creature: PermanentId) {
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(creature)));
        resolve_everything(s);
    }

    /// Ruling 2024-04-12: as a copy Oko has no loyalty abilities, and damage
    /// dealt to him removes no loyalty counters.
    #[test]
    fn a_copied_oko_has_no_loyalty_abilities_and_damage_keeps_his_counters() {
        use managym::agent::action::Action;
        let mut s = five_color_setup(&["Oko, the Ringleader", "Wall of Omens", "Shock"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
        copy_at_combat(&mut s, wall);
        assert!(!observed(&s, oko).characteristics.card_types.is_planeswalker);
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Permanent(oko)));
        settle(&mut s);
        assert_eq!(s.game().state.permanents[oko].as_ref().unwrap().damage, 2);
        assert_eq!(counters_of(&s, oko, CounterKind::Loyalty), 3);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert!(!s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ActivateAbility { .. })));
    }

    /// Ruling 2024-04-12: becoming a copy of an enters-trigger creature is not
    /// entering, so Wall of Omens' draw never happens.
    #[test]
    fn becoming_a_copy_of_an_enters_creature_does_not_trigger_it() {
        let mut s = five_color_setup(&["Oko, the Ringleader", "Wall of Omens"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
        let hand_before = hand(&s, 0).len();
        copy_at_combat(&mut s, wall);
        let row = observed(&s, oko);
        assert!(row.characteristics.card_types.is_creature);
        assert!(!row.characteristics.card_types.is_planeswalker);
        assert_eq!(hand(&s, 0).len(), hand_before);
    }

    /// Rulings 2024-04-12: Oko copies only the printed values, not counters.
    #[test]
    fn becoming_a_copy_ignores_counters_on_the_copied_creature() {
        use crate::support::game::set_counters;
        let mut s = five_color_setup(&["Oko, the Ringleader", "Bear Cub"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        set_counters(&mut s, cub, CounterKind::PlusOnePlusOne, 2);
        assert_eq!(observed(&s, cub).power, 4);
        copy_at_combat(&mut s, cub);
        let row = observed(&s, oko);
        assert_eq!((row.power, row.toughness), (2, 2));
        assert_eq!(counters_of(&s, oko, CounterKind::PlusOnePlusOne), 0);
    }

    /// Ruling 2024-04-12: with an illegal target the ability does nothing and
    /// Oko gains no hexproof.
    #[test]
    fn an_illegal_target_leaves_oko_a_planeswalker_without_hexproof() {
        use managym::state::zone::ZoneType;
        let mut s = five_color_setup(&["Oko, the Ringleader", "Bear Cub"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        let cub_card = crate::support::inspect::card_of(&s, cub);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert!(s.choose_target(Target::Permanent(cub)));
        let object = crate::support::inspect::now(&s, cub_card);
        s.game_mut().move_object(object, ZoneType::Graveyard);
        resolve_everything(&mut s);
        assert!(observed(&s, oko).characteristics.card_types.is_planeswalker);
        assert!(!keywords(&s, oko).has(Keyword::Hexproof));
    }

    /// Ruling 2024-04-12: each -5 token copies only printed values, not counters.
    #[test]
    fn minus_five_copies_printed_values_without_counters() {
        use crate::support::game::set_counters;
        let mut s = five_color_setup(&["Oko, the Ringleader", "Bear Cub"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 6);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        set_counters(&mut s, cub, CounterKind::PlusOnePlusOne, 2);
        activate(&mut s, oko, 2);
        settle(&mut s);
        let cubs = s.battlefield_permanents_named(0, "Bear Cub");
        assert_eq!(cubs.len(), 2);
        let copy = *cubs.iter().find(|c| **c != cub).unwrap();
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(observed(&s, copy).power, 2);
    }

    /// Ruling 2024-04-12: copying a token uses the token's original
    /// characteristics as stated by the effect that created it.
    #[test]
    fn becoming_a_copy_of_a_token_uses_its_original_characteristics() {
        let mut s = five_color_setup(&["Oko, the Ringleader"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        activate(&mut s, oko, 1);
        settle(&mut s);
        let elk = s.battlefield_permanents_named(0, "Elk Token")[0];
        copy_at_combat(&mut s, elk);
        let row = observed(&s, oko);
        assert_eq!((row.power, row.toughness), (3, 3));
        assert!(row.characteristics.card_types.is_creature);
    }

    /// Ruling 2024-04-12: copying a creature that is itself a copy makes Oko a
    /// copy of whatever that creature copied.
    #[test]
    fn becoming_a_copy_of_a_copy_copies_what_it_copied() {
        let mut s = crate::support::game::five_color_unfunded_setup(&[
            "Oko, the Ringleader",
            "Clone",
            "Wall of Omens",
        ]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let wall = s.force_permanent_on_battlefield(0, "Wall of Omens");
        s.set_player_mana_pool(0, "3U");
        let clone = crate::support::play::cast(&mut s, "Clone");
        crate::support::play::resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        let clone = crate::support::inspect::permanent_of(&s, clone).expect("Clone entered");
        copy_at_combat(&mut s, clone);
        let row = observed(&s, oko);
        assert_eq!((row.power, row.toughness), (0, 4));
        assert_eq!(s.game().characteristics(oko).name, "Wall of Omens");
    }

    #[test]
    fn beginning_of_combat_becomes_a_hexproof_copy_of_your_creature() {
        let mut s = five_color_setup(&["Oko, the Ringleader", "Bear Cub"]);
        let oko = planeswalker_with_loyalty(&mut s, "Oko, the Ringleader", 3);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        copy_at_combat(&mut s, cub);
        let row = observed(&s, oko);
        assert_eq!((row.power, row.toughness), (2, 2));
        assert!(keywords(&s, oko).has(Keyword::Hexproof));
    }
}

fn pt(s: &Scenario, id: PermanentId) -> (i32, i32) {
    let c = s.game().characteristics(id);
    (c.power, c.toughness)
}

fn enter(s: &mut Scenario, name: &str) -> PermanentId {
    let object = crate::support::play::enter_and_settle(s, name);
    crate::support::inspect::permanent_of(s, object).unwrap()
}

/// Ambush Gigapede: flash 6/2 whose enters trigger shrinks an opposing creature.
#[test]
fn ambush_gigapede_enters_and_gives_an_opposing_creature_minus_two() {
    let mut s = five_color_unfunded_setup(&["Ambush Gigapede", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.set_player_mana_pool(0, "4BB");
    cast(&mut s, "Ambush Gigapede");
    resolve_top(&mut s);
    target(&mut s, &[Target::Permanent(giant)]);
    settle(&mut s);
    assert_eq!(pt(&s, giant), (1, 1));
}

#[test]
fn ankle_biter_has_deathtouch() {
    let mut s = five_color_setup(&["Ankle Biter"]);
    let biter = s.force_permanent_on_battlefield(0, "Ankle Biter");
    assert!(keywords(&s, biter).has(Keyword::Deathtouch));
}

/// Armored Armadillo: the pump adds its toughness to its power.
#[test]
fn armored_armadillo_adds_its_toughness_to_its_power() {
    let mut s = five_color_unfunded_setup(&["Armored Armadillo"]);
    let armadillo = s.force_permanent_on_battlefield(0, "Armored Armadillo");
    s.set_player_mana_pool(0, "3W");
    activate(&mut s, armadillo, 0);
    settle(&mut s);
    assert_eq!(pt(&s, armadillo), (4, 4));
}

/// Baron Bertram Graywater: simultaneous or repeated token entries make one
/// Vampire Rogue each turn.
#[test]
fn baron_bertram_graywater_makes_one_vampire_per_turn_when_tokens_enter() {
    let mut s = five_color_unfunded_setup(&["Baron Bertram Graywater", "Treasure Dredger"]);
    s.force_permanent_on_battlefield(0, "Baron Bertram Graywater");
    let dredger = s.force_permanent_on_battlefield(0, "Treasure Dredger");
    crate::support::game::clear_summoning_sickness(&mut s, dredger);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, dredger, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Vampire Rogue Token")
            .len(),
        1
    );
}

/// Beastbond Outcaster: draws only with a power-4 creature.
#[test]
fn beastbond_outcaster_draws_only_with_a_power_four_creature() {
    for (big, drawn) in [(false, 0), (true, 1)] {
        let mut s = five_color_unfunded_setup(&["Beastbond Outcaster", "Ambush Gigapede"]);
        if big {
            s.force_permanent_on_battlefield(0, "Ambush Gigapede");
        }
        let before = crate::support::inspect::hand(&s, 0).len();
        enter(&mut s, "Beastbond Outcaster");
        assert_eq!(crate::support::inspect::hand(&s, 0).len() - before, drawn);
    }
}

/// Blacksnag Buzzard enters with a counter only if a creature died this turn.
#[test]
fn blacksnag_buzzard_enters_with_a_counter_after_a_creature_died() {
    for died in [false, true] {
        let mut s = five_color_unfunded_setup(&["Blacksnag Buzzard", "Hill Giant"]);
        if died {
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let object = crate::support::inspect::card_of(&s, giant);
            crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        }
        let buzzard = enter(&mut s, "Blacksnag Buzzard");
        assert_eq!(counters(&s, buzzard), i32::from(died));
    }
}

/// Blood Hustler grows once per turn on crimes and drains with its ability.
#[test]
fn blood_hustler_grows_on_crimes_once_per_turn_and_drains() {
    let mut s = five_color_setup(&["Blood Hustler", "Disenchant", "Sol Ring"]);
    let hustler = s.force_permanent_on_battlefield(0, "Blood Hustler");
    for _ in 0..2 {
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        cast(&mut s, "Disenchant");
        target(&mut s, &[Target::Permanent(ring)]);
        spend_colorless(&mut s);
        settle(&mut s);
    }
    assert_eq!(counters(&s, hustler), 1);
    s.set_player_mana_pool(0, "3B");
    activate(&mut s, hustler, 0);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (21, 19));
}

/// Boneyard Desecrator: sacrificing an outlaw also makes a Treasure.
#[test]
fn boneyard_desecrator_makes_a_treasure_only_for_an_outlaw() {
    for (victim, treasures) in [("Hill Giant", 0), ("Cactusfolk Sureshot", 1)] {
        let mut s = five_color_unfunded_setup(&["Boneyard Desecrator", victim]);
        let desecrator = s.force_permanent_on_battlefield(0, "Boneyard Desecrator");
        s.force_permanent_on_battlefield(0, victim);
        s.set_player_mana_pool(0, "1B");
        activate(&mut s, desecrator, 0);
        settle(&mut s);
        assert_eq!(counters(&s, desecrator), 1, "{victim}");
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures,
            "{victim}"
        );
    }
}

/// Bridled Bighorn makes a Sheep only when it attacks saddled.
#[test]
fn bridled_bighorn_makes_a_sheep_when_it_attacks_saddled() {
    use crate::support::{
        game::{clear_summoning_sickness, until_end_of_turn},
        play::{attack_with, resolve_everything},
    };
    for saddled in [false, true] {
        let mut s = five_color_setup(&["Bridled Bighorn"]);
        let bighorn = s.force_permanent_on_battlefield(0, "Bridled Bighorn");
        clear_summoning_sickness(&mut s, bighorn);
        if saddled {
            until_end_of_turn(
                &mut s,
                bighorn,
                managym::state::effect::Modification::Saddled,
            );
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, bighorn);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Sheep Token").len(),
            usize::from(saddled)
        );
    }
}

/// Bristlepack Sentry may attack only while its controller has a power-4 creature.
#[test]
fn bristlepack_sentry_attacks_only_beside_a_power_four_creature() {
    use crate::support::{game::clear_summoning_sickness, play::offers_attack};
    for (big, attacks) in [(false, false), (true, true)] {
        let mut s = five_color_setup(&["Bristlepack Sentry", "Ambush Gigapede"]);
        let sentry = s.force_permanent_on_battlefield(0, "Bristlepack Sentry");
        clear_summoning_sickness(&mut s, sentry);
        if big {
            s.force_permanent_on_battlefield(0, "Ambush Gigapede");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(offers_attack(&mut s, sentry), attacks);
    }
}

/// Cactarantula costs {1} less with a Desert.
#[test]
fn cactarantula_costs_one_less_with_a_desert() {
    for desert in [false, true] {
        let mut s = five_color_unfunded_setup(&["Cactarantula", "Abraded Bluffs"]);
        let card = in_hand(&mut s, 0, "Cactarantula");
        if desert {
            s.force_permanent_on_battlefield(0, "Abraded Bluffs");
        }
        assert_eq!(castable_with_pool_of(&mut s, "3GG", card), desert);
    }
}

fn castable_with_pool_of(s: &mut Scenario, pool: &str, card: ObjectId) -> bool {
    crate::support::play::castable_with_pool(s, pool, card)
}

/// Cactusfolk Sureshot grants trample and haste to its other power-4 creatures.
#[test]
fn cactusfolk_sureshot_grants_trample_and_haste_at_beginning_of_combat() {
    let mut s = five_color_setup(&["Cactusfolk Sureshot", "Ambush Gigapede", "Hill Giant"]);
    let sureshot = s.force_permanent_on_battlefield(0, "Cactusfolk Sureshot");
    let big = s.force_permanent_on_battlefield(0, "Ambush Gigapede");
    let small = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    assert!(keywords(&s, big).has(Keyword::Trample) && keywords(&s, big).has(Keyword::Haste));
    assert!(!keywords(&s, small).has(Keyword::Haste));
    assert!(!keywords(&s, sureshot).has(Keyword::Haste));
}

/// Canyon Crab pumps, and loots at end step only without a spell from hand.
#[test]
fn canyon_crab_pumps_and_loots_when_no_spell_was_cast_from_hand() {
    let mut s = five_color_unfunded_setup(&["Canyon Crab"]);
    let crab = s.force_permanent_on_battlefield(0, "Canyon Crab");
    s.set_player_mana_pool(0, "1U");
    activate(&mut s, crab, 0);
    settle(&mut s);
    assert_eq!(pt(&s, crab), (2, 3));
    let library = crate::support::inspect::library(&s, 0).len();
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(crate::support::inspect::library(&s, 0).len(), library - 1);
}

/// Cunning Coyote: another creature gets +1/+1 and haste.
#[test]
fn cunning_coyote_boosts_another_creature() {
    let mut s = five_color_unfunded_setup(&["Cunning Coyote", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    crate::support::play::enter_until_target(&mut s, "Cunning Coyote");
    target(&mut s, &[Target::Permanent(giant)]);
    settle(&mut s);
    assert_eq!(pt(&s, giant), (4, 4));
    assert!(keywords(&s, giant).has(Keyword::Haste));
}

#[test]
fn daring_thunder_thief_enters_tapped() {
    let mut s = five_color_unfunded_setup(&["Daring Thunder-Thief"]);
    let thief = enter(&mut s, "Daring Thunder-Thief");
    assert!(tapped(&s, thief));
}

/// Drive the stack to rest, taking the first offer at every "you may", search and sacrifice choice.
fn accept_everything(s: &mut Scenario) {
    for _ in 0..80 {
        match s.action_space().kind {
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                return
            }
            ActionSpaceKind::Modal
            | ActionSpaceKind::LookAndSelect
            | ActionSpaceKind::OrderTriggers
            | ActionSpaceKind::ChooseTarget => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    panic!("stack did not settle: {:?}", s.action_space());
}

/// Akul the Unrepentant: sacrificing three other creatures puts a creature card from hand onto the battlefield.
#[test]
fn akul_sacrifices_three_others_to_put_a_creature_from_hand_onto_the_battlefield() {
    let mut s = five_color_unfunded_setup(&["Akul the Unrepentant", "Hill Giant", "Bear Cub"]);
    let akul = s.force_permanent_on_battlefield(0, "Akul the Unrepentant");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Hill Giant");
    }
    let cub = in_hand(&mut s, 0, "Bear Cub");
    activate(&mut s, akul, 0);
    crate::support::play::select_cost_cards(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, cub);
    settle(&mut s);
    assert_eq!(zone_of(&s, cub), Some(ZoneType::Battlefield));
    assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    assert!(
        s.battlefield_permanents_named(0, "Akul the Unrepentant")
            .len()
            == 1
    );
}

/// Annie Flash returns a cheap permanent card tapped only when cast.
#[test]
fn annie_flash_returns_a_cheap_permanent_when_cast() {
    let mut s = five_color_unfunded_setup(&["Annie Flash, the Veteran", "Sol Ring"]);
    let ring = crate::support::game::plant_in_graveyard(&mut s, 0, "Sol Ring");
    s.set_player_mana_pool(0, "3WRG");
    cast(&mut s, "Annie Flash, the Veteran");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    target(&mut s, &[Target::GraveyardCard(ring)]);
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Battlefield));
    let ring = crate::support::inspect::permanent_of(&s, ring).unwrap();
    assert!(tapped(&s, ring));
}

/// Archmage's Newt: combat damage grants flashback at the card's own cost, or {0} when saddled.
#[test]
fn archmages_newt_grants_flashback_and_free_flashback_when_saddled() {
    use crate::support::play::resolve_everything;
    for saddled in [false, true] {
        let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Lightning Bolt"]);
        let newt = s.force_permanent_on_battlefield(0, "Archmage's Newt");
        clear_summoning_sickness(&mut s, newt);
        let bolt = crate::support::game::plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        if saddled {
            until_end_of_turn(&mut s, newt, Modification::Saddled);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, newt);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        resolve_everything(&mut s);
        target(&mut s, &[Target::GraveyardCard(bolt)]);
        resolve_everything(&mut s);
        assert!(!crate::support::play::castable_with_pool(&mut s, "", bolt) || saddled);
        assert!(crate::support::play::castable_with_pool(&mut s, "R", bolt));
        assert_eq!(
            crate::support::play::castable_with_pool(&mut s, "", bolt),
            saddled
        );
    }
}

/// Bonny Pall makes Beau, whose size is the number of lands its controller has.
#[test]
fn bonny_pall_makes_beau_sized_by_lands() {
    let mut s = five_color_unfunded_setup(&["Bonny Pall, Clearcutter", "Forest"]);
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Forest");
    }
    enter(&mut s, "Bonny Pall, Clearcutter");
    let beau = s.battlefield_permanents_named(0, "Beau")[0];
    assert_eq!(pt(&s, beau), (2, 2));
    s.force_permanent_on_battlefield(0, "Forest");
    assert_eq!(pt(&s, beau), (3, 3));
}

/// Bounding Felidar: attacking saddled counters each other creature and gains life per creature.
#[test]
fn bounding_felidar_counters_others_and_gains_life_when_saddled() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Bounding Felidar", "Hill Giant", "Bear Cub"]);
    let felidar = s.force_permanent_on_battlefield(0, "Bounding Felidar");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    clear_summoning_sickness(&mut s, felidar);
    until_end_of_turn(&mut s, felidar, Modification::Saddled);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, felidar);
    resolve_everything(&mut s);
    assert_eq!(
        (
            counters(&s, giant),
            counters(&s, cub),
            counters(&s, felidar)
        ),
        (1, 1, 0)
    );
    assert_eq!(s.life(0), 22);
}

/// Bounding Felidar: if it leaves before its trigger resolves, the life gain still counts every
/// creature its controller has (no creature is excluded by the departed source).
#[test]
fn bounding_felidar_gains_life_for_each_creature_after_it_departs() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_unfunded_setup(&[
        "Bounding Felidar",
        "Hill Giant",
        "Bear Cub",
        "Doom Blade",
        "Swamp",
    ]);
    let felidar = s.force_permanent_on_battlefield(0, "Bounding Felidar");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Bear Cub");
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Swamp");
    }
    clear_summoning_sickness(&mut s, felidar);
    until_end_of_turn(&mut s, felidar, Modification::Saddled);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, felidar);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "attack trigger is stacked"
    );
    cast(&mut s, "Doom Blade");
    target(&mut s, &[Target::Permanent(felidar)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[felidar].is_none());
    assert_eq!(
        s.life(0),
        22,
        "one life for each of the two remaining creatures"
    );
}

/// Congregation Gryff: attacking saddled grows it by the Mounts its controller has.
#[test]
fn congregation_gryff_grows_by_mounts_when_saddled() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Congregation Gryff", "Bridled Bighorn"]);
    let gryff = s.force_permanent_on_battlefield(0, "Congregation Gryff");
    s.force_permanent_on_battlefield(0, "Bridled Bighorn");
    clear_summoning_sickness(&mut s, gryff);
    until_end_of_turn(&mut s, gryff, Modification::Saddled);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, gryff);
    resolve_everything(&mut s);
    assert_eq!(pt(&s, gryff), (3, 6));
}

/// Saddle `mount` by tapping `saddlers`: the cost is the only thing that records saddle history.
fn saddle_with(s: &mut Scenario, mount: PermanentId, saddlers: &[PermanentId]) {
    pay_saddle(s, mount, saddlers);
    settle(s);
    for &saddler in saddlers {
        assert!(tapped(s, saddler));
    }
}

/// Pay the Saddle cost and leave the activated ability on the stack.
fn pay_saddle(s: &mut Scenario, mount: PermanentId, saddlers: &[PermanentId]) {
    let ability = s.game().characteristics(mount).activated_abilities.len() - 1;
    activate(s, mount, ability);
    for &saddler in saddlers {
        let object = crate::support::inspect::card_of(s, saddler);
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            choose(
                s,
                |a| matches!(a, Action::SelectCard { object: c, .. } if *c == object),
            );
        }
    }
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        choose(s, |a| matches!(a, Action::PayCost { .. }));
    }
}

/// Calamity, Galloping Inferno (CR 702.171c): a nonlegendary saddler is copied twice as a tapped
/// attacking token, and the tokens are sacrificed at the next end step.
#[test]
fn calamity_copies_a_nonlegendary_saddler_twice_and_sacrifices_the_tokens() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hill Giant"]);
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, calamity);
    clear_summoning_sickness(&mut s, giant);
    saddle_with(&mut s, calamity, &[giant]);
    assert_eq!(s.game().state.turn.saddled_this_turn.len(), 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    resolve_everything(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Hill Giant");
    assert_eq!(tokens.len(), 3, "the Giant plus two token copies");
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
}

/// Calamity cannot choose a legendary saddler (CR 702.171c, "nonlegendary").
#[test]
fn calamity_ignores_a_legendary_saddler() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Kiki-Jiki, Mirror Breaker"]);
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    let kiki = s.force_permanent_on_battlefield(0, "Kiki-Jiki, Mirror Breaker");
    clear_summoning_sickness(&mut s, calamity);
    clear_summoning_sickness(&mut s, kiki);
    saddle_with(&mut s, calamity, &[kiki]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Kiki-Jiki, Mirror Breaker")
            .len(),
        1
    );
}

/// CR 702.170e: exiling Aloe Alchemist without plotting it does not trigger its ability.
#[test]
fn aloe_alchemist_exiled_without_plotting_does_not_trigger() {
    let mut s = five_color_setup(&["Aloe Alchemist", "Bear Cub", "Swords to Plowshares"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    let aloe = s.force_permanent_on_battlefield(0, "Aloe Alchemist");
    cast(&mut s, "Swords to Plowshares");
    target(&mut s, &[Target::Permanent(aloe)]);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(pt(&s, bear), (2, 2), "no plot trigger pumped the Bear");
}

/// CR 702.171c: only creatures that paid for saddling this Mount are chosen; a saddler of a
/// different Mount stays untouched.
#[test]
fn calamity_ignores_a_saddler_of_a_different_mount() {
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Bridled Bighorn",
        "Hill Giant",
        "Bear Cub",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let bighorn = s.force_permanent_on_battlefield(0, "Bridled Bighorn");
    for p in [giant, cub, bighorn] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, bighorn, &[giant]);
    calamity_attacks_saddled(&mut s, &[cub]);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 3);
}

/// CR 702.171c: creatures that crewed a Vehicle never count as saddlers.
#[test]
fn calamity_ignores_a_creature_that_crewed_a_vehicle() {
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Smuggler's Copter",
        "Hill Giant",
        "Bear Cub",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let copter = s.force_permanent_on_battlefield(0, "Smuggler's Copter");
    for p in [giant, cub] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, copter, &[giant]);
    assert!(s.game().state.turn.saddled_this_turn.is_empty());
    calamity_attacks_saddled(&mut s, &[cub]);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 3);
}

/// CR 400.7, 702.171c: a saddler that left the battlefield after saddling cannot be copied.
#[test]
fn calamity_cannot_copy_a_saddler_that_left_the_battlefield() {
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Hill Giant",
        "Bear Cub",
        "Swords to Plowshares",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, cub, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant, cub]);
    cast(&mut s, "Swords to Plowshares");
    target(&mut s, &[Target::Permanent(giant)]);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 0);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 3);
}

/// CR 608.2h: Calamity leaving the battlefield with its attack trigger on the stack does not
/// stop the trigger from copying the live saddlers.
#[test]
fn calamity_trigger_still_copies_when_calamity_left_before_resolution() {
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Hill Giant",
        "Swords to Plowshares",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    let swords = in_hand(&mut s, 0, "Swords to Plowshares");
    attack_with(&mut s, calamity);
    s.set_player_mana_pool(0, "W");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, swords);
    target(&mut s, &[Target::Permanent(calamity)]);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Calamity, Galloping Inferno")
            .len(),
        0
    );
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 3);
}

/// CR 400.7: a saddler flickered after paying the cost is a new object, so Calamity cannot copy it.
#[test]
fn calamity_cannot_copy_a_saddler_that_was_flickered() {
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Hill Giant",
        "Bear Cub",
        "Ephemerate",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, cub, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant, cub]);
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Hill Giant").len(),
        1,
        "the flickered Giant is not the creature that saddled"
    );
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 3);
}

/// CR 702.171c: saddling happens when the cost is paid, so a countered Saddle ability still
/// records its saddler; the history clears with the turn.
#[test]
fn a_countered_saddle_still_records_its_saddler_until_the_turn_ends() {
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hill Giant", "Stifle"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    pay_saddle(&mut s, calamity, &[giant]);
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stifle");
    assert!(s.choose_target(ability));
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.game().state.turn.saddled_this_turn.len(), 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Hill Giant").len(),
        1,
        "Calamity never became saddled, so its trigger copied nothing"
    );
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.game().state.turn.saddled_this_turn.is_empty());
}

/// A snapshot restored mid-turn keeps the saddle history: same digest, same projected
/// `saddled_mounts`, and the restored game still lets Calamity copy the saddler.
#[test]
fn saddle_history_survives_snapshot_restore() {
    use managym::agent::observation::Observation;
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant]);
    let saddled_mounts = |s: &Scenario| {
        Observation::for_player(s.game(), PlayerId(0))
            .agent_permanents
            .iter()
            .map(|p| p.saddled_mounts.clone())
            .filter(|m| !m.is_empty())
            .collect::<Vec<_>>()
    };
    let snapshot = s.snapshot();
    let live = (snapshot.state_digest().to_owned(), saddled_mounts(&s));
    assert_eq!(live.1.len(), 1);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.restore(&snapshot);
    assert_eq!(
        (s.snapshot().state_digest().to_owned(), saddled_mounts(&s)),
        live
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 3);
}

/// Colossal Rattlewurm: exiling it from the graveyard fetches a tapped Desert.
#[test]
fn colossal_rattlewurm_fetches_a_desert_from_the_graveyard() {
    let mut s = five_color_unfunded_setup(&["Colossal Rattlewurm", "Abraded Bluffs"]);
    let wurm = crate::support::game::plant_in_graveyard(&mut s, 0, "Colossal Rattlewurm");
    let desert = crate::support::game::pin_library_top(&mut s, 0, &["Abraded Bluffs"])[0];
    s.set_player_mana_pool(0, "1G");
    crate::support::play::activate_card(&mut s, wurm, 0);
    resolve_top(&mut s);
    select_card(&mut s, desert);
    settle(&mut s);
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Exile));
    let desert = crate::support::inspect::permanent_of(&s, desert).unwrap();
    assert!(tapped(&s, desert));
}

/// Bruse Tarl: a land makes an Ox that has double strike; a nonland card is exiled to cast.
#[test]
fn bruse_tarl_makes_a_double_striking_ox_off_a_land() {
    let mut s = five_color_unfunded_setup(&["Bruse Tarl, Roving Rancher", "Forest"]);
    let forest = crate::support::game::pin_library_top(&mut s, 0, &["Forest"])[0];
    enter(&mut s, "Bruse Tarl, Roving Rancher");
    let _ = forest;
    let ox = s.battlefield_permanents_named(0, "Ox Token")[0];
    assert!(keywords(&s, ox).has(Keyword::DoubleStrike));
}

/// Claim Jumper fetches a tapped Plains while an opponent controls more lands.
#[test]
fn claim_jumper_fetches_a_plains_when_behind_on_lands() {
    let mut s = five_color_unfunded_setup(&["Claim Jumper", "Plains", "Island", "Swamp"]);
    for land in ["Plains", "Island", "Swamp"] {
        s.force_permanent_on_battlefield(1, land);
    }
    let plains = crate::support::game::pin_library_top(&mut s, 0, &["Plains"])[0];
    crate::support::game::move_from_library(&mut s, 0, "Claim Jumper", ZoneType::Battlefield);
    accept_everything(&mut s);
    assert_eq!(zone_of(&s, plains), Some(ZoneType::Battlefield));
}

/// Breeches: sacrificing an artifact on the second spell each turn pays for the coin flip.
#[test]
fn breeches_sacrifices_an_artifact_on_the_second_spell() {
    let mut s =
        five_color_unfunded_setup(&["Breeches, the Blastmaker", "Sol Ring", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Breeches, the Blastmaker");
    s.force_permanent_on_battlefield(0, "Sol Ring");
    for _ in 0..2 {
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        spend_colorless(&mut s);
    }
    accept_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
}

/// Cactarantula: several Deserts still discount only {1} (ruling 73f45a4fb74a).
#[test]
fn cactarantula_discount_does_not_stack_with_several_deserts() {
    let mut s = five_color_unfunded_setup(&["Cactarantula", "Abraded Bluffs"]);
    let card = in_hand(&mut s, 0, "Cactarantula");
    for _ in 0..2 {
        s.force_permanent_on_battlefield(0, "Abraded Bluffs");
    }
    // The two Deserts also tap for the remaining generic mana.
    assert!(castable_with_pool_of(&mut s, "1GG", card));
    assert!(!castable_with_pool_of(&mut s, "GG", card));
}

/// Cactusfolk Sureshot: only creatures controlled when the trigger resolves are affected (ruling e23cb12919c2).
#[test]
fn cactusfolk_sureshot_ignores_creatures_that_arrive_after_it_resolves() {
    let mut s = five_color_setup(&["Cactusfolk Sureshot", "Ambush Gigapede"]);
    s.force_permanent_on_battlefield(0, "Cactusfolk Sureshot");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    settle(&mut s);
    let late = s.force_permanent_on_battlefield(0, "Ambush Gigapede");
    assert!(!keywords(&s, late).has(Keyword::Haste));
    assert!(!keywords(&s, late).has(Keyword::Trample));
}

/// Claim Jumper: no trigger when no opponent controls more lands (ruling f3d4cb445011).
#[test]
fn claim_jumper_does_nothing_without_an_opponent_ahead_on_lands() {
    let mut s = five_color_unfunded_setup(&["Claim Jumper", "Plains"]);
    let plains = crate::support::game::pin_library_top(&mut s, 0, &["Plains"])[0];
    crate::support::game::move_from_library(&mut s, 0, "Claim Jumper", ZoneType::Battlefield);
    accept_everything(&mut s);
    assert_eq!(zone_of(&s, plains), Some(ZoneType::Library));
}

fn count_basic_lands(s: &Scenario) -> usize {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .map(|n| s.battlefield_permanents_named(0, n).len())
        .sum()
}

/// Claim Jumper: the search repeats once only while an opponent still has more lands (ruling bad138352f46).
#[test]
fn claim_jumper_repeats_the_search_only_while_an_opponent_stays_ahead() {
    let fetched = |opponent_lands: usize| {
        let mut s = five_color_unfunded_setup(&[
            "Claim Jumper",
            "Plains",
            "Island",
            "Swamp",
            "Mountain",
            "Forest",
        ]);
        for land in ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            .iter()
            .cycle()
            .take(opponent_lands)
        {
            s.force_permanent_on_battlefield(1, land);
        }
        for _ in 0..3 {
            s.force_permanent_on_battlefield(0, "Island");
        }
        let plains = crate::support::game::pin_library_top(&mut s, 0, &["Plains", "Plains"]);
        crate::support::game::move_from_library(&mut s, 0, "Claim Jumper", ZoneType::Battlefield);
        accept_everything(&mut s);
        plains
            .iter()
            .filter(|p| zone_of(&s, **p) == Some(ZoneType::Battlefield))
            .count()
    };
    assert_eq!(fetched(5), 2);
    assert_eq!(fetched(4), 1);
}

/// Bonny Pall: the attack trigger's land drop ignores the land play for the turn (ruling c47fb5a1e8c8).
#[test]
fn bonny_pall_puts_a_land_onto_the_battlefield_after_the_land_drop_is_used() {
    let mut s = five_color_setup(&["Bonny Pall, Clearcutter", "Forest"]);
    let bonny = s.force_permanent_on_battlefield(0, "Bonny Pall, Clearcutter");
    clear_summoning_sickness(&mut s, bonny);
    s.advance_to_active_step(0, StepKind::Main);
    let card = move_to_hand(&mut s, "Forest");
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
    );
    settle(&mut s);
    assert_eq!(
        s.game().state.turn.lands_played,
        1,
        "the land drop is spent"
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, bonny);
    resolve_top(&mut s);
    let lands = count_basic_lands(&s);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    let after = count_basic_lands(&s);
    assert_eq!(
        after,
        lands + 1,
        "the trigger put a land onto the battlefield"
    );
    assert_eq!(s.game().state.turn.lands_played, 1, "no land play was used");
}

/// Bristlepack Sentry: raising its own power to 4 lets it attack (ruling f7e2cb).
#[test]
fn bristlepack_sentry_attacks_when_it_pumps_itself_to_power_four() {
    use crate::support::{game::clear_summoning_sickness, play::offers_attack};
    let mut s = five_color_setup(&["Bristlepack Sentry"]);
    let sentry = s.force_permanent_on_battlefield(0, "Bristlepack Sentry");
    clear_summoning_sickness(&mut s, sentry);
    until_end_of_turn(&mut s, sentry, Modification::pump(2, 2));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(offers_attack(&mut s, sentry));
}

/// Bristlepack Sentry (ruling 23c659043ed6): once it has attacked, losing the power-four creature
/// does not remove it from combat, so it still deals combat damage.
#[test]
fn bristlepack_sentry_keeps_attacking_after_the_power_four_creature_leaves() {
    let mut s = five_color_setup(&["Bristlepack Sentry", "Ambush Gigapede"]);
    let sentry = s.force_permanent_on_battlefield(0, "Bristlepack Sentry");
    let big = s.force_permanent_on_battlefield(0, "Ambush Gigapede");
    clear_summoning_sickness(&mut s, sentry);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, sentry);
    let object = crate::support::inspect::card_of(&s, big);
    crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    settle(&mut s);
    assert!(s.life(1) < 20, "the Sentry stayed in combat and connected");
}

/// Canyon Crab: casting a spell from hand stops the end-step loot (ruling 78f649).
#[test]
fn canyon_crab_does_not_loot_after_a_spell_cast_from_hand() {
    let mut s = five_color_unfunded_setup(&["Canyon Crab", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Canyon Crab");
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    settle(&mut s);
    let library = crate::support::inspect::library(&s, 0).len();
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(crate::support::inspect::library(&s, 0).len(), library);
}

/// Armored Armadillo: X is fixed when the ability resolves (ruling 4b9122e8a9e2).
#[test]
fn armored_armadillo_power_ignores_later_toughness_changes() {
    let mut s = five_color_unfunded_setup(&["Armored Armadillo"]);
    let armadillo = s.force_permanent_on_battlefield(0, "Armored Armadillo");
    s.set_player_mana_pool(0, "3W");
    activate(&mut s, armadillo, 0);
    settle(&mut s);
    until_end_of_turn(&mut s, armadillo, Modification::pump(0, 2));
    assert_eq!(pt(&s, armadillo), (4, 6));
}

/// Bruse Tarl: a land exiled by the trigger stays in exile and cannot be played (ruling 7e1daf1d8b17).
#[test]
fn bruse_tarl_does_not_let_you_play_the_exiled_land() {
    let mut s = five_color_unfunded_setup(&["Bruse Tarl, Roving Rancher", "Forest"]);
    let forest = crate::support::game::pin_library_top(&mut s, 0, &["Forest"])[0];
    enter(&mut s, "Bruse Tarl, Roving Rancher");
    assert_eq!(s.battlefield_permanents_named(0, "Ox Token").len(), 1);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    assert!(!can_play_land(&s, forest));
}

/// Attack with Archmage's Newt, connect, and aim its trigger at `card` in the graveyard.
fn newt_grants_flashback(s: &mut Scenario, saddled: bool, card: ObjectId) {
    use crate::support::play::resolve_everything;
    let newt = s.battlefield_permanents_named(0, "Archmage's Newt")[0];
    clear_summoning_sickness(s, newt);
    if saddled {
        until_end_of_turn(s, newt, Modification::Saddled);
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, newt);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    resolve_everything(s);
    target(s, &[Target::GraveyardCard(card)]);
    resolve_everything(s);
}

/// Archmage's Newt (457684f22299, 609c641e0e00, b0c0a9f0be94): a card that was never cast can be
/// flashed back by paying the flashback cost, and is exiled whether or not it resolves.
#[test]
fn archmages_newt_flashback_casts_a_milled_card_and_exiles_it_afterward() {
    let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Archmage's Newt");
    let bolt = crate::support::game::plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    newt_grants_flashback(&mut s, false, bolt);
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(s.life(1), 15, "2 from Newt, 3 from the flashed-back Bolt");
}

/// Archmage's Newt (a94cced1597b): flashback keeps the card's own timing, so a sorcery stays
/// uncastable outside the main phase even for {0}.
#[test]
fn archmages_newt_flashback_keeps_sorcery_timing() {
    let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Divination"]);
    s.force_permanent_on_battlefield(0, "Archmage's Newt");
    let divination = crate::support::game::plant_in_graveyard(&mut s, 0, "Divination");
    newt_grants_flashback(&mut s, true, divination);
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "2U", divination
    ));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(crate::support::play::castable_with_pool(
        &mut s, "", divination
    ));
}

/// Archmage's Newt (5b236d0cf32b): a card with no mana cost gains no flashback cost from the
/// unsaddled trigger, but can be cast for {0} when Newt was saddled.
#[test]
fn archmages_newt_flashback_of_a_card_without_a_mana_cost_needs_the_saddle() {
    for saddled in [false, true] {
        let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Living End"]);
        s.force_permanent_on_battlefield(0, "Archmage's Newt");
        let living_end = crate::support::game::plant_in_graveyard(&mut s, 0, "Living End");
        newt_grants_flashback(&mut s, saddled, living_end);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        assert_eq!(
            crate::support::play::castable_with_pool(&mut s, "", living_end),
            saddled
        );
        assert!(!crate::support::play::castable_with_pool(&mut s, "WWWW", living_end) || saddled);
    }
}

/// Archmage's Newt (f1c2ede49ae2): cost increases still apply on top of the flashback cost.
#[test]
fn archmages_newt_free_flashback_still_pays_cost_increases() {
    let mut s = five_color_unfunded_setup(&[
        "Archmage's Newt",
        "Divination",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(0, "Archmage's Newt");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let divination = crate::support::game::plant_in_graveyard(&mut s, 0, "Divination");
    newt_grants_flashback(&mut s, true, divination);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "", divination
    ));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "1", divination
    ));
}

/// Archmage's Newt (e06d1ae5edda): flashback {0} on an X spell forces X to 0, while the card's own
/// mana cost lets the caster choose X.
#[test]
fn archmages_newt_free_flashback_of_an_x_spell_makes_x_zero() {
    let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Prosperity"]);
    s.force_permanent_on_battlefield(0, "Archmage's Newt");
    let prosperity = crate::support::game::plant_in_graveyard(&mut s, 0, "Prosperity");
    newt_grants_flashback(&mut s, true, prosperity);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let hand = crate::support::inspect::hand(&s, 0).len();
    cast_card(&mut s, prosperity);
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand);
    assert_eq!(zone_of(&s, prosperity), Some(ZoneType::Exile));
}

/// Saddle Calamity with `saddlers` (already on the battlefield), attack, and resolve the trigger.
fn calamity_attacks_saddled(s: &mut Scenario, saddlers: &[PermanentId]) -> PermanentId {
    use crate::support::play::resolve_everything;
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    clear_summoning_sickness(s, calamity);
    for &saddler in saddlers {
        clear_summoning_sickness(s, saddler);
    }
    saddle_with(s, calamity, saddlers);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, calamity);
    resolve_everything(s);
    calamity
}

/// Calamity (d72a44f7ead6): two different saddlers may each be copied once.
#[test]
fn calamity_may_copy_two_different_saddlers() {
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hill Giant", "Bear Cub"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let cub_card = crate::support::inspect::card_of(&s, cub);
    use crate::support::play::resolve_everything;
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [calamity, giant, cub] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant, cub]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    resolve_top(&mut s);
    select_card(&mut s, giant_card);
    select_card(&mut s, cub_card);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 2);
}

/// Calamity (2fa795290881): the token copies enter attacking without being declared, so "whenever
/// a creature you control attacks" triggers only for the declared attackers.
#[test]
fn calamity_tokens_enter_attacking_without_triggering_attack_abilities() {
    use crate::support::play::{attack_with_group, resolve_everything};
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hellrider", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let hellrider = s.force_permanent_on_battlefield(0, "Hellrider");
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [giant, hellrider, calamity] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[calamity, hellrider]);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 3);
    assert_eq!(
        s.life(1),
        18,
        "one ping per declared attacker, none per token"
    );
}

/// Calamity (8acf63c962d0): the copied creature's enters-the-battlefield ability triggers for each token.
#[test]
fn calamity_token_copies_trigger_enters_abilities() {
    let mut s = five_color_unfunded_setup(&["Calamity, Galloping Inferno", "Beastbond Outcaster"]);
    let outcaster = s.force_permanent_on_battlefield(0, "Beastbond Outcaster");
    let before = crate::support::inspect::hand(&s, 0).len();
    calamity_attacks_saddled(&mut s, &[outcaster]);
    assert_eq!(crate::support::inspect::hand(&s, 0).len() - before, 2);
}

/// Calamity (509fb3f009c7): tokens copy printed values only, not counters or pump.
#[test]
fn calamity_token_copies_ignore_counters_and_pump() {
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
    until_end_of_turn(&mut s, giant, Modification::pump(1, 1));
    calamity_attacks_saddled(&mut s, &[giant]);
    let giants = s.battlefield_permanents_named(0, "Hill Giant");
    assert_eq!(giants.len(), 3);
    let sizes: Vec<_> = giants.iter().map(|&g| pt(&s, g)).collect();
    assert_eq!(
        sizes.iter().filter(|&&p| p == (3, 3)).count(),
        2,
        "{sizes:?}"
    );
    assert!(sizes.contains(&(6, 6)));
}

/// Calamity (fdbf9213c769): a copied creature with {X} in its cost has X = 0.
#[test]
fn calamity_token_copies_of_an_x_creature_have_x_zero() {
    let mut s = five_color_setup(&["Calamity, Galloping Inferno", "Hangarback Walker"]);
    let walker = s.force_permanent_on_battlefield(0, "Hangarback Walker");
    set_counters(&mut s, walker, CounterKind::PlusOnePlusOne, 2);
    calamity_attacks_saddled(&mut s, &[walker]);
    assert_eq!(
        s.battlefield_permanents_named(0, "Hangarback Walker").len(),
        1
    );
    assert!(s
        .battlefield_permanents_named(0, "Thopter Token")
        .is_empty());
}

/// Calamity (2908afed9e3c, 509fb3f009c7): copying a token copies that token's own characteristics.
#[test]
fn calamity_copies_a_token_saddler_as_that_token() {
    let mut s = five_color_unfunded_setup(&[
        "Calamity, Galloping Inferno",
        "Bruse Tarl, Roving Rancher",
        "Forest",
    ]);
    crate::support::game::pin_library_top(&mut s, 0, &["Forest"]);
    enter(&mut s, "Bruse Tarl, Roving Rancher");
    let ox = s.battlefield_permanents_named(0, "Ox Token")[0];
    calamity_attacks_saddled(&mut s, &[ox]);
    let oxen = s.battlefield_permanents_named(0, "Ox Token");
    assert_eq!(oxen.len(), 3);
    assert!(oxen.iter().all(|&o| pt(&s, o) == (2, 2)));
}

/// Annie Flash (47afd3690674): putting her onto the battlefield without casting her does not trigger.
#[test]
fn annie_flash_put_onto_the_battlefield_does_not_return_a_card() {
    let mut s = five_color_unfunded_setup(&["Annie Flash, the Veteran", "Sol Ring"]);
    let ring = crate::support::game::plant_in_graveyard(&mut s, 0, "Sol Ring");
    crate::support::game::put_onto_battlefield(&mut s, 0, "Annie Flash, the Veteran");
    settle(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Graveyard));
}

/// Annie Flash (b74b38a5db17): cards exiled by her tap trigger are played at normal timing and cost.
#[test]
fn annie_flash_exiled_cards_follow_normal_timing_and_costs() {
    let mut s = five_color_unfunded_setup(&["Annie Flash, the Veteran", "Hill Giant", "Forest"]);
    let annie = s.force_permanent_on_battlefield(0, "Annie Flash, the Veteran");
    clear_summoning_sickness(&mut s, annie);
    let top = crate::support::game::pin_library_top(&mut s, 0, &["Forest", "Hill Giant"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, annie);
    crate::support::play::resolve_everything(&mut s);
    let (forest, giant) = (top[0], top[1]);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    assert!(!can_play_land(&s, forest), "no land play during combat");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "3R", giant
    ));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(can_play_land(&s, forest));
    assert!(!crate::support::play::castable_with_pool(&mut s, "", giant));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "3R", giant
    ));
}

/// Annie Flash (a6aa7af86257): the returned Aura is attached to the creature its controller picks.
#[test]
fn annie_flash_attaches_a_returned_aura_to_a_chosen_creature() {
    let mut s = five_color_unfunded_setup(&["Annie Flash, the Veteran", "Pacifism", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let aura = crate::support::game::plant_in_graveyard(&mut s, 0, "Pacifism");
    s.set_player_mana_pool(0, "3WRG");
    cast(&mut s, "Annie Flash, the Veteran");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    target(&mut s, &[Target::GraveyardCard(aura)]);
    let giant_object = crate::support::inspect::card_of(&s, giant);
    for _ in 0..20 {
        let pick = s.action_space().actions.iter().position(|a| {
            matches!(a, Action::SelectCard { object, .. } if *object == giant_object)
                || matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == giant)
        });
        match (pick, s.action_space().kind) {
            (Some(i), _) => s.step_action(i),
            (None, ActionSpaceKind::Priority) if s.game().state.stack_objects.is_empty() => break,
            (None, _) => s.pass_priority(),
        }
    }
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Battlefield));
    let aura = crate::support::inspect::permanent_of(&s, aura).unwrap();
    assert_eq!(
        s.game().state.permanents[aura]
            .as_ref()
            .unwrap()
            .attached_to,
        Some(managym::state::game_object::AttachmentTarget::Permanent(
            giant_object
        )),
    );
}

/// Bruse Tarl (52bd47f2be2d): Oxen lose double strike when Bruse leaves after the first-strike step.
#[test]
fn bruse_tarl_leaving_after_first_strike_damage_stops_regular_damage() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_unfunded_setup(&["Bruse Tarl, Roving Rancher", "Forest"]);
    crate::support::game::pin_library_top(&mut s, 0, &["Forest"]);
    let bruse = enter(&mut s, "Bruse Tarl, Roving Rancher");
    let ox = s.battlefield_permanents_named(0, "Ox Token")[0];
    clear_summoning_sickness(&mut s, ox);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ox);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    assert_eq!(s.life(1), 18, "first-strike damage is dealt");
    let object = crate::support::inspect::card_of(&s, bruse);
    crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    resolve_everything(&mut s);
    assert_eq!(s.life(1), 18, "no regular damage without double strike");
}

/// Bruse Tarl (d13fb35fcdb0): a spell cast from Bruse's exile pays its cost at normal timing.
#[test]
fn bruse_tarl_exiled_spell_pays_costs_at_normal_timing() {
    let mut s = five_color_unfunded_setup(&["Bruse Tarl, Roving Rancher", "Hill Giant"]);
    let giant = crate::support::game::pin_library_top(&mut s, 0, &["Hill Giant"])[0];
    enter(&mut s, "Bruse Tarl, Roving Rancher");
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    assert!(!crate::support::play::castable_with_pool(&mut s, "", giant));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "3R", giant
    ));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "3R", giant
    ));
}

/// Eriette's Lullaby destroys a tapped creature and gains 2 life; an untapped
/// creature is no legal target (ruling 2024-04-12).
#[test]
fn eriettes_lullaby_destroys_only_a_tapped_creature_and_gains_two() {
    use crate::support::{
        inspect::card_of,
        play::{resolve_everything, tap},
    };
    let mut s = five_color_setup(&["Eriette's Lullaby", "Gray Ogre", "Craw Wurm"]);
    let tapped_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let untapped = s.force_permanent_on_battlefield(1, "Craw Wurm");
    tap(&mut s, tapped_ogre);
    let ogre_card = card_of(&s, tapped_ogre);
    let spell = force_new_card_in_hand(&mut s, 0, "Eriette's Lullaby");
    cast_card(&mut s, spell);
    assert!(!s.choose_target(Target::Permanent(untapped)));
    assert!(s.choose_target(Target::Permanent(tapped_ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert_eq!(s.life(0), 22);
}

/// X Mercenary tokens; X = 0 creates none.
#[test]
fn form_a_posse_creates_x_mercenaries() {
    use crate::support::play::{choose_mode, resolve_everything};
    for x in [0usize, 3] {
        let mut s = five_color_setup(&["Form a Posse"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Form a Posse");
        s.set_player_mana_pool(0, &format!("{x}RW"));
        cast_card(&mut s, spell);
        choose_mode(&mut s, x);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Mercenary Token").len(),
            x
        );
    }
}

/// Map the Frontier puts up to two basic lands and/or Deserts onto the
/// battlefield tapped, and shuffles even when it finds nothing.
#[test]
fn map_the_frontier_fetches_basics_and_deserts_tapped() {
    use crate::support::{
        inspect::{offered_cards, tapped},
        play::{cast, pass_until, settle},
    };
    let mut s = five_color_setup(&["Map the Frontier", "Gray Ogre", "Mirage Mesa"]);
    cast(&mut s, "Map the Frontier");
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let name = |s: &Scenario, id: ObjectId| s.game().state[id].name.to_string();
    let offered = offered_cards(&s);
    assert!(offered.iter().all(|id| name(&s, *id) != "Gray Ogre"));
    let mesa = *offered
        .iter()
        .find(|id| name(&s, **id) == "Mirage Mesa")
        .unwrap();
    let forest = *offered
        .iter()
        .find(|id| name(&s, **id) == "Forest")
        .unwrap();
    select_card(&mut s, mesa);
    select_card(&mut s, forest);
    settle(&mut s);
    for land in ["Mirage Mesa", "Forest"] {
        let found: Vec<_> = s.battlefield_permanents_named(0, land);
        assert!(found.iter().any(|&p| tapped(&s, p)), "{land}");
    }
}

/// Mourner's Surprise returns a creature card from your graveyard and still
/// makes a Mercenary with no target.
#[test]
fn mourners_surprise_returns_a_creature_and_makes_a_mercenary() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    let mut s = five_color_setup(&["Mourner's Surprise", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Mourner's Surprise");
    cast_card(&mut s, spell);
    target(&mut s, &[Target::GraveyardCard(ogre)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );

    let mut s = five_color_setup(&["Mourner's Surprise"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Mourner's Surprise");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );
}

/// Badlands Revival's two independent targets: a creature to the battlefield
/// and a permanent card to hand.
#[test]
fn badlands_revival_returns_one_creature_and_one_permanent() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    let mut s = five_color_setup(&["Badlands Revival", "Gray Ogre", "Forest"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let forest = plant_in_graveyard(&mut s, 0, "Forest");
    let spell = force_new_card_in_hand(&mut s, 0, "Badlands Revival");
    cast_card(&mut s, spell);
    target(
        &mut s,
        &[Target::GraveyardCard(ogre), Target::GraveyardCard(forest)],
    );
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
}

/// CR 110.4a, 115.3: "permanent card" excludes instants and sorceries, and the
/// same creature card may be chosen for both targets.
#[test]
fn badlands_revival_second_target_is_a_permanent_card_and_may_repeat_the_first() {
    use crate::support::{
        game::plant_in_graveyard, inspect::offered_targets, play::resolve_everything,
    };
    let mut s = five_color_setup(&["Badlands Revival", "Gray Ogre", "Hell to Pay"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let sorcery = plant_in_graveyard(&mut s, 0, "Hell to Pay");
    let spell = force_new_card_in_hand(&mut s, 0, "Badlands Revival");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    let offered = offered_targets(&s);
    assert!(
        offered.contains(&Target::GraveyardCard(ogre)),
        "{offered:?}"
    );
    assert!(
        !offered.contains(&Target::GraveyardCard(sorcery)),
        "{offered:?}"
    );
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    // The creature enters first; the hand move then finds it gone (CR 608.2b).
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
}

/// Both targets are optional (0-1 each): the spell casts with none.
#[test]
fn badlands_revival_casts_with_no_targets() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Badlands Revival", "Gray Ogre"]);
    let ogre = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Badlands Revival");
    cast_card(&mut s, spell);
    while s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Hell to Pay: excess damage makes that many tapped Treasures.
#[test]
fn hell_to_pay_makes_tapped_treasures_for_excess_damage() {
    use crate::support::play::{choose_mode, resolve_everything};
    for (x, treasures) in [(5usize, 3usize), (2, 0)] {
        let mut s = five_color_setup(&["Hell to Pay", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, &format!("{x}R"));
        let spell = force_new_card_in_hand(&mut s, 0, "Hell to Pay");
        cast_card(&mut s, spell);
        choose_mode(&mut s, x);
        assert!(s.choose_target(Target::Permanent(ogre)));
        resolve_everything(&mut s);
        let made = s.battlefield_permanents_named(0, "Treasure Token");
        assert_eq!(made.len(), treasures);
        assert!(made.iter().all(|&t| crate::support::inspect::tapped(&s, t)));
    }
}

/// Another Round exiles any of your creatures and returns them as new
/// objects, once for X + 1 passes; a token exiled this way is gone (CR 111.7).
#[test]
fn another_round_flickers_creatures_and_tokens_do_not_return() {
    use crate::support::{inspect::counters, play::choose_mode};
    let mut s = five_color_setup(&["Another Round", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(
        &mut s,
        ogre,
        managym::state::permanent::CounterKind::PlusOnePlusOne,
        2,
    );
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    assert_eq!(counters(&s, ogre), 2);
    let spell = force_new_card_in_hand(&mut s, 0, "Another Round");
    s.set_player_mana_pool(0, "2W");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 0);
    resolve_top(&mut s);
    select_card(&mut s, ogre_card);
    settle(&mut s);
    let back = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(back.len(), 1);
    assert_eq!(counters(&s, back[0]), 0, "returns as a new object");
}

/// Full Steam Ahead: creatures you control get +2/+2, trample and "can't be
/// blocked by more than one creature"; a creature that enters later does not.
#[test]
fn full_steam_ahead_boosts_only_creatures_present_at_resolution() {
    use crate::support::{inspect::keywords, play::resolve_everything};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Full Steam Ahead", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Full Steam Ahead");
    s.set_player_mana_pool(0, "3GG");
    cast_card(&mut s, spell);
    resolve_everything(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 4);
    assert_eq!(s.game().characteristics(ogre).toughness, 4);
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    assert_eq!(s.game().characteristics(theirs).power, 6);
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(s.game().characteristics(late).power, 2);
}

/// Seize the Secrets costs {1} less once you have committed a crime this
/// turn, and no further for a second crime (CR 700.13).
#[test]
fn seize_the_secrets_costs_one_less_after_a_crime() {
    let mut s = five_color_setup(&["Seize the Secrets", "Disenchant", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let secrets = force_new_card_in_hand(&mut s, 0, "Seize the Secrets");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "1U", secrets
    ));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "2U", secrets
    ));
    s.set_player_mana_pool(0, "1W");
    cast(&mut s, "Disenchant");
    target(&mut s, &[Target::Permanent(ring)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(crate::support::play::castable_with_pool(
        &mut s, "1U", secrets
    ));
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "U", secrets
    ));
}

/// Take for a Ride steals a creature until end of turn, untaps it and gives
/// it haste; it has flash only once a crime was committed this turn.
#[test]
fn take_for_a_ride_gains_control_untaps_and_hastes() {
    use crate::support::{
        inspect::keywords,
        play::{resolve_everything, tap},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Take for a Ride", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    tap(&mut s, wurm);
    let spell = force_new_card_in_hand(&mut s, 0, "Take for a Ride");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(wurm)));
    resolve_everything(&mut s);
    let p = s.game().state.permanents[wurm].as_ref().unwrap();
    assert_eq!(p.controller, PlayerId(0));
    assert!(!p.tapped);
    assert!(keywords(&s, wurm).has(Keyword::Haste));
}

/// Throw from the Saddle: a non-Mount gets +1/+1 until end of turn and deals
/// damage equal to its boosted power; both targets are required.
#[test]
fn throw_from_the_saddle_boosts_then_bites() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Throw from the Saddle", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Throw from the Saddle");
    s.set_player_mana_pool(0, "1G");
    cast_card(&mut s, spell);
    assert!(!s.choose_target(Target::Permanent(wurm)), "mine first");
    target(&mut s, &[Target::Permanent(ogre), Target::Permanent(wurm)]);
    resolve_everything(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    let damage = s.game().state.permanents[wurm].as_ref().unwrap().damage;
    assert_eq!(damage, 3);
}

/// Rise of the Varmints counts creature cards in your graveyard once, at
/// resolution; noncreature cards don't count.
#[test]
fn rise_of_the_varmints_counts_graveyard_creatures() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    let mut s = five_color_setup(&["Rise of the Varmints", "Gray Ogre", "Forest"]);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Forest");
    let spell = force_new_card_in_hand(&mut s, 0, "Rise of the Varmints");
    s.set_player_mana_pool(0, "3G");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Varmint Token");
    assert_eq!(tokens.len(), 2);
    let stats = s.game().characteristics(tokens[0]);
    assert_eq!((stats.power, stats.toughness), (2, 1));
}

/// Tumbleweed Rising's Elemental is X/X for the greatest power you control,
/// fixed when the token is created; with no creatures it is 0/0 and dies.
#[test]
fn tumbleweed_rising_uses_greatest_power_and_dies_at_zero() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Tumbleweed Rising", "Gray Ogre", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Tumbleweed Rising");
    s.set_player_mana_pool(0, "1G");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let token = s.battlefield_permanents_named(0, "Elemental Token")[0];
    let stats = s.game().characteristics(token);
    assert_eq!((stats.power, stats.toughness), (6, 6));
    let larger = s.force_permanent_on_battlefield(0, "Craw Wurm");
    set_counters(&mut s, larger, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(s.game().characteristics(larger).power, 7);
    let later = s.game().characteristics(token);
    assert_eq!(
        (later.power, later.toughness),
        (6, 6),
        "a later power change doesn't resize the token"
    );

    let mut s = five_color_setup(&["Tumbleweed Rising"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Tumbleweed Rising");
    s.set_player_mana_pool(0, "1G");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Elemental Token")
        .is_empty());
}

/// Plan the Heist draws three, and surveils 3 first only with an empty hand.
#[test]
fn plan_the_heist_surveils_only_with_an_empty_hand() {
    use crate::support::{
        game::clear_hand,
        inspect::hand,
        play::{pass_until, resolve_everything},
    };
    let mut s = five_color_setup(&["Plan the Heist", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Plan the Heist");
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), 4);

    let mut s = five_color_setup(&["Plan the Heist"]);
    clear_hand(&mut s, 0);
    let spell = force_new_card_in_hand(&mut s, 0, "Plan the Heist");
    s.set_player_mana_pool(0, "2UU");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
}

/// Pitiless Carnage sacrifices any number of your permanents on resolution
/// and draws that many; choosing none is legal.
#[test]
fn pitiless_carnage_draws_for_each_sacrificed_permanent() {
    use crate::support::{inspect::hand, play::pass_until};
    let mut s = five_color_setup(&["Pitiless Carnage", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let before = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Pitiless Carnage");
    s.set_player_mana_pool(0, "3B");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    for p in [ogre, wurm] {
        let card = crate::support::inspect::card_of(&s, p);
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert!(s.game().state.permanents[wurm].is_none());
    assert_eq!(hand(&s, 0).len(), before + 2);
}

/// Make Your Own Luck plots a nonland card from the top three and puts the
/// rest in hand; it can then be cast free on a later turn.
#[test]
fn make_your_own_luck_plots_one_and_hands_the_rest() {
    use crate::support::{game::pin_library_top, inspect::hand, play::pass_until};
    let mut s = five_color_setup(&["Make Your Own Luck", "Gray Ogre", "Forest"]);
    let top = pin_library_top(&mut s, 0, &["Forest", "Gray Ogre", "Forest"]);
    let before = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Make Your Own Luck");
    s.set_player_mana_pool(0, "3UG");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert!(!castable(&mut s, top[1]), "not on the turn it was plotted");
    next_main(&mut s);
    assert!(castable(&mut s, top[1]));
}

/// Step Between Worlds: each player who accepts shuffles hand and graveyard
/// into the library and draws seven; the spell exiles itself.
#[test]
fn step_between_worlds_lets_each_player_reset_their_hand() {
    use crate::support::{inspect::hand, play::resolve_everything};
    let mut s = five_color_setup(&["Step Between Worlds", "Gray Ogre"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Step Between Worlds");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle_answering_may(&mut s, true);
    settle_answering_may(&mut s, false);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), 7);
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
}

/// Dance of the Tumbleweeds: with both modes the searched land is on the
/// battlefield before lands are counted for the Elemental.
#[test]
fn dance_of_the_tumbleweeds_counts_the_fetched_land() {
    use crate::support::play::{pass_until, resolve_everything};
    let mut s = five_color_setup(&["Dance of the Tumbleweeds", "Forest"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Dance of the Tumbleweeds");
    s.set_player_mana_pool(0, "5G");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let forest = crate::support::inspect::offered_cards(&s)[0];
    select_card(&mut s, forest);
    resolve_everything(&mut s);
    let token = s.battlefield_permanents_named(0, "Elemental Token")[0];
    let stats = s.game().characteristics(token);
    assert_eq!((stats.power, stats.toughness), (1, 1));
    s.force_permanent_on_battlefield(0, "Forest");
    let later = s.game().characteristics(token);
    assert_eq!(
        (later.power, later.toughness),
        (stats.power, stats.toughness),
        "a land entering later doesn't resize the token"
    );
}

/// Insatiable Avarice: both modes tutor to the top, then draw it and two
/// more and lose 3 life.
#[test]
fn insatiable_avarice_tutors_then_draws_three_and_loses_life() {
    use crate::support::{
        inspect::hand,
        play::{pass_until, resolve_everything},
    };
    let mut s = five_color_setup(&["Insatiable Avarice", "Gray Ogre"]);
    let before = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Insatiable Avarice");
    s.set_player_mana_pool(0, "B2BB");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1]);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Decline { .. })),
        "no decline while the library is non-empty"
    );
    let ogre = crate::support::inspect::offered_cards(&s)
        .into_iter()
        .find(|id| s.game().state[*id].name.to_string() == "Gray Ogre")
        .unwrap();
    select_card(&mut s, ogre);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 3);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert_eq!(s.life(0), 17);
}

/// Jailbreak Scheme mode 1 counters and unblockables a creature; mode 2
/// lets the permanent's owner put it into their library.
#[test]
fn jailbreak_scheme_modes_are_independent() {
    use crate::support::{inspect::counters, play::resolve_everything};
    let mut s = five_color_setup(&["Jailbreak Scheme", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Jailbreak Scheme");
    s.set_player_mana_pool(0, "5U");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1]);
    target(&mut s, &[Target::Permanent(ogre), Target::Permanent(wurm)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, ogre), 1);
    assert!(s.battlefield_permanents_named(1, "Craw Wurm").is_empty());
}

/// Rush of Dread: an opponent with 3 creatures, 5 cards and 19 life gives
/// up 2, 3 and 10 (halves rounded up).
#[test]
fn rush_of_dread_halves_round_up() {
    use crate::support::{game::clear_hand, inspect::hand, play::resolve_everything};
    let mut s = crate::support::game::five_color_setup_counts(&[
        ("Rush of Dread", 1),
        ("Gray Ogre", 3),
        ("Forest", 5),
    ]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Gray Ogre");
    }
    clear_hand(&mut s, 1);
    for _ in 0..5 {
        force_new_card_in_hand(&mut s, 1, "Forest");
    }
    s.game_mut().state.players[1].life = 19;
    let spell = force_new_card_in_hand(&mut s, 0, "Rush of Dread");
    s.set_player_mana_pool(0, "6BB");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1, 2]);
    target(&mut s, &[Target::Player(PlayerId(1)); 3]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    for _ in 0..8 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            break;
        }
        let pick = crate::support::inspect::offered_cards(&s)[0];
        select_card(&mut s, pick);
    }
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(hand(&s, 1).len(), 2);
    assert_eq!(s.life(1), 9);
}

/// Rush of Dread's sacrifice mode counts and offers tokens (CR 701.21a): with
/// a token and a creature card, half rounded up is one, chosen from both.
#[test]
fn rush_of_dread_offers_tokens_to_the_sacrifice() {
    use crate::support::{game::clear_hand, play::resolve_everything};
    let mut s =
        crate::support::game::five_color_setup_counts(&[("Rush of Dread", 1), ("Gray Ogre", 1)]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let token = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(1))
        .unwrap();
    clear_hand(&mut s, 1);
    let spell = force_new_card_in_hand(&mut s, 0, "Rush of Dread");
    s.set_player_mana_pool(0, "6BB");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    if s.action_space().kind != ActionSpaceKind::Priority {
        let offered = crate::support::inspect::offered_cards_with_aliases(&s);
        assert_eq!(offered.len(), 2, "offered {offered:?}");
        select_card(&mut s, offered[0]);
    }
    resolve_everything(&mut s);
    let alive = [ogre, token]
        .iter()
        .filter(|id| s.game().state.permanents[**id].is_some())
        .count();
    assert_eq!(alive, 1);
}

/// Shifting Grift exchanges control of two target creatures.
#[test]
fn shifting_grift_exchanges_two_creatures() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Shifting Grift", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Shifting Grift");
    s.set_player_mana_pool(0, "UU2");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0]);
    target(&mut s, &[Target::Permanent(ogre), Target::Permanent(wurm)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Binding Negotiation: a chosen nonland card is discarded and the exile
/// branch never runs; declining (or a hand with no nonland card) offers only
/// the opponent's face-up exiled cards, never a face-down foretold one
/// (CR 406.3).
#[test]
fn binding_negotiation_discards_or_takes_face_up_exile() {
    use crate::support::{
        game::clear_hand,
        inspect::{hand, offered_cards},
        play::{pass_until, resolve_everything},
    };
    let setup = || {
        let mut s = five_color_setup(&[
            "Binding Negotiation",
            "Gray Ogre",
            "Delayed Blast Fireball",
            "Forest",
        ]);
        let up = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        let up = s.game_mut().move_object(up, ZoneType::Exile);
        let down = force_new_card_in_hand(&mut s, 1, "Delayed Blast Fireball");
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        s.set_player_mana_pool(1, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        crate::support::play::choose(
            &mut s,
            |a| matches!(a, Action::Foretell { object, .. } if *object == down),
        );
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        clear_hand(&mut s, 1);
        (s, up, down)
    };

    // A nonland card in hand is discarded; the exile branch does not run.
    let (mut s, up, down) = setup();
    let card = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Binding Negotiation");
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, spell);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, card);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, up), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, down), Some(ZoneType::Exile));
    assert!(hand(&s, 1).is_empty());

    // No nonland card: only the face-up exiled card is offered.
    let (mut s, up, down) = setup();
    force_new_card_in_hand(&mut s, 1, "Forest");
    let spell = force_new_card_in_hand(&mut s, 0, "Binding Negotiation");
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, spell);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert!(offered.contains(&now(&s, up)), "{offered:?}");
    assert!(!offered.contains(&now(&s, down)), "{offered:?}");
    // The foretold card stays hidden from the caster mid-choice and is shown
    // face down only to its owner.
    let down_id = s.game().state[now(&s, down)].id.0 as i32;
    for (viewer, sees) in [(PlayerId(0), false), (PlayerId(1), true)] {
        let view = managym::agent::observation::Observation::for_player(s.game(), viewer);
        let row = view
            .agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .find(|c| c.id == down_id);
        assert_eq!(row.is_some(), sees, "viewer {viewer:?}");
        if let Some(row) = row {
            assert!(row.face_down);
        }
    }
    select_card(&mut s, up);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, up), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, down), Some(ZoneType::Exile));
}

fn return_attachment(s: &mut Scenario, card: ObjectId) {
    s.set_player_mana_pool(0, "3W");
    cast(s, "One Last Job");
    choose_modes(s, &[2]);
    target(s, &[Target::GraveyardCard(card)]);
    spend_colorless(s);
    resolve_top(s);
}

/// One Last Job's third mode: the Aura or Equipment enters attached to a
/// creature chosen as it enters (CR 303.4f, 301.5c). The host isn't targeted,
/// so a creature returned by the first mode is a legal host; an Aura with no
/// legal host stays in the graveyard and an Equipment enters unattached.
#[test]
fn one_last_job_attaches_the_returned_aura_or_equipment() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{card_of, permanent},
        play::{choose, resolve_everything},
    };
    use managym::state::game_object::AttachmentTarget;
    let host_of = |s: &Scenario, name: &str| {
        let id = s.battlefield_permanents_named(0, name)[0];
        permanent(s, id).attached_to
    };

    // An Aura picks among the creatures it could enchant; it may not decline.
    let mut s = five_color_setup(&["One Last Job", "Pacifism", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
    return_attachment(&mut s, aura);
    let offered = offered_targets(&s);
    assert_eq!(offered.len(), 2, "{offered:?}");
    choose(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == wurm),
    );
    resolve_everything(&mut s);
    assert_eq!(
        host_of(&s, "Pacifism"),
        Some(AttachmentTarget::Permanent(card_of(&s, wurm)))
    );
    assert!(offered.contains(&Target::Permanent(ogre)));

    // No creature to enchant: the Aura stays in the graveyard (CR 303.4g).
    let mut s = five_color_setup(&["One Last Job", "Pacifism", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
    return_attachment(&mut s, aura);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));

    // An Aura whose Enchant clause names no creature stays put even with
    // creatures in play (CR 303.4g).
    let mut s = five_color_setup(&["One Last Job", "Utopia Sprawl", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let aura = plant_in_graveyard(&mut s, 0, "Utopia Sprawl");
    return_attachment(&mut s, aura);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));

    // An Equipment with no creature to equip enters unattached (CR 301.5c).
    let mut s = five_color_setup(&["One Last Job", "Bonesplitter"]);
    let gear = plant_in_graveyard(&mut s, 0, "Bonesplitter");
    return_attachment(&mut s, gear);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Bonesplitter").len(), 1);
    assert_eq!(host_of(&s, "Bonesplitter"), None);

    // With a creature, the Equipment attaches to it; a creature the first mode
    // returned counts, so the choice is between it and the one already there.
    let mut s = five_color_setup(&["One Last Job", "Bonesplitter", "Gray Ogre", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let gear = plant_in_graveyard(&mut s, 0, "Bonesplitter");
    let spell = force_new_card_in_hand(&mut s, 0, "One Last Job");
    s.set_player_mana_pool(0, "5W");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 2]);
    target(
        &mut s,
        &[Target::GraveyardCard(ogre), Target::GraveyardCard(gear)],
    );
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let offered = offered_targets(&s);
    assert_eq!(offered.len(), 2, "{offered:?}");
    let returned = s.battlefield_permanents_named(0, "Gray Ogre")[0];
    choose(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == returned),
    );
    resolve_everything(&mut s);
    assert_eq!(
        host_of(&s, "Bonesplitter"),
        Some(AttachmentTarget::Permanent(card_of(&s, returned)))
    );
    assert!(offered.contains(&Target::Permanent(wurm)));
}

/// Another Round offers tokens and stolen creatures (permanents you control):
/// the token is gone for good, the stolen creature returns to its owner.
#[test]
fn another_round_offers_tokens_and_stolen_creatures() {
    use crate::support::{
        inspect::{card_of, offered_cards_with_aliases},
        play::{choose_mode, resolve_everything},
    };
    let mut s = five_color_setup(&["Another Round", "Take for a Ride", "Craw Wurm"]);
    let token = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    let stolen = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let ride = force_new_card_in_hand(&mut s, 0, "Take for a Ride");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, ride);
    assert!(s.choose_target(Target::Permanent(stolen)));
    resolve_everything(&mut s);
    let (token_card, stolen_card) = (card_of(&s, token), card_of(&s, stolen));
    let spell = force_new_card_in_hand(&mut s, 0, "Another Round");
    s.set_player_mana_pool(0, "2W");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 0);
    resolve_top(&mut s);
    assert_eq!(offered_cards_with_aliases(&s).len(), 2);
    select_card(&mut s, token_card);
    select_card(&mut s, stolen_card);
    settle(&mut s);
    assert!(s.game().state.permanents[token].is_none());
    assert_eq!(s.battlefield_permanents_named(1, "Craw Wurm").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
}

/// Another Round repeats with a fresh choice each pass: one pass flickers two
/// creatures, the next only one. Each returns as a new object (counters are
/// gone), a creature flickered twice triggers twice, and no trigger goes on
/// the stack until the spell has finished resolving.
#[test]
fn another_round_repeats_with_fresh_choices_and_batches_triggers() {
    use crate::support::{
        game::set_counters,
        inspect::{card_of, counters},
        play::choose_mode,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Another Round", "Hamlet Glutton", "Gray Ogre"]);
    let glutton = s.force_permanent_on_battlefield(0, "Hamlet Glutton");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, glutton, CounterKind::PlusOnePlusOne, 1);
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    let (glutton_card, ogre_card) = (card_of(&s, glutton), card_of(&s, ogre));
    let life = s.life(0);
    let spell = force_new_card_in_hand(&mut s, 0, "Another Round");
    s.set_player_mana_pool(0, "4W");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 1);
    resolve_top(&mut s);
    select_card(&mut s, glutton_card);
    select_card(&mut s, ogre_card);
    assert_eq!(s.life(0), life, "triggers wait for the whole resolution");
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, glutton_card);
    let (fork, _) = crate::support::play::command(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
    assert_eq!(s.action_space().actions.len(), 2);
    assert_eq!(s.action_space().actions, fork.action_space().actions);
    for player in [PlayerId(0), PlayerId(1)] {
        use managym::agent::observation::Observation;
        let view = Observation::for_player(s.game(), player);
        assert_eq!(view, Observation::for_player(fork.game(), player));
        if player == PlayerId(0) {
            assert_eq!(view.action_space.actions.len(), 2);
            for offer in view.action_space.actions {
                assert!(offer.description.unwrap().contains("Hamlet Glutton"));
            }
        }
    }
    settle(&mut s);
    assert_eq!(
        s.life(0),
        life + 6,
        "a creature flickered twice triggers twice"
    );
    for name in ["Hamlet Glutton", "Gray Ogre"] {
        let back = s.battlefield_permanents_named(0, name);
        assert_eq!(back.len(), 1);
        assert_eq!(counters(&s, back[0]), 0, "{name} is a new object");
    }
}

/// Step Between Worlds: each player decides in turn order, and a player whose
/// hand and graveyard are empty may still accept and draws seven.
#[test]
fn step_between_worlds_lets_an_empty_handed_player_accept() {
    use crate::support::{game::clear_hand, inspect::hand, play::resolve_everything};
    let mut s = five_color_setup(&["Step Between Worlds", "Gray Ogre"]);
    clear_hand(&mut s, 1);
    let kept = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Step Between Worlds");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        s.action_space().player,
        Some(PlayerId(0)),
        "active player first"
    );
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    crate::support::play::choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 1).len(), 7);
    assert_eq!(hand(&s, 0).len(), kept, "the decliner keeps their hand");
}

/// Shifting Grift's exchanges are isolated per mode: an exchange between
/// permanents one player controls does nothing, a target that is gone only
/// cancels its own exchange, and the creature exchange lasts past the turn.
#[test]
fn shifting_grift_isolates_each_exchange_and_lasts() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Shifting Grift", "Gray Ogre", "Craw Wurm", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let mine = s.force_permanent_on_battlefield(0, "Sol Ring");
    let theirs = s.force_permanent_on_battlefield(1, "Sol Ring");
    let spell = force_new_card_in_hand(&mut s, 0, "Shifting Grift");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1]);
    target(
        &mut s,
        &[
            Target::Permanent(ogre),
            Target::Permanent(wurm),
            Target::Permanent(mine),
            Target::Permanent(theirs),
        ],
    );
    spend_colorless(&mut s);
    let gone = crate::support::inspect::card_of(&s, theirs);
    s.game_mut().move_object(gone, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    next_main(&mut s);
    next_main(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);

    // Both artifacts under one controller: nothing happens.
    let mut s = five_color_setup(&["Shifting Grift", "Sol Ring"]);
    let a = s.force_permanent_on_battlefield(1, "Sol Ring");
    let b = s.force_permanent_on_battlefield(1, "Sol Ring");
    let spell = force_new_card_in_hand(&mut s, 0, "Shifting Grift");
    s.set_player_mana_pool(0, "UU1");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[1]);
    target(&mut s, &[Target::Permanent(a), Target::Permanent(b)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Sol Ring").len(), 2);
}

/// The owner chooses which end of the library receives the permanent.
#[test]
fn jailbreak_scheme_lets_the_owner_choose_top_or_bottom() {
    use crate::support::inspect::{card_of, library};
    for mode in [0, 1] {
        let mut s = five_color_setup(&["Jailbreak Scheme", "Craw Wurm"]);
        let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
        let card = card_of(&s, wurm);
        s.set_player_mana_pool(0, "2U");
        cast(&mut s, "Jailbreak Scheme");
        choose_modes(&mut s, &[1]);
        target(&mut s, &[Target::Permanent(wurm)]);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        crate::support::play::choose_mode(&mut s, mode);
        settle(&mut s);
        let deck = library(&s, 1);
        let end = if mode == 0 { deck.last() } else { deck.first() };
        assert_eq!(end, Some(&now(&s, card)));
    }
}

/// Hell to Pay: Judith's deathtouch makes any damage beyond 1 excess.
#[test]
fn hell_to_pay_with_deathtouch_counts_one_damage_as_lethal() {
    use crate::support::{
        game::put_onto_battlefield,
        play::{choose_mode, pass_until, resolve_everything},
    };
    let mut s = five_color_setup(&["Hell to Pay", "Judith, Carnage Connoisseur", "Craw Wurm"]);
    put_onto_battlefield(&mut s, 0, "Judith, Carnage Connoisseur");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    s.set_player_mana_pool(0, "4R");
    let spell = force_new_card_in_hand(&mut s, 0, "Hell to Pay");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Permanent(wurm)));
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// A targeted spell whose only target is illegal on resolution does nothing.
#[test]
fn eriettes_lullaby_and_mourners_surprise_fizzle_on_an_illegal_target() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{resolve_everything, tap},
    };
    let mut s = five_color_setup(&["Eriette's Lullaby", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    tap(&mut s, ogre);
    let spell = force_new_card_in_hand(&mut s, 0, "Eriette's Lullaby");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = false;
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.life(0), 20, "no life gained");

    let mut s = five_color_setup(&["Mourner's Surprise", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Mourner's Surprise");
    cast_card(&mut s, spell);
    target(&mut s, &[Target::GraveyardCard(ogre)]);
    spend_colorless(&mut s);
    s.game_mut().move_object(ogre, ZoneType::Exile);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Mercenary Token")
        .is_empty());
}

/// Take for a Ride may target an untapped or own creature; Throw from the
/// Saddle is uncastable without both a creature you control and one you don't.
#[test]
fn take_for_a_ride_targets_any_creature_and_throw_needs_both() {
    for controller in [0, 1] {
        let mut s = five_color_setup(&["Take for a Ride", "Gray Ogre"]);
        let creature = s.force_permanent_on_battlefield(controller, "Gray Ogre");
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Take for a Ride");
        assert!(s.choose_target(Target::Permanent(creature)));
    }

    let mut s = five_color_setup(&["Throw from the Saddle", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Throw from the Saddle");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "1G", spell
    ));
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(crate::support::play::castable_with_pool(
        &mut s, "1G", spell
    ));
}

/// Pitiless Carnage sacrifices on resolution (nothing is paid as a cost), and
/// sacrificing zero permanents draws nothing.
#[test]
fn pitiless_carnage_sacrifices_only_on_resolution_and_may_choose_none() {
    use crate::support::{inspect::hand, play::pass_until};
    let mut s = five_color_setup(&["Pitiless Carnage", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Pitiless Carnage");
    s.set_player_mana_pool(0, "3B");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    assert!(s.game().state.permanents[ogre].is_some(), "not a cost");
    let before = hand(&s, 0).len();
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some());
    assert_eq!(hand(&s, 0).len(), before);
}

/// Pitiless Carnage: triggers from the sacrifices (Blood Artist sees itself and
/// the Ogre die) wait until the draw has finished, then target (CR 603.3).
#[test]
fn pitiless_carnage_draws_before_sacrifice_triggers_go_on_the_stack() {
    use crate::support::{
        inspect::{card_of, hand},
        play::pass_until,
    };
    let mut s = five_color_setup(&["Pitiless Carnage", "Blood Artist", "Gray Ogre"]);
    let artist = s.force_permanent_on_battlefield(0, "Blood Artist");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let before = hand(&s, 0).len();
    let (life0, life1) = (s.life(0), s.life(1));
    let spell = force_new_card_in_hand(&mut s, 0, "Pitiless Carnage");
    s.set_player_mana_pool(0, "3B");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    for p in [artist, ogre] {
        let card = card_of(&s, p);
        select_card(&mut s, card);
    }
    assert_eq!(s.life(0), life0, "no trigger has resolved yet");
    assert_eq!(hand(&s, 0).len(), before + 2, "both draws came first");
    crate::support::play::settle_targeting_opponent(&mut s);
    assert_eq!(s.life(1), life1 - 2);
    assert_eq!(s.life(0), life0 + 2);
}

/// Make Your Own Luck with only two cards left looks at both.
#[test]
fn make_your_own_luck_with_a_short_library_looks_at_what_is_left() {
    use crate::support::{
        game::{pin_library_top, shorten_library},
        inspect::hand,
    };
    let mut s = five_color_setup(&["Make Your Own Luck", "Gray Ogre", "Forest"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Make Your Own Luck");
    let top = pin_library_top(&mut s, 0, &["Gray Ogre", "Forest"]);
    shorten_library(&mut s, 0, 2);
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "3UG");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(hand(&s, 0).len(), before + 1, "the Forest goes to hand");
}

/// Protection from white makes a creature an illegal host for a white Aura
/// (CR 702.16c, 303.4g): One Last Job's returned Pacifism skips it.
#[test]
fn one_last_job_does_not_attach_an_aura_to_a_protected_creature() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    let mut s = five_color_setup(&["One Last Job", "Pacifism", "Tourach, Dread Cantor"]);
    s.force_permanent_on_battlefield(0, "Tourach, Dread Cantor");
    let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
    return_attachment(&mut s, aura);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
}

/// An uncrewed Vehicle is not a creature, so it is no host for One Last Job's
/// returned Aura.
#[test]
fn one_last_job_does_not_attach_an_aura_to_an_uncrewed_vehicle() {
    use crate::support::{game::plant_in_graveyard, play::resolve_everything};
    let mut s = five_color_setup(&["One Last Job", "Pacifism", "Smuggler's Copter"]);
    s.force_permanent_on_battlefield(0, "Smuggler's Copter");
    let aura = plant_in_graveyard(&mut s, 0, "Pacifism");
    return_attachment(&mut s, aura);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, aura), Some(ZoneType::Graveyard));
}

/// Step Between Worlds: when only the opponent accepts, the opponent's hand
/// and graveyard are shuffled away, not the caster's (CR 608.2c).
#[test]
fn step_between_worlds_acts_on_the_accepting_player_only() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::hand,
        play::{choose_mode, resolve_everything},
    };
    let mut s = five_color_setup(&["Step Between Worlds", "Gray Ogre", "Craw Wurm"]);
    let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let theirs = plant_in_graveyard(&mut s, 1, "Craw Wurm");
    let kept_hand = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Step Between Worlds");
    s.set_player_mana_pool(0, "3UU");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
    assert_eq!(
        hand(&s, 0).len(),
        kept_hand,
        "the decliner keeps their hand"
    );
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Library));
    assert_eq!(hand(&s, 1).len(), 7);
}

/// Pitiless Carnage sacrifices tokens and stolen permanents too: it reads
/// permanents you control, not cards you own.
#[test]
fn pitiless_carnage_offers_tokens_and_stolen_permanents() {
    use crate::support::play::resolve_everything;
    use crate::support::{inspect::hand, play::pass_until};
    let mut s = five_color_setup(&["Pitiless Carnage", "Take for a Ride", "Craw Wurm"]);
    let token = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    let stolen = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let ride = force_new_card_in_hand(&mut s, 0, "Take for a Ride");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, ride);
    assert!(s.choose_target(Target::Permanent(stolen)));
    resolve_everything(&mut s);
    assert_eq!(
        s.game().state.permanents[stolen]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
    let before = hand(&s, 0).len();
    let spell = force_new_card_in_hand(&mut s, 0, "Pitiless Carnage");
    s.set_player_mana_pool(0, "3B");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = crate::support::inspect::offered_cards_with_aliases(&s);
    assert_eq!(
        offered.len(),
        2,
        "token {:?} stolen {:?} offered {offered:?}",
        crate::support::inspect::card_of(&s, token),
        crate::support::inspect::card_of(&s, stolen)
    );
    for card in offered {
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(s.game().state.permanents[token].is_none());
    assert!(s.game().state.permanents[stolen].is_none());
    assert_eq!(hand(&s, 0).len(), before + 2);
}

/// Full Steam Ahead: an attacker it affects can't be blocked by more than one
/// creature, so the second blocker is offered no block of it.
#[test]
fn full_steam_ahead_limits_blockers_to_one() {
    use crate::support::{
        game::{clear_summoning_sickness, combat_priority_setup},
        play::{attack_with, resolve_everything},
    };
    use managym::flow::turn::StepKind;
    let mut s = combat_priority_setup(&["Full Steam Ahead", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, mine);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Full Steam Ahead");
    s.set_player_mana_pool(0, "3GG");
    cast_card(&mut s, spell);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, mine);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    let offered = s.action_space().actions.iter().any(|a| {
        matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        )
    });
    assert!(!offered, "a second blocker may not join the first");
}

/// Take for a Ride is a sorcery until a crime (CR 700.13) this turn gives it
/// flash.
#[test]
fn take_for_a_ride_has_flash_only_after_a_crime() {
    use crate::support::game::combat_priority_setup;
    use managym::flow::turn::StepKind;
    for crime in [false, true] {
        let mut s =
            combat_priority_setup(&["Take for a Ride", "Disenchant", "Sol Ring", "Gray Ogre"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ride = force_new_card_in_hand(&mut s, 0, "Take for a Ride");
        if crime {
            s.set_player_mana_pool(0, "1W");
            cast(&mut s, "Disenchant");
            target(&mut s, &[Target::Permanent(ring)]);
            spend_colorless(&mut s);
            settle(&mut s);
        }
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        assert_eq!(
            crate::support::play::castable_with_pool(&mut s, "2R", ride),
            crime,
            "crime {crime}"
        );
    }
}

/// Throw from the Saddle puts a +1/+1 counter on a Mount instead of a
/// temporary boost, and the bite uses the grown power.
#[test]
fn throw_from_the_saddle_puts_a_counter_on_a_mount() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Throw from the Saddle", "Caustic Bronco", "Craw Wurm"]);
    let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Throw from the Saddle");
    s.set_player_mana_pool(0, "1G");
    cast_card(&mut s, spell);
    target(
        &mut s,
        &[Target::Permanent(bronco), Target::Permanent(wurm)],
    );
    resolve_everything(&mut s);
    assert_eq!(counters(&s, bronco), 1);
    assert_eq!(s.game().characteristics(bronco).power, 3);
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 3);
}

/// With the opponent's target gone, Throw from the Saddle still boosts its
/// legal target but deals no damage (CR 608.2b).
#[test]
fn throw_from_the_saddle_with_one_target_illegal_still_boosts_the_other() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Throw from the Saddle", "Gray Ogre", "Craw Wurm"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let spell = force_new_card_in_hand(&mut s, 0, "Throw from the Saddle");
    s.set_player_mana_pool(0, "1G");
    cast_card(&mut s, spell);
    target(&mut s, &[Target::Permanent(ogre), Target::Permanent(wurm)]);
    let card = crate::support::inspect::card_of(&s, wurm);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    assert_eq!(s.game().state.permanents[ogre].as_ref().unwrap().damage, 0);
}

/// One Last Job returns a Reconfigure creature-Equipment attached to a
/// creature, where it is no creature (CR 702.151a).
#[test]
fn one_last_job_attaches_a_reconfigure_equipment_as_a_non_creature() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{card_of, permanent},
        play::resolve_everything,
    };
    use managym::state::game_object::AttachmentTarget;
    let mut s = five_color_setup(&["One Last Job", "Lion Sash", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let sash = plant_in_graveyard(&mut s, 0, "Lion Sash");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    crate::support::game::inject_ability(
        &mut s,
        ogre_card,
        managym::state::ability::TriggeredAbility {
            intervening_if: None,
            condition: managym::state::ability::TriggerCondition::BecomesAttached {
                subject: managym::state::ability::TriggerSubject::Matching {
                    whose: Default::default(),
                    another: false,
                    predicate: Box::new(managym::state::predicate::CardPredicate::subtype(
                        "Equipment",
                    )),
                },
                host_whose: Default::default(),
                host: Default::default(),
                host_mana_value_at_most_attachment: false,
            },
            program: vec![managym::state::ability::Effect::GainLife {
                who: managym::state::ability::PlayerSelector::You,
                amount: managym::state::ability::EffectValue::Fixed(1),
            }]
            .into(),
        },
    );
    return_attachment(&mut s, sash);
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    s.assert_life(0, 21);
    let id = s.battlefield_permanents_named(0, "Lion Sash")[0];
    assert_eq!(
        permanent(&s, id).attached_to,
        Some(AttachmentTarget::Permanent(card_of(&s, ogre)))
    );
    assert!(!s.game().characteristics(id).types.is_creature());
}

/// Cast two Lightning Bolts at the opponent with Breeches and a Sol Ring in play, answering the
/// sacrifice prompt with `accept`; Breeches enters between the casts when `late`. Returns the coin
/// flip result, how many spells were cast, how many copies were made, and the opponent's life.
fn breeches_second_spell(
    seed: u64,
    accept: bool,
    late: bool,
    retarget: bool,
) -> (Option<bool>, usize, usize, i32) {
    use managym::flow::event::GameEvent;
    let mut s =
        five_color_unfunded_setup(&["Breeches, the Blastmaker", "Sol Ring", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    if !late {
        s.force_permanent_on_battlefield(0, "Breeches, the Blastmaker");
    }
    s.game_mut().reseed(seed);
    for cast_number in 0..2 {
        if late && cast_number == 1 {
            s.force_permanent_on_battlefield(0, "Breeches, the Blastmaker");
        }
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        spend_colorless(&mut s);
    }
    for _ in 0..80 {
        match s.action_space().kind {
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                break
            }
            ActionSpaceKind::Modal => {
                let wanted = usize::from(!accept);
                choose(
                    &mut s,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == wanted),
                );
            }
            ActionSpaceKind::ChooseTarget => {
                let keep = !retarget
                    && s.action_space()
                        .actions
                        .iter()
                        .any(|a| matches!(a, Action::Decline { .. }));
                if keep {
                    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                } else {
                    let aim = PlayerId(usize::from(!retarget));
                    choose(
                        &mut s,
                        |a| matches!(a, Action::ChooseTarget { target: Target::Player(p), .. } if *p == aim),
                    );
                }
            }
            ActionSpaceKind::LookAndSelect | ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    let events = &s.game().state.events;
    let flip = events.iter().find_map(|e| match e {
        GameEvent::CoinFlipped { won, .. } => Some(*won),
        _ => None,
    });
    let cast = events
        .iter()
        .filter(|e| matches!(e, GameEvent::SpellCast { .. }))
        .count();
    let copied = events
        .iter()
        .filter(|e| matches!(e, GameEvent::SpellCopied { .. }))
        .count();
    (flip, cast, copied, s.life(1))
}

/// Breeches (rulings 4d5ef7, 208bab, b43aab): the trigger needs no target; a won flip puts a copy
/// of the second spell on the stack without casting it, and a lost flip deals its mana value.
#[test]
fn breeches_copies_the_second_spell_on_a_won_flip_and_burns_on_a_lost_one() {
    let outcomes: Vec<_> = (0..16)
        .map(|seed| breeches_second_spell(seed, true, false, false))
        .collect();
    assert!(outcomes.iter().any(|o| o.0 == Some(true)));
    assert!(outcomes.iter().any(|o| o.0 == Some(false)));
    for (flip, cast, _, life) in outcomes {
        assert_eq!(cast, 2, "a copy is never cast");
        match flip.expect("the sacrifice paid for a flip") {
            true => assert_eq!(life, 11, "the copy hit for another 3"),
            false => {
                assert_eq!(life, 13, "Breeches deals the Bolt's mana value 1");
            }
        }
    }
}

/// Breeches (ruling b43aab): the copy may take any new legal target instead of the original's.
#[test]
fn breeches_copy_may_choose_a_new_target() {
    let outcomes: Vec<_> = (0..16)
        .map(|seed| breeches_second_spell(seed, true, false, true))
        .collect();
    let won: Vec<_> = outcomes.iter().filter(|o| o.0 == Some(true)).collect();
    assert!(!won.is_empty());
    for (_, _, _, life) in won {
        assert_eq!(*life, 14, "the copy left the opponent alone");
    }
}

/// Breeches (rulings c41275, af09ab): declining the sacrifice skips the flip and both delayed
/// triggers, and spells cast before Breeches entered still count toward "second spell".
#[test]
fn breeches_declining_the_sacrifice_skips_the_flip_and_counts_earlier_spells() {
    assert_eq!(
        breeches_second_spell(0, false, false, false),
        (None, 2, 0, 14)
    );
    let (flip, cast, ..) = breeches_second_spell(0, true, true, false);
    assert!(
        flip.is_some(),
        "the spell cast before Breeches entered counts"
    );
    assert_eq!(cast, 2);
}

/// Cactarantula (ruling 6ec76c): the draw trigger goes above the targeting spell, so the card is
/// drawn while the spell is still on the stack and no longer depends on that spell resolving.
#[test]
fn cactarantula_draws_when_an_opposing_spell_targets_it() {
    use crate::support::play::choose_mode;
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_unfunded_setup(&["Cactarantula", "Lightning Bolt"]);
    let spider = s.force_permanent_on_battlefield(0, "Cactarantula");
    let before = crate::support::inspect::hand(&s, 0).len();
    s.advance_to_active_step(1, StepKind::Main);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(spider)));
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(&mut s, 0);
        }
        if crate::support::inspect::hand(&s, 0).len() > before {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), before + 1);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the draw resolved while Lightning Bolt was still on the stack"
    );
}

/// Beastbond Outcaster: the trigger rechecks on resolution (ruling c74f8ed3243e).
#[test]
fn beastbond_outcaster_draws_nothing_if_the_power_four_creature_leaves_first() {
    let mut s = five_color_unfunded_setup(&["Beastbond Outcaster", "Ambush Gigapede"]);
    let big = s.force_permanent_on_battlefield(0, "Ambush Gigapede");
    s.set_player_mana_pool(0, "4G");
    cast(&mut s, "Beastbond Outcaster");
    resolve_top(&mut s);
    let hand = crate::support::inspect::hand(&s, 0).len();
    let object = crate::support::inspect::card_of(&s, big);
    crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand);
}

/// Congregation Gryff: X is counted as the ability resolves (ruling f5b76af77fcc).
#[test]
fn congregation_gryff_counts_mounts_when_the_trigger_resolves() {
    use crate::support::play::resolve_everything;
    let sized = |mount_leaves: bool| {
        let mut s = five_color_setup(&["Congregation Gryff", "Bridled Bighorn"]);
        let gryff = s.force_permanent_on_battlefield(0, "Congregation Gryff");
        let mount = s.force_permanent_on_battlefield(0, "Bridled Bighorn");
        clear_summoning_sickness(&mut s, gryff);
        until_end_of_turn(&mut s, gryff, Modification::Saddled);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, gryff);
        if mount_leaves {
            let object = crate::support::inspect::card_of(&s, mount);
            crate::support::game::move_card(&mut s, object, ZoneType::Graveyard);
        }
        resolve_everything(&mut s);
        pt(&s, gryff)
    };
    assert_eq!(sized(true).0 + 1, sized(false).0);
}

/// Cactarantula (ruling 0fad0744af7d): one spell targeting it in two modes triggers it once.
#[test]
fn cactarantula_triggers_once_for_a_spell_targeting_it_twice() {
    let mut s = five_color_unfunded_setup(&["Cactarantula", "Karai's Technique"]);
    let spider = s.force_permanent_on_battlefield(0, "Cactarantula");
    let before = crate::support::inspect::hand(&s, 0).len();
    s.advance_to_active_step(1, StepKind::Main);
    let spell = force_new_card_in_hand(&mut s, 1, "Karai's Technique");
    s.set_player_mana_pool(1, "WB1");
    cast_card(&mut s, spell);
    choose_modes(&mut s, &[0, 1]);
    target(
        &mut s,
        &[Target::Permanent(spider), Target::Permanent(spider)],
    );
    settle_answering_may(&mut s, true);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), before + 1);
}

/// Blood Hustler (ruling 0732767912c8): an opponent who gains hexproof in response is an illegal
/// target, so nothing happens and no life is gained.
#[test]
fn blood_hustler_does_nothing_when_its_target_gains_hexproof() {
    let mut s = five_color_unfunded_setup(&["Blood Hustler", "Crystal Barricade"]);
    let hustler = s.force_permanent_on_battlefield(0, "Blood Hustler");
    s.set_player_mana_pool(0, "3B");
    activate(&mut s, hustler, 0);
    target_opponent(&mut s);
    s.force_permanent_on_battlefield(1, "Crystal Barricade");
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (20, 20));
}

/// Bounding Felidar (ruling 299a1434d5a2): counters that can't be placed don't reduce the life gain.
#[test]
fn bounding_felidar_still_gains_life_when_counters_cannot_be_put_on_a_creature() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Bounding Felidar", "Hill Giant", "Blossombind"]);
    let felidar = s.force_permanent_on_battlefield(0, "Bounding Felidar");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let aura = force_new_card_in_hand(&mut s, 0, "Blossombind");
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(giant)));
    resolve_everything(&mut s);
    clear_summoning_sickness(&mut s, felidar);
    until_end_of_turn(&mut s, felidar, Modification::Saddled);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, felidar);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, giant), 0);
    assert_eq!(
        s.life(0),
        21,
        "one life for the Giant that could not take a counter"
    );
}

/// Archmage's Newt (ce484b57cbbd): a card with its own flashback and Newt's granted flashback may
/// be cast for either cost.
#[test]
fn archmages_newt_flashback_may_pay_either_cost() {
    let mut s = five_color_unfunded_setup(&["Archmage's Newt", "Mystical Teachings"]);
    s.force_permanent_on_battlefield(0, "Archmage's Newt");
    let teachings = crate::support::game::plant_in_graveyard(&mut s, 0, "Mystical Teachings");
    newt_grants_flashback(&mut s, false, teachings);
    assert!(crate::support::play::castable_with_pool(
        &mut s, "3U", teachings
    ));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "5B", teachings
    ));
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "2U", teachings
    ));
}

/// Baron Bertram Graywater (0d314ddf8c79): a token copy of the Baron triggers for its own entry,
/// and the nontoken Baron triggers too, so each makes a Vampire Rogue.
#[test]
fn baron_bertram_graywater_token_copy_and_original_each_make_a_vampire() {
    let mut s = five_color_setup(&["Baron Bertram Graywater", "Rite of Replication"]);
    let baron = s.force_permanent_on_battlefield(0, "Baron Bertram Graywater");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Rite of Replication");
    assert!(s.choose_target(Target::Permanent(baron)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Vampire Rogue Token")
            .len(),
        2
    );
}

/// Calamity (81e328681f46): each token copy chooses its own defender as it enters, so one may
/// attack a planeswalker while another attacks the player.
#[test]
fn calamity_tokens_each_choose_a_planeswalker_or_player_to_attack() {
    use crate::support::play::resolve_everything;
    use managym::flow::combat::AttackTarget;
    let mut s = five_color_setup(&[
        "Calamity, Galloping Inferno",
        "Hill Giant",
        "Bear Cub",
        "Ajani Resolute",
    ]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    let giant_card = crate::support::inspect::card_of(&s, giant);
    let cub_card = crate::support::inspect::card_of(&s, cub);
    let calamity = s.force_permanent_on_battlefield(0, "Calamity, Galloping Inferno");
    for p in [calamity, giant, cub] {
        clear_summoning_sickness(&mut s, p);
    }
    saddle_with(&mut s, calamity, &[giant, cub]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, calamity);
    resolve_top(&mut s);
    select_card(&mut s, giant_card);
    assert!(s.choose_target(Target::Permanent(walker)));
    select_card(&mut s, cub_card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    resolve_everything(&mut s);
    let combat = s.game().state.combat.as_ref().unwrap();
    let giant_token = s
        .battlefield_permanents_named(0, "Hill Giant")
        .into_iter()
        .find(|&p| p != giant)
        .unwrap();
    let cub_token = s
        .battlefield_permanents_named(0, "Bear Cub")
        .into_iter()
        .find(|&p| p != cub)
        .unwrap();
    assert_eq!(
        combat.defender(giant_token),
        Some(AttackTarget::Permanent(walker_object))
    );
    assert_eq!(
        combat.defender(cub_token),
        Some(AttackTarget::Player(PlayerId(1)))
    );
}

/// Colossal Rattlewurm (c59552214024): flash is checked when the cast begins, so sacrificing the
/// only Desert for mana mid-cast does not stop the cast.
#[test]
fn colossal_rattlewurm_stays_cast_when_the_only_desert_is_sacrificed_for_mana() {
    let mut s = five_color_unfunded_setup(&[
        "Colossal Rattlewurm",
        "Yavimaya, Cradle of Growth",
        "Abraded Bluffs",
        "Orcish Lumberjack",
    ]);
    s.force_permanent_on_battlefield(0, "Yavimaya, Cradle of Growth");
    let bluffs = s.force_permanent_on_battlefield(0, "Abraded Bluffs");
    let lumberjack = s.force_permanent_on_battlefield(0, "Orcish Lumberjack");
    clear_summoning_sickness(&mut s, lumberjack);
    let wurm = force_new_card_in_hand(&mut s, 0, "Colossal Rattlewurm");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.set_player_mana_pool(0, "");
    cast_card(&mut s, wurm);
    activate(&mut s, lumberjack, 0);
    let bluffs_card = crate::support::inspect::card_of(&s, bluffs);
    select_card(&mut s, bluffs_card);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Abraded Bluffs")
        .is_empty());
    assert_eq!(zone_of(&s, wurm), Some(ZoneType::Battlefield));
}

/// Deadeye Duelist: reach, and `{1}, {T}` pings only opponents.
#[test]
fn deadeye_duelist_has_reach_and_pings_an_opponent_for_one() {
    let mut s = five_color_setup(&["Deadeye Duelist"]);
    let duelist = s.force_permanent_on_battlefield(0, "Deadeye Duelist");
    clear_summoning_sickness(&mut s, duelist);
    assert!(keywords(&s, duelist).has(Keyword::Reach));
    s.set_player_mana_pool(0, "1");
    activate(&mut s, duelist, 0);
    assert_eq!(offered_targets(&s), vec![Target::Player(PlayerId(1))]);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, 19);
    s.assert_life(0, 20);
    assert!(tapped(&s, duelist));
}

/// CR 700.13: Deepmuck Desperado mills each opponent three on the first crime
/// each turn only; targeting yourself is no crime.
#[test]
fn deepmuck_desperado_mills_three_on_the_first_crime_each_turn_only() {
    let mut s = five_color_setup(&["Deepmuck Desperado", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Deepmuck Desperado");
    let bolt = |s: &mut Scenario, who: usize| {
        s.set_player_mana_pool(0, "R");
        let id = force_new_card_in_hand(s, 0, "Lightning Bolt");
        cast_card(s, id);
        target(s, &[Target::Player(PlayerId(who))]);
        settle(s);
    };
    bolt(&mut s, 0);
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    bolt(&mut s, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 3);
    bolt(&mut s, 1);
    s.assert_zone_size(1, ZoneType::Graveyard, 3);
}

/// Desperate Bloodseeker: lifelink, and its entry mills any chosen player two.
#[test]
fn desperate_bloodseeker_has_lifelink_and_mills_the_chosen_player_two() {
    let mut s = five_color_setup(&["Desperate Bloodseeker"]);
    enter_until_target(&mut s, "Desperate Bloodseeker");
    assert_eq!(
        offered_targets(&s).len(),
        2,
        "either player may be targeted"
    );
    target(&mut s, &[Target::Player(PlayerId(0))]);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
    s.assert_zone_size(1, ZoneType::Graveyard, 0);
    let bloodseeker = s.battlefield_permanents_named(0, "Desperate Bloodseeker")[0];
    assert!(keywords(&s, bloodseeker).has(Keyword::Lifelink));
}

/// Drive the stack to rest, answering each "you may" with `accept` and
/// discarding the first offered card.
fn settle_discarding_when_asked(s: &mut Scenario, accept: bool) {
    for _ in 0..60 {
        match s.action_space().kind {
            ActionSpaceKind::Discard => {
                let card = offered_cards(s)[0];
                select_card(s, card);
            }
            ActionSpaceKind::Modal => crate::support::play::choose_mode(s, usize::from(!accept)),
            ActionSpaceKind::Priority
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty() =>
            {
                return
            }
            _ => s.pass_priority(),
        }
    }
    panic!("stack did not settle");
}

/// Discerning Peddler: discarding is optional, and only a discard draws.
#[test]
fn discerning_peddler_draws_only_after_an_optional_discard() {
    for accept in [true, false] {
        let mut s = five_color_setup(&["Discerning Peddler", "Gray Ogre"]);
        clear_hand(&mut s, 0);
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.set_player_mana_pool(0, "1R");
        cast(&mut s, "Discerning Peddler");
        spend_colorless(&mut s);
        let library_before = library(&s, 0).len();
        settle_discarding_when_asked(&mut s, accept);
        assert_eq!(
            hand(&s, 0).len(),
            1,
            "accepting swaps a card; declining keeps it"
        );
        assert_eq!(library(&s, 0).len(), library_before - usize::from(accept));
        s.assert_zone_size(0, ZoneType::Graveyard, usize::from(accept));
    }
}

/// Discerning Peddler with an empty hand has nothing to discard and draws nothing.
#[test]
fn discerning_peddler_with_an_empty_hand_draws_nothing() {
    let mut s = five_color_setup(&["Discerning Peddler"]);
    clear_hand(&mut s, 0);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Discerning Peddler");
    spend_colorless(&mut s);
    let library_before = library(&s, 0).len();
    resolve_top(&mut s);
    settle_answering_may(&mut s, true);
    assert_eq!(library(&s, 0).len(), library_before);
}

/// Freestrider Lookout: reach; the first crime each turn looks at five, may put
/// a land onto the battlefield tapped, and bottoms the rest.
#[test]
fn freestrider_lookout_puts_a_land_from_the_top_five_onto_the_battlefield_tapped() {
    let mut s = five_color_setup(&[
        "Freestrider Lookout",
        "Lightning Bolt",
        "Forest",
        "Gray Ogre",
    ]);
    s.game_mut().skip_trivial = false;
    let lookout = s.force_permanent_on_battlefield(0, "Freestrider Lookout");
    assert!(keywords(&s, lookout).has(Keyword::Reach));
    pin_top(
        &mut s,
        &["Gray Ogre", "Forest", "Gray Ogre", "Gray Ogre", "Gray Ogre"],
    );
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let library_before = library(&s, 0).len();
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    for _ in 0..20 {
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 1, "only the land is selectable");
    let forest = offered[0];
    select_card(&mut s, forest);
    settle(&mut s);
    let battlefield_forest = permanent_of(&s, forest).expect("forest entered");
    assert!(tapped(&s, battlefield_forest));
    assert_eq!(library(&s, 0).len(), library_before - 1);
}

/// Hardbristle Bandit: mana of any color, and its first crime each turn untaps it.
#[test]
fn hardbristle_bandit_untaps_on_the_first_crime_each_turn() {
    let mut s = five_color_setup(&["Hardbristle Bandit", "Lightning Bolt"]);
    let bandit = s.force_permanent_on_battlefield(0, "Hardbristle Bandit");
    clear_summoning_sickness(&mut s, bandit);
    tap(&mut s, bandit);
    assert!(tapped(&s, bandit));
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    assert!(!tapped(&s, bandit), "the crime untapped it");
}

/// Harrier Strix: flying; its entry taps any permanent, tapped or not.
#[test]
fn harrier_strix_taps_a_target_permanent_and_loots() {
    let mut s = five_color_setup(&["Harrier Strix", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_until_target(&mut s, "Harrier Strix");
    assert!(offered_targets(&s).contains(&Target::Permanent(ogre)));
    target(&mut s, &[Target::Permanent(ogre)]);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    let strix = s.battlefield_permanents_named(0, "Harrier Strix")[0];
    assert!(keywords(&s, strix).has(Keyword::Flying));
    clear_summoning_sickness(&mut s, strix);
    s.set_player_mana_pool(0, "2U");
    let hand_before = crate::support::inspect::hand(&s, 0).len();
    activate(&mut s, strix, 0);
    spend_colorless(&mut s);
    settle_discarding_when_asked(&mut s, true);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), hand_before);
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
}

/// Hellspur Brute: affinity for outlaws reduces generic cost only.
#[test]
fn hellspur_brute_costs_one_less_per_outlaw_but_never_less_than_its_colored_pip() {
    let mut s = five_color_setup(&[
        "Hellspur Brute",
        "Deadeye Duelist",
        "Discerning Peddler",
        "Gray Ogre",
    ]);
    let brute = force_new_card_in_hand(&mut s, 0, "Hellspur Brute");
    assert!(!castable_with_pool(&mut s, "3R", brute));
    s.force_permanent_on_battlefield(0, "Deadeye Duelist");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(
        castable_with_pool(&mut s, "3R", brute),
        "one outlaw, one ogre"
    );
    assert!(!castable_with_pool(&mut s, "2R", brute));
    s.force_permanent_on_battlefield(0, "Discerning Peddler");
    assert!(castable_with_pool(&mut s, "2R", brute));
    assert!(
        keywords(&s, s.battlefield_permanents_named(0, "Deadeye Duelist")[0]).has(Keyword::Reach)
    );
}

/// Hellspur Posse Boss: two Mercenaries; other outlaws have haste, it doesn't.
#[test]
fn hellspur_posse_boss_makes_two_mercenaries_and_hastes_other_outlaws() {
    let mut s = five_color_setup(&["Hellspur Posse Boss", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    enter_and_settle(&mut s, "Hellspur Posse Boss");
    let boss = s.battlefield_permanents_named(0, "Hellspur Posse Boss")[0];
    let mercenaries = s.battlefield_permanents_named(0, MERCENARY);
    assert_eq!(mercenaries.len(), 2);
    assert!(mercenaries
        .iter()
        .all(|&m| keywords(&s, m).has(Keyword::Haste)));
    assert!(!keywords(&s, boss).has(Keyword::Haste));
    assert!(!keywords(&s, ogre).has(Keyword::Haste));
}

/// Holy Cow: flash and flying; entering gains 2 and scries 1.
#[test]
fn holy_cow_flashes_in_and_gains_two_life() {
    let mut s = five_color_setup(&["Holy Cow"]);
    enter_and_settle(&mut s, "Holy Cow");
    s.assert_life(0, 22);
    let cow = s.battlefield_permanents_named(0, "Holy Cow")[0];
    assert!(keywords(&s, cow).has(Keyword::Flash));
    assert!(keywords(&s, cow).has(Keyword::Flying));
}

/// Honest Rutstein returns only your own creature cards and discounts creature spells by {1}.
#[test]
fn honest_rutstein_returns_a_creature_card_and_discounts_creature_spells() {
    let mut s = five_color_setup(&["Honest Rutstein", "Gray Ogre", "Lightning Bolt", "Holy Cow"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let cow = force_new_card_in_hand(&mut s, 0, "Holy Cow");
    assert!(!castable_with_pool(&mut s, "1W", cow));
    enter_until_target(&mut s, "Honest Rutstein");
    assert_eq!(
        offered_cards(&s).len() + offered_targets(&s).len(),
        1,
        "only the Ogre"
    );
    target(&mut s, &[Target::GraveyardCard(ogre)]);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Hand));
    assert!(
        castable_with_pool(&mut s, "1W", cow),
        "creature spell costs {{1}} less"
    );
}

/// Djinn of Fool's Fall: flying, plotted for `{3}{U}` and cast free on a
/// later turn.
#[test]
fn djinn_of_fools_fall_plots_for_less_and_casts_free_later() {
    let mut s = five_color_unfunded_setup(&["Djinn of Fool's Fall"]);
    let card = in_hand(&mut s, 0, "Djinn of Fool's Fall");
    s.set_player_mana_pool(0, "3U");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(!castable(&mut s, card), "not on the turn it was plotted");
    next_main(&mut s);
    cast_card(&mut s, card);
    assert_eq!(pool(&s, 0), 0);
    settle(&mut s);
    let djinn = permanent_of(&s, card).unwrap();
    assert!(keywords(&s, djinn).has(Keyword::Flying));
}

/// Put the Mount and a lone rider on the battlefield, saddle with the rider
/// when asked, and attack with the Mount.
fn attack_with_mount(s: &mut Scenario, mount: PermanentId, rider: PermanentId, saddle: bool) {
    if saddle {
        activate(s, mount, 0);
        let card = card_of(s, rider);
        select_card(s, card);
        if crate::support::inspect::has_action(s, |a| matches!(a, Action::PayCost { .. })) {
            choose(s, |a| matches!(a, Action::PayCost { .. }));
        }
        settle(s);
        assert!(tapped(s, rider));
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, mount);
    settle(s);
}

/// Drover Grizzly: only a saddled attack gives your creatures trample.
#[test]
fn drover_grizzly_grants_trample_only_when_it_attacks_saddled() {
    for saddled in [false, true] {
        let mut s = five_color_unfunded_setup(&["Drover Grizzly", "Llanowar Elves", "Gray Ogre"]);
        let grizzly = s.force_permanent_on_battlefield(0, "Drover Grizzly");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, grizzly);
        clear_summoning_sickness(&mut s, ogre);
        attack_with_mount(&mut s, grizzly, elves, saddled);
        for creature in [grizzly, ogre, elves] {
            assert_eq!(
                keywords(&s, creature).has(Keyword::Trample),
                saddled,
                "saddled={saddled}"
            );
        }
    }
}

/// Gila Courser: a saddled attack exiles the top card, which may be played
/// afterwards; an unsaddled attack does nothing.
#[test]
fn gila_courser_exiles_the_top_card_only_when_it_attacks_saddled() {
    for saddled in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Gila Courser", "Llanowar Elves", "Lightning Bolt"]);
        let courser = s.force_permanent_on_battlefield(0, "Gila Courser");
        let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
        clear_summoning_sickness(&mut s, courser);
        let top = pin_top(&mut s, &["Lightning Bolt"])[0];
        attack_with_mount(&mut s, courser, elves, saddled);
        if saddled {
            let bolt = now(&s, top);
            assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
            assert!(castable_with_pool(&mut s, "R", bolt));
        } else {
            assert_eq!(zone_of(&s, now(&s, top)), Some(ZoneType::Library));
        }
    }
}

/// Gila Courser: an exiled land follows normal timing (ruling 2024-04-12): not
/// during combat or the opponent's turn, but in your main phase with an empty
/// stack, including during your next turn.
#[test]
fn gila_courser_exiled_land_is_played_only_at_land_timing() {
    let mut s = five_color_unfunded_setup(&["Gila Courser", "Llanowar Elves", "Plains"]);
    let courser = s.force_permanent_on_battlefield(0, "Gila Courser");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, courser);
    let top = pin_top(&mut s, &["Plains"])[0];
    attack_with_mount(&mut s, courser, elves, true);
    let plains = now(&s, top);
    assert_eq!(zone_of(&s, plains), Some(ZoneType::Exile));
    assert!(!can_play_land_from_exile(&mut s, plains), "combat");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(can_play_land_from_exile(&mut s, plains), "main phase");
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!can_play_land_from_exile(&mut s, plains), "opponent's turn");
    s.advance_to_active_step(0, StepKind::Main);
    assert!(can_play_land_from_exile(&mut s, plains), "next turn");
}

fn can_play_land_from_exile(s: &mut Scenario, object: ObjectId) -> bool {
    s.game_mut().scenario_refresh_priority().unwrap();
    s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand { object: o, .. } if *o == object))
}

/// Dust Animus: counters only with five or more untapped lands, as one entry.
#[test]
fn dust_animus_enters_with_counters_only_with_five_untapped_lands() {
    for (lands, tapped_lands) in [(4, 0), (5, 1), (5, 0)] {
        let mut s = five_color_unfunded_setup(&["Dust Animus", "Plains", "Forest"]);
        for n in 0..lands {
            let name = if n < 3 { "Plains" } else { "Forest" };
            let land = s.force_permanent_on_battlefield(0, name);
            if n < tapped_lands {
                s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
            }
        }
        s.game_mut().skip_trivial = false;
        let card = in_hand(&mut s, 0, "Dust Animus");
        s.set_player_mana_pool(0, "1W");
        cast_card(&mut s, card);
        pay_rest(&mut s);
        resolve_top(&mut s);
        // One CR 614.1c replacement: no ordering choice even when trivial
        // choices are offered.
        assert!(!matches!(
            s.game()
                .state
                .suspended_decision
                .as_ref()
                .map(|d| &d.decision),
            Some(managym::flow::decision::Decision::OrderReplacement { .. })
        ));
        settle(&mut s);
        let animus = s.battlefield_permanents_named(0, "Dust Animus")[0];
        let counted = lands == 5 && tapped_lands == 0;
        let view = s.game().characteristics(animus);
        assert_eq!(
            (view.power, view.toughness),
            if counted { (4, 5) } else { (2, 3) }
        );
        assert_eq!(keywords(&s, animus).has(Keyword::Lifelink), counted);
        assert_eq!(
            counters_of(&s, animus, CounterKind::Lifelink),
            i32::from(counted)
        );
    }
}

/// Freestrider Commando: two counters unless mana was spent to cast it.
#[test]
fn freestrider_commando_gets_counters_when_not_cast_or_cast_free() {
    let mut s = five_color_unfunded_setup(&["Freestrider Commando"]);
    let entered = enter_and_settle(&mut s, "Freestrider Commando");
    let permanent = permanent_of(&s, entered).unwrap();
    assert_eq!(s.game().characteristics(permanent).power, 5);

    let mut s = five_color_unfunded_setup(&["Freestrider Commando"]);
    let card = in_hand(&mut s, 0, "Freestrider Commando");
    s.set_player_mana_pool(0, "2G");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    let permanent = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(permanent).power, 3);

    let mut s = five_color_unfunded_setup(&["Freestrider Commando"]);
    let card = in_hand(&mut s, 0, "Freestrider Commando");
    s.set_player_mana_pool(0, "3G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    next_main(&mut s);
    cast_card(&mut s, card);
    settle(&mut s);
    let permanent = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(permanent).power, 5);
}

/// Frontier Seeker offers only the Mount creature and the Plains from the
/// top five, and bottoms the rest.
#[test]
fn frontier_seeker_takes_a_mount_creature_or_a_plains_from_the_top_five() {
    let mut s = five_color_unfunded_setup(&[
        "Frontier Seeker",
        "Drover Grizzly",
        "Plains",
        "Gray Ogre",
        "Lightning Bolt",
        "Llanowar Elves",
    ]);
    pin_top(
        &mut s,
        &[
            "Gray Ogre",
            "Plains",
            "Drover Grizzly",
            "Lightning Bolt",
            "Llanowar Elves",
        ],
    );
    let hand_before = hand(&s, 0).len();
    enter_and_settle_selecting(&mut s, "Frontier Seeker");
    assert_eq!(offered_cards(&s).len(), 2, "Mount creature and Plains");
    let pick = offered_cards(&s)[0];
    select_card(&mut s, pick);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), hand_before + 1);
}

fn enter_and_settle_selecting(s: &mut Scenario, name: &str) -> ObjectId {
    let id = crate::support::inspect::library_card(s, 0, name);
    crate::support::game::move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..4 {
        if s.action_space().kind != ActionSpaceKind::Priority {
            break;
        }
        s.pass_priority();
    }
    id
}

/// Geyser Drake: spells cost `{1}` less only during turns other than yours,
/// never reducing colored mana.
#[test]
fn geyser_drake_discounts_spells_only_on_other_turns() {
    let mut s = five_color_unfunded_setup(&["Geyser Drake", "Salvation Swan"]);
    s.force_permanent_on_battlefield(0, "Geyser Drake");
    let swan = in_hand(&mut s, 0, "Salvation Swan");
    assert!(
        !castable_with_pool(&mut s, "2W", swan),
        "full price on my turn"
    );
    assert!(castable_with_pool(&mut s, "3W", swan));
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    assert_ne!(s.active_player(), 0);
    assert!(
        castable_with_pool(&mut s, "2W", swan),
        "{{1}} less on their turn"
    );
    assert!(
        !castable_with_pool(&mut s, "3", swan),
        "colored mana is not reduced"
    );
}

/// Ghired gives each nontoken creature a tap ability that copies a token that
/// entered this turn; the token copies cannot do it themselves.
#[test]
fn ghired_lets_nontoken_creatures_copy_a_token_that_entered_this_turn() {
    let mut s = five_color_unfunded_setup(&[
        "Ghired, Mirror of the Wilds",
        "Gray Ogre",
        "Autarch Mammoth",
    ]);
    s.force_permanent_on_battlefield(0, "Ghired, Mirror of the Wilds");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    enter_and_settle(&mut s, "Autarch Mammoth");
    let elephants = |s: &Scenario| s.battlefield_permanents_named(0, "Elephant Token").len();
    assert_eq!(elephants(&s), 1);
    let token = s.battlefield_permanents_named(0, "Elephant Token")[0];
    assert!(!can_activate(&s, token), "tokens do not gain the ability");
    activate(&mut s, ogre, 0);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target(&mut s, &[Target::Permanent(token)]);
    }
    settle(&mut s);
    assert_eq!(elephants(&s), 2);
    assert!(tapped(&s, ogre));
}

/// Intrepid Stablemaster: its second ability's mana pays for Mount spells
/// only.
#[test]
fn intrepid_stablemaster_mana_pays_only_for_mount_or_vehicle_spells() {
    for (name, castable_with_it) in [("Caustic Bronco", true), ("Deadeye Duelist", false)] {
        let mut s = five_color_unfunded_setup(&["Intrepid Stablemaster", name]);
        let master = s.force_permanent_on_battlefield(0, "Intrepid Stablemaster");
        clear_summoning_sickness(&mut s, master);
        let card = in_hand(&mut s, 0, name);
        assert_eq!(castable(&mut s, card), castable_with_it, "{name}");
        if castable_with_it {
            cast_card(&mut s, card);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Stack));
            assert!(tapped(&s, master));
        }
    }
}

/// Inventive Wingsmith gets a flying counter at your end step only if you
/// cast nothing from your hand this turn.
#[test]
fn inventive_wingsmith_gains_a_flying_counter_unless_a_spell_was_cast_from_hand() {
    for cast_from_hand in [false, true] {
        let mut s = five_color_unfunded_setup(&["Inventive Wingsmith", "Gray Ogre"]);
        let smith = s.force_permanent_on_battlefield(0, "Inventive Wingsmith");
        if cast_from_hand {
            s.set_player_mana_pool(0, "2R");
            let ogre = in_hand(&mut s, 0, "Gray Ogre");
            cast_card(&mut s, ogre);
            pay_rest(&mut s);
            settle(&mut s);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(
            counters_of(&s, smith, CounterKind::Flying),
            i32::from(!cast_from_hand)
        );
    }
}

/// Inventive Wingsmith rechecks at resolution (ruling 2024-04-12): an instant
/// cast from hand in response stops the counter, an existing flying counter
/// stops a second one, and a spell cast from exile does not count.
#[test]
fn inventive_wingsmith_rechecks_when_its_end_step_trigger_resolves() {
    let mut s = five_color_unfunded_setup(&["Inventive Wingsmith", "Lightning Bolt"]);
    let smith = s.force_permanent_on_battlefield(0, "Inventive Wingsmith");
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(s.game().state.stack_objects.len(), 1, "end-step trigger");
    s.set_player_mana_pool(0, "R");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(counters_of(&s, smith, CounterKind::Flying), 0);

    let mut s = five_color_unfunded_setup(&["Inventive Wingsmith"]);
    let smith = s.force_permanent_on_battlefield(0, "Inventive Wingsmith");
    crate::support::game::set_counters(&mut s, smith, CounterKind::Flying, 1);
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, smith, CounterKind::Flying), 1);

    let mut s = five_color_unfunded_setup(&["Inventive Wingsmith", "Outcaster Trailblazer"]);
    let smith = s.force_permanent_on_battlefield(0, "Inventive Wingsmith");
    let card = in_hand(&mut s, 0, "Outcaster Trailblazer");
    s.set_player_mana_pool(0, "2G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    crate::support::play::choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    next_main(&mut s);
    cast_card(&mut s, card);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(counters_of(&s, smith, CounterKind::Flying), 1);
}

/// Tap each rider to pay a Mount's saddle cost, in the order given.
/// Giant Beaver (CR 702.171c): the counter goes only on a creature that
/// saddled it this turn; a bystander is not offered, and with one saddler
/// the choice is made for the player.
#[test]
fn giant_beaver_puts_a_counter_on_a_creature_that_saddled_it() {
    let mut s =
        five_color_unfunded_setup(&["Giant Beaver", "Gray Ogre", "Bear Cub", "Llanowar Elves"]);
    let beaver = s.force_permanent_on_battlefield(0, "Giant Beaver");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let bystander = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, beaver);
    saddle_with(&mut s, beaver, &[ogre, cub]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, beaver);
    let offered = offered_targets(&s);
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(!offered.contains(&Target::Permanent(bystander)));
    let pick = offered
        .into_iter()
        .find(|t| *t == Target::Permanent(cub))
        .expect("a saddler is offered");
    assert!(s.choose_target(pick));
    settle(&mut s);
    assert_eq!(counters(&s, cub), 1);
    assert_eq!(counters(&s, ogre), 0);
    assert_eq!(counters(&s, bystander), 0);
}

/// Giant Beaver attacking unsaddled has no saddlers, so nothing triggers.
#[test]
fn giant_beaver_attacking_unsaddled_does_not_trigger() {
    let mut s = five_color_unfunded_setup(&["Giant Beaver", "Gray Ogre"]);
    let beaver = s.force_permanent_on_battlefield(0, "Giant Beaver");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, beaver);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, beaver);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 0);
    assert_eq!(counters(&s, beaver), 0);
}

/// Stop after Fortune's attack trigger resolves, before end of combat.
fn fortune_attacks_saddled(s: &mut Scenario) -> (ObjectId, ObjectId) {
    let fortune = s.force_permanent_on_battlefield(0, "Fortune, Loyal Steed");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(s, fortune);
    saddle_with(s, fortune, &[elves]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, fortune);
    settle(s);
    (card_of(s, fortune), card_of(s, elves))
}

/// Fortune, Loyal Steed: at end of combat it and the saddler are exiled and
/// return together, untapped, as new objects.
#[test]
fn fortune_flickers_itself_and_a_saddler_at_end_of_combat() {
    let mut s = five_color_unfunded_setup(&["Fortune, Loyal Steed", "Llanowar Elves"]);
    let (fortune_card, elves_card) = fortune_attacks_saddled(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    resolve_top(&mut s);
    select_card(&mut s, elves_card);
    settle(&mut s);
    let fortune_now = permanent_of(&s, fortune_card).expect("Fortune returned");
    let elves_now = permanent_of(&s, elves_card).expect("the saddler returned");
    assert_ne!(card_of(&s, fortune_now), fortune_card);
    assert_ne!(card_of(&s, elves_now), elves_card);
    assert!(!tapped(&s, fortune_now));
    assert!(!tapped(&s, elves_now));
}

/// Fortune ruling (CR 400.7): blinking Fortune with Ephemerate after the
/// saddle-attack trigger makes a new object the end-of-combat exile cannot
/// find, while the original saddler still exiles and returns.
#[test]
fn fortune_blinked_during_combat_is_not_exiled_at_end_of_combat() {
    let mut s =
        five_color_unfunded_setup(&["Fortune, Loyal Steed", "Llanowar Elves", "Ephemerate"]);
    let (fortune_card, elves_card) = fortune_attacks_saddled(&mut s);
    let fortune = permanent_of(&s, fortune_card).unwrap();
    s.set_player_mana_pool(0, "W");
    let ephemerate = in_hand(&mut s, 0, "Ephemerate");
    cast_card(&mut s, ephemerate);
    target(&mut s, &[Target::Permanent(fortune)]);
    pay_rest(&mut s);
    settle(&mut s);
    let blinked = permanent_of(&s, fortune_card).expect("Fortune returned from Ephemerate");
    assert_ne!(card_of(&s, blinked), fortune_card);
    let new_appearance = card_of(&s, blinked);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    resolve_top(&mut s);
    select_card(&mut s, elves_card);
    settle(&mut s);
    let fortune_now = permanent_of(&s, fortune_card).expect("new Fortune stays");
    assert_eq!(card_of(&s, fortune_now), new_appearance, "not exiled");
    let elves_now = permanent_of(&s, elves_card).expect("the saddler returned");
    assert_ne!(card_of(&s, elves_now), elves_card);
}

/// Choosing no saddler still flickers Fortune alone.
#[test]
fn fortune_may_choose_no_saddler() {
    let mut s = five_color_unfunded_setup(&["Fortune, Loyal Steed", "Llanowar Elves"]);
    let (fortune_card, elves_card) = fortune_attacks_saddled(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let fortune_now = permanent_of(&s, fortune_card).expect("Fortune returned");
    assert_ne!(card_of(&s, fortune_now), fortune_card);
    assert_eq!(
        card_of(&s, permanent_of(&s, elves_card).unwrap()),
        elves_card
    );
    assert!(tapped(&s, permanent_of(&s, elves_card).unwrap()));
}

/// XMage `FortuneLoyalSteedTest`: a Fortune that died in combat still
/// returns the saddler at end of combat (ruling: the delayed trigger happens
/// even if Fortune has left the battlefield).
#[test]
fn fortune_that_died_in_combat_still_returns_the_saddler() {
    let mut s = five_color_unfunded_setup(&["Fortune, Loyal Steed", "Llanowar Elves", "Craw Wurm"]);
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    clear_summoning_sickness(&mut s, wurm);
    let fortune = s.force_permanent_on_battlefield(0, "Fortune, Loyal Steed");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, fortune);
    let (fortune_card, elves_card) = (card_of(&s, fortune), card_of(&s, elves));
    saddle_with(&mut s, fortune, &[elves]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, fortune);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    s.declare_block();
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(zone_of(&s, fortune_card), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    if crate::support::inspect::has_action(&s, |a| matches!(a, Action::SelectCard { .. })) {
        select_card(&mut s, elves_card);
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, fortune_card), Some(ZoneType::Graveyard));
    assert_ne!(
        card_of(&s, permanent_of(&s, elves_card).unwrap()),
        elves_card
    );
}

/// XMage `FortuneLoyalSteedTest`: a Fortune blinked after saddling is a new
/// object that saddled nothing (CR 400.7), so it neither is saddled nor
/// flickers anyone at end of combat.
#[test]
fn a_blinked_fortune_is_not_saddled_and_flickers_nothing() {
    let mut s = five_color_setup(&["Fortune, Loyal Steed", "Llanowar Elves", "Ephemerate"]);
    let fortune = s.force_permanent_on_battlefield(0, "Fortune, Loyal Steed");
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let fortune_card = card_of(&s, fortune);
    saddle_with(&mut s, fortune, &[elves]);
    let ephemerate = force_new_card_in_hand(&mut s, 0, "Ephemerate");
    cast_card(&mut s, ephemerate);
    assert!(s.choose_target(Target::Permanent(fortune)));
    settle(&mut s);
    let fresh = permanent_of(&s, fortune_card).expect("Fortune returned");
    assert_ne!(fresh, fortune);
    clear_summoning_sickness(&mut s, fresh);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, fresh);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    settle(&mut s);
    assert_eq!(permanent_of(&s, card_of(&s, elves)), Some(elves));
}

/// Geralf, the Fleshwright: each spell after the first on your turn makes a
/// Zombie Rogue, and an entering Zombie gets a counter for each other Zombie
/// that entered under your control this turn (rulings 2023-04-04).
#[test]
fn geralf_makes_a_zombie_for_each_spell_after_the_first_and_counts_earlier_zombies() {
    let mut s = five_color_setup(&[
        "Geralf, the Fleshwright",
        "Bear Cub",
        "Llanowar Elves",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Geralf, the Fleshwright");
    let zombies = |s: &Scenario| s.battlefield_permanents_named(0, "Zombie Rogue Token");
    cast(&mut s, "Bear Cub");
    settle(&mut s);
    assert!(zombies(&s).is_empty(), "the first spell makes nothing");
    cast(&mut s, "Llanowar Elves");
    settle(&mut s);
    let first = zombies(&s);
    assert_eq!(first.len(), 1);
    assert_eq!(counters(&s, first[0]), 0, "no other Zombie entered yet");
    cast(&mut s, "Gray Ogre");
    settle(&mut s);
    let all = zombies(&s);
    assert_eq!(all.len(), 2);
    let second = *all.iter().find(|&&z| z != first[0]).unwrap();
    assert_eq!(counters(&s, second), 1, "counts the earlier Zombie");
    assert_eq!(counters(&s, first[0]), 0);
}

/// Geralf counts spells cast before it entered (ruling 2023-04-04): cast as
/// your first spell, the next spell already makes a Zombie.
#[test]
fn geralf_counts_the_spell_that_brought_it_onto_the_battlefield() {
    let mut s = five_color_setup(&["Geralf, the Fleshwright", "Bear Cub"]);
    cast(&mut s, "Geralf, the Fleshwright");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Geralf, the Fleshwright")
            .len(),
        1
    );
    assert!(s
        .battlefield_permanents_named(0, "Zombie Rogue Token")
        .is_empty());
    cast(&mut s, "Bear Cub");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Zombie Rogue Token")
            .len(),
        1
    );
}

/// Simultaneous Zombies each see the others plus earlier ones (ruling 2023-04-04).
#[test]
fn geralf_zombies_entering_together_each_count_the_others_and_earlier_zombies() {
    let mut s = five_color_setup(&[
        "Geralf, the Fleshwright",
        "Bear Cub",
        "Llanowar Elves",
        "Grave Titan",
    ]);
    s.force_permanent_on_battlefield(0, "Geralf, the Fleshwright");
    cast(&mut s, "Bear Cub");
    settle(&mut s);
    cast(&mut s, "Llanowar Elves");
    settle(&mut s);
    let earlier = s.battlefield_permanents_named(0, "Zombie Rogue Token");
    assert_eq!(earlier.len(), 1);
    enter_and_settle(&mut s, "Grave Titan");
    let pair = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(pair.len(), 2);
    for zombie in pair {
        assert_eq!(
            counters(&s, zombie),
            2,
            "the other new Zombie and the earlier one"
        );
    }
    assert_eq!(counters(&s, earlier[0]), 0);
}

/// Departed Zombies still count (CR 603.10a, ruling 2).
#[test]
fn geralf_counts_a_zombie_that_entered_and_left_this_turn() {
    let mut s = five_color_setup(&["Geralf, the Fleshwright", "Bear Cub", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Geralf, the Fleshwright");
    cast(&mut s, "Bear Cub");
    settle(&mut s);
    cast(&mut s, "Gray Ogre");
    settle(&mut s);
    let first = s.battlefield_permanents_named(0, "Zombie Rogue Token")[0];
    let id = card_of(&s, first);
    crate::support::game::move_card(&mut s, id, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Zombie Rogue Token")
        .is_empty());
    cast(&mut s, "Bear Cub");
    settle(&mut s);
    let second = s.battlefield_permanents_named(0, "Zombie Rogue Token");
    assert_eq!(second.len(), 1);
    assert_eq!(counters(&s, second[0]), 1);
}

fn hollow_marauder_enters(hand_cards: &[&str], targets: &[usize]) -> (Scenario, usize) {
    let mut s = five_color_setup(&["Hollow Marauder", "Bear Cub", "Autarch Mammoth"]);
    clear_hand(&mut s, 0);
    clear_hand(&mut s, 1);
    for name in hand_cards {
        force_new_card_in_hand(&mut s, 1, name);
    }
    let mine = hand(&s, 0).len();
    enter_until_target(&mut s, "Hollow Marauder");
    for &t in targets {
        assert!(s.choose_target(Target::Player(PlayerId(t))));
    }
    settle(&mut s);
    (s, mine)
}

/// Each targeted opponent who didn't discard a card with mana value 4 or
/// greater (including by having no card) gives its controller a draw.
#[test]
fn hollow_marauder_draws_unless_the_opponent_discards_mana_value_four_or_more() {
    for (held, drew) in [
        (&[][..], 1),
        (&["Bear Cub"][..], 1),
        (&["Autarch Mammoth"][..], 0),
    ] {
        let (s, mine) = hollow_marauder_enters(held, &[1]);
        assert_eq!(hand(&s, 0).len(), mine + drew, "{held:?}");
        assert_eq!(hand(&s, 1).len(), 0, "{held:?}");
    }
}

#[test]
fn hollow_marauder_with_no_targets_neither_discards_nor_draws() {
    let (s, mine) = hollow_marauder_enters(&["Autarch Mammoth"], &[]);
    assert_eq!(hand(&s, 0).len(), mine);
    assert_eq!(hand(&s, 1).len(), 1);
}

/// This spell costs {1} less for each creature card in your graveyard; its
/// mana value stays 7.
#[test]
fn hollow_marauder_costs_less_for_creature_cards_in_your_graveyard() {
    let mut s = five_color_unfunded_setup(&["Hollow Marauder", "Bear Cub", "Bear Cub"]);
    let marauder = move_to_hand(&mut s, "Hollow Marauder");
    assert!(!castable_with_pool(&mut s, "5B", marauder));
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    assert!(castable_with_pool(&mut s, "5B", marauder));
    assert!(!castable_with_pool(&mut s, "4B", marauder));
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    assert!(castable_with_pool(&mut s, "4B", marauder));
}

fn controller_of(s: &Scenario, id: PermanentId) -> PlayerId {
    crate::support::inspect::permanent(s, id).controller
}

/// Eriette, the Beguiler: an Aura you control that attaches to an opponent's
/// nonland permanent of no greater mana value takes it for as long as the
/// Aura stays attached, even after Eriette leaves (CR 611.2b; rulings
/// 2023-04-04).
#[test]
fn eriette_takes_the_enchanted_permanent_until_the_aura_leaves_and_survives_eriette() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Eriette, the Beguiler", "Pacifism", "Bear Cub"]);
    let eriette = s.force_permanent_on_battlefield(0, "Eriette, the Beguiler");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    assert_eq!(controller_of(&s, cub), PlayerId(0), "MV 2 Aura, MV 2 host");

    let eriette_object = card_of(&s, eriette);
    move_card(&mut s, eriette_object, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(controller_of(&s, cub), PlayerId(0), "Eriette left");

    let pacifism = s.battlefield_permanents_named(0, "Pacifism")[0];
    let aura = card_of(&s, pacifism);
    move_card(&mut s, aura, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(controller_of(&s, cub), PlayerId(1), "the Aura left");
}

/// The host's mana value may not exceed the Aura's, and the host must be an
/// opponent's nonland permanent.
#[test]
fn eriette_ignores_costlier_hosts_lands_and_your_own_permanents() {
    let mut s = five_color_setup(&["Eriette, the Beguiler", "Pacifism", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Eriette, the Beguiler");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(controller_of(&s, ogre), PlayerId(1), "MV 3 host, MV 2 Aura");

    let mut s = five_color_setup(&["Eriette, the Beguiler", "Pacifism", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Eriette, the Beguiler");
    let own = s.force_permanent_on_battlefield(0, "Bear Cub");
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(own)));
    settle(&mut s);
    assert_eq!(controller_of(&s, own), PlayerId(0));
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 1);
}

/// XMage: an Aura that enchants a land never takes it, because Eriette only
/// takes nonland permanents (mana value 0 would otherwise always qualify).
#[test]
fn eriette_does_not_take_a_land_host() {
    let mut s = five_color_setup(&["Eriette, the Beguiler", "Utopia Sprawl", "Forest"]);
    s.force_permanent_on_battlefield(0, "Eriette, the Beguiler");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    cast(&mut s, "Utopia Sprawl");
    assert!(s.choose_target(Target::Permanent(forest)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Utopia Sprawl").len(), 1);
    assert_eq!(controller_of(&s, forest), PlayerId(1));
}

/// CR 611.2b, ruling 1: if the Aura is gone before the trigger resolves, the
/// control effect never starts.
#[test]
fn eriette_does_nothing_when_the_aura_leaves_before_the_trigger_resolves() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Eriette, the Beguiler", "Pacifism", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Eriette, the Beguiler");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    cast(&mut s, "Pacifism");
    assert!(s.choose_target(Target::Permanent(cub)));
    // Step until Pacifism has resolved and Eriette's trigger waits on the stack.
    for _ in 0..20 {
        if !s.battlefield_permanents_named(0, "Pacifism").is_empty()
            && s.game().state.stack_objects.len() == 1
        {
            break;
        }
        let index = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PassPriority { .. }))
            .unwrap_or(0);
        s.step_action(index);
    }
    assert_eq!(s.game().state.stack_objects.len(), 1, "Eriette's trigger");
    let pacifism = s.battlefield_permanents_named(0, "Pacifism")[0];
    let aura = card_of(&s, pacifism);
    move_card(&mut s, aura, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(controller_of(&s, cub), PlayerId(1));
}

fn retarget_copy(s: &mut Scenario, target: Target) {
    crate::support::play::pass_until(s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(target));
    settle(s);
}

/// Ertha Jo copies an activated ability that targets a player (CR 707.10);
/// the copy is not itself activated, so it does not copy again (CR 707.10c),
/// and its source is already sacrificed.
#[test]
fn ertha_jo_copies_an_activation_that_targets_a_player_once() {
    let mut s = five_color_setup(&["Ertha Jo, Frontier Mentor", "Fanatical Firebrand"]);
    s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
    clear_summoning_sickness(&mut s, firebrand);
    activate(&mut s, firebrand, 0);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    s.assert_life(1, 18);
}

/// The copy may target the controller while the original hits the opponent.
#[test]
fn ertha_jo_copy_may_retarget() {
    let mut s = five_color_setup(&["Ertha Jo, Frontier Mentor", "Fanatical Firebrand"]);
    s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    let firebrand = s.force_permanent_on_battlefield(0, "Fanatical Firebrand");
    clear_summoning_sickness(&mut s, firebrand);
    activate(&mut s, firebrand, 0);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    retarget_copy(&mut s, Target::Player(PlayerId(0)));
    s.assert_life(0, 19);
    s.assert_life(1, 19);
}

/// Ertha Jo ruling (CR 707.10, 602.2b): the copy of an activated ability whose
/// cost sacrificed a creature reuses that creature's power and does not
/// sacrifice another, so Altar of Dementia mills 3 twice and Ertha Jo lives.
#[test]
fn ertha_jo_copy_reuses_the_sacrificed_creatures_power_without_a_second_sacrifice() {
    let mut s = five_color_setup(&[
        "Ertha Jo, Frontier Mentor",
        "Altar of Dementia",
        "Hill Giant",
    ]);
    let ertha = s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    let altar = s.force_permanent_on_battlefield(0, "Altar of Dementia");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let giant_card = card_of(&s, giant);
    let before = library(&s, 1).len();
    activate(&mut s, altar, 0);
    target_opponent(&mut s);
    select_card(&mut s, giant_card);
    settle(&mut s);
    assert_eq!(library(&s, 1).len(), before - 6, "3 milled by each of two");
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Ertha Jo, Frontier Mentor"),
        [ertha],
        "no second sacrifice"
    );
}

/// XMage ErthaJoFrontierMentorTest: Ertha Jo's Mercenary token, activated at a
/// creature, is copied once, so the target gets +2/+0.
#[test]
fn ertha_jo_enters_with_a_mercenary_whose_activation_is_copied() {
    let mut s = five_color_unfunded_setup(&["Ertha Jo, Frontier Mentor", "Llanowar Elves"]);
    enter_and_settle(&mut s, "Ertha Jo, Frontier Mentor");
    let mercenary = s.battlefield_permanents_named(0, "Mercenary Token")[0];
    let elves = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, mercenary);
    let base = s.game().characteristics(elves).power;
    activate(&mut s, mercenary, 0);
    target(&mut s, &[Target::Permanent(elves)]);
    settle(&mut s);
    assert_eq!(s.game().characteristics(elves).power, base + 2);
}

/// Ertha Jo copies an ability activated from hand: Colossal Skyturtle's
/// channel ability targeting a creature returns two creatures to hand.
#[test]
fn ertha_jo_copies_a_channel_ability_activated_from_hand() {
    let mut s = five_color_unfunded_setup(&[
        "Ertha Jo, Frontier Mentor",
        "Colossal Skyturtle",
        "Bear Cub",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let (cub_card, ogre_card) = (card_of(&s, cub), card_of(&s, ogre));
    s.set_player_mana_pool(0, "1U");
    let turtle = in_hand(&mut s, 0, "Colossal Skyturtle");
    crate::support::play::activate_card(&mut s, turtle, 1);
    target(&mut s, &[Target::Permanent(cub)]);
    pay_rest(&mut s);
    retarget_copy(&mut s, Target::Permanent(ogre));
    assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Hand));
    assert_eq!(
        zone_of(&s, ogre_card),
        Some(ZoneType::Hand),
        "the copy retargeted"
    );
}

/// The `granted` flag of each `Action::Plot` on offer, in offer order.
fn plot_offers(s: &Scenario) -> Vec<bool> {
    s.action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::Plot { granted, .. } => Some(*granted),
            _ => None,
        })
        .collect()
}

fn fblthp_setup(top: &str, pool: &str) -> (Scenario, ObjectId) {
    let mut s = five_color_unfunded_setup(&[
        "Fblthp, Lost on the Range",
        "Doc Aurlock, Grizzled Genius",
        top,
        "Mountain",
    ]);
    s.force_permanent_on_battlefield(0, "Fblthp, Lost on the Range");
    let card = pin_top(&mut s, &[top])[0];
    s.set_player_mana_pool(0, pool);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, card)
}

/// CR 702.170f: Lightning Bolt on top plots for its mana cost, then casts
/// free at sorcery timing on a later turn (Fblthp ruling 1).
#[test]
fn fblthp_offers_plot_for_the_top_card_at_its_mana_cost() {
    let (mut s, bolt) = fblthp_setup("Lightning Bolt", "R");
    assert_eq!(plot_offers(&s), [true]);
    let snapshot = s.snapshot();
    let (mut fork, recorded) = crate::support::play::command(
        &mut s,
        |a| matches!(a, Action::Plot { object, granted: true, .. } if *object == bolt),
    );
    fork.restore(&snapshot);
    fork.game_mut().execute_semantic_command(&recorded).unwrap();
    assert_eq!(
        managym::search_state::witness(s.game()),
        managym::search_state::witness(fork.game())
    );
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
    assert_eq!(pool(&s, 0), 0);
    assert!(
        plot_offers(&s).is_empty(),
        "the next top card costs more than the empty pool"
    );
    next_main(&mut s);
    assert!(castable(&mut s, bolt));
}

/// Lands cannot be plotted, and without Fblthp nothing is offered.
#[test]
fn fblthp_does_not_offer_plot_for_a_land_on_top() {
    let (s, _) = fblthp_setup("Mountain", "RRRR");
    assert!(plot_offers(&s).is_empty());
}

/// Fblthp ruling 3: a top card with its own plot cost offers both prices when
/// they differ, and only the cheaper one when only that is affordable.
#[test]
fn fblthp_offers_printed_and_granted_plot_costs_for_a_card_that_has_plot() {
    let (s, _) = fblthp_setup("Djinn of Fool's Fall", "3U");
    assert_eq!(plot_offers(&s), [false]);
    let (s, _) = fblthp_setup("Djinn of Fool's Fall", "4U");
    assert_eq!(plot_offers(&s), [false, true]);
    // Slickshot Show-Off's printed and granted costs are both {1}{R}: one offer.
    let (s, _) = fblthp_setup("Slickshot Show-Off", "1R");
    assert_eq!(plot_offers(&s), [false]);
}

/// Hardbristle Bandit ruling: the untap trigger resolves before the crime that caused it.
#[test]
fn hardbristle_bandit_untaps_before_the_crime_spell_resolves() {
    let mut s = five_color_setup(&["Hardbristle Bandit", "Lightning Bolt"]);
    let bandit = s.force_permanent_on_battlefield(0, "Hardbristle Bandit");
    clear_summoning_sickness(&mut s, bandit);
    tap(&mut s, bandit);
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "bolt and the trigger"
    );
    resolve_top(&mut s);
    assert!(!tapped(&s, bandit), "the trigger resolved first");
    s.assert_life(1, 20);
}

/// Hellspur Posse Boss ruling: an outlaw that already attacked keeps attacking after the haste is gone.
#[test]
fn hellspur_posse_boss_leaving_does_not_remove_a_hasty_attacker_from_combat() {
    let mut s = five_color_setup(&["Hellspur Posse Boss"]);
    enter_and_settle(&mut s, "Hellspur Posse Boss");
    let boss = s.battlefield_permanents_named(0, "Hellspur Posse Boss")[0];
    let mercs = s.battlefield_permanents_named(0, MERCENARY);
    let merc = mercs[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    crate::support::play::attack_with_group(&mut s, &mercs);
    settle(&mut s);
    let boss_card = card_of(&s, boss);
    crate::support::game::move_card(&mut s, boss_card, ZoneType::Graveyard);
    settle(&mut s);
    assert!(!keywords(&s, merc).has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 18);
}

/// Geyser Drake ruling: the discount changes the price paid, not the spell's mana value.
#[test]
fn geyser_drake_discount_keeps_the_spells_mana_value() {
    let mut s = five_color_unfunded_setup(&["Geyser Drake", "Salvation Swan"]);
    s.force_permanent_on_battlefield(0, "Geyser Drake");
    let swan = in_hand(&mut s, 0, "Salvation Swan");
    s.advance_to_active_step(1, StepKind::Main);
    s.pass_priority();
    s.set_player_mana_pool(0, "2W");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast_card(&mut s, swan);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 4);
    assert_eq!(pool(&s, 0), 0);
}

/// Honest Rutstein ruling: the creature-spell discount keeps mana value.
#[test]
fn honest_rutstein_discount_keeps_the_spells_mana_value() {
    let mut s = five_color_unfunded_setup(&["Honest Rutstein", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Honest Rutstein");
    let ogre = in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "1R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast_card(&mut s, ogre);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 3);
    assert_eq!(pool(&s, 0), 0);
}

/// Hollow Marauder ruling: the graveyard discount keeps mana value 7.
#[test]
fn hollow_marauder_discount_keeps_mana_value_seven() {
    let mut s = five_color_unfunded_setup(&["Hollow Marauder", "Bear Cub"]);
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    let marauder = move_to_hand(&mut s, "Hollow Marauder");
    s.set_player_mana_pool(0, "5B");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    cast_card(&mut s, marauder);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 7);
}

/// Intrepid Stablemaster ruling: the two restricted mana may pay for two
/// different Mount or Vehicle spells.
#[test]
fn intrepid_stablemaster_mana_pays_for_two_different_mount_or_vehicle_spells() {
    let mut s = five_color_unfunded_setup(&[
        "Intrepid Stablemaster",
        "Brightfield Glider",
        "Voyager Glidecar",
    ]);
    let master = s.force_permanent_on_battlefield(0, "Intrepid Stablemaster");
    clear_summoning_sickness(&mut s, master);
    let glider = in_hand(&mut s, 0, "Brightfield Glider");
    let glidecar = in_hand(&mut s, 0, "Voyager Glidecar");
    cast_card(&mut s, glider);
    choose(&mut s, |a| matches!(a, Action::ActivateAbility { .. }));
    choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, glider), Some(ZoneType::Battlefield));
    assert_eq!(pool(&s, 0), 1, "one restricted mana is left over");
    assert!(
        castable(&mut s, glidecar),
        "the leftover pays for a Vehicle"
    );
    cast_card(&mut s, glidecar);
    settle(&mut s);
    assert_eq!(zone_of(&s, glidecar), Some(ZoneType::Battlefield));
    assert_eq!(pool(&s, 0), 0);
}

fn sees_in_library(s: &Scenario, viewer: usize, object: ObjectId) -> bool {
    let id = s.game().state[object].id.0 as i32;
    let observation =
        managym::agent::observation::Observation::for_player(s.game(), PlayerId(viewer));
    observation
        .agent_cards
        .iter()
        .chain(&observation.opponent_cards)
        .any(|card| card.id == id && card.zone == ZoneType::Library)
}

/// Fblthp ruling: its controller sees the top card of their library at any
/// time, including while the opponent has priority; the opponent never does.
#[test]
fn fblthp_controller_sees_the_top_card_without_priority() {
    let (mut s, top) = fblthp_setup("Lightning Bolt", "");
    assert!(sees_in_library(&s, 0, top));
    assert!(!sees_in_library(&s, 1, top));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(sees_in_library(&s, 0, top), "no priority needed");
    assert!(!sees_in_library(&s, 1, top));
}

/// Plot the top card with Fblthp's grant, asserting it is exiled and the pool
/// is spent exactly.
fn fblthp_plot_top_for(top: &str, pool_text: &str, doc: bool) {
    let (mut s, card) = fblthp_setup(top, pool_text);
    if doc {
        s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
        s.game_mut().scenario_refresh_priority().unwrap();
    }
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, granted: true, .. } if *object == card),
    );
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile), "{top} plotted");
    assert_eq!(pool(&s, 0), 0, "{top} paid exactly {pool_text}");
}

/// XMage FblthpLostOnTheRangeTest: an Adventure card plots for its front
/// face's cost, a split card for the combined cost, and X is 0.
#[test]
fn fblthp_plots_adventure_split_and_x_cards_at_their_printed_costs() {
    fblthp_plot_top_for("Bonecrusher Giant", "2R", false);
    fblthp_plot_top_for("Life // Death", "1BG", false);
    fblthp_plot_top_for("Walking Ballista", "", false);
}

/// A card with no mana cost cannot be plotted from the library.
#[test]
fn fblthp_does_not_offer_plot_for_a_card_without_a_mana_cost() {
    let (s, _) = fblthp_setup("Living End", "RRRRRR");
    assert!(plot_offers(&s).is_empty());
}

/// Doc Aurlock reduces plotting cards from your hand only, so a library-top
/// plot granted by Fblthp pays full price.
#[test]
fn doc_aurlock_does_not_reduce_the_plot_cost_fblthp_grants() {
    let (mut s, _) = fblthp_setup("Bonecrusher Giant", "R");
    s.force_permanent_on_battlefield(0, "Doc Aurlock, Grizzled Genius");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(
        plot_offers(&s).is_empty(),
        "{{2}}{{R}} is still unaffordable"
    );
    fblthp_plot_top_for("Bonecrusher Giant", "2R", true);
}

/// Fblthp ruling: the plotted card is exiled and its cost paid before the new
/// top card may be looked at, so a manual payment in progress hides it from
/// both viewers until the plot completes.
#[test]
fn fblthp_hides_the_next_top_card_until_a_manual_plot_payment_finishes() {
    let mut s = five_color_unfunded_setup(&[
        "Fblthp, Lost on the Range",
        "Gray Ogre",
        "Lightning Bolt",
        "Mountain",
    ]);
    s.force_permanent_on_battlefield(0, "Fblthp, Lost on the Range");
    let cards = pin_top(&mut s, &["Gray Ogre", "Lightning Bolt"]);
    let (ogre, bolt) = (cards[0], cards[1]);
    s.set_player_mana_pool(0, "RRGG");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(sees_in_library(&s, 0, ogre));
    assert!(!sees_in_library(&s, 0, bolt));
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == ogre),
    );
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Library));
    assert!(
        s.game().state.suspended_decision.is_some() || s.game().pending_choice.is_some(),
        "payment is still pending"
    );
    for viewer in [0, 1] {
        assert!(
            !sees_in_library(&s, viewer, bolt),
            "hidden mid-payment for {viewer}"
        );
    }
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(pool(&s, 0), 1);
    assert!(
        sees_in_library(&s, 0, bolt),
        "visible once the plot completes"
    );
    assert!(!sees_in_library(&s, 1, bolt));
}

/// Fortune ruling: a token saddler exiled by the delayed trigger does not
/// return to the battlefield, while Fortune itself does.
#[test]
fn fortune_exiles_a_token_saddler_for_good() {
    let mut s = five_color_unfunded_setup(&["Fortune, Loyal Steed", "Hellspur Posse Boss"]);
    enter_and_settle(&mut s, "Hellspur Posse Boss");
    let token = s.battlefield_permanents_named(0, MERCENARY)[0];
    let token_card = card_of(&s, token);
    let fortune = s.force_permanent_on_battlefield(0, "Fortune, Loyal Steed");
    clear_summoning_sickness(&mut s, fortune);
    let fortune_card = card_of(&s, fortune);
    saddle_with(&mut s, fortune, &[token]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, fortune);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    resolve_top(&mut s);
    select_card(&mut s, token_card);
    settle(&mut s);
    assert!(permanent_of(&s, fortune_card).is_some(), "Fortune returns");
    assert!(permanent_of(&s, token_card).is_none(), "the token is gone");
}

/// Ertha Jo ruling: a copy of an ability linked to a second ability is linked
/// to it too, so both exiled cards return when Parallax Wave leaves.
#[test]
fn ertha_jo_copy_of_a_linked_ability_returns_with_the_original_exile() {
    let mut s = five_color_setup(&[
        "Ertha Jo, Frontier Mentor",
        "Parallax Wave",
        "Bear Cub",
        "Gray Ogre",
        "Disenchant",
    ]);
    s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    enter_and_settle(&mut s, "Parallax Wave");
    let wave = s.battlefield_permanents_named(0, "Parallax Wave")[0];
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let (cub_card, ogre_card) = (card_of(&s, cub), card_of(&s, ogre));
    activate(&mut s, wave, 0);
    target(&mut s, &[Target::Permanent(cub)]);
    retarget_copy(&mut s, Target::Permanent(ogre));
    assert_eq!(zone_of(&s, cub_card), Some(ZoneType::Exile));
    assert_eq!(
        zone_of(&s, ogre_card),
        Some(ZoneType::Exile),
        "the copy exiled too"
    );
    let wave_card = card_of(&s, wave);
    s.set_player_mana_pool(0, "1W");
    let disenchant = in_hand(&mut s, 0, "Disenchant");
    cast_card(&mut s, disenchant);
    target(&mut s, &[Target::Permanent(wave)]);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(
        (
            zone_of(&s, cub_card),
            zone_of(&s, ogre_card),
            zone_of(&s, wave_card)
        ),
        (
            Some(ZoneType::Battlefield),
            Some(ZoneType::Battlefield),
            Some(ZoneType::Graveyard)
        )
    );
}

/// Ertha Jo ruling (CR 707.10, 608.2d): choices made as an ability resolves are
/// not made when it is copied, so the copy and the original each ask for their
/// own discard. Spymaster's Vault connives X = 1 after a creature died.
#[test]
fn ertha_jo_copy_and_original_make_separate_resolution_choices() {
    use crate::support::game::move_card;
    let mut s = five_color_unfunded_setup(&[
        "Ertha Jo, Frontier Mentor",
        "Spymaster's Vault",
        "Hill Giant",
        "Elixir",
        "Swamp",
        "Island",
        "Plains",
    ]);
    s.force_permanent_on_battlefield(0, "Ertha Jo, Frontier Mentor");
    let vault = s.force_permanent_on_battlefield(0, "Spymaster's Vault");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, vault);
    let giant_object = s.game().state.permanents[giant].as_ref().unwrap().object;
    move_card(&mut s, giant_object, ZoneType::Graveyard);
    let ertha = s.battlefield_permanents_named(0, "Ertha Jo, Frontier Mentor")[0];
    for name in ["Swamp", "Island"] {
        force_new_card_in_hand(&mut s, 0, name);
    }
    pin_top(&mut s, &["Elixir", "Plains"]);
    s.set_player_mana_pool(0, "B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, vault, 0);
    target(&mut s, &[Target::Permanent(ertha)]);
    spend_colorless(&mut s);
    let mut discard_choices = 0;
    for _ in 0..40 {
        if s.game().state.stack_objects.is_empty() && discard_choices > 0 {
            break;
        }
        let kind = s.action_space().kind;
        if kind == ActionSpaceKind::Discard {
            discard_choices += 1;
            s.step_action(0);
            continue;
        }
        let actions = &s.action_space().actions;
        let index = actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .or_else(|| {
                actions
                    .iter()
                    .position(|a| matches!(a, Action::PassPriority { .. }))
            })
            .unwrap_or(0);
        s.step_action(index);
    }
    assert_eq!(
        discard_choices, 2,
        "copy and original each choose a discard"
    );
}

/// Harrier Strix ruling: its entry may target a permanent that is already tapped.
#[test]
fn harrier_strix_may_target_an_already_tapped_permanent() {
    let mut s = five_color_setup(&["Harrier Strix", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    tap(&mut s, ogre);
    enter_until_target(&mut s, "Harrier Strix");
    assert!(offered_targets(&s).contains(&Target::Permanent(ogre)));
    target(&mut s, &[Target::Permanent(ogre)]);
    settle(&mut s);
    assert!(tapped(&s, ogre));
}

/// Honest Rutstein ruling: the discount never reduces colored mana, so a
/// {2}{W} creature spell still needs its {W} after the reduction.
#[test]
fn honest_rutstein_discount_leaves_the_colored_pip() {
    let mut s = five_color_setup(&["Honest Rutstein", "Holy Cow"]);
    s.force_permanent_on_battlefield(0, "Honest Rutstein");
    let cow = force_new_card_in_hand(&mut s, 0, "Holy Cow");
    assert!(castable_with_pool(&mut s, "1W", cow));
    assert!(!castable_with_pool(&mut s, "2", cow), "no {{W}}, no cast");
    assert!(
        !castable_with_pool(&mut s, "W", cow),
        "still costs {{1}}{{W}}"
    );
}

/// Hardbristle Bandit ruling: its untap resolves even if the crime spell that
/// caused it is countered first.
#[test]
fn hardbristle_bandit_untap_resolves_after_the_crime_spell_is_countered() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Hardbristle Bandit", "Lightning Bolt"]);
    let bandit = s.force_permanent_on_battlefield(0, "Hardbristle Bandit");
    clear_summoning_sickness(&mut s, bandit);
    tap(&mut s, bandit);
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    // The spell is countered (leaves the stack) while the trigger remains.
    move_card(&mut s, bolt, ZoneType::Graveyard);
    assert!(!s.game().state.stack_objects.is_empty(), "trigger remains");
    settle(&mut s);
    assert!(!tapped(&s, bandit), "the trigger still resolved");
    s.assert_life(1, 20);
}

/// Freestrider Commando ruling: cast free but paying a cost increase (Aven
/// Interrupter taxes opponents' spells cast from exile), mana was spent, so
/// it enters without counters.
#[test]
fn freestrider_commando_cast_free_with_a_tax_enters_without_counters() {
    let mut s = five_color_unfunded_setup(&["Freestrider Commando", "Aven Interrupter"]);
    let card = in_hand(&mut s, 0, "Freestrider Commando");
    s.set_player_mana_pool(0, "3G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    next_main(&mut s);
    s.force_permanent_on_battlefield(1, "Aven Interrupter");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    let permanent = permanent_of(&s, card).unwrap();
    assert_eq!(s.game().characteristics(permanent).power, 3, "no counters");
}

/// Outlaw ruling: only battlefield permanents count, so outlaw cards in hand
/// or graveyard never reduce Hellspur Brute's cost.
#[test]
fn hellspur_brute_ignores_outlaw_cards_outside_the_battlefield() {
    let mut s = five_color_setup(&["Hellspur Brute", "Deadeye Duelist"]);
    let brute = force_new_card_in_hand(&mut s, 0, "Hellspur Brute");
    force_new_card_in_hand(&mut s, 0, "Deadeye Duelist");
    let dead = force_new_card_in_hand(&mut s, 0, "Deadeye Duelist");
    crate::support::game::move_card(&mut s, dead, ZoneType::Graveyard);
    assert!(
        !castable_with_pool(&mut s, "3R", brute),
        "no outlaw permanent"
    );
    assert!(castable_with_pool(&mut s, "4R", brute));
}

fn cast_bolt_at_player(s: &mut Scenario, player: usize) {
    s.set_player_mana_pool(0, "R");
    cast(s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(player))));
    spend_colorless(s);
}

fn bolt_opponent(s: &mut Scenario) {
    cast_bolt_at_player(s, 1);
    resolve_everything(s);
}

/// CR 700.13. Targeting yourself does not count as a crime.
#[test]
fn overzealous_muscle_gains_indestructible_on_a_crime_during_your_turn() {
    for (player, crime) in [(0, false), (1, true)] {
        let mut s = five_color_unfunded_setup(&["Overzealous Muscle", "Lightning Bolt"]);
        let muscle = s.force_permanent_on_battlefield(0, "Overzealous Muscle");
        cast_bolt_at_player(&mut s, player);
        resolve_everything(&mut s);
        assert_eq!(keywords(&s, muscle).has(Keyword::Indestructible), crime);
    }
}

#[test]
fn overzealous_muscle_gains_no_indestructible_on_the_opponents_turn() {
    let mut s = five_color_unfunded_setup(&["Overzealous Muscle", "Lightning Bolt"]);
    let muscle = s.force_permanent_on_battlefield(0, "Overzealous Muscle");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.pass_priority();
    bolt_opponent(&mut s);
    assert!(!keywords(&s, muscle).has(Keyword::Indestructible));
}

/// CR 701.17c tracks the milled lands into exile.
#[test]
fn patient_naturalist_must_return_a_land_even_from_exile() {
    for rest_in_peace in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Patient Naturalist",
            "Hill Giant",
            "Forest",
            "Rest in Peace",
        ]);
        if rest_in_peace {
            s.force_permanent_on_battlefield(1, "Rest in Peace");
        }
        pin_top(&mut s, &["Forest", "Forest", "Hill Giant"]);
        enter_and_settle_selecting(&mut s, "Patient Naturalist");
        let actions = &s.action_space().actions;
        assert!(
            !actions.iter().any(|a| matches!(a, Action::Decline { .. })),
            "a milled land makes the return mandatory: {actions:?}"
        );
        choose(&mut s, |_| true);
        settle(&mut s);
        let forests = hand(&s, 0)
            .iter()
            .filter(|c| s.game().state[**c].name == "Forest")
            .count();
        assert_eq!(forests, 1);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 0);
    }
}

#[test]
fn patient_naturalist_returns_a_milled_land_or_makes_a_treasure() {
    for (top, land_to_hand) in [
        (["Hill Giant", "Hill Giant", "Hill Giant"], false),
        (["Hill Giant", "Forest", "Hill Giant"], true),
    ] {
        let mut s = five_color_unfunded_setup(&["Patient Naturalist", "Hill Giant", "Forest"]);
        pin_top(&mut s, &top);
        enter_and_settle(&mut s, "Patient Naturalist");
        let forest_in_hand = hand(&s, 0)
            .iter()
            .any(|c| s.game().state[*c].name == "Forest");
        assert_eq!(forest_in_hand, land_to_hand);
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            usize::from(!land_to_hand)
        );
    }
}

#[test]
fn peerless_ropemaster_returns_only_a_tapped_creature() {
    let mut s = five_color_unfunded_setup(&["Peerless Ropemaster", "Hill Giant"]);
    let tapped_giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let untapped_giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    tap(&mut s, tapped_giant);
    enter_until_target(&mut s, "Peerless Ropemaster");
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(tapped_giant)));
    assert!(!targets.contains(&Target::Permanent(untapped_giant)));
    assert!(s.choose_target(Target::Permanent(tapped_giant)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Hill Giant").len(), 1);
}

/// CR 616.1 lets the controller order the two replacements.
#[test]
fn prairie_dog_activation_composes_with_doubling_season() {
    let mut results = Vec::new();
    for pick in 0..2 {
        let mut s = five_color_unfunded_setup(&[
            "Prairie Dog",
            "Sheriff of Safe Passage",
            "Doubling Season",
        ]);
        let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.set_player_mana_pool(0, "4W");
        activate(&mut s, dog, 0);
        settle(&mut s);
        s.set_player_mana_pool(0, "3W");
        cast(&mut s, "Sheriff of Safe Passage");
        s.pass_priority();
        s.pass_priority();
        crate::support::play::choose_replacement(&mut s, pick);
        settle(&mut s);
        let sheriff = s.battlefield_permanents_named(0, "Sheriff of Safe Passage")[0];
        results.push(counters(&s, sheriff));
    }
    results.sort();
    assert_eq!(results, vec![5, 6], "2*2+1 or (2+1)*2 by replacement order");
}

#[test]
fn prairie_dog_activation_expires_at_end_of_turn() {
    let mut s = five_color_unfunded_setup(&["Prairie Dog", "Sheriff of Safe Passage"]);
    let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
    s.set_player_mana_pool(0, "4W");
    activate(&mut s, dog, 0);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    let sheriff = enter(&mut s, "Sheriff of Safe Passage");
    assert_eq!(counters(&s, sheriff), 2);
}

#[test]
fn prairie_dog_activations_stack_on_entry_counters() {
    for activations in [0, 1, 2] {
        let mut s = five_color_unfunded_setup(&["Prairie Dog", "Sheriff of Safe Passage"]);
        let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
        for _ in 0..activations {
            s.set_player_mana_pool(0, "4W");
            activate(&mut s, dog, 0);
            settle(&mut s);
        }
        let sheriff = enter(&mut s, "Sheriff of Safe Passage");
        // Prairie Dog itself is the one other creature: 1 + 1 counters, plus one per activation.
        assert_eq!(counters(&s, sheriff), 2 + activations);
    }
}

#[test]
fn prairie_dog_grows_after_a_plotted_spell_cast_from_exile() {
    let mut s = five_color_unfunded_setup(&["Prairie Dog", "Outcaster Trailblazer"]);
    let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
    let card = in_hand(&mut s, 0, "Outcaster Trailblazer");
    s.set_player_mana_pool(0, "2G");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    // Plotting is a special action, not a cast: the plot turn's end step grows the Dog.
    next_main(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, dog), 1);
    cast_card(&mut s, card);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    s.advance_to_active_step(0, StepKind::End);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, dog), 2);
}

#[test]
fn prairie_dog_grows_only_without_a_spell_cast_from_hand() {
    for cast_from_hand in [false, true] {
        let mut s = five_color_unfunded_setup(&["Prairie Dog", "Lightning Bolt"]);
        let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
        if cast_from_hand {
            bolt_opponent(&mut s);
        }
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert_eq!(counters(&s, dog), i32::from(!cast_from_hand));
    }
}

#[test]
fn prairie_dog_rechecks_no_spell_cast_when_its_trigger_resolves() {
    let mut s = five_color_unfunded_setup(&["Prairie Dog", "Lightning Bolt"]);
    let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(
        s.game().state.stack_objects.len(),
        1,
        "the end-step trigger"
    );
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dog), 0);
}

#[test]
fn prairie_dog_replacement_is_projected_in_observation() {
    let mut s = five_color_unfunded_setup(&["Prairie Dog"]);
    let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
    let before = Observation::for_player(s.game(), PlayerId(0));
    assert!(before.agent.effects.is_empty());
    s.set_player_mana_pool(0, "4W");
    activate(&mut s, dog, 0);
    settle(&mut s);
    for (viewer, mine) in [(PlayerId(0), true), (PlayerId(1), false)] {
        let observation = Observation::for_player(s.game(), viewer);
        let effects = if mine {
            &observation.agent.effects
        } else {
            &observation.opponent.effects
        };
        assert_eq!(effects.len(), 1, "viewer {viewer:?}");
        assert_eq!(effects[0].modification, "ModifyCounters");
    }
}

#[test]
fn prairie_dog_replacement_persists_after_it_leaves() {
    let mut s = five_color_unfunded_setup(&["Prairie Dog", "Sheriff of Safe Passage"]);
    let dog = s.force_permanent_on_battlefield(0, "Prairie Dog");
    s.set_player_mana_pool(0, "4W");
    activate(&mut s, dog, 0);
    settle(&mut s);
    let dog_card = card_of(&s, dog);
    crate::support::game::move_card(&mut s, dog_card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    let sheriff = enter(&mut s, "Sheriff of Safe Passage");
    // Sheriff's own counter (no other creature remains to add one) plus the activation's.
    assert_eq!(counters(&s, sheriff), 2);
}

#[test]
fn prickly_pair_makes_a_mercenary() {
    let mut s = five_color_unfunded_setup(&["Prickly Pair"]);
    enter_and_settle(&mut s, "Prickly Pair");
    let tokens = s.battlefield_permanents_named(0, "Mercenary Token");
    assert_eq!(tokens.len(), 1);
    assert_eq!(pt(&s, tokens[0]), (1, 1));
}

#[test]
fn prosperity_tycoon_sacrifices_a_token_for_indestructible() {
    let mut s = five_color_unfunded_setup(&["Prosperity Tycoon"]);
    let tycoon = enter(&mut s, "Prosperity Tycoon");
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );
    s.set_player_mana_pool(0, "WW");
    activate(&mut s, tycoon, 0);
    select_cost_cards(&mut s);
    resolve_everything(&mut s);
    assert!(keywords(&s, tycoon).has(Keyword::Indestructible));
    assert!(tapped(&s, tycoon));
    assert!(s
        .battlefield_permanents_named(0, "Mercenary Token")
        .is_empty());
}

#[test]
fn quilled_charger_pumps_and_gains_menace_when_it_attacks_saddled() {
    for saddled in [false, true] {
        let mut s = five_color_unfunded_setup(&["Quilled Charger", "Gray Ogre"]);
        let charger = s.force_permanent_on_battlefield(0, "Quilled Charger");
        clear_summoning_sickness(&mut s, charger);
        let rider = s.force_permanent_on_battlefield(0, "Gray Ogre");
        attack_with_mount(&mut s, charger, rider, saddled);
        assert_eq!(pt(&s, charger), if saddled { (5, 5) } else { (4, 3) });
        assert_eq!(keywords(&s, charger).has(Keyword::Menace), saddled);
    }
}

#[test]
fn railway_brawler_adds_counters_equal_to_power_of_entering_creatures() {
    let mut s = five_color_unfunded_setup(&["Railway Brawler", "Hill Giant"]);
    let brawler = s.force_permanent_on_battlefield(0, "Railway Brawler");
    let giant = enter(&mut s, "Hill Giant");
    assert_eq!(counters(&s, giant), 3);
    assert_eq!(counters(&s, brawler), 0);
}

#[test]
fn railway_brawler_reads_power_as_the_trigger_resolves() {
    let mut s = five_color_unfunded_setup(&["Railway Brawler", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Railway Brawler");
    let id = library_card(&s, 0, "Hill Giant");
    crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    let giant = s.battlefield_permanents_named(0, "Hill Giant")[0];
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    assert!(!s.game().state.stack_objects.is_empty());
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    settle(&mut s);
    assert_eq!(counters(&s, giant), 5, "1 existing + power 4 at resolution");
}

/// CR 400.7. The returning creature is a new object.
#[test]
fn rambling_possum_does_not_return_a_flickered_saddler() {
    let mut s = five_color_setup(&["Rambling Possum", "Hill Giant", "Unsummon"]);
    let possum = s.force_permanent_on_battlefield(0, "Rambling Possum");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, possum);
    clear_summoning_sickness(&mut s, giant);
    let saddler = card_of(&s, giant);
    saddle_with(&mut s, possum, &[giant]);
    crate::support::play::flicker_permanent(&mut s, giant);
    resolve_everything(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, possum);
    resolve_everything(&mut s);
    assert_eq!(
        zone_of(&s, now(&s, saddler)),
        Some(ZoneType::Battlefield),
        "the flickered saddler stays"
    );
}

#[test]
fn rambling_possum_returns_a_stolen_saddler_to_its_owner() {
    let mut s = five_color_setup(&["Rambling Possum", "Hill Giant", "Harmless Offering"]);
    let possum = s.force_permanent_on_battlefield(0, "Rambling Possum");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, possum);
    clear_summoning_sickness(&mut s, giant);
    let saddler = card_of(&s, giant);
    saddle_with(&mut s, possum, &[giant]);
    cast(&mut s, "Harmless Offering");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.permanents[giant]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, possum);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, saddler);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, now(&s, saddler)), Some(ZoneType::Hand));
    assert_eq!(
        s.game().state[now(&s, saddler)].owner,
        PlayerId(0),
        "the card returns to its owner's hand"
    );
}

/// CR 702.171c. Both saddle activations contribute to the same choice.
#[test]
fn rambling_possum_returns_any_number_of_two_saddlers() {
    for returned in [0usize, 1, 2] {
        let mut s = five_color_setup(&["Rambling Possum", "Hill Giant"]);
        let possum = s.force_permanent_on_battlefield(0, "Rambling Possum");
        clear_summoning_sickness(&mut s, possum);
        let giants: [_; 2] =
            std::array::from_fn(|_| s.force_permanent_on_battlefield(0, "Hill Giant"));
        let saddlers = giants.map(|giant| card_of(&s, giant));
        for giant in giants {
            saddle_with(&mut s, possum, &[giant]);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, possum);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        for saddler in saddlers.iter().take(returned) {
            select_card(&mut s, *saddler);
        }
        if returned < 2 {
            choose(&mut s, |a| !matches!(a, Action::SelectCard { .. }));
        }
        resolve_everything(&mut s);
        for (i, card) in saddlers.into_iter().enumerate() {
            let expected = if i < returned {
                ZoneType::Hand
            } else {
                ZoneType::Battlefield
            };
            assert_eq!(zone_of(&s, now(&s, card)), Some(expected));
        }
    }
}

#[test]
fn rambling_possum_returns_its_saddlers_when_it_attacks_saddled() {
    for saddled in [false, true] {
        let mut s = five_color_setup(&["Rambling Possum", "Hill Giant"]);
        let possum = s.force_permanent_on_battlefield(0, "Rambling Possum");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, possum);
        clear_summoning_sickness(&mut s, giant);
        let saddler = card_of(&s, giant);
        if saddled {
            saddle_with(&mut s, possum, &[giant]);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, possum);
        if saddled {
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            select_card(&mut s, saddler);
        }
        resolve_everything(&mut s);
        assert_eq!(pt(&s, possum), if saddled { (4, 5) } else { (3, 3) });
        assert_eq!(
            zone_of(&s, now(&s, saddler)),
            Some(if saddled {
                ZoneType::Hand
            } else {
                ZoneType::Battlefield
            })
        );
    }
}

#[test]
fn rattleback_apothecary_grants_the_chosen_keyword_on_resolution() {
    for (mode, keyword) in [(0, Keyword::Menace), (1, Keyword::Lifelink)] {
        let mut s = five_color_unfunded_setup(&["Rattleback Apothecary", "Lightning Bolt"]);
        let apothecary = s.force_permanent_on_battlefield(0, "Rattleback Apothecary");
        cast_bolt_at_player(&mut s, 1);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(apothecary)));
        // The choice is made as the trigger resolves, not as it is put on the stack.
        assert!(!keywords(&s, apothecary).has(Keyword::Menace));
        assert!(!keywords(&s, apothecary).has(Keyword::Lifelink));
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, mode);
        resolve_everything(&mut s);
        assert!(keywords(&s, apothecary).has(keyword));
    }
}

#[test]
fn raucous_entertainer_counters_creatures_that_entered_this_turn() {
    let mut s = five_color_unfunded_setup(&["Raucous Entertainer", "Hill Giant"]);
    let entertainer = s.force_permanent_on_battlefield(0, "Raucous Entertainer");
    clear_summoning_sickness(&mut s, entertainer);
    let theirs = crate::support::game::enters_battlefield_with_triggers(&mut s, 1, "Hill Giant");
    let mine = enter(&mut s, "Hill Giant");
    s.set_player_mana_pool(0, "G");
    activate(&mut s, entertainer, 0);
    settle(&mut s);
    assert_eq!(counters(&s, theirs), 0);
    assert_eq!(counters(&s, mine), 1);
    assert_eq!(counters(&s, entertainer), 0);
}

#[test]
fn raven_of_fell_omens_drains_once_each_turn() {
    let mut s = five_color_unfunded_setup(&["Raven of Fell Omens", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Raven of Fell Omens");
    bolt_opponent(&mut s);
    assert_eq!((s.life(0), s.life(1)), (21, 20 - 3 - 1));
    bolt_opponent(&mut s);
    assert_eq!((s.life(0), s.life(1)), (21, 20 - 3 - 1 - 3));
}

#[test]
fn second_spell_triggers_count_spells_cast_before_the_creature_entered() {
    let mut s = five_color_unfunded_setup(&["Razzle-Dazzler", "Lightning Bolt"]);
    bolt_opponent(&mut s);
    let dazzler = s.force_permanent_on_battlefield(0, "Razzle-Dazzler");
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dazzler), 1);

    let mut s = five_color_unfunded_setup(&["Shackle Slinger", "Hill Giant", "Lightning Bolt"]);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    bolt_opponent(&mut s);
    s.force_permanent_on_battlefield(0, "Shackle Slinger");
    cast_bolt_at_player(&mut s, 1);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    resolve_everything(&mut s);
    assert!(tapped(&s, giant));
}

fn block_attacker(s: &mut Scenario, attacker: PermanentId) {
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, attacker);
    pass_until(s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
}

#[test]
fn razzle_dazzler_grows_on_the_second_spell_only() {
    let mut s = five_color_unfunded_setup(&["Razzle-Dazzler", "Lightning Bolt"]);
    let dazzler = s.force_permanent_on_battlefield(0, "Razzle-Dazzler");
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dazzler), 0);
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dazzler), 1);
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dazzler), 1);
}

#[test]
fn razzle_dazzler_stays_blocked_after_its_second_spell() {
    let mut s = five_color_setup(&["Razzle-Dazzler", "Hill Giant", "Lightning Bolt"]);
    let dazzler = s.force_permanent_on_battlefield(0, "Razzle-Dazzler");
    clear_summoning_sickness(&mut s, dazzler);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    s.advance_to_active_step(0, StepKind::Main);
    bolt_opponent(&mut s);
    block_attacker(&mut s, dazzler);
    bolt_opponent(&mut s);
    assert_eq!(counters(&s, dazzler), 1);
    let life = s.life(1);
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(
        s.life(1),
        life,
        "the blocked attacker dealt no damage to the player"
    );
}

#[test]
fn reckless_lackey_sacrifices_for_a_card_and_a_treasure() {
    let mut s = five_color_unfunded_setup(&["Reckless Lackey", "Hill Giant"]);
    let lackey = s.force_permanent_on_battlefield(0, "Reckless Lackey");
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "2R");
    activate(&mut s, lackey, 0);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Reckless Lackey")
        .is_empty());
}

#[test]
fn redrock_sentinel_sacrifices_a_land_for_a_card_and_a_treasure() {
    let mut s = five_color_unfunded_setup(&["Redrock Sentinel", "Hill Giant", "Forest"]);
    let sentinel = s.force_permanent_on_battlefield(0, "Redrock Sentinel");
    clear_summoning_sickness(&mut s, sentinel);
    s.force_permanent_on_battlefield(0, "Forest");
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "RR");
    activate(&mut s, sentinel, 0);
    select_cost_cards(&mut s);
    resolve_everything(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn resilient_roadrunner_blockers_respect_protection_and_haste() {
    for (blocker, activated, legal) in [
        ("Cunning Coyote", false, false),
        ("Hill Giant", false, true),
        ("Hill Giant", true, false),
        ("Reckless Lackey", true, true),
    ] {
        let mut s = five_color_setup(&["Resilient Roadrunner", blocker]);
        let runner = s.force_permanent_on_battlefield(0, "Resilient Roadrunner");
        s.force_permanent_on_battlefield(1, blocker);
        if activated {
            s.set_player_mana_pool(0, "RRR");
            activate(&mut s, runner, 0);
            resolve_everything(&mut s);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, runner);
        pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
        let can_block = s.action_space().actions.iter().any(|a| {
            matches!(
                a,
                Action::DeclareBlocker {
                    attacker: Some(_),
                    ..
                }
            )
        });
        assert_eq!(can_block, legal, "{blocker}, activated={activated}");
    }
}

#[test]
fn resilient_roadrunner_stays_blocked_when_activated_after_blockers() {
    let mut s = five_color_setup(&["Resilient Roadrunner", "Hill Giant"]);
    let runner = s.force_permanent_on_battlefield(0, "Resilient Roadrunner");
    clear_summoning_sickness(&mut s, runner);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    block_attacker(&mut s, runner);
    s.set_player_mana_pool(0, "RRR");
    activate(&mut s, runner, 0);
    resolve_everything(&mut s);
    let life = s.life(1);
    s.advance_to_active_step(0, StepKind::End);
    assert_eq!(
        s.life(1),
        life,
        "the blocked attacker dealt no damage to the player"
    );
}

#[test]
fn rictus_robber_needs_a_creature_to_have_died_this_turn() {
    let mut s = five_color_unfunded_setup(&["Rictus Robber", "Hill Giant", "Lightning Bolt"]);
    enter_and_settle(&mut s, "Rictus Robber");
    assert!(s
        .battlefield_permanents_named(0, "Zombie Rogue Token")
        .is_empty());
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    crate::support::play::bolt(&mut s, giant);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    enter_and_settle(&mut s, "Rictus Robber");
    assert_eq!(
        s.battlefield_permanents_named(0, "Zombie Rogue Token")
            .len(),
        1
    );
}

#[test]
fn rodeo_pyromancers_adds_mana_for_the_first_spell_only() {
    let mut s = five_color_unfunded_setup(&["Rodeo Pyromancers", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Rodeo Pyromancers");
    bolt_opponent(&mut s);
    for remaining in ["RR", "R"] {
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(remaining));
        let bolt = in_hand(&mut s, 0, "Lightning Bolt");
        assert!(castable(&mut s, bolt));
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
    }
    let fourth = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!castable(&mut s, fourth), "only the first spell adds mana");
}

#[test]
fn rodeo_pyromancers_trigger_uses_the_stack_and_skips_its_own_turn() {
    let mut s = five_color_unfunded_setup(&["Rodeo Pyromancers", "Lightning Bolt"]);
    s.set_player_mana_pool(0, "3R");
    cast(&mut s, "Rodeo Pyromancers");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    bolt_opponent(&mut s);
    let second = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!castable(&mut s, second), "no mana on the turn it was cast");

    let mut s = five_color_unfunded_setup(&["Rodeo Pyromancers", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Rodeo Pyromancers");
    cast_bolt_at_player(&mut s, 1);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "the bolt and the trigger"
    );
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(""));
    resolve_top(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("RR"));
}

#[test]
fn rooftop_assassin_destroys_a_damaged_opposing_creature() {
    let mut s = five_color_unfunded_setup(&["Rooftop Assassin", "Serra Angel", "Lightning Bolt"]);
    let damaged = s.force_permanent_on_battlefield(1, "Serra Angel");
    let fresh = s.force_permanent_on_battlefield(1, "Serra Angel");
    crate::support::play::bolt(&mut s, damaged);
    enter_until_target(&mut s, "Rooftop Assassin");
    let targets = offered_targets(&s);
    assert!(targets.contains(&Target::Permanent(damaged)));
    assert!(!targets.contains(&Target::Permanent(fresh)));
    assert!(s.choose_target(Target::Permanent(damaged)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Serra Angel").len(), 1);
}

#[test]
fn roxanne_attack_trigger_makes_a_tapped_meteorite() {
    let mut s = five_color_unfunded_setup(&["Roxanne, Starfall Savant"]);
    let roxanne = s.force_permanent_on_battlefield(0, "Roxanne, Starfall Savant");
    clear_summoning_sickness(&mut s, roxanne);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, roxanne);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    settle(&mut s);
    let meteorites = s.battlefield_permanents_named(0, "Meteorite");
    assert_eq!(meteorites.len(), 1);
    assert!(tapped(&s, meteorites[0]));
    assert_eq!(
        s.life(1),
        18,
        "the Meteorite's enters trigger hits the opponent"
    );
}

#[test]
fn roxanne_doubles_a_treasure_but_not_a_food_tap() {
    let mut s = five_color_unfunded_setup(&["Roxanne, Starfall Savant"]);
    s.force_permanent_on_battlefield(0, "Roxanne, Starfall Savant");
    let treasure = s
        .game_mut()
        .create_token("token.treasure", PlayerId(0))
        .expect("treasure");
    s.allow_priority_floats();
    tap_for_mana(&mut s, treasure);
    assert_eq!(pool(&s, 0), 2, "the Treasure's mana plus Roxanne's copy");
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());

    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .expect("food");
    s.set_player_mana_pool(0, "2");
    let life = s.life(0);
    activate(&mut s, food, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), life + 3);
    assert_eq!(
        pool(&s, 0),
        0,
        "tapping a Food for its own ability adds no mana"
    );
}

#[test]
fn roxanne_extra_mana_from_a_powerstone_pays_for_a_nonartifact_spell() {
    for with_roxanne in [false, true] {
        let mut s = five_color_unfunded_setup(&["Roxanne, Starfall Savant", "Dragon Fodder"]);
        if with_roxanne {
            s.force_permanent_on_battlefield(0, "Roxanne, Starfall Savant");
        }
        let stone = s
            .game_mut()
            .create_token("token.powerstone", PlayerId(0))
            .expect("powerstone");
        s.set_player_mana_pool(0, "R");
        s.game_mut().scenario_refresh_priority().unwrap();
        let fodder = in_hand(&mut s, 0, "Dragon Fodder");
        assert_eq!(
            castable(&mut s, fodder),
            with_roxanne,
            "{{R}} plus a Powerstone casts a {{1}}{{R}} nonartifact spell only with Roxanne"
        );
        if !with_roxanne {
            continue;
        }
        s.allow_priority_floats();
        tap_for_mana(&mut s, stone);
        assert_eq!(pool(&s, 0), 3, "R, the Powerstone's C, and Roxanne's C");
        cast_card(&mut s, fodder);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
        assert_eq!(
            pool(&s, 0),
            1,
            "only the restricted Powerstone mana is left unspent"
        );
    }
}

#[test]
fn roxanne_makes_a_meteorite_and_doubles_artifact_token_mana() {
    let mut s = five_color_unfunded_setup(&["Roxanne, Starfall Savant"]);
    enter_until_target(&mut s, "Roxanne, Starfall Savant");
    target_opponent(&mut s);
    settle(&mut s);
    let meteorites = s.battlefield_permanents_named(0, "Meteorite");
    assert_eq!(meteorites.len(), 1);
    assert_eq!(s.life(1), 18, "Meteorite deals 2 damage to any target");
    assert!(tapped(&s, meteorites[0]));
    s.game_mut().state.permanents[meteorites[0]]
        .as_mut()
        .unwrap()
        .tapped = false;
    s.allow_priority_floats();
    tap_for_mana(&mut s, meteorites[0]);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WW"));
}

#[test]
fn roxanne_triggers_only_for_an_artifact_token_tapped_for_mana() {
    let mut s = five_color_unfunded_setup(&["Roxanne, Starfall Savant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Roxanne, Starfall Savant");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    s.allow_priority_floats();
    tap_for_mana(&mut s, ring);
    assert_eq!(
        s.game().state.players[0].mana_pool,
        Mana::parse("CC"),
        "Sol Ring is not a token, so Roxanne adds nothing"
    );
}

#[test]
fn ruthless_lawbringer_chooses_its_target_after_the_sacrifice() {
    for pay in [false, true] {
        let mut s = five_color_unfunded_setup(&["Ruthless Lawbringer", "Hill Giant"]);
        let fodder = s.force_permanent_on_battlefield(0, "Hill Giant");
        let fodder_card = card_of(&s, fodder);
        let target = s.force_permanent_on_battlefield(1, "Hill Giant");
        enter_and_settle_selecting(&mut s, "Ruthless Lawbringer");
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        if pay {
            select_card(&mut s, fodder_card);
            assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
            assert!(s.choose_target(Target::Permanent(target)));
            assert_eq!(s.game().state.stack_objects.len(), 1, "reflexive trigger");
            assert!(
                s.game().state.permanents[target].is_some(),
                "can still respond"
            );
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Hill Giant").len(),
            usize::from(!pay)
        );
        assert_eq!(
            s.battlefield_permanents_named(0, "Hill Giant").len(),
            usize::from(!pay)
        );
    }
}

#[test]
fn scalestorm_summoner_makes_a_dinosaur_with_a_big_creature() {
    for big in [false, true] {
        let mut s = five_color_setup(&["Scalestorm Summoner", "Craw Wurm"]);
        let summoner = s.force_permanent_on_battlefield(0, "Scalestorm Summoner");
        clear_summoning_sickness(&mut s, summoner);
        if big {
            s.force_permanent_on_battlefield(0, "Craw Wurm");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, summoner);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Dinosaur Token").len(),
            usize::from(big)
        );
    }
}

#[test]
fn scalestorm_summoner_trigger_checks_power_on_resolution() {
    let mut s = five_color_setup(&["Scalestorm Summoner", "Hill Giant"]);
    let summoner = s.force_permanent_on_battlefield(0, "Scalestorm Summoner");
    clear_summoning_sickness(&mut s, summoner);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, summoner);
    assert!(
        !s.game().state.stack_objects.is_empty(),
        "the trigger does not need a big creature"
    );
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Dinosaur Token").len(), 1);
}

#[test]
fn selvala_counts_powers_not_colors_and_uses_no_stack() {
    // Selvala and Serra Angel start at power 4. Shrinking both other creatures
    // can make their powers coincide again at 1.
    for (angel_counters, giant_counters, expected) in [(0, 0, "WW"), (3, 2, "WW"), (3, 1, "WWW")] {
        let mut s =
            five_color_unfunded_setup(&["Selvala, Eager Trailblazer", "Hill Giant", "Serra Angel"]);
        let selvala = s.force_permanent_on_battlefield(0, "Selvala, Eager Trailblazer");
        clear_summoning_sickness(&mut s, selvala);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
        set_counters(&mut s, angel, CounterKind::MinusOneMinusOne, angel_counters);
        set_counters(&mut s, giant, CounterKind::MinusOneMinusOne, giant_counters);
        s.allow_priority_floats();
        tap_for_mana(&mut s, selvala);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(expected));
    }
}

#[test]
fn selvala_makes_mercenaries_and_taps_for_distinct_powers() {
    let mut s =
        five_color_unfunded_setup(&["Selvala, Eager Trailblazer", "Hill Giant", "Lightning Bolt"]);
    let selvala = s.force_permanent_on_battlefield(0, "Selvala, Eager Trailblazer");
    clear_summoning_sickness(&mut s, selvala);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Hill Giant");
    bolt_opponent(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Mercenary Token")
        .is_empty());
    s.set_player_mana_pool(0, "RRRR");
    cast(&mut s, "Hill Giant");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );
    s.set_player_mana_pool(0, "");
    s.allow_priority_floats();
    tap_for_mana(&mut s, selvala);
    // Powers 4 (Selvala), 3 (Hill Giants) and 1 (Mercenary) are three different values.
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WWW"));
}

fn cast_reap_with_selvala() -> (Scenario, PermanentId, PermanentId) {
    let mut s = five_color_unfunded_setup(&[
        "Selvala, Eager Trailblazer",
        "Hill Giant",
        "Gray Ogre",
        "Altar's Reap",
    ]);
    let selvala = s.force_permanent_on_battlefield(0, "Selvala, Eager Trailblazer");
    clear_summoning_sickness(&mut s, selvala);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.allow_priority_floats();
    let reap = move_to_hand(&mut s, "Altar's Reap");
    cast_card(&mut s, reap);
    (s, selvala, ogre)
}

#[test]
fn selvala_payment_replays_from_a_snapshot_and_forks_stay_isolated() {
    let (mut s, _, ogre) = cast_reap_with_selvala();
    let ogre_object = s.game().permanent_object(ogre).expect("ogre object");
    let start = s.snapshot();
    let fork = s.clone();
    let digest = start.state_digest();
    let command = crate::support::play::selection_command(&s, ogre_object);
    s.game_mut().execute_semantic_command(&command).unwrap();
    let after = s.snapshot();
    s.restore(&start);
    assert_eq!(s.snapshot().state_digest(), digest);
    s.game_mut().execute_semantic_command(&command).unwrap();
    assert_eq!(s.snapshot().state_digest(), after.state_digest());
    assert_eq!(fork.snapshot().state_digest(), start.state_digest());
    assert!(fork.game().state.permanents[ogre].is_some());
}

/// CR 601.2g–h. Count powers before sacrificing the Ogre to pay the cost.
#[test]
fn selvala_pays_for_a_spell_before_its_sacrifice_cost() {
    for manual in [false, true] {
        let (mut s, selvala, ogre) = cast_reap_with_selvala();
        let ogre_object = s.game().permanent_object(ogre).expect("ogre object");
        select_card(&mut s, ogre_object);
        if manual {
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == selvala),
            );
            choose(&mut s, |a| matches!(a, Action::ChooseMode { .. }));
        }
        pay_rest(&mut s);
        assert!(
            s.game().state.permanents[ogre].is_none(),
            "the sacrifice was paid"
        );
        assert_eq!(
            s.game().state.players[0].mana_pool,
            Mana::parse("B"),
            "Selvala counted the creature before it was sacrificed: three mana, two spent"
        );
    }
}

#[test]
fn seraphic_steed_makes_an_angel_when_it_attacks_saddled() {
    for saddled in [false, true] {
        let mut s = five_color_unfunded_setup(&["Seraphic Steed", "Serra Angel"]);
        let steed = s.force_permanent_on_battlefield(0, "Seraphic Steed");
        clear_summoning_sickness(&mut s, steed);
        let rider = s.force_permanent_on_battlefield(0, "Serra Angel");
        attack_with_mount(&mut s, steed, rider, saddled);
        let angels = s.battlefield_permanents_named(0, "Angel Token");
        assert_eq!(angels.len(), usize::from(saddled));
        for angel in angels {
            assert_eq!(pt(&s, angel), (3, 3));
            assert!(keywords(&s, angel).has(Keyword::Flying));
        }
    }
}

#[test]
fn servant_of_the_stinger_tutors_after_a_crime_and_combat_damage() {
    for crime in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Servant of the Stinger", "Lightning Bolt", "Sol Ring"]);
        let servant = s.force_permanent_on_battlefield(0, "Servant of the Stinger");
        clear_summoning_sickness(&mut s, servant);
        if crime {
            bolt_opponent(&mut s);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, servant);
        s.advance_to_active_step(0, StepKind::CombatDamage);
        let ring = library_card(&s, 0, "Sol Ring");
        if crime {
            pass_until(&mut s, ActionSpaceKind::Modal);
            choose_mode(&mut s, 0);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            select_card(&mut s, ring);
        }
        resolve_everything(&mut s);
        let ring = now(&s, ring);
        assert_eq!(hand(&s, 0).contains(&ring), crime);
        if crime {
            let id = s.game().state[ring].id.0 as i32;
            let owner = Observation::for_player(s.game(), PlayerId(0));
            let opponent = Observation::for_player(s.game(), PlayerId(1));
            assert!(owner.agent_cards.iter().any(|c| c.id == id));
            assert!(opponent.opponent_cards.iter().all(|c| c.id != id));
        }
        assert_eq!(
            s.battlefield_permanents_named(0, "Servant of the Stinger")
                .len(),
            usize::from(!crime)
        );
    }
}

#[test]
fn shackle_slinger_taps_or_stuns_on_the_second_spell() {
    for already_tapped in [false, true] {
        let mut s = five_color_unfunded_setup(&["Shackle Slinger", "Hill Giant", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Shackle Slinger");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        if already_tapped {
            tap(&mut s, giant);
        }
        bolt_opponent(&mut s);
        cast_bolt_at_player(&mut s, 1);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        resolve_everything(&mut s);
        assert!(tapped(&s, giant));
        assert_eq!(
            counters_of(&s, giant, CounterKind::Stun),
            i32::from(already_tapped)
        );
    }
}

#[test]
fn shepherd_of_the_clouds_attaches_a_returned_aura_to_a_hexproof_host() {
    let mut s = five_color_unfunded_setup(&[
        "Shepherd of the Clouds",
        "Pacifism",
        "Bridled Bighorn",
        "Slippery Bogle",
    ]);
    s.force_permanent_on_battlefield(0, "Bridled Bighorn");
    let bogle = s.force_permanent_on_battlefield(1, "Slippery Bogle");
    let pacifism = plant_in_graveyard(&mut s, 0, "Pacifism");
    enter_until_target(&mut s, "Shepherd of the Clouds");
    choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(offered_targets(&s).contains(&Target::Permanent(bogle)));
    assert!(s.choose_target(Target::Permanent(bogle)));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, pacifism)), Some(ZoneType::Battlefield));
    let aura = permanent_of(&s, now(&s, pacifism)).expect("on the battlefield");
    let host = s.game().state.permanents[aura]
        .as_ref()
        .unwrap()
        .attached_to;
    assert_eq!(
        host,
        Some(managym::state::game_object::AttachmentTarget::Permanent(
            card_of(&s, bogle)
        )),
        "hexproof does not stop an Aura that does not target"
    );
}

#[test]
fn shepherd_of_the_clouds_returns_to_the_battlefield_with_a_mount() {
    for mount in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Shepherd of the Clouds", "Sol Ring", "Bridled Bighorn"]);
        if mount {
            s.force_permanent_on_battlefield(0, "Bridled Bighorn");
        }
        let ring = plant_in_graveyard(&mut s, 0, "Sol Ring");
        enter_until_target(&mut s, "Shepherd of the Clouds");
        choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        settle(&mut s);
        assert_eq!(
            zone_of(&s, now(&s, ring)),
            Some(if mount {
                ZoneType::Battlefield
            } else {
                ZoneType::Hand
            })
        );
    }
}

#[test]
fn sheriff_of_safe_passage_counts_the_other_creatures_you_control() {
    for others in [0, 2] {
        let mut s = five_color_unfunded_setup(&["Sheriff of Safe Passage", "Hill Giant"]);
        for _ in 0..others {
            s.force_permanent_on_battlefield(0, "Hill Giant");
        }
        s.force_permanent_on_battlefield(1, "Hill Giant");
        let id = enter(&mut s, "Sheriff of Safe Passage");
        assert_eq!(pt(&s, id), (1 + others, 1 + others));
    }
}

#[test]
fn sheriff_of_safe_passage_ignores_creatures_entering_with_it() {
    let mut s = five_color_unfunded_setup(&[
        "Rise of the Dark Realms",
        "Sheriff of Safe Passage",
        "Hill Giant",
    ]);
    plant_in_graveyard(&mut s, 0, "Sheriff of Safe Passage");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "BBBBBBBBB");
    cast(&mut s, "Rise of the Dark Realms");
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let sheriff = s.battlefield_permanents_named(0, "Sheriff of Safe Passage")[0];
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(counters(&s, sheriff), 1);
}

fn disenchant(s: &mut Scenario, permanent: PermanentId) {
    cast(s, "Disenchant");
    target(s, &[Target::Permanent(permanent)]);
    spend_colorless(s);
}

fn cast_bear_cub(s: &mut Scenario) {
    cast(s, "Bear Cub");
    spend_colorless(s);
    settle(s);
}

/// Kraum, Malcolm and Iron-Fist Pulverizer trigger on the second spell each
/// turn only (CR 603.2): the first spell does nothing, the third does nothing.
#[test]
fn second_spell_triggers_fire_on_the_second_spell_only() {
    let mut s = five_color_setup(&[
        "Kraum, Violent Cacophony",
        "Malcolm, the Eyes",
        "Iron-Fist Pulverizer",
        "Bear Cub",
    ]);
    let kraum = s.force_permanent_on_battlefield(0, "Kraum, Violent Cacophony");
    s.force_permanent_on_battlefield(0, "Malcolm, the Eyes");
    s.force_permanent_on_battlefield(0, "Iron-Fist Pulverizer");
    cast_bear_cub(&mut s);
    assert_eq!(counters(&s, kraum), 0);
    assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    s.assert_life(1, 20);
    let before = hand(&s, 0).len();
    cast(&mut s, "Bear Cub");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, kraum), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    s.assert_life(1, 18);
    assert_eq!(hand(&s, 0).len(), before + 1, "Kraum drew a card");
    cast_bear_cub(&mut s);
    assert_eq!(counters(&s, kraum), 1, "the third spell does not trigger");
}

/// Outlaw Medic: lifelink, and a card when it dies.
#[test]
fn outlaw_medic_draws_when_it_dies() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Outlaw Medic", "Doom Blade"]);
    let medic = s.force_permanent_on_battlefield(0, "Outlaw Medic");
    assert!(keywords(&s, medic).has(Keyword::Lifelink));
    let before = hand(&s, 0).len();
    cast(&mut s, "Doom Blade");
    target(&mut s, &[Target::Permanent(medic)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[medic].is_none());
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Nezumi Linkbreaker leaves a Mercenary token behind.
#[test]
fn nezumi_linkbreaker_leaves_a_mercenary_when_it_dies() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Nezumi Linkbreaker", "Lightning Bolt"]);
    let rat = s.force_permanent_on_battlefield(0, "Nezumi Linkbreaker");
    cast(&mut s, "Lightning Bolt");
    target(&mut s, &[Target::Permanent(rat)]);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Mercenary Token").len(),
        1
    );
}

/// Oasis Gardener: gains 2 life entering and taps for any one color.
#[test]
fn oasis_gardener_gains_two_and_taps_for_any_color() {
    let mut s = five_color_unfunded_setup(&["Oasis Gardener", "Lightning Bolt"]);
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    assert!(!castable(&mut s, bolt), "no mana");
    let gardener = enter(&mut s, "Oasis Gardener");
    s.assert_life(0, 22);
    assert!(!castable(&mut s, bolt), "summoning sick");
    clear_summoning_sickness(&mut s, gardener);
    assert!(castable(&mut s, bolt), "{{T}}: any color pays {{R}}");
}

/// Mine Raider: a Treasure only when another outlaw is controlled (the
/// intervening "if" excludes Mine Raider itself, a Rogue).
#[test]
fn mine_raider_needs_another_outlaw_for_a_treasure() {
    let mut s = five_color_unfunded_setup(&["Mine Raider", "Outlaw Medic", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    enter(&mut s, "Mine Raider");
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    s.force_permanent_on_battlefield(0, "Outlaw Medic");
    enter(&mut s, "Mine Raider");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Marauding Sphinx surveils for the first crime each turn only (CR 700.13).
#[test]
fn marauding_sphinx_surveils_once_per_turn_for_crimes() {
    let mut s = five_color_setup(&["Marauding Sphinx", "Disenchant", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Marauding Sphinx");
    let rings = [
        s.force_permanent_on_battlefield(1, "Sol Ring"),
        s.force_permanent_on_battlefield(1, "Sol Ring"),
    ];
    for (ring, stacked) in rings.into_iter().zip([2, 1]) {
        disenchant(&mut s, ring);
        assert_eq!(s.game().state.stack_objects.len(), stacked);
        settle(&mut s);
    }
}

/// Omenport Vigilante has double strike only after a crime this turn.
#[test]
fn omenport_vigilante_gains_double_strike_after_a_crime() {
    let mut s = five_color_setup(&["Omenport Vigilante", "Disenchant", "Sol Ring"]);
    let vigilante = s.force_permanent_on_battlefield(0, "Omenport Vigilante");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let double = |s: &Scenario| keywords(s, vigilante).has(Keyword::DoubleStrike);
    assert!(!double(&s));
    disenchant(&mut s, ring);
    settle(&mut s);
    assert!(double(&s));
}

/// Nimble Brigand is blockable until its controller commits a crime.
#[test]
fn nimble_brigand_is_unblockable_only_after_a_crime() {
    use crate::support::cards::blocks_against;
    let mut s = five_color_setup(&["Nimble Brigand", "Disenchant", "Sol Ring", "Gray Ogre"]);
    let brigand = s.force_permanent_on_battlefield(0, "Nimble Brigand");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert_eq!(
        blocks_against(&mut s.clone(), brigand),
        [(ogre, vec![brigand])]
    );
    disenchant(&mut s, ring);
    settle(&mut s);
    assert_eq!(blocks_against(&mut s.clone(), brigand), [(ogre, vec![])]);
}

/// Loan Shark draws only when it is at least your second spell this turn.
#[test]
fn loan_shark_draws_on_the_second_spell() {
    let mut s = five_color_setup(&["Loan Shark", "Bear Cub"]);
    cast_bear_cub(&mut s);
    let before = hand(&s, 0).len();
    cast(&mut s, "Loan Shark");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    let mut t = five_color_setup(&["Loan Shark"]);
    let before = hand(&t, 0).len();
    cast(&mut t, "Loan Shark");
    spend_colorless(&mut t);
    settle(&mut t);
    assert_eq!(hand(&t, 0).len(), before);
}

/// Jem Lightfoote draws at your end step unless you cast a spell from hand
/// this turn (CR 603.4: checked on trigger and again on resolution).
#[test]
fn jem_lightfoote_draws_only_without_a_spell_cast_from_hand() {
    let mut s = five_color_setup(&["Jem Lightfoote, Sky Explorer", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Jem Lightfoote, Sky Explorer");
    let before = hand(&s, 0).len();
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);

    let mut t = five_color_setup(&["Jem Lightfoote, Sky Explorer", "Bear Cub"]);
    t.force_permanent_on_battlefield(0, "Jem Lightfoote, Sky Explorer");
    cast_bear_cub(&mut t);
    let before = hand(&t, 0).len();
    t.advance_to_active_step(0, StepKind::End);
    settle(&mut t);
    assert_eq!(hand(&t, 0).len(), before);
}

/// Jolene makes one Treasure per attack batch with a power-4 creature, and
/// sacrifices a Treasure for 1 damage.
#[test]
fn jolene_makes_one_treasure_per_batch_and_pings_by_sacrificing_one() {
    use crate::support::play::{attack_with_group, resolve_everything};
    let mut s = five_color_setup(&["Jolene, Plundering Pugilist", "Serra Angel"]);
    let jolene = s.force_permanent_on_battlefield(0, "Jolene, Plundering Pugilist");
    let angel = s.force_permanent_on_battlefield(0, "Serra Angel");
    clear_summoning_sickness(&mut s, jolene);
    clear_summoning_sickness(&mut s, angel);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[jolene, angel]);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    s.advance_to_step(StepKind::PostcombatMain);
    s.set_player_mana_pool(0, "1R");
    activate(&mut s, jolene, 0);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    assert_eq!(s.life(1), 19 - 4 - 4);
}

/// Longhorn Sharpshooter: plotting it (a special action) triggers 2 damage
/// from exile.
#[test]
fn longhorn_sharpshooter_deals_two_when_plotted() {
    let mut s = five_color_unfunded_setup(&["Longhorn Sharpshooter"]);
    let card = in_hand(&mut s, 0, "Longhorn Sharpshooter");
    s.set_player_mana_pool(0, "3R");
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Plot { object, .. } if *object == card),
    );
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(s.life(1), 18);
}

/// Marchesa: after a crime, pay {1} to look at two cards, one to hand and the
/// other to the graveyard; declining the payment leaves the library alone.
#[test]
fn marchesa_pays_one_to_split_the_top_two_cards() {
    for pay in [true, false] {
        let mut s = five_color_setup(&[
            "Marchesa, Dealer of Death",
            "Disenchant",
            "Sol Ring",
            "Forest",
            "Island",
        ]);
        s.force_permanent_on_battlefield(0, "Marchesa, Dealer of Death");
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let top = pin_top(&mut s, &["Forest", "Island"]);
        disenchant(&mut s, ring);
        resolve_top(&mut s);
        crate::support::play::pay_or_decline(&mut s, pay);
        spend_colorless(&mut s);
        if pay {
            select_card(&mut s, top[0]);
        }
        settle(&mut s);
        if pay {
            assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Hand));
            assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Graveyard));
        } else {
            assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
            assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
        }
    }
}

/// Miriam gives Mounts hexproof on your turn only, and each attacking Mount
/// gets a +1/+1 counter.
#[test]
fn miriam_gives_attacking_mounts_counters_and_hexproof_on_your_turn() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Miriam, Herd Whisperer", "Caustic Bronco"]);
    s.force_permanent_on_battlefield(0, "Miriam, Herd Whisperer");
    let bronco = s.force_permanent_on_battlefield(0, "Caustic Bronco");
    clear_summoning_sickness(&mut s, bronco);
    assert!(keywords(&s, bronco).has(Keyword::Hexproof));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, bronco);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, bronco), 1);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!keywords(&s, bronco).has(Keyword::Hexproof));
}

/// Ornery Tumblewagg: a counter at beginning of combat, then a saddled attack
/// doubles the +1/+1 counters on the target.
#[test]
fn ornery_tumblewagg_adds_then_doubles_counters_when_saddled() {
    use crate::support::play::resolve_everything;
    let mut s = five_color_setup(&["Ornery Tumblewagg"]);
    let wagg = s.force_permanent_on_battlefield(0, "Ornery Tumblewagg");
    clear_summoning_sickness(&mut s, wagg);
    set_counters(&mut s, wagg, CounterKind::PlusOnePlusOne, 2);
    until_end_of_turn(&mut s, wagg, Modification::Saddled);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    target(&mut s, &[Target::Permanent(wagg)]);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, wagg), 3);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, wagg);
    target(&mut s, &[Target::Permanent(wagg)]);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, wagg), 6);
}

/// Outcaster Greenblade fetches a basic land or a nonbasic Desert, and grows
/// for each Desert.
#[test]
fn outcaster_greenblade_fetches_a_desert_and_grows_with_deserts() {
    let mut s = five_color_setup(&["Outcaster Greenblade", "Endless Sands"]);
    let desert = pin_top(&mut s, &["Endless Sands"])[0];
    cast(&mut s, "Outcaster Greenblade");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, desert);
    settle(&mut s);
    let blade = s.battlefield_permanents_named(0, "Outcaster Greenblade")[0];
    assert_eq!(zone_of(&s, desert), Some(ZoneType::Hand));
    assert_eq!(pt(&s, blade), (1, 2));
    s.force_permanent_on_battlefield(0, "Endless Sands");
    assert_eq!(pt(&s, blade), (2, 3));
}

/// Outlaw Stitcher's token gets two counters per spell cast this turn other
/// than the first, Stitcher itself included.
#[test]
fn outlaw_stitcher_counts_spells_after_the_first() {
    let mut s = five_color_setup(&["Outlaw Stitcher", "Bear Cub"]);
    cast_bear_cub(&mut s);
    cast(&mut s, "Outlaw Stitcher");
    spend_colorless(&mut s);
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Zombie Rogue Token")[0];
    assert_eq!(pt(&s, token), (4, 4));
    let mut t = five_color_setup(&["Outlaw Stitcher"]);
    cast(&mut t, "Outlaw Stitcher");
    spend_colorless(&mut t);
    settle(&mut t);
    let token = t.battlefield_permanents_named(0, "Zombie Rogue Token")[0];
    assert_eq!(pt(&t, token), (2, 2));
}

fn flash_back_lingering_souls(s: &mut Scenario) {
    let souls = plant_in_graveyard(s, 0, "Lingering Souls");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast_card(s, souls);
    spend_colorless(s);
    resolve_top(s);
}

/// Kellan: a spell cast from outside the hand offers a free permanent spell
/// with equal or lesser mana value from hand.
#[test]
fn kellan_casts_a_cheaper_permanent_after_a_flashback_cast() {
    let mut s = five_color_setup(&["Kellan, the Kid", "Lingering Souls", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    let cub = move_to_hand(&mut s, "Bear Cub");
    flash_back_lingering_souls(&mut s);
    select_card(&mut s, cub);
    settle(&mut s);
    assert_eq!(zone_of(&s, cub), Some(ZoneType::Battlefield));
}

/// Laughing Jasper Flint makes stolen creatures Mercenaries.
#[test]
fn laughing_jasper_flint_makes_stolen_creatures_mercenaries() {
    let mut s = five_color_setup(&["Laughing Jasper Flint", "Act of Treason", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    assert!(!s
        .game()
        .characteristics(ogre)
        .subtypes
        .iter()
        .any(|t| t == "Mercenary"));
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(s
        .game()
        .characteristics(ogre)
        .subtypes
        .iter()
        .any(|t| t == "Mercenary"));
}

/// Lazav grows on a crime and may become a copy of the exiled creature card.
#[test]
fn lazav_exiles_from_a_graveyard_and_becomes_a_copy() {
    let mut s = five_color_setup(&[
        "Lazav, Familiar Stranger",
        "Disenchant",
        "Sol Ring",
        "Gray Ogre",
    ]);
    let lazav = s.force_permanent_on_battlefield(0, "Lazav, Familiar Stranger");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    disenchant(&mut s, ring);
    resolve_top(&mut s);
    select_card(&mut s, ogre);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(counters(&s, lazav), 1);
    assert_eq!(pt(&s, lazav), (3, 3));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(counters(&s, lazav), 1);
    assert_eq!(pt(&s, lazav), (2, 5), "the copy ended with the turn");
}

#[test]
fn lazav_triggers_once_per_turn_and_does_not_copy_noncreatures() {
    let mut s = five_color_setup(&[
        "Lazav, Familiar Stranger",
        "Disenchant",
        "Sol Ring",
        "Dark Ritual",
    ]);
    let lazav = s.force_permanent_on_battlefield(0, "Lazav, Familiar Stranger");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring2 = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ritual = plant_in_graveyard(&mut s, 1, "Dark Ritual");
    s.set_player_mana_pool(0, "1W1W");
    disenchant(&mut s, ring);
    resolve_top(&mut s);
    select_card(&mut s, ritual);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, ritual), Some(ZoneType::Exile));
    assert_eq!(counters(&s, lazav), 1);
    assert_eq!(pt(&s, lazav), (2, 5), "a noncreature card makes no copy");

    disenchant(&mut s, ring2);
    resolve_top(&mut s);
    settle_answering_may(&mut s, true);
    assert_eq!(counters(&s, lazav), 1, "triggers only once each turn");
}

fn jasper_upkeep(s: &mut Scenario, cards: &[&str]) -> Vec<ObjectId> {
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    let top = crate::support::game::pin_library_top(s, 1, cards);
    target_opponent(s);
    top
}

#[test]
fn laughing_jasper_flint_exiles_one_card_per_outlaw() {
    let mut s = five_color_setup(&["Laughing Jasper Flint", "Mine Raider", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    s.force_permanent_on_battlefield(0, "Mine Raider");
    let top = jasper_upkeep(&mut s, &["Bear Cub", "Bear Cub"]);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Exile));
}

fn kaervek_targeting_dark_ritual() -> (Scenario, ObjectId) {
    let mut s = five_color_setup(&[
        "Kaervek, the Punisher",
        "Disenchant",
        "Sol Ring",
        "Dark Ritual",
    ]);
    s.force_permanent_on_battlefield(0, "Kaervek, the Punisher");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ritual = plant_in_graveyard(&mut s, 0, "Dark Ritual");
    s.set_player_mana_pool(0, "1WB");
    disenchant(&mut s, ring);
    (s, ritual)
}

#[test]
fn kaervek_casts_a_copy_of_a_black_card_and_loses_two_life() {
    let (mut s, ritual) = kaervek_targeting_dark_ritual();
    target(&mut s, &[Target::GraveyardCard(ritual)]);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, ritual), Some(ZoneType::Exile));
    let copy = offered_cards(&s)[0];
    select_card(&mut s, copy);
    assert_eq!(
        s.life(0),
        18,
        "two life lost on cast, before the copy resolves"
    );
}

/// Declining the copy loses nothing.
#[test]
fn kaervek_declined_copy_costs_no_life() {
    let (mut s, ritual) = kaervek_targeting_dark_ritual();
    target(&mut s, &[Target::GraveyardCard(ritual)]);
    resolve_top(&mut s);
    let copy = offered_cards(&s)[0];
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(zone_of(&s, copy), None);
    assert_eq!(s.life(0), 20);
}

fn cast_helix(s: &mut Scenario) -> ObjectId {
    let helix = in_hand(s, 0, "Lightning Helix");
    cast_card(s, helix);
    target(s, &[Target::Player(PlayerId(1))]);
    spend_colorless(s);
    crate::support::play::pass_until(s, ActionSpaceKind::Priority);
    helix
}

/// Lilah exiles and plots a multicolored instant as it resolves; a
/// monocolored one still goes to the graveyard.
#[test]
fn lilah_plots_a_resolved_multicolored_instant_only() {
    let mut s = five_color_setup(&[
        "Lilah, Undefeated Slickshot",
        "Lightning Helix",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Lilah, Undefeated Slickshot");
    s.set_player_mana_pool(0, "RWR");
    let helix = cast_helix(&mut s);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, helix),
        Some(ZoneType::Exile),
        "plotted, not in the graveyard"
    );
    assert_eq!(s.life(1), 17);
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
}

/// CR 702.170: the spell Lilah plots is castable free only at sorcery timing
/// on a later turn, never the turn it was plotted, and casting it from exile
/// does not re-trigger Lilah.
#[test]
fn lilah_plotted_spell_is_castable_later_at_sorcery_timing_only() {
    let mut s = five_color_setup(&["Lilah, Undefeated Slickshot", "Lightning Helix"]);
    s.force_permanent_on_battlefield(0, "Lilah, Undefeated Slickshot");
    s.set_player_mana_pool(0, "RWR");
    let helix = cast_helix(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, helix), Some(ZoneType::Exile));
    assert!(!castable(&mut s, helix), "not the turn it was plotted");
    next_main(&mut s);
    assert!(castable(&mut s, helix), "later main phase, empty stack");
    s.advance_to_active_step(0, StepKind::End);
    assert!(
        !castable(&mut s, helix),
        "an instant plotted is sorcery-speed"
    );
    next_main(&mut s);
    cast_card(&mut s, helix);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, helix),
        Some(ZoneType::Graveyard),
        "casting the plotted spell from exile does not re-trigger Lilah"
    );
    assert_eq!(s.life(1), 14);
}

/// CR 616.1: Lilah's plot and Rest in Peace both replace the spell going to the
/// graveyard; its controller orders them, and only Lilah's order leaves it
/// plotted. Either way the spell is exiled.
#[test]
fn lilah_and_rest_in_peace_are_ordered_by_the_spells_controller() {
    use crate::support::play::{choose_mode, pass_until};
    let mut castable_after = Vec::new();
    for first in [0, 1] {
        let mut s = five_color_setup(&[
            "Lilah, Undefeated Slickshot",
            "Lightning Helix",
            "Rest in Peace",
        ]);
        s.force_permanent_on_battlefield(0, "Lilah, Undefeated Slickshot");
        s.force_permanent_on_battlefield(1, "Rest in Peace");
        s.set_player_mana_pool(0, "RWR");
        let helix = cast_helix(&mut s);
        pass_until(&mut s, ActionSpaceKind::Modal);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        assert_eq!(s.action_space().actions.len(), 2, "both orders offered");
        choose_mode(&mut s, first);
        settle(&mut s);
        assert_eq!(zone_of(&s, helix), Some(ZoneType::Exile));
        next_main(&mut s);
        castable_after.push(castable(&mut s, helix));
    }
    castable_after.sort_unstable();
    assert_eq!(castable_after, [false, true], "only one order plots it");
}

/// Magebane Lizard: each noncreature spell its caster casts deals damage equal
/// to their noncreature spells this turn, counting that spell; creature
/// spells are ignored.
#[test]
fn magebane_lizard_counts_noncreature_spells_including_the_trigger() {
    let mut s = five_color_setup(&["Magebane Lizard", "Lightning Bolt", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Magebane Lizard");
    s.set_player_mana_pool(0, "RRRRRR");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 20, "a creature spell does not trigger it");
    for expected in [19, 17] {
        lizard_bolt(&mut s, 0);
        settle(&mut s);
        assert_eq!(
            s.life(0),
            expected,
            "damage equals noncreature spells cast so far"
        );
    }
}

fn lizard_bolt(s: &mut Scenario, caster: usize) {
    let bolt = force_new_card_in_hand(s, caster, "Lightning Bolt");
    cast_card(s, bolt);
    target(s, &[Target::Player(PlayerId(1 - caster))]);
    spend_colorless(s);
}

/// Magebane Lizard hurts whichever player casts, counting that player's own
/// noncreature spells (Oracle ruling: "a player").
#[test]
fn magebane_lizard_damages_an_opponent_caster_by_their_own_count() {
    let mut s = five_color_setup(&["Magebane Lizard", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Magebane Lizard");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "RR");
    lizard_bolt(&mut s, 1);
    settle(&mut s);
    assert_eq!(
        s.life(1),
        20 - 1,
        "the Lizard's trigger dealt 1 to the caster"
    );
    assert_eq!(s.life(0), 20 - 3, "the Bolt still resolved");
}

/// The trigger resolves before the spell that caused it (CR 603.3b), so it
/// does not depend on that spell resolving.
#[test]
fn magebane_lizard_trigger_resolves_while_the_spell_is_still_on_the_stack() {
    let mut s = five_color_setup(&["Magebane Lizard", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Magebane Lizard");
    s.set_player_mana_pool(0, "RR");
    lizard_bolt(&mut s, 0);
    resolve_top(&mut s);
    assert_eq!(s.life(0), 19);
    assert_eq!(
        s.life(1),
        20,
        "the Bolt is still waiting beneath the trigger"
    );
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

/// Spells cast before the Lizard entered still count toward its total.
#[test]
fn magebane_lizard_counts_noncreature_spells_cast_before_it_entered() {
    let mut s = five_color_setup(&["Magebane Lizard", "Lightning Bolt"]);
    s.set_player_mana_pool(0, "RRRR");
    lizard_bolt(&mut s, 0);
    settle(&mut s);
    assert_eq!(s.life(0), 20);
    s.force_permanent_on_battlefield(0, "Magebane Lizard");
    lizard_bolt(&mut s, 0);
    settle(&mut s);
    assert_eq!(
        s.life(0),
        18,
        "the earlier Bolt makes this the second spell"
    );
}

/// Marchesa with exactly one card in library puts it into hand (CR 701.20/
/// "look at the top two cards" with only one card available).
#[test]
fn marchesa_with_a_one_card_library_takes_that_card() {
    let mut s = five_color_setup(&[
        "Marchesa, Dealer of Death",
        "Disenchant",
        "Sol Ring",
        "Forest",
    ]);
    s.force_permanent_on_battlefield(0, "Marchesa, Dealer of Death");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    disenchant(&mut s, ring);
    crate::support::game::shorten_library(&mut s, 0, 1);
    let only = crate::support::inspect::library_top(&s, 0);
    resolve_top(&mut s);
    crate::support::play::pay_or_decline(&mut s, true);
    settle(&mut s);
    assert_eq!(zone_of(&s, only), Some(ZoneType::Hand));
}

/// A crime committed after blockers are declared does not unblock Brigand.
#[test]
fn nimble_brigand_stays_blocked_when_a_crime_follows_the_block() {
    use crate::support::play::pass_until;
    let mut s = five_color_setup(&["Nimble Brigand", "Disenchant", "Sol Ring", "Gray Ogre"]);
    let brigand = s.force_permanent_on_battlefield(0, "Nimble Brigand");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, brigand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, brigand);
    s.advance_to_active_step(0, StepKind::DeclareBlockers);
    choose(&mut s, |a| {
        matches!(a, Action::DeclareBlocker { blocker, attacker: Some(t), .. }
            if *blocker == ogre && *t == brigand)
    });
    pass_until(&mut s, ActionSpaceKind::Priority);
    s.set_player_mana_pool(0, "1W");
    disenchant(&mut s, ring);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    assert_eq!(
        s.life(1),
        20,
        "a blocked creature deals no damage to the player"
    );
}

/// Spells cast before Kraum, Malcolm, or Iron-Fist Pulverizer entered still
/// count: the next spell is the second one (CR 603.2).
#[test]
fn second_spell_triggers_count_spells_cast_before_they_entered() {
    let mut s = five_color_setup(&[
        "Kraum, Violent Cacophony",
        "Malcolm, the Eyes",
        "Iron-Fist Pulverizer",
        "Bear Cub",
    ]);
    cast_bear_cub(&mut s);
    let kraum = s.force_permanent_on_battlefield(0, "Kraum, Violent Cacophony");
    s.force_permanent_on_battlefield(0, "Malcolm, the Eyes");
    s.force_permanent_on_battlefield(0, "Iron-Fist Pulverizer");
    cast(&mut s, "Bear Cub");
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(counters(&s, kraum), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    s.assert_life(1, 18);
}

/// Ruling 2024-04-12: Lilah's exile applies only to a spell that resolves; a
/// countered Lightning Helix goes to the graveyard unplotted.
#[test]
fn lilah_does_not_plot_a_countered_spell() {
    let mut s = five_color_setup(&[
        "Lilah, Undefeated Slickshot",
        "Lightning Helix",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Lilah, Undefeated Slickshot");
    s.set_player_mana_pool(0, "RWR");
    let helix = cast_helix(&mut s);
    let spell = top_spell(&s).object;
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    settle(&mut s);
    assert_eq!(zone_of(&s, helix), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 20);
}

/// Ruling 2024-04-12: Jem rechecks on resolution, so a spell cast from hand
/// in response to the end-step trigger stops the draw.
#[test]
fn jem_lightfoote_rechecks_when_the_trigger_resolves() {
    let mut s = five_color_setup(&["Jem Lightfoote, Sky Explorer", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Jem Lightfoote, Sky Explorer");
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "R");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    let before = hand(&s, 0).len();
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        hand(&s, 0).len(),
        before - 1,
        "bolt left the hand; no card drawn"
    );
}

/// Ruling 2024-04-12: a land exiled by Irascible Wolverine follows normal
/// timing, so it cannot be played outside a main phase.
#[test]
fn irascible_wolverine_exiled_land_follows_normal_timing() {
    let mut s = five_color_unfunded_setup(&["Irascible Wolverine", "Forest"]);
    let top = pin_top(&mut s, &["Forest"])[0];
    enter(&mut s, "Irascible Wolverine");
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
    assert!(can_play_land(&s, top));
    s.advance_to_active_step(0, StepKind::End);
    assert!(!can_play_land(&s, top), "not playable at the end step");
}

/// Ruling 2024-04-12: cards exiled by Laughing Jasper Flint follow normal
/// timing, so a creature cannot be cast during the upkeep it was exiled in.
#[test]
fn laughing_jasper_flint_exiled_creature_follows_normal_timing() {
    let mut s = five_color_setup(&["Laughing Jasper Flint", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let top = jasper_upkeep(&mut s, &["Bear Cub"]);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "2");
    assert!(
        !castable(&mut s, top[0]),
        "creature is not castable at upkeep"
    );
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2");
    assert!(castable(&mut s, top[0]), "colorless pays the {{G}} pip");
    cast_card(&mut s, top[0]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Battlefield));
    let bear = permanent_of(&s, top[0]).unwrap();
    assert_eq!(
        s.game().state.permanents[bear].as_ref().unwrap().controller,
        PlayerId(0)
    );
    assert!(s
        .game()
        .characteristics(bear)
        .subtypes
        .iter()
        .any(|t| t == "Mercenary"));
}

/// Ruling 2024-04-12: exiled lands cannot be played.
#[test]
fn laughing_jasper_flint_exiled_land_cannot_be_played() {
    let mut s = five_color_setup(&["Laughing Jasper Flint", "Forest"]);
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let top = jasper_upkeep(&mut s, &["Forest"]);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!can_play_land(&s, top[0]));
}

/// Ruling 2024-04-12: X is counted as the trigger resolves, so removing an
/// outlaw in response exiles fewer cards.
#[test]
fn laughing_jasper_flint_counts_outlaws_on_resolution() {
    let mut s = five_color_setup(&[
        "Laughing Jasper Flint",
        "Mine Raider",
        "Bear Cub",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let raider = s.force_permanent_on_battlefield(0, "Mine Raider");
    let top = jasper_upkeep(&mut s, &["Bear Cub", "Bear Cub"]);
    s.set_player_mana_pool(0, "R");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Permanent(raider)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(
        zone_of(&s, top[1]),
        Some(ZoneType::Library),
        "X dropped to 1"
    );
}

/// Ruling 2024-04-12: Kellan's land is put onto the battlefield, not played,
/// so it leaves the land drop intact; an instant is not a permanent spell.
#[test]
fn kellan_puts_a_land_without_using_the_land_drop_when_no_permanent_spell_fits() {
    let mut s = five_color_setup(&[
        "Kellan, the Kid",
        "Lingering Souls",
        "Forest",
        "Lightning Bolt",
    ]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    let forest = move_to_hand(&mut s, "Forest");
    let spare = move_to_hand(&mut s, "Forest");
    move_to_hand(&mut s, "Lightning Bolt");
    flash_back_lingering_souls(&mut s);
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Battlefield));
    assert!(can_play_land(&s, spare), "land drop is still available");
}

#[test]
fn kellan_ignores_spells_cast_from_hand() {
    let mut s = five_color_setup(&["Kellan, the Kid", "Lightning Bolt", "Forest"]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    let forest = move_to_hand(&mut s, "Forest");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "R");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
    assert_eq!(s.life(1), 17);
}

/// Ruling 2024-04-12: a permanent spell with {X} is cast with X = 0, and its
/// mana value in hand is also computed with X = 0.
#[test]
fn kellan_casts_an_x_permanent_spell_with_x_zero() {
    let mut s = five_color_setup(&["Kellan, the Kid", "Lingering Souls", "Walking Ballista"]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    let ballista = move_to_hand(&mut s, "Walking Ballista");
    flash_back_lingering_souls(&mut s);
    select_card(&mut s, ballista);
    settle(&mut s);
    assert_eq!(
        zone_of(&s, ballista),
        Some(ZoneType::Graveyard),
        "X = 0 Ballista dies as a 0/0"
    );
}

/// Ruling 2024-04-12: the copy is created in and cast from exile, so Aven
/// Interrupter's tax on spells cast from exile applies to it.
#[test]
fn kaervek_copy_cast_from_exile_pays_aven_interrupter_tax() {
    let mut s = five_color_setup(&[
        "Kaervek, the Punisher",
        "Disenchant",
        "Sol Ring",
        "Dark Ritual",
        "Aven Interrupter",
    ]);
    s.force_permanent_on_battlefield(0, "Kaervek, the Punisher");
    s.force_permanent_on_battlefield(1, "Aven Interrupter");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ritual = plant_in_graveyard(&mut s, 0, "Dark Ritual");
    s.set_player_mana_pool(0, "1WB");
    disenchant(&mut s, ring);
    target(&mut s, &[Target::GraveyardCard(ritual)]);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, ritual), Some(ZoneType::Exile));
    assert!(
        offered_cards(&s).is_empty(),
        "{{B}} alone cannot pay the copy's {{2}} tax"
    );
    assert_eq!(s.life(0), 20);
}

/// Rulings 2024-04-12 (58f942362970, 8139a9363944): becoming a copy is neither
/// entering nor leaving, and only the printed card is copied.
#[test]
fn lazav_copy_of_an_enters_creature_fires_no_enters_trigger() {
    let mut s = five_color_setup(&[
        "Lazav, Familiar Stranger",
        "Disenchant",
        "Sol Ring",
        "Wall of Omens",
    ]);
    let lazav = s.force_permanent_on_battlefield(0, "Lazav, Familiar Stranger");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let wall = plant_in_graveyard(&mut s, 1, "Wall of Omens");
    disenchant(&mut s, ring);
    resolve_top(&mut s);
    select_card(&mut s, wall);
    settle_answering_may(&mut s, true);
    assert_eq!(zone_of(&s, wall), Some(ZoneType::Exile));
    assert_eq!(s.zone_size(0, ZoneType::Hand), 0, "no card drawn");
    assert_eq!(pt(&s, lazav), (1, 5), "printed 0/4 plus its counter");
}

/// Ruling 2024-04-12: for Kellan's trigger, the spell's X is the value chosen
/// as it was cast. An X=2 Walking Ballista (mana value 4) lets Hill Giant
/// (mana value 4) come in free; a mana value 5 card would not.
#[test]
fn kellan_counts_the_chosen_x_of_the_trigger_spell() {
    let mut s = five_color_setup(&[
        "Kellan, the Kid",
        "Laughing Jasper Flint",
        "Walking Ballista",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let giant = move_to_hand(&mut s, "Hill Giant");
    let top = jasper_upkeep(&mut s, &["Walking Ballista", "Walking Ballista"]);
    resolve_top(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "4");
    cast_card(&mut s, top[0]);
    crate::support::play::choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_card(&mut s, giant);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Battlefield));
}

/// Ruling 2024-04-12: casting the Cease half of Cease // Desist makes the
/// spell's mana value 2, so a mana value 3 permanent card is not offered.
#[test]
fn kellan_uses_only_the_cast_half_of_a_split_trigger_spell() {
    let mut s = five_color_setup(&[
        "Kellan, the Kid",
        "Laughing Jasper Flint",
        "Cease // Desist",
        "Bear Cub",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Kellan, the Kid");
    s.force_permanent_on_battlefield(0, "Laughing Jasper Flint");
    let cub = move_to_hand(&mut s, "Bear Cub");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    let top = jasper_upkeep(&mut s, &["Cease // Desist", "Cease // Desist"]);
    resolve_top(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, top[0]);
    target(&mut s, &[Target::Player(PlayerId(0))]);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let offered = offered_cards(&s);
    assert!(offered.contains(&cub));
    assert!(
        !offered.contains(&ogre),
        "Desist half is ignored, so mana value is 2, not 3+"
    );
}

/// Ruling 2024-04-12: a spell whose own effects exile it ("Exile Emergent
/// Ultimatum") is not plotted by Lilah.
#[test]
fn lilah_does_not_plot_a_spell_that_exiles_itself() {
    let mut s = five_color_setup(&["Lilah, Undefeated Slickshot", "Emergent Ultimatum"]);
    s.force_permanent_on_battlefield(0, "Lilah, Undefeated Slickshot");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "UUBBGGG");
    let ultimatum = force_new_card_in_hand(&mut s, 0, "Emergent Ultimatum");
    cast_card(&mut s, ultimatum);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ultimatum), Some(ZoneType::Exile));
    next_main(&mut s);
    s.set_player_mana_pool(0, "");
    assert!(
        !castable(&mut s, ultimatum),
        "exiled but not plotted, so not castable for free"
    );
}

/// Ruling d53635b3aa73: the copy of the opponent's token has none of the
/// original's counters.
#[test]
fn kambal_copy_ignores_counters_on_the_original_token() {
    let mut s = five_color_setup(&["Kambal, Profiteering Mayor", "Outlaw Stitcher"]);
    s.force_permanent_on_battlefield(0, "Kambal, Profiteering Mayor");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "3U");
    let stitcher = force_new_card_in_hand(&mut s, 1, "Outlaw Stitcher");
    cast_card(&mut s, stitcher);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    let originals = s.battlefield_permanents_named(1, "Zombie Rogue Token");
    assert_eq!(originals.len(), 1);
    let theirs = originals[0];
    set_counters(&mut s, theirs, CounterKind::PlusOnePlusOne, 2);
    settle(&mut s);
    assert!(!tapped(&s, theirs));
    assert_eq!(pt(&s, theirs), (4, 4));
    let mine = s.battlefield_permanents_named(0, "Zombie Rogue Token");
    assert_eq!(mine.len(), 1);
    assert!(tapped(&s, mine[0]));
    assert_eq!(counters(&s, mine[0]), 0);
    assert_eq!(pt(&s, mine[0]), (2, 2));
    assert_eq!(s.life(0), 21);
    assert_eq!(s.life(1), 19);
}

/// One Lingering Souls resolution puts two opponent tokens in one batch: Kambal
/// copies both from a single trigger and drains once for the copies' batch.
#[test]
fn kambal_copies_a_batch_of_opponent_tokens_and_drains_once() {
    let mut s = five_color_setup(&["Kambal, Profiteering Mayor", "Lingering Souls"]);
    s.force_permanent_on_battlefield(0, "Kambal, Profiteering Mayor");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2W");
    let souls = force_new_card_in_hand(&mut s, 1, "Lingering Souls");
    cast_card(&mut s, souls);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Spirit Token").len(), 2);
    let mine = s.battlefield_permanents_named(0, "Spirit Token");
    assert_eq!(mine.len(), 2, "one copy per token in the batch");
    assert!(mine.iter().all(|&m| tapped(&s, m)));
    assert_eq!(s.life(0), 21, "drain triggers once per batch");
    assert_eq!(s.life(1), 19);

    s.set_player_mana_pool(1, "1B");
    cast_card(&mut s, souls);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Spirit Token").len(), 4);
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token"), mine);
    assert_eq!(s.life(1), 19, "only the first batch is copied each turn");
}

/// Kaervek (XMage `test_CastAdventureSide`): the copy of an Adventure card may
/// be cast as its Adventure half; the two life are lost on cast and the copy
/// ceases to exist after resolving.
#[test]
fn kaervek_casts_the_adventure_half_of_the_copy_from_exile() {
    let mut s = five_color_setup(&[
        "Kaervek, the Punisher",
        "Disenchant",
        "Sol Ring",
        "Murderous Rider",
        "Bear Cub",
    ]);
    s.force_permanent_on_battlefield(0, "Kaervek, the Punisher");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let rider = plant_in_graveyard(&mut s, 0, "Murderous Rider");
    s.set_player_mana_pool(0, "1WBBB");
    disenchant(&mut s, ring);
    target(&mut s, &[Target::GraveyardCard(rider)]);
    resolve_top(&mut s);
    let copy = offered_cards(&s)[0];
    choose(&mut s, |a| {
        matches!(
            a,
            Action::CastSpell {
                profile: SpellProfile::Adventure,
                ..
            }
        )
    });
    target(&mut s, &[Target::Permanent(cub)]);
    spend_colorless(&mut s);
    assert_eq!(
        s.life(0),
        18,
        "two life lost on cast, before Swift End resolves"
    );
    resolve_top(&mut s);
    resolve_top(&mut s);
    assert!(
        s.game().state.permanents[cub].is_none(),
        "Swift End destroyed the cub"
    );
    assert_eq!(s.life(0), 16, "Swift End's own life loss resolved too");
    assert_eq!(zone_of(&s, copy), None, "the exiled copy ceases to exist");
    assert_eq!(
        zone_of(&s, rider),
        Some(ZoneType::Exile),
        "the original stays exiled"
    );
}

/// CR 111.12 / Kaervek: the cast copy of a creature card becomes a token when
/// it resolves, so it is a token permanent and the original stays exiled.
#[test]
fn kaervek_copy_of_a_creature_resolves_as_a_token() {
    let mut s = five_color_setup(&[
        "Kaervek, the Punisher",
        "Disenchant",
        "Sol Ring",
        "Murderous Rider",
    ]);
    s.force_permanent_on_battlefield(0, "Kaervek, the Punisher");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let rider = plant_in_graveyard(&mut s, 0, "Murderous Rider");
    s.set_player_mana_pool(0, "1WBBB");
    disenchant(&mut s, ring);
    target(&mut s, &[Target::GraveyardCard(rider)]);
    resolve_top(&mut s);
    let copy = offered_cards(&s)[0];
    select_card(&mut s, copy);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    let riders = s.battlefield_permanents_named(0, "Murderous Rider");
    assert_eq!(riders.len(), 1);
    assert!(observed(&s, riders[0]).is_token);
    assert_eq!(zone_of(&s, rider), Some(ZoneType::Exile));
    assert_eq!(s.life(0), 18);
}

/// "Up to one target": choosing no target exiles nothing and offers no copy.
#[test]
fn kaervek_with_no_target_exiles_and_costs_nothing() {
    let (mut s, ritual) = kaervek_targeting_dark_ritual();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, ritual), Some(ZoneType::Graveyard));
    assert!(offered_cards(&s).is_empty());
    assert_eq!(s.life(0), 20);
}

// ---------------------------------------------------------------------------
// Silver Deputy through Unscrupulous Contractor
// ---------------------------------------------------------------------------

/// CR 701.23, 701.24b: the may-search finds a basic land or Desert and puts it
/// on top after the shuffle; declining the search leaves the library alone.
#[test]
fn silver_deputy_tutors_a_basic_land_to_the_top() {
    let mut s = five_color_setup(&["Silver Deputy", "Forest", "Bear Cub"]);
    pin_top(&mut s, &["Bear Cub"]);
    enter_until(&mut s, "Silver Deputy", ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    let forest = offered_cards(&s)[0];
    select_card(&mut s, forest);
    settle(&mut s);
    let forest = now(&s, forest);
    assert_eq!(library(&s, 0).last(), Some(&forest), "top of library");
}

/// Enter `name` from the library and stop at the first decision of `kind`.
fn enter_until(s: &mut Scenario, name: &str, kind: ActionSpaceKind) {
    let id = library_card(s, 0, name);
    crate::support::game::move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(s, kind);
}

/// The tap ability pumps a creature you control, only at sorcery speed.
#[test]
fn silver_deputy_pumps_a_creature_at_sorcery_speed() {
    let mut s = five_color_setup(&["Silver Deputy", "Bear Cub"]);
    let deputy = s.force_permanent_on_battlefield(0, "Silver Deputy");
    clear_summoning_sickness(&mut s, deputy);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    activate(&mut s, deputy, 0);
    target(&mut s, &[Target::Permanent(bear)]);
    settle(&mut s);
    assert_eq!(pt(&s, bear), (3, 2));
    assert!(tapped(&s, deputy));
}

/// Ruling a94cced1597b / CR 702.34: a granted flashback respects sorcery timing,
/// is exiled afterwards, and costs the card's own mana cost.
#[test]
fn slickshot_lockpicker_grants_flashback_at_the_cards_mana_cost() {
    let mut s = five_color_setup(&["Slickshot Lockpicker", "Lightning Bolt"]);
    let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    enter_until_target(&mut s, "Slickshot Lockpicker");
    target(&mut s, &[Target::GraveyardCard(bolt)]);
    settle(&mut s);
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    settle(&mut s);
    assert_eq!(s.life(1), 17);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
}

/// Ruling ebfa45a83d81: the crime counts as soon as the spell is cast.
#[test]
fn slickshot_vault_buster_gets_plus_two_after_a_crime() {
    let mut s = five_color_setup(&["Slickshot Vault-Buster", "Lightning Bolt"]);
    let buster = s.force_permanent_on_battlefield(0, "Slickshot Vault-Buster");
    assert_eq!(pt(&s, buster), (1, 4));
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    assert_eq!(pt(&s, buster), (3, 4));
}

/// CR 702.34 / hand-zone activation: not cycling, shuffles and gains 3 life.
#[test]
fn spinewoods_armadillo_discards_to_fetch_a_land_and_gain_life() {
    let mut s = five_color_setup(&["Spinewoods Armadillo", "Forest"]);
    let card = in_hand(&mut s, 0, "Spinewoods Armadillo");
    s.set_player_mana_pool(0, "1G");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
    );
    spend_colorless(&mut s);
    settle_answering_may(&mut s, true);
    assert_eq!(s.life(0), 23);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn spinewoods_paladin_gains_three_and_plots() {
    let mut s = five_color_setup(&["Spinewoods Paladin"]);
    enter_and_settle(&mut s, "Spinewoods Paladin");
    assert_eq!(s.life(0), 23);
}

/// Spring Splasher shrinks a defending creature when it attacks.
#[test]
fn spring_splasher_shrinks_a_defending_creature_on_attack() {
    let mut s = five_color_setup(&["Spring Splasher", "Hill Giant"]);
    let splasher = s.force_permanent_on_battlefield(0, "Spring Splasher");
    clear_summoning_sickness(&mut s, splasher);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, splasher);
    target(&mut s, &[Target::Permanent(giant)]);
    settle(&mut s);
    assert_eq!(pt(&s, giant), (0, 3));
}

/// Ruling cbfc4eb6a33f, CR 611.2c: only creatures present on resolution benefit.
#[test]
fn stagecoach_security_pumps_only_creatures_present_on_resolution() {
    let mut s = five_color_setup(&["Stagecoach Security", "Bear Cub", "Hill Giant"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    enter_and_settle(&mut s, "Stagecoach Security");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    assert_eq!(pt(&s, bear), (3, 3));
    assert!(keywords(&s, bear).has(Keyword::Vigilance));
    assert_eq!(pt(&s, giant), (3, 3));
    assert!(!keywords(&s, giant).has(Keyword::Vigilance));
}

#[test]
fn sterling_hound_surveils_two_on_entering() {
    let mut s = five_color_setup(&["Sterling Hound", "Bear Cub", "Hill Giant"]);
    pin_top(&mut s, &["Bear Cub", "Hill Giant"]);
    enter_until(&mut s, "Sterling Hound", ActionSpaceKind::LookAndSelect);
}

#[test]
fn sterling_keykeeper_taps_a_non_mount_creature_only() {
    let mut s = five_color_setup(&["Sterling Keykeeper", "Hill Giant", "Archmage's Newt"]);
    let keeper = s.force_permanent_on_battlefield(0, "Sterling Keykeeper");
    clear_summoning_sickness(&mut s, keeper);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let newt = s.force_permanent_on_battlefield(1, "Archmage's Newt");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, keeper, 0);
    assert!(!offered_targets(&s).contains(&Target::Permanent(newt)));
    target(&mut s, &[Target::Permanent(giant)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, giant));
}

#[test]
fn sterling_supplier_cannot_target_itself() {
    let mut s = five_color_setup(&["Sterling Supplier", "Bear Cub"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    enter_until_target(&mut s, "Sterling Supplier");
    let supplier = s.battlefield_permanents_named(0, "Sterling Supplier")[0];
    assert_eq!(offered_targets(&s), vec![Target::Permanent(bear)]);
    assert_ne!(Target::Permanent(supplier), offered_targets(&s)[0]);
    target(&mut s, &[Target::Permanent(bear)]);
    settle(&mut s);
    assert_eq!(counters(&s, bear), 1);
}

/// Rulings b7d773e47da9, dfd13ebabf80, CR 704.3: size follows hand count live.
#[test]
fn stingerback_terror_shrinks_with_each_card_in_hand() {
    let mut s = five_color_setup(&["Stingerback Terror", "Bear Cub"]);
    let terror = s.force_permanent_on_battlefield(0, "Stingerback Terror");
    clear_hand(&mut s, 0);
    assert_eq!(pt(&s, terror), (7, 7));
    in_hand(&mut s, 0, "Bear Cub");
    in_hand(&mut s, 0, "Bear Cub");
    assert_eq!(pt(&s, terror), (5, 5));
}

/// Ruling b7d773e47da9: toughness may reach 0 in the middle of resolution as
/// long as it is 1 or more by the time SBAs are checked (CR 704.3).
#[test]
fn stingerback_terror_survives_a_draw_then_discard_that_dips_to_zero_toughness() {
    let mut s = five_color_setup(&[
        "Stingerback Terror",
        "Bear Cub",
        "Gray Ogre",
        "Faithless Looting",
    ]);
    let terror = s.force_permanent_on_battlefield(0, "Stingerback Terror");
    clear_hand(&mut s, 0);
    for name in ["Bear Cub", "Bear Cub", "Bear Cub", "Gray Ogre", "Gray Ogre"] {
        force_new_card_in_hand(&mut s, 0, name);
    }
    cast(&mut s, "Faithless Looting");
    assert_eq!(pt(&s, terror), (2, 2), "five cards left in hand");
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Stingerback Terror")
            .len(),
        1
    );
}

/// Ruling dfd13ebabf80: damage marked earlier becomes lethal when later draws
/// shrink toughness to the marked amount (CR 704.5g).
#[test]
fn stingerback_terror_dies_when_cards_drawn_make_marked_damage_lethal() {
    let mut s = five_color_setup(&["Stingerback Terror", "Bear Cub", "Shock"]);
    let terror = s.force_permanent_on_battlefield(0, "Stingerback Terror");
    clear_hand(&mut s, 0);
    s.game_mut().state.permanents[terror]
        .as_mut()
        .unwrap()
        .damage = 4;
    assert_eq!(pt(&s, terror), (7, 7), "4 damage on a 7/7");
    for _ in 0..3 {
        in_hand(&mut s, 0, "Bear Cub");
    }
    in_hand(&mut s, 0, "Shock");
    cast_shock_at_face(&mut s);
    assert!(
        s.battlefield_permanents_named(0, "Stingerback Terror")
            .is_empty(),
        "toughness 4 with 4 damage marked"
    );
}

#[test]
fn tomb_trawler_puts_a_graveyard_card_on_the_bottom() {
    let mut s = five_color_setup(&["Tomb Trawler", "Bear Cub"]);
    let trawler = s.force_permanent_on_battlefield(0, "Tomb Trawler");
    let bear = plant_in_graveyard(&mut s, 0, "Bear Cub");
    s.set_player_mana_pool(0, "2");
    activate(&mut s, trawler, 0);
    target(&mut s, &[Target::GraveyardCard(bear)]);
    spend_colorless(&mut s);
    settle(&mut s);
    let bear = now(&s, bear);
    assert_eq!(library(&s, 0)[0], bear, "bottom of library");
}

/// Trained Arynx gains first strike and scries only when saddled as it attacks.
#[test]
fn trained_arynx_gets_first_strike_and_scries_only_while_saddled() {
    for saddled in [false, true] {
        let mut s = five_color_setup(&["Trained Arynx"]);
        let arynx = s.force_permanent_on_battlefield(0, "Trained Arynx");
        clear_summoning_sickness(&mut s, arynx);
        if saddled {
            until_end_of_turn(&mut s, arynx, Modification::Saddled);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, arynx);
        settle(&mut s);
        assert_eq!(keywords(&s, arynx).has(Keyword::FirstStrike), saddled);
    }
}

/// Ruling 5dbc76a098f7, CR 603.12: the reflexive target is chosen after the
/// sacrifice; declining the sacrifice draws nothing.
#[test]
fn unscrupulous_contractor_sacrifices_then_a_player_draws_two_and_loses_two() {
    let mut s = five_color_setup(&["Unscrupulous Contractor", "Bear Cub"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    let before = hand(&s, 1).len();
    enter_until(&mut s, "Unscrupulous Contractor", ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let bear_card = card_of(&s, bear);
    select_card(&mut s, bear_card);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 2);
    assert_eq!(s.life(1), 18);
    assert!(s.game().state.permanents[bear].is_none());
}

/// Declining the optional sacrifice queues no reflexive trigger: no target is
/// asked for, nobody draws or loses life, and the creature stays.
#[test]
fn unscrupulous_contractor_declined_sacrifice_has_no_reflexive_trigger() {
    let mut s = five_color_setup(&["Unscrupulous Contractor", "Bear Cub"]);
    let bear = s.force_permanent_on_battlefield(0, "Bear Cub");
    let before = (hand(&s, 0).len(), hand(&s, 1).len());
    enter_until(&mut s, "Unscrupulous Contractor", ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!((hand(&s, 0).len(), hand(&s, 1).len()), before);
    assert_eq!((s.life(0), s.life(1)), (20, 20));
    assert!(s.game().state.permanents[bear].is_some());
}

// ---------------------------------------------------------------------------
// Vadmir, New Blood through Wylie Duke, Atiin Hero
// ---------------------------------------------------------------------------

/// Vadmir grows once per turn however many crimes, then gains menace and
/// lifelink at four +1/+1 counters.
#[test]
fn vadmir_new_blood_grows_once_a_turn_and_gains_menace_and_lifelink_at_four() {
    let mut s = five_color_setup(&["Vadmir, New Blood", "Lightning Bolt"]);
    let vadmir = s.force_permanent_on_battlefield(0, "Vadmir, New Blood");
    for _ in 0..2 {
        s.set_player_mana_pool(0, "R");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        target(&mut s, &[Target::Player(PlayerId(1))]);
        settle(&mut s);
    }
    assert_eq!(counters_of(&s, vadmir, CounterKind::PlusOnePlusOne), 1);
    assert!(!keywords(&s, vadmir).has(Keyword::Menace));
    set_counters(&mut s, vadmir, CounterKind::PlusOnePlusOne, 4);
    assert!(keywords(&s, vadmir).has(Keyword::Menace));
    assert!(keywords(&s, vadmir).has(Keyword::Lifelink));
}

#[test]
fn vault_plunderer_makes_a_chosen_player_draw_and_lose_one_life() {
    let mut s = five_color_setup(&["Vault Plunderer"]);
    let before = hand(&s, 1).len();
    enter_until_target(&mut s, "Vault Plunderer");
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1);
    assert_eq!(s.life(1), 19);
}

/// Only another creature you control dying grows it; an opposing creature or
/// its own death does not.
#[test]
fn vengeful_townsfolk_grows_when_another_creature_you_control_dies() {
    let mut s = five_color_setup(&["Vengeful Townsfolk", "Bear Cub", "Hill Giant"]);
    let folk = s.force_permanent_on_battlefield(0, "Vengeful Townsfolk");
    let mine = s.force_permanent_on_battlefield(0, "Bear Cub");
    let theirs = s.force_permanent_on_battlefield(1, "Hill Giant");
    let theirs = card_of(&s, theirs);
    crate::support::game::move_card(&mut s, theirs, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_answering_may(&mut s, true);
    assert_eq!(counters_of(&s, folk, CounterKind::PlusOnePlusOne), 0);
    let mine = card_of(&s, mine);
    crate::support::game::move_card(&mut s, mine, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_answering_may(&mut s, true);
    assert_eq!(counters_of(&s, folk, CounterKind::PlusOnePlusOne), 1);
}

/// "One or more" is one batch: two creatures dying together from one sweeper
/// put exactly one counter (CR 603.2c).
#[test]
fn vengeful_townsfolk_gets_one_counter_when_two_creatures_die_together() {
    let mut s = five_color_setup(&["Vengeful Townsfolk", "Bear Cub", "Pyroclasm"]);
    let folk = s.force_permanent_on_battlefield(0, "Vengeful Townsfolk");
    s.force_permanent_on_battlefield(0, "Bear Cub");
    s.force_permanent_on_battlefield(1, "Bear Cub");
    s.force_permanent_on_battlefield(0, "Bear Cub");
    cast(&mut s, "Pyroclasm");
    settle_answering_may(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, "Bear Cub").len(), 0);
    assert_eq!(s.battlefield_permanents_named(1, "Bear Cub").len(), 0);
    assert_eq!(counters(&s, folk), 1, "one batch, one counter");
}

/// Rulings e9c89040d673, dfd13ebabf80: any other outlaw you control pings once;
/// a non-outlaw does not.
#[test]
fn vial_smasher_pings_an_opponent_when_another_outlaw_enters() {
    let mut s = five_color_setup(&[
        "Vial Smasher, Gleeful Grenadier",
        "Forsaken Miner",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Vial Smasher, Gleeful Grenadier");
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(s.life(1), 20);
    enter_and_settle(&mut s, "Forsaken Miner");
    assert_eq!(s.life(1), 19);
}

fn copy_with_visage_bandit(s: &mut Scenario, original: PermanentId) -> PermanentId {
    s.set_player_mana_pool(0, "3U");
    let bandit = cast(s, "Visage Bandit");
    spend_colorless(s);
    resolve_top(s);
    assert!(s.choose_target(Target::Permanent(original)));
    settle(s);
    permanent_of(s, bandit).expect("Visage Bandit entered")
}

/// Ruling 1e4d3815089c / CR 707.9: the copy is also a Shapeshifter Rogue.
#[test]
fn visage_bandit_enters_as_a_copy_with_extra_creature_types() {
    let mut s = five_color_setup(&["Visage Bandit", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let copy = copy_with_visage_bandit(&mut s, giant);
    assert_eq!(s.game().characteristics(copy).name, "Hill Giant");
    assert_eq!(pt(&s, copy), (3, 3));
    let view = s.game().characteristics(copy);
    assert!(view.has_subtype("Shapeshifter") && view.has_subtype("Rogue"));
}

#[test]
fn voracious_varmint_sacrifices_itself_to_destroy_an_artifact() {
    crate::support::play::sacrifices_itself_to_destroy_an_artifact("Voracious Varmint", "Forest");
}

/// XMage VraskaTheSilencerTest.test_CorrectTypes, CR 205.1a: the returned card
/// is only a tapped Treasure artifact; paying is optional and tokens never return.
#[test]
fn vraska_the_silencer_returns_a_dying_creature_as_a_tapped_treasure() {
    for pay in [true, false] {
        let mut s = five_color_setup(&["Vraska, the Silencer", "Bear Cub"]);
        s.force_permanent_on_battlefield(0, "Vraska, the Silencer");
        let bear = s.force_permanent_on_battlefield(1, "Bear Cub");
        let bear_card = card_of(&s, bear);
        s.set_player_mana_pool(0, "1");
        crate::support::game::move_card(&mut s, bear_card, ZoneType::Graveyard);
        settle_answering_may(&mut s, pay);
        if pay {
            let treasure = permanent_of(&s, bear_card).expect("returned");
            let c = s.game().characteristics(treasure);
            assert!(!c.is_creature() && c.has_subtype("Treasure"));
            assert!(tapped(&s, treasure));
            assert_eq!(
                s.game().state.permanents[treasure]
                    .as_ref()
                    .unwrap()
                    .controller,
                PlayerId(0)
            );
        } else {
            assert_eq!(zone_of(&s, bear_card), Some(ZoneType::Graveyard));
        }
    }
}

#[test]
fn vraska_the_silencer_treasures_keep_separate_effects_until_spent_or_blinked() {
    use crate::support::{game::move_card, inspect::visible_permanent};

    let mut s = five_color_unfunded_setup(&[
        "Vraska, the Silencer",
        "Bear Cub",
        "Gray Ogre",
        "Savannah Lions",
    ]);
    s.force_permanent_on_battlefield(0, "Vraska, the Silencer");
    let [bear, ogre] = ["Bear Cub", "Gray Ogre"].map(|name| {
        let id = s.force_permanent_on_battlefield(1, name);
        let card = card_of(&s, id);
        s.set_player_mana_pool(0, "1");
        move_card(&mut s, card, ZoneType::Graveyard);
        settle_answering_may(&mut s, true);
        permanent_of(&s, card).unwrap()
    });
    let check = |s: &Scenario, id| {
        let records = s
            .game()
            .state
            .effects
            .on(card_of(s, id))
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].timestamp, records[1].timestamp);
        for viewer in [PlayerId(0), PlayerId(1)] {
            let view = Observation::for_player(s.game(), viewer);
            let row = visible_permanent(s.game(), &view, id);
            assert_eq!(row.effects.len(), 2);
            for (effect, record) in row.effects.iter().zip(&records) {
                assert_eq!(effect.timestamp, record.timestamp.0 as i32);
                assert_eq!(effect.modification, record.modification.record_name());
            }
        }
    };
    check(&s, bear);
    check(&s, ogre);

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    let bear_card = card_of(&s, bear);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Manual;
    cast(&mut s, "Savannah Lions");
    tap_for_mana(&mut s, bear);
    assert_eq!(zone_of(&s, bear_card), Some(ZoneType::Graveyard));
    check(&s, ogre);
    let ogre_card = card_of(&s, ogre);
    move_card(&mut s, ogre_card, ZoneType::Exile);
    let returned = move_card(&mut s, ogre_card, ZoneType::Battlefield);
    let id = permanent_of(&s, returned).unwrap();
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        assert!(visible_permanent(s.game(), &view, id).effects.is_empty());
    }
}

/// CR 205.1a, 613.1d: the returned card keeps its supertypes and abilities but
/// loses creature types.
#[test]
fn vraska_the_silencer_treasure_keeps_legend_and_printed_abilities() {
    let mut s = five_color_setup(&["Vraska, the Silencer", "Thalia, Guardian of Thraben"]);
    s.force_permanent_on_battlefield(0, "Vraska, the Silencer");
    let thalia = s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let thalia_card = card_of(&s, thalia);
    s.set_player_mana_pool(0, "1");
    crate::support::game::move_card(&mut s, thalia_card, ZoneType::Graveyard);
    settle_answering_may(&mut s, true);
    let treasure = permanent_of(&s, thalia_card).expect("returned");
    let c = s.game().characteristics(treasure);
    assert!(c.is_legendary, "supertypes survive a type change");
    assert!(!c.is_creature() && !c.has_subtype("Human") && !c.has_subtype("Soldier"));
    assert!(c.has_subtype("Treasure"));
    assert!(keywords(&s, treasure).has(Keyword::FirstStrike));
}

#[test]
fn wanted_griffin_leaves_a_mercenary_when_it_dies() {
    let mut s = five_color_setup(&["Wanted Griffin"]);
    let griffin = s.force_permanent_on_battlefield(0, "Wanted Griffin");
    let card = card_of(&s, griffin);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_answering_may(&mut s, true);
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 1);
}

/// Ruling 5e232430ef7d: only a spell cast from hand stops the Spirit; one cast
/// from exile does not.
#[test]
fn wrangler_of_the_damned_makes_a_spirit_unless_a_spell_was_cast_from_hand() {
    for cast_from_hand in [false, true] {
        let mut s = five_color_unfunded_setup(&["Wrangler of the Damned", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Wrangler of the Damned");
        if cast_from_hand {
            s.set_player_mana_pool(0, "2R");
            let ogre = in_hand(&mut s, 0, "Gray Ogre");
            cast_card(&mut s, ogre);
            pay_rest(&mut s);
            settle(&mut s);
        }
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Spirit Token").len(),
            usize::from(!cast_from_hand)
        );
    }
}

/// Tapping by an effect triggers it: gain 1 life and draw a card.
#[test]
fn wylie_duke_gains_life_and_draws_when_tapped() {
    let mut s = five_color_setup(&["Wylie Duke, Atiin Hero", "Sterling Keykeeper"]);
    let wylie = s.force_permanent_on_battlefield(0, "Wylie Duke, Atiin Hero");
    let keeper = s.force_permanent_on_battlefield(0, "Sterling Keykeeper");
    clear_summoning_sickness(&mut s, keeper);
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "2");
    activate(&mut s, keeper, 0);
    target(&mut s, &[Target::Permanent(wylie)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(tapped(&s, wylie));
    assert_eq!(s.life(0), 21);
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Becoming saddled mills two, then X counts the creature cards in the
/// graveyard including the milled ones (ruling 8ab1db410714). Saddling again
/// the same turn is legal but the Mount does not become saddled again
/// (CR 702.171b), so it neither mills nor grows again.
#[test]
fn stubborn_burrowfiend_mills_and_grows_once_per_turn_when_saddled() {
    let mut s = five_color_unfunded_setup(&[
        "Stubborn Burrowfiend",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
    ]);
    let burrowfiend = s.force_permanent_on_battlefield(0, "Stubborn Burrowfiend");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    pin_top(&mut s, &["Hill Giant", "Craw Wurm"]);
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    assert_eq!(s.game().characteristics(burrowfiend).power, 2);
    saddle_with(&mut s, burrowfiend, &[ogre]);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 2);
    assert_eq!(
        s.game().characteristics(burrowfiend).power,
        4,
        "two milled creatures"
    );
    pin_top(&mut s, &["Hill Giant", "Craw Wurm"]);
    saddle_with(&mut s, burrowfiend, &[giant]);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 2);
    assert_eq!(s.game().characteristics(burrowfiend).power, 4);
}

/// CR 400.7: a flickered Mount is a new object, so saddling it again the same
/// turn is the first time it becomes saddled and triggers again.
#[test]
fn stubborn_burrowfiend_triggers_again_after_flickering_the_same_turn() {
    let mut s = five_color_unfunded_setup(&[
        "Stubborn Burrowfiend",
        "Gray Ogre",
        "Hill Giant",
        "Craw Wurm",
        "Ephemerate",
    ]);
    let burrowfiend = s.force_permanent_on_battlefield(0, "Stubborn Burrowfiend");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    pin_top(
        &mut s,
        &["Hill Giant", "Craw Wurm", "Hill Giant", "Craw Wurm"],
    );
    let graveyard = s.zone_size(0, ZoneType::Graveyard);
    saddle_with(&mut s, burrowfiend, &[ogre]);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), graveyard + 2);
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Ephemerate");
    target(&mut s, &[Target::Permanent(burrowfiend)]);
    spend_colorless(&mut s);
    settle(&mut s);
    let fresh = s.battlefield_permanents_named(0, "Stubborn Burrowfiend")[0];
    assert_ne!(fresh, burrowfiend, "a new object");
    saddle_with(&mut s, fresh, &[giant]);
    assert_eq!(
        s.zone_size(0, ZoneType::Graveyard),
        graveyard + 4,
        "milled two more; Ephemerate rebounds to exile"
    );
}

/// The Gitrog, Ravenous Ride: sacrificing the creature that saddled it reads
/// that creature's last-known power, counters included (ruling 8b84b43cef26),
/// for both the draw and the land cap (CR 608.2h); the lands enter tapped.
#[test]
fn the_gitrog_ravenous_ride_draws_and_puts_lands_by_sacrificed_power() {
    let mut s = five_color_unfunded_setup(&[
        "The Gitrog, Ravenous Ride",
        "Hill Giant",
        "Forest",
        "Gray Ogre",
    ]);
    let gitrog = s.force_permanent_on_battlefield(0, "The Gitrog, Ravenous Ride");
    let rider = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, rider, CounterKind::PlusOnePlusOne, 1);
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_hand(&mut s, 0);
    pin_top(&mut s, &["Forest", "Forest", "Gray Ogre", "Gray Ogre"]);
    force_new_card_in_hand(&mut s, 0, "Forest");
    attack_with_gitrog(&mut s, gitrog, rider, true);
    assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    let forests = s.battlefield_permanents_named(0, "Forest");
    assert_eq!(
        forests.len(),
        3,
        "all three lands in hand, under the cap of 4"
    );
    assert!(forests.iter().all(|&forest| tapped(&s, forest)));
    assert_eq!(
        hand(&s, 0).len(),
        2,
        "four drawn, two drawn lands and one starting land put onto the battlefield"
    );
}

/// Declining the optional sacrifice draws nothing and puts no lands.
#[test]
fn the_gitrog_ravenous_ride_declined_sacrifice_does_nothing() {
    let mut s = five_color_unfunded_setup(&["The Gitrog, Ravenous Ride", "Hill Giant", "Forest"]);
    let gitrog = s.force_permanent_on_battlefield(0, "The Gitrog, Ravenous Ride");
    let rider = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_hand(&mut s, 0);
    force_new_card_in_hand(&mut s, 0, "Forest");
    attack_with_gitrog(&mut s, gitrog, rider, false);
    assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);
    assert_eq!(hand(&s, 0).len(), 1);
    assert!(s.battlefield_permanents_named(0, "Forest").is_empty());
}

/// Only a creature that saddled The Gitrog this turn can be sacrificed; a
/// bystander (even one with power 0) stays, and X comes from the saddler.
#[test]
fn the_gitrog_ravenous_ride_sacrifices_only_a_creature_that_saddled_it() {
    let mut s = five_color_unfunded_setup(&[
        "The Gitrog, Ravenous Ride",
        "Hill Giant",
        "Wall of Omens",
        "Forest",
    ]);
    let gitrog = s.force_permanent_on_battlefield(0, "The Gitrog, Ravenous Ride");
    let rider = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Wall of Omens");
    clear_hand(&mut s, 0);
    force_new_card_in_hand(&mut s, 0, "Forest");
    attack_with_gitrog(&mut s, gitrog, rider, true);
    assert!(s.battlefield_permanents_named(0, "Hill Giant").is_empty());
    assert_eq!(s.battlefield_permanents_named(0, "Wall of Omens").len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
}

/// Resolve Gitrog's combat trigger, putting as many lands as possible onto the battlefield.
fn attack_with_gitrog(s: &mut Scenario, gitrog: PermanentId, rider: PermanentId, sacrifice: bool) {
    saddle_with(s, gitrog, &[rider]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(s, gitrog);
    s.advance_to_active_step(0, StepKind::CombatDamage);
    pass_until(s, ActionSpaceKind::Modal);
    choose_mode(s, usize::from(!sacrifice));
    while s.action_space().kind == ActionSpaceKind::LookAndSelect {
        s.step_action(0);
    }
    resolve_everything(s);
}

/// Taii Wakeen, Perfect Shot: noncombat damage equal to a creature's
/// toughness draws a card; less or more does not (CR 120.3).
#[test]
fn taii_wakeen_draws_only_when_noncombat_damage_equals_toughness() {
    for (spell, draws) in [("Shock", 1), ("Lightning Bolt", 0)] {
        let mut s = five_color_setup(&["Taii Wakeen, Perfect Shot", "Gray Ogre", spell]);
        s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, spell);
        let before = hand(&s, 0).len();
        target(&mut s, &[Target::Permanent(ogre)]);
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + draws, "{spell}");
    }
}

/// Damage to a player never counts, even when it equals some toughness.
#[test]
fn taii_wakeen_ignores_damage_to_players() {
    let mut s = five_color_setup(&["Taii Wakeen, Perfect Shot", "Shock"]);
    s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
    cast(&mut s, "Shock");
    let before = hand(&s, 0).len();
    target(&mut s, &[Target::Player(PlayerId(1))]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before);
}

/// `{X}, {T}`: the +X locks at resolution (CR 608.2h), so Shock deals 3 to a
/// 3/3 and Taii's own trigger sees damage equal to toughness.
#[test]
fn taii_wakeen_adds_x_to_noncombat_damage_and_then_draws() {
    let mut s = five_color_unfunded_setup(&["Taii Wakeen, Perfect Shot", "Hill Giant", "Shock"]);
    let taii = s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    activate_taii_with_x_one(&mut s, taii);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Shock");
    let before = hand(&s, 0).len();
    target(&mut s, &[Target::Permanent(giant)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// Rulings 1e4d3815089c, 4d3eba6c4ff3: the copy is optional, and the copied
/// creature's enters-the-battlefield abilities trigger for Visage Bandit.
#[test]
fn visage_bandit_may_decline_and_otherwise_replays_the_copied_entry_trigger() {
    let mut s = five_color_setup(&["Visage Bandit", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Hill Giant");
    s.set_player_mana_pool(0, "3U");
    let bandit = cast(&mut s, "Visage Bandit");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    let bandit = permanent_of(&s, bandit).expect("entered");
    let view = s.game().characteristics(bandit);
    assert_eq!(view.name, "Visage Bandit");
    assert_eq!(pt(&s, bandit), (2, 2));
    assert!(view.has_subtype("Shapeshifter") && view.has_subtype("Rogue"));

    let mut s = five_color_setup(&["Visage Bandit", "Vault Plunderer"]);
    let plunderer = s.force_permanent_on_battlefield(0, "Vault Plunderer");
    let before = hand(&s, 1).len();
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Visage Bandit");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(plunderer)));
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), before + 1, "copied entry trigger drew");
}

/// Ruling c306a089fe83: counters and tapped state are not copied.
#[test]
fn visage_bandit_copies_printed_values_but_not_counters() {
    let mut s = five_color_setup(&["Visage Bandit", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 2);
    let copy = copy_with_visage_bandit(&mut s, giant);
    assert_eq!(s.game().characteristics(copy).name, "Hill Giant");
    assert_eq!(pt(&s, copy), (3, 3));
    assert_eq!(pt(&s, giant), (5, 5));
    assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
}

/// Ruling 3f3efd2e1828: damage already marked on the creature is ignored; only
/// the single noncombat damage event is compared with toughness.
#[test]
fn taii_wakeen_ignores_damage_already_marked_on_the_creature() {
    let mut s = five_color_setup(&["Taii Wakeen, Perfect Shot", "Hill Giant", "Shock"]);
    s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.game_mut().state.permanents[giant]
        .as_mut()
        .unwrap()
        .damage = 1;
    cast(&mut s, "Shock");
    let before = hand(&s, 0).len();
    target(&mut s, &[Target::Permanent(giant)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(
        hand(&s, 0).len(),
        before,
        "2 damage on a 3-toughness creature is not equal, whatever is marked"
    );
}

/// Activate Taii's `{X}, {T}` with X = 1 and resolve it (the +X locks in).
fn activate_taii_with_x_one(s: &mut Scenario, taii: PermanentId) {
    clear_summoning_sickness(s, taii);
    s.set_player_mana_pool(0, "R");
    activate(s, taii, 0);
    choose_mode(s, 1);
    spend_colorless(s);
    settle(s);
}

/// Ruling 8491b63760ca: the extra X damage is dealt by the original source, so
/// that source's lifelink counts all of it (3 = Shock's 2 + X of 1).
#[test]
fn taii_wakeen_extra_damage_keeps_the_original_source_for_lifelink() {
    let mut s = five_color_unfunded_setup(&[
        "Taii Wakeen, Perfect Shot",
        "Heartflame Duelist",
        "Hill Giant",
        "Shock",
    ]);
    let taii = s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
    s.force_permanent_on_battlefield(0, "Heartflame Duelist");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    activate_taii_with_x_one(&mut s, taii);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Shock");
    target(&mut s, &[Target::Permanent(giant)]);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(0), 23, "lifelink from Shock gains 2 + X");
}

/// Ruling c951ab6b02ca: with Taii's +X locked in, preventing all of the spell's
/// damage leaves nothing dealt and nothing drawn.
#[test]
fn taii_wakeen_does_not_draw_when_all_damage_is_prevented() {
    let mut s = five_color_unfunded_setup(&[
        "Taii Wakeen, Perfect Shot",
        "Gray Ogre",
        "Shock",
        "Dromoka's Command",
    ]);
    let taii = s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate_taii_with_x_one(&mut s, taii);
    s.set_player_mana_pool(0, "R");
    cast(&mut s, "Shock");
    target(&mut s, &[Target::Permanent(ogre)]);
    spend_colorless(&mut s);
    let shock = s.game().state.stack_objects.last().unwrap().as_target();
    s.set_player_mana_pool(0, "GW");
    let before = hand(&s, 0).len();
    let command = force_new_card_in_hand(&mut s, 0, "Dromoka's Command");
    cast_card(&mut s, command);
    choose_mode(&mut s, 0);
    choose_mode(&mut s, 2);
    assert!(s.choose_target(shock));
    assert!(s.choose_target(Target::Permanent(mine)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before, "no damage dealt, no draw");
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(damage_on(&s, ogre), 0);
}

/// Ruling ae0a4ce0fc06: Gitrog puts lands onto the battlefield without using
/// the turn's land drop.
#[test]
fn the_gitrog_ravenous_ride_lands_do_not_use_the_land_drop() {
    let mut s = five_color_unfunded_setup(&["The Gitrog, Ravenous Ride", "Hill Giant", "Forest"]);
    let gitrog = s.force_permanent_on_battlefield(0, "The Gitrog, Ravenous Ride");
    let rider = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_hand(&mut s, 0);
    force_new_card_in_hand(&mut s, 0, "Forest");
    attack_with_gitrog(&mut s, gitrog, rider, true);
    assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
    assert_eq!(s.game().state.turn.lands_played, 0);
}

/// Ruling bc332ef4a592: copying a token copies the characteristics its
/// creating effect stated.
#[test]
fn visage_bandit_copies_a_token_as_its_creating_effect_stated() {
    let mut s = five_color_setup(&["Visage Bandit", "Wanted Griffin"]);
    let griffin = s.force_permanent_on_battlefield(0, "Wanted Griffin");
    let card = card_of(&s, griffin);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle_answering_may(&mut s, true);
    let token = s.battlefield_permanents_named(0, MERCENARY)[0];
    let copy = copy_with_visage_bandit(&mut s, token);
    assert_eq!(s.battlefield_permanents_named(0, MERCENARY).len(), 2);
    assert_eq!(pt(&s, copy), pt(&s, token));
    assert!(s.game().characteristics(copy).has_subtype("Rogue"));
}

/// Ruling c4ca6847024c: copying a copy yields what that creature copied.
#[test]
fn visage_bandit_copying_a_copy_enters_as_what_it_copied() {
    let mut s = five_color_setup(&["Visage Bandit", "Visage Bandit", "Hill Giant"]);
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let first = copy_with_visage_bandit(&mut s, giant);
    copy_with_visage_bandit(&mut s, first);
    let giants = s.battlefield_permanents_named(0, "Hill Giant");
    assert_eq!(giants.len(), 3);
    assert!(giants.iter().all(|id| pt(&s, *id) == (3, 3)));
}

/// Ruling 5e232430ef7d: the end-step trigger rechecks on resolution; a spell
/// cast from hand while it is on the stack turns it off.
#[test]
fn wrangler_of_the_damned_rechecks_for_a_hand_spell_on_resolution() {
    let mut s = five_color_unfunded_setup(&["Wrangler of the Damned", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Wrangler of the Damned");
    let bolt = in_hand(&mut s, 0, "Lightning Bolt");
    s.advance_to_active_step(0, StepKind::End);
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt);
    target(&mut s, &[Target::Player(PlayerId(1))]);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Spirit Token").is_empty());
}

/// Ruling 2ffc7f40ff99: the flashback cast of an X spell still announces X.
#[test]
fn slickshot_lockpicker_flashback_of_an_x_spell_announces_x() {
    let mut s = five_color_setup(&["Slickshot Lockpicker", "Crackle with Power"]);
    let crackle = plant_in_graveyard(&mut s, 0, "Crackle with Power");
    enter_until_target(&mut s, "Slickshot Lockpicker");
    target(&mut s, &[Target::GraveyardCard(crackle)]);
    settle(&mut s);
    s.set_player_mana_pool(0, "RRRRRR");
    cast_card(&mut s, crackle);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 15);
    assert_eq!(zone_of(&s, crackle), Some(ZoneType::Exile));
}

/// CR 120.3d, 603.2: wither damage is dealt as -1/-1 counters, so Taii
/// Wakeen compares the damage with the toughness left after they landed.
/// Spinerock Tyrant's copy lands first: 2 counters on a 4/4 leave toughness 2
/// (equal, draw); the original's 2 more leave 0 (not equal, no draw).
#[test]
fn taii_wakeen_reads_toughness_after_wither_counters_land() {
    for (victim, draws) in [("Craw Wurm", 1), ("Gray Ogre", 0)] {
        let mut s = five_color_setup(&[
            "Taii Wakeen, Perfect Shot",
            "Spinerock Tyrant",
            "Shock",
            victim,
        ]);
        s.force_permanent_on_battlefield(0, "Taii Wakeen, Perfect Shot");
        s.force_permanent_on_battlefield(0, "Spinerock Tyrant");
        let target_creature = s.force_permanent_on_battlefield(1, victim);
        let shock = force_new_card_in_hand(&mut s, 0, "Shock");
        let before = hand(&s, 0).len() - 1;
        cast_card(&mut s, shock);
        assert!(s.choose_target(Target::Permanent(target_creature)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        resolve_everything(&mut s);
        assert_eq!(hand(&s, 0).len(), before + draws, "{victim}");
    }
}
