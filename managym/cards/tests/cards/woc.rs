//! Wilds of Eldraine Commander card tests.
use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand, Scenario},
    inspect::counters_of,
    play::{attack_with_group, cast_card, resolve_everything, spend_colorless},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{PermanentId, Target},
        zone::ZoneType,
    },
};

fn ellivere_board() -> (Scenario, PermanentId, PermanentId) {
    ellivere_board_with(&[])
}

fn ellivere_board_with(extra: &[&str]) -> (Scenario, PermanentId, PermanentId) {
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
    let (mut s, ellivere, ogre) = ellivere_board();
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
        .attached_to = Some(managym::state::game_object::AttachmentTarget::Permanent(
        object,
    ));
    s.game_mut().scenario_refresh_priority().unwrap();
}

/// Attack with `attackers` and return the cards player 0 drew by the second
/// main phase.
fn ellivere_draws_after_attacking(s: &mut Scenario, attackers: &[PermanentId]) -> usize {
    let before = s.zone_size(0, ZoneType::Hand);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(s, attackers);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.zone_size(0, ZoneType::Hand) - before
}

/// "Enchanted" is any Aura attached (CR 303.4), whoever controls it: an
/// opponent's Rancor on our creature still draws, and a lone Equipment
/// (not "enchanted") does not.
#[test]
fn ellivere_counts_an_opponents_aura_but_not_an_equipment() {
    let (mut s, _ellivere, ogre) = ellivere_board_with(&["Rancor", "Bonesplitter"]);
    let rancor = s.force_permanent_on_battlefield(1, "Rancor");
    attach(&mut s, rancor, ogre);
    assert_eq!(ellivere_draws_after_attacking(&mut s, &[ogre]), 1);

    let (mut s, _ellivere, ogre) = ellivere_board_with(&["Rancor", "Bonesplitter"]);
    let splitter = s.force_permanent_on_battlefield(0, "Bonesplitter");
    attach(&mut s, splitter, ogre);
    assert_eq!(ellivere_draws_after_attacking(&mut s, &[ogre]), 0);
}

/// Two enchanted creatures dealing combat damage together draw a card each.
#[test]
fn ellivere_draws_for_each_enchanted_creature_that_connects() {
    let (mut s, ellivere, ogre) = ellivere_board_with(&["Rancor"]);
    let rancor = s.force_permanent_on_battlefield(0, "Rancor");
    let second = s.force_permanent_on_battlefield(0, "Rancor");
    attach(&mut s, rancor, ogre);
    attach(&mut s, second, ellivere);
    assert_eq!(ellivere_draws_after_attacking(&mut s, &[ogre, ellivere]), 2);
}
