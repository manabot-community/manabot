//! Wilds of Eldraine Commander card tests.
use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, force_new_card_in_hand, set_counters, Scenario,
    },
    inspect::{counters, counters_of},
    play::{
        attack_with_group, cast_card, choose, hand_gain_after_attack, resolve_everything, settle,
        spend_colorless,
    },
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        game_object::{AttachmentTarget, PermanentId, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};

fn ellivere_board(extra: &[&str]) -> (Scenario, PermanentId, PermanentId) {
    let mut names = vec!["Ellivere of the Wild Court", "Gray Ogre"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let ellivere = s.force_permanent_on_battlefield(0, "Ellivere of the Wild Court");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ellivere);
    clear_summoning_sickness(&mut s, ogre);
    (s, ellivere, ogre)
}

/// Ellivere's enter trigger attaches a Virtuous Role to another creature,
/// which gets +1/+1 for each enchantment its controller controls.
#[test]
fn ellivere_enters_and_attaches_a_virtuous_role_to_another_creature() {
    let mut s = five_color_setup(&["Ellivere of the Wild Court", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = force_new_card_in_hand(&mut s, 0, "Ellivere of the Wild Court");
    s.set_player_mana_pool(0, "2GW");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let _ = s.choose_target(Target::Permanent(ogre));
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Virtuous").len(), 1);
    assert_eq!(
        s.game().characteristics(ogre).power,
        3,
        "2 + one enchantment"
    );
}

/// Attacking with Ellivere enchants the other attacker, which then draws when
/// it connects; Ellivere itself is not enchanted and draws nothing.
#[test]
fn ellivere_draws_for_an_enchanted_attacker_that_connects() {
    let (mut s, ellivere, ogre) = ellivere_board(&[]);
    let before = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[ellivere, ogre]);
    let _ = s.choose_target(Target::Permanent(ogre));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.battlefield_permanents_named(0, "Virtuous").len(), 1);
    assert_eq!(
        counters_of(
            &s,
            ogre,
            managym::state::permanent::CounterKind::PlusOnePlusOne
        ),
        0
    );
    assert_eq!(s.zone_size(0, ZoneType::Hand) - before, 1);
}

/// Attach `attachment` (already on the battlefield) to `creature`.
fn attach(s: &mut Scenario, attachment: PermanentId, creature: PermanentId) {
    let object = s.game().permanent_object(creature).unwrap();
    s.game_mut().state.permanents[attachment]
        .as_mut()
        .unwrap()
        .attached_to = Some(AttachmentTarget::Permanent(object));
    s.game_mut().scenario_refresh_priority().unwrap();
}

/// "Enchanted" is any Aura attached (CR 303.4), whoever controls it: an
/// opponent's Rancor on our creature still draws, and a lone Equipment
/// (not "enchanted") does not.
#[test]
fn ellivere_counts_an_opponents_aura_but_not_an_equipment() {
    let (mut s, _ellivere, ogre) = ellivere_board(&["Rancor", "Bonesplitter"]);
    let rancor = s.force_permanent_on_battlefield(1, "Rancor");
    attach(&mut s, rancor, ogre);
    assert_eq!(hand_gain_after_attack(&mut s, &[ogre]), 1);

    let (mut s, _ellivere, ogre) = ellivere_board(&["Rancor", "Bonesplitter"]);
    let splitter = s.force_permanent_on_battlefield(0, "Bonesplitter");
    attach(&mut s, splitter, ogre);
    assert_eq!(hand_gain_after_attack(&mut s, &[ogre]), 0);
}

/// Two enchanted creatures dealing combat damage together draw a card each.
#[test]
fn ellivere_draws_for_each_enchanted_creature_that_connects() {
    let (mut s, ellivere, ogre) = ellivere_board(&["Rancor"]);
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let second = s.force_permanent_on_battlefield(0, "Rancor");
    attach(&mut s, rancor, ogre);
    attach(&mut s, second, ellivere);
    assert_eq!(hand_gain_after_attack(&mut s, &[ogre, ellivere]), 2);
}

const COURT: &str = "Court of Garenbrig";

/// Player 0 holds the Court, a Gray Ogre and a Hill Giant at their upkeep.
fn at_upkeep(monarch: bool) -> (Scenario, PermanentId, PermanentId) {
    let mut s = five_color_setup(&[COURT, "Gray Ogre", "Hill Giant", "Wind Drake"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    s.game_mut().state.monarch = monarch.then_some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    (s, ogre, giant)
}

fn target(s: &mut Scenario, id: PermanentId) {
    choose(
        s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == id),
    );
}

fn finish_targets(s: &mut Scenario) {
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(s);
}

/// XMage `CourtOfGarenbrigTest`: the monarch doubles existing counters even
/// when the trigger has no targets.
#[test]
fn court_of_garenbrig_doubles_counters_with_no_targets_while_monarch() {
    let mut s = five_color_setup(&[COURT, "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 3);
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    finish_targets(&mut s);
    assert_eq!(counters(&s, ogre), 6);
}

#[test]
fn court_of_garenbrig_one_target_gets_two_then_doubles() {
    let (mut s, ogre, giant) = at_upkeep(true);
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    target(&mut s, ogre);
    finish_targets(&mut s);
    assert_eq!(counters(&s, ogre), 4);
    assert_eq!(counters(&s, giant), 2);
}

#[test]
fn court_of_garenbrig_two_targets_get_one_each_then_double() {
    let (mut s, ogre, giant) = at_upkeep(true);
    target(&mut s, ogre);
    target(&mut s, giant);
    finish_targets(&mut s);
    assert_eq!((counters(&s, ogre), counters(&s, giant)), (2, 2));
}

#[test]
fn court_of_garenbrig_without_the_crown_only_distributes() {
    let (mut s, ogre, giant) = at_upkeep(false);
    set_counters(&mut s, giant, CounterKind::PlusOnePlusOne, 1);
    target(&mut s, ogre);
    finish_targets(&mut s);
    assert_eq!((counters(&s, ogre), counters(&s, giant)), (2, 1));
}

/// "Target creatures" is not limited to your own: an opponent's creature
/// takes counters, and only creatures you control double.
#[test]
fn court_of_garenbrig_may_target_an_opponents_creature() {
    let mut s = five_color_setup(&[COURT, "Gray Ogre", "Wind Drake"]);
    s.force_permanent_on_battlefield(0, COURT);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Wind Drake");
    s.game_mut().state.monarch = Some(PlayerId(0));
    s.advance_to_active_step(0, StepKind::Upkeep);
    target(&mut s, theirs);
    finish_targets(&mut s);
    assert_eq!(counters(&s, theirs), 2);
    assert_eq!(counters(&s, ogre), 0);
}

/// Oracle ruling (2023-09-01): the game starts with no monarch, and a new
/// monarch replaces the old one (CR 724.1, 724.2).
#[test]
fn the_game_starts_without_a_monarch_and_the_crown_moves() {
    let mut s = five_color_setup(&[COURT]);
    assert_eq!(s.game().state.monarch, None);
    s.game_mut().state.monarch = Some(PlayerId(1));
    crate::support::play::enter_and_settle(&mut s, COURT);
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
}

/// Oracle ruling (2023-09-01): a target that is illegal on resolution loses
/// its share; the others keep theirs.
#[test]
fn court_of_garenbrig_illegal_target_loses_its_share() {
    use crate::support::{game::move_card, inspect::card_of};
    use managym::state::zone::ZoneType;
    let (mut s, ogre, giant) = at_upkeep(false);
    target(&mut s, ogre);
    target(&mut s, giant);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    let giant_card = card_of(&s, giant);
    move_card(&mut s, giant_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(counters(&s, ogre), 1);
}
