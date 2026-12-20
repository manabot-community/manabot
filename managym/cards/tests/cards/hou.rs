//! Hour of Devastation card behavior.

#[test]
fn foundations_spell_abrade() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{card_of, zone_of};
    use crate::support::play::{cast, choose_mode, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Abrade", "Sol Ring", "Hill Giant"]);
    let subject = s.force_permanent_on_battlefield(1, "Sol Ring");
    let object = card_of(&s, subject);
    let creature = s.force_permanent_on_battlefield(1, "Hill Giant");
    let killed = card_of(&s, creature);
    cast(&mut s, "Abrade");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::Permanent(subject)));
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    cast(&mut s, "Abrade");
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(creature)));
    settle(&mut s);
    assert_eq!(zone_of(&s, killed), Some(ZoneType::Graveyard));
}

#[test]
fn foundations_permanent_firebrand_archer() {
    use crate::support::game::five_color_setup;
    use crate::support::play::play_and_settle;
    let mut s = five_color_setup(&[
        "Firebrand Archer",
        "Gray Ogre",
        "Sol Ring",
        "Scout's Warning",
    ]);
    s.force_permanent_on_battlefield(0, "Firebrand Archer");
    play_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 20);
    play_and_settle(&mut s, "Sol Ring");
    s.assert_life(1, 19);
    play_and_settle(&mut s, "Scout's Warning");
    s.assert_life(1, 18);
    s.assert_life(0, 20);
}

#[test]
fn firebrand_archer_resolves_before_its_spell_or_after_it_is_countered() {
    use crate::support::{
        game::{force_new_card_in_hand, response_priority_setup},
        inspect::zone_of,
        play::{cast_card, resolve_top, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = response_priority_setup(&["Firebrand Archer", "Sol Ring", "Counterspell"]);
    s.force_permanent_on_battlefield(0, "Firebrand Archer");
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    cast_card(&mut s, ring);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    let mut uncountered = s.clone();
    resolve_top(&mut uncountered);
    uncountered.assert_life(1, 19);
    assert_eq!(zone_of(&uncountered, ring), Some(ZoneType::Stack));

    crate::counter_pending_spell(&mut s, ring, 1);
    s.assert_life(1, 20);
    settle(&mut s);
    s.assert_life(1, 19);
}

#[test]
fn foundations_5e_crash_through() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{hand, keywords};
    use crate::support::play::{cast, settle};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Crash Through", "Gray Ogre"]);
    let mut empty = s.clone();
    cast(&mut empty, "Crash Through");
    settle(&mut empty);
    assert_eq!(hand(&empty, 0).len(), 1);

    let ours = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let before = hand(&s, 0).len();
    cast(&mut s, "Crash Through");
    settle(&mut s);
    assert!(keywords(&s, ours).has(Keyword::Trample));
    assert!(!keywords(&s, theirs).has(Keyword::Trample));
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!keywords(&s, late).has(Keyword::Trample));
    assert_eq!(hand(&s, 0).len(), before + 1);
}

/// 2017-04-18 and both 2017-07-14 rulings: Desert grants no ability of its
/// own, and Scavenger Grounds may sacrifice itself, then be exiled.
#[test]
fn scavenger_grounds_sacrifices_itself_and_exiles_itself() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{card_of, now, zone_of},
        play::{activate, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Scavenger Grounds", "Gray Ogre"]);
    let grounds = s.force_permanent_on_battlefield(0, "Scavenger Grounds");
    let card = card_of(&s, grounds);
    assert_eq!(s.game().characteristics(grounds).subtypes.len(), 1);
    let ogres = [0, 1].map(|player| plant_in_graveyard(&mut s, player, "Gray Ogre"));
    s.set_player_mana_pool(0, "2");
    activate(&mut s, grounds, 0);
    spend_colorless(&mut s);
    crate::support::play::pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Graveyard));
    settle(&mut s);
    for object in ogres.into_iter().chain([card]) {
        assert_eq!(zone_of(&s, now(&s, object)), Some(ZoneType::Exile));
    }
}

/// 2017-07-14 and 2017-04-18 rulings: only this land's creature cards return,
/// together, to their owners.
#[test]
fn endless_sands_returns_only_its_own_creature_cards() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, now, zone_of},
        play::{activate, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Endless Sands", "Gray Ogre", "Hill Giant", "Mutavault"]);
    let sands = s.force_permanent_on_battlefield(0, "Endless Sands");
    let other = s.force_permanent_on_battlefield(0, "Endless Sands");
    let exile = |s: &mut crate::support::game::Scenario, land, creature| {
        s.set_player_mana_pool(0, "2");
        activate(s, land, 0);
        assert!(s.choose_target(Target::Permanent(creature)));
        spend_colorless(s);
        settle(s);
    };
    let untap = |s: &mut crate::support::game::Scenario,
                 land: managym::state::game_object::PermanentId| {
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = false;
    };
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let (ogre_card, giant_card) = (card_of(&s, ogre), card_of(&s, giant));
    exile(&mut s, sands, ogre);
    untap(&mut s, sands);
    let vault = s.force_permanent_on_battlefield(0, "Mutavault");
    let vault_card = card_of(&s, vault);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, vault, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    exile(&mut s, sands, vault);
    exile(&mut s, other, giant);
    untap(&mut s, sands);

    s.set_player_mana_pool(0, "4");
    activate(&mut s, sands, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre_card)), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, now(&s, vault_card)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Exile));

    // The land that exiled the Giant leaves and returns as a new object.
    let land_card = card_of(&s, other);
    s.game_mut().move_object(land_card, ZoneType::Graveyard);
    let land_card = now(&s, land_card);
    s.game_mut().move_object(land_card, ZoneType::Battlefield);
    let other = s.game().state.permanent_of(now(&s, land_card)).unwrap();
    s.set_player_mana_pool(0, "4");
    activate(&mut s, other, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, giant_card)), Some(ZoneType::Exile));
}

#[test]
fn consign_is_one_combined_card_and_only_the_chosen_half_on_stack() {
    use crate::support::game::{five_color_setup, move_to_hand};
    use crate::support::inspect::{now, top_spell, zone_of};
    use crate::support::play::{cast_profile, cast_profiles, resolve_top, spend_colorless};
    use managym::state::card::{CardType, SpellProfile};
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::mana::Color;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Consign // Oblivion", "Sol Ring", "Counterspell"]);
    let card = move_to_hand(&mut s, "Consign // Oblivion");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let combined = &s.game().state[card];
    assert_eq!(combined.mana_value_with_x(0), 7);
    assert_eq!(combined.colors(), [Color::Blue, Color::Black].into());
    assert!(combined.types.types.contains(&CardType::Instant));
    assert!(combined.types.types.contains(&CardType::Sorcery));
    let names = managym::cards::content_pack::default_content_pack().name_candidates();
    let has_name = |name| names.iter().any(|candidate| candidate.name == name);
    assert!(has_name("Consign"));
    assert!(has_name("Oblivion"));
    assert!(!has_name("Consign // Oblivion"));

    assert_eq!(cast_profiles(&mut s, card), [SpellProfile::SplitLeft]);
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Stack));
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    let spell = &s.game().state[top_spell(&s).object];
    assert_eq!(spell.name, "Consign");
    assert_eq!(spell.mana_value_with_x(0), 2);
    assert_eq!(spell.colors(), [Color::Blue].into());
    assert!(!spell.types.types.contains(&CardType::Sorcery));

    let mut countered = s.clone();
    crate::counter_pending_spell(&mut countered, top_spell(&s).object, 1);
    assert_eq!(zone_of(&countered, card), Some(ZoneType::Graveyard));
    assert!(countered.game().state.permanents[ring].is_some());

    resolve_top(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(
        s.game().state.zones.size(ZoneType::Graveyard, PlayerId(0)),
        1
    );
    assert_eq!(s.game().state[now(&s, card)].name, "Consign // Oblivion");
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    s.set_player_mana_pool(0, "4B");
    assert_eq!(cast_profiles(&mut s, card), [SpellProfile::SplitRight]);
    use managym::decision::Command;
    let frame = s.game().semantic_decision_frame().unwrap();
    let offer_id = frame
        .offers
        .iter()
        .find(|offer| offer.label.contains("Cast Oblivion with aftermath"))
        .expect("the viewer-facing cast label")
        .id
        .0;
    let command = Command {
        command_id: "oblivion-from-graveyard".into(),
        expected_revision: frame.revision,
        offer_id,
        object_preconditions: frame
            .object_candidates
            .into_iter()
            .filter(|address| address.offer_id == offer_id)
            .collect(),
    };
    s.assert_exact_restore(|branch| {
        branch
            .game_mut()
            .execute_semantic_command(&command)
            .unwrap();
        assert!(branch.choose_target(Target::Player(PlayerId(1))));
        spend_colorless(branch);
        crate::support::play::settle(branch);
        assert_eq!(zone_of(branch, card), Some(ZoneType::Exile));
    });
}

#[test]
fn oblivion_discards_two_and_exiles_on_resolution_or_counter() {
    use crate::support::game::{
        force_new_card_in_hand, plant_in_graveyard, response_priority_setup,
    };
    use crate::support::inspect::{hand, top_spell, zone_of};
    use crate::support::play::{cast_card, cast_profile, resolve_top};
    use managym::state::card::SpellProfile;
    use managym::state::zone::ZoneType;

    let mut s = response_priority_setup(&["Consign // Oblivion", "Counterspell"]);
    let card = plant_in_graveyard(&mut s, 0, "Consign // Oblivion");
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    let stack = top_spell(&s).object;
    assert_eq!(s.game().state[stack].name, "Oblivion");
    assert_eq!(s.game().state[stack].mana_value_with_x(0), 5);

    let mut countered = s.clone();
    countered.pass_priority();
    cast_card(&mut countered, counter);
    assert_eq!(
        top_spell(&countered).answers.chosen,
        [managym::state::game_object::Target::StackSpell(stack)]
    );
    resolve_top(&mut countered);
    assert_eq!(zone_of(&countered, card), Some(ZoneType::Exile));

    let before = hand(&s, 1).len();
    resolve_top(&mut s);
    crate::support::play::settle(&mut s);
    assert_eq!(hand(&s, 1).len(), before - 2);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

#[test]
fn consign_miracle_window_excludes_oblivion_in_hand() {
    use crate::support::game::{five_color_unfunded_setup, pin_top};
    use crate::support::inspect::top_spell;
    use crate::support::play::{cast_owned, choose, resolve_top};
    use managym::agent::action::{Action, ActionType};
    use managym::state::card::SpellProfile;
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Consign // Oblivion",
        "Lorehold, the Historian",
        "Divination",
        "Sol Ring",
    ]);
    s.force_permanent_on_battlefield(0, "Lorehold, the Historian");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    s.set_player_mana_pool(0, "UCCCC");
    pin_top(&mut s, &["Consign // Oblivion"]);
    cast_owned(&mut s, "Divination");
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::PayCost));
    resolve_top(&mut s);
    assert!(!s.action_space().actions.iter().any(|action| matches!(
        action,
        Action::CastSpell {
            profile: SpellProfile::SplitRight,
            ..
        }
    )));
    choose(&mut s, |action| {
        matches!(
            action,
            Action::CastSpell {
                profile: SpellProfile::SplitLeft,
                ..
            }
        )
    });
    assert!(s.choose_target(Target::Permanent(ring)));
    assert_eq!(s.game().state[top_spell(&s).object].name, "Consign");
}

#[test]
fn consign_copy_in_exile_keeps_both_halves_and_cannot_cast_oblivion() {
    use crate::support::game::{five_color_setup, move_to_hand, plant_in_graveyard};
    use crate::support::inspect::{top_spell, zone_of};
    use crate::support::play::{cast_card, choose, resolve_top, spend_colorless};
    use managym::agent::action::Action;
    use managym::state::card::SpellProfile;
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Consign // Oblivion", "Mizzix's Mastery", "Sol Ring"]);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let split = plant_in_graveyard(&mut s, 0, "Consign // Oblivion");
    let mastery = move_to_hand(&mut s, "Mizzix's Mastery");
    cast_card(&mut s, mastery);
    assert!(s.choose_target(Target::GraveyardCard(split)));
    spend_colorless(&mut s);
    resolve_top(&mut s);

    assert_eq!(zone_of(&s, split), Some(ZoneType::Exile));
    let profiles: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::CastSpell {
                object, profile, ..
            } => {
                let copy = &s.game().state[*object];
                assert!(!copy.is_card());
                assert_eq!(copy.mana_value_with_x(0), 7);
                assert!(copy.split_halves().is_some());
                Some(*profile)
            }
            _ => None,
        })
        .collect();
    assert_eq!(profiles, [SpellProfile::SplitLeft]);
    choose(&mut s, |action| matches!(action, Action::CastSpell { .. }));
    assert!(s.choose_target(Target::Permanent(ring)));
    assert_eq!(s.game().state[top_spell(&s).object].name, "Consign");
}

/// Ramunap Excavator lets its controller play lands from their own graveyard
/// and nothing else from there.
#[test]
fn ramunap_excavator_plays_your_graveyard_lands_only() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::can_play_land,
    };

    let mut s = five_color_setup(&["Ramunap Excavator", "Gray Ogre"]);
    let mine = plant_in_graveyard(&mut s, 0, "Forest");
    let theirs = plant_in_graveyard(&mut s, 1, "Forest");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_play_land(&s, mine));
    s.force_permanent_on_battlefield(0, "Ramunap Excavator");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_play_land(&s, mine));
    assert!(!can_play_land(&s, theirs));
    assert!(!can_play_land(&s, ogre));
}

/// Ramunap Excavator's graveyard lands follow the ordinary land drop and gain
/// no activated abilities from the graveyard.
#[test]
fn ramunap_excavator_graveyard_land_uses_the_land_drop_without_activations() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{can_play_land, find_object_action_index, has_action},
    };
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Ramunap Excavator", "Forest"]);
    s.force_permanent_on_battlefield(0, "Ramunap Excavator");
    let first = plant_in_graveyard(&mut s, 0, "Forest");
    let second = plant_in_graveyard(&mut s, 0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == first)
    ));
    assert!(can_play_land(&s, first) && can_play_land(&s, second));
    let before = s.battlefield_permanents_named(0, "Forest").len();
    let i = find_object_action_index(
        &s,
        first,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == first),
        |a| matches!(a, Action::PlayLand { .. }),
    )
    .unwrap();
    s.step_action(i);
    assert_eq!(
        s.battlefield_permanents_named(0, "Forest").len(),
        before + 1
    );
    assert!(!can_play_land(&s, second));
}

/// Earthshaker Khenra's enter trigger targets only creatures whose power is at
/// most its own (CR 608.2b); the chosen creature can't block, others can.
#[test]
fn earthshaker_khenra_targets_power_at_most_its_own_and_stops_that_block() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::play::{attack_with, cast, pay_rest, resolve_top, settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Earthshaker Khenra", "Gray Ogre", "Hill Giant"]);
    let stopped = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let big = s.force_permanent_on_battlefield(1, "Hill Giant");
    cast(&mut s, "Earthshaker Khenra");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(!s.choose_target(Target::Permanent(big)), "power 3 > 2");
    assert!(s.choose_target(Target::Permanent(stopped)), "power 2 <= 2");
    settle(&mut s);
    let khenra = s.battlefield_permanents_named(0, "Earthshaker Khenra")[0];
    clear_summoning_sickness(&mut s, khenra);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, khenra);
    let blocks = crate::walk_block_declaration(&mut s);
    assert_eq!(blocks, [(big, vec![khenra])]);
}

/// Earthshaker Khenra's trigger on the stack with its target chosen; returns
/// the attacker, the target, and the Khenra after letting the opponent respond
/// via `respond`, then blockers the opponent has against `attacker`.
fn khenra_block_after(
    respond: impl FnOnce(
        &mut crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
        managym::state::game_object::PermanentId,
    ),
) -> Vec<(
    managym::state::game_object::PermanentId,
    Vec<managym::state::game_object::PermanentId>,
)> {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::play::{attack_with, cast, pay_rest, resolve_top, settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Earthshaker Khenra", "Gray Ogre", "Hill Giant"]);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let attacker = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, attacker);
    cast(&mut s, "Earthshaker Khenra");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(target)));
    let khenra = s.battlefield_permanents_named(0, "Earthshaker Khenra")[0];
    respond(&mut s, khenra, target);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    crate::walk_block_declaration(&mut s)
}

/// CR 608.2b: raising the target's power above the source's in response makes
/// it illegal on resolution, so it can still block.
#[test]
fn earthshaker_khenra_trigger_fizzles_when_target_outgrows_it() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;
    let blocks = khenra_block_after(|s, _, target| {
        set_counters(s, target, CounterKind::PlusOnePlusOne, 1);
    });
    assert_eq!(blocks.len(), 1, "the 3/3 Ogre may block");
}

/// CR 608.2h: with the Khenra gone, a still-legal target is checked against
/// the Khenra's last known power, so it can't block.
#[test]
fn earthshaker_khenra_uses_last_known_power_after_it_leaves() {
    use crate::support::game::move_card;
    use managym::state::zone::ZoneType;
    let blocks = khenra_block_after(|s, khenra, _| {
        let card = s.game().state.permanents[khenra].as_ref().unwrap().object;
        move_card(s, card, ZoneType::Graveyard);
    });
    assert!(blocks.is_empty(), "power 2 <= last known power 2");
}

/// CR 608.2h: a target outgrowing the Khenra's last known power is illegal.
#[test]
fn earthshaker_khenra_last_known_power_still_rejects_larger_targets() {
    use crate::support::game::{move_card, set_counters};
    use managym::state::{permanent::CounterKind, zone::ZoneType};
    let blocks = khenra_block_after(|s, khenra, target| {
        set_counters(s, target, CounterKind::PlusOnePlusOne, 1);
        let card = s.game().state.permanents[khenra].as_ref().unwrap().object;
        move_card(s, card, ZoneType::Graveyard);
    });
    assert_eq!(blocks.len(), 1);
}

/// Eternalize makes a 4/4 token whose own enter trigger compares against
/// power 4, so a power-3 creature is now a legal target.
#[test]
fn earthshaker_khenra_eternalized_token_uses_power_four() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate_card, pay_rest, resolve_top, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Earthshaker Khenra", "Hill Giant"]);
    let big = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = plant_in_graveyard(&mut s, 0, "Earthshaker Khenra");
    activate_card(&mut s, card, 0);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(big)), "power 3 <= 4");
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Earthshaker Khenra")[0];
    assert_eq!(s.game().characteristics(token).pt(), (4, 4));
}

/// Eternalize Khenra from the graveyard (ability 0) and answer its entry
/// trigger by targeting `target`, if any is given.
fn eternalize_khenra(
    s: &mut crate::support::game::Scenario,
    card: managym::state::game_object::ObjectId,
) {
    use crate::support::play::{activate_card, pay_rest};
    activate_card(s, card, 0);
    pay_rest(s);
}

/// 2017-07-14: the eternalize cost exiles the card at once, and the token
/// copy's own "enters" trigger fires and can target.
#[test]
fn earthshaker_khenra_eternalize_exiles_immediately_and_the_token_triggers() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{resolve_top, settle};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Earthshaker Khenra", "Gray Ogre"]);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = plant_in_graveyard(&mut s, 0, "Earthshaker Khenra");
    eternalize_khenra(&mut s, card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile), "exiled as a cost");
    resolve_top(&mut s);
    assert!(
        s.choose_target(Target::Permanent(target)),
        "the token's enter trigger asks for a target"
    );
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Earthshaker Khenra")[0];
    assert_eq!(s.game().characteristics(token).pt(), (4, 4));
}

/// 2017-07-14: a creature card with eternalize put into the graveyard in a
/// main phase leaves its owner priority to eternalize before anything can
/// exile it.
#[test]
fn earthshaker_khenra_can_eternalize_with_priority_right_after_dying() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::zone_of;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Earthshaker Khenra"]);
    let khenra = s.force_permanent_on_battlefield(0, "Earthshaker Khenra");
    let card = crate::support::inspect::card_of(&s, khenra);
    let grave = move_card(&mut s, card, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    eternalize_khenra(&mut s, grave);
    assert_eq!(zone_of(&s, grave), Some(ZoneType::Exile));
}

/// 2017-07-14: static abilities raise the Khenra's power in time to target a
/// larger creature.
#[test]
fn earthshaker_khenra_counts_static_power_boosts_when_targeting() {
    use crate::support::game::five_color_setup;
    use crate::support::play::{cast, pay_rest, resolve_top};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Earthshaker Khenra", "Hill Giant", "Wedding Festivity"]);
    let big = s.force_permanent_on_battlefield(1, "Hill Giant");
    s.force_permanent_on_battlefield(0, "Wedding Festivity");
    cast(&mut s, "Earthshaker Khenra");
    pay_rest(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(big)), "power 3 <= 3");
}

/// 2017-07-14: power is checked when targeting and on resolution; growth
/// after resolution doesn't let the creature block.
#[test]
fn earthshaker_khenra_target_still_cannot_block_after_it_grows() {
    use crate::support::game::{clear_summoning_sickness, set_counters};
    use managym::state::permanent::CounterKind;
    let blocks_after = |grow: bool| {
        use crate::support::game::five_color_setup;
        use crate::support::play::{attack_with, cast, pay_rest, resolve_top, settle};
        use managym::{flow::turn::StepKind, state::game_object::Target};
        let mut s = five_color_setup(&["Earthshaker Khenra", "Gray Ogre", "Hill Giant"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let attacker = s.force_permanent_on_battlefield(0, "Hill Giant");
        clear_summoning_sickness(&mut s, attacker);
        cast(&mut s, "Earthshaker Khenra");
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        if grow {
            set_counters(&mut s, target, CounterKind::PlusOnePlusOne, 2);
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        crate::walk_block_declaration(&mut s)
    };
    assert!(blocks_after(false).is_empty());
    assert!(blocks_after(true).is_empty());
}

/// The eternalized token is a 4/4 black Zombie Jackal Warrior with no mana
/// cost (mana value 0).
#[test]
fn earthshaker_khenra_eternalized_token_has_mana_value_zero_and_zombie_jackal_warrior() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::play::{activate_card, pay_rest, resolve_top, settle};

    let mut s = five_color_setup(&["Earthshaker Khenra"]);
    let card = plant_in_graveyard(&mut s, 0, "Earthshaker Khenra");
    activate_card(&mut s, card, 0);
    pay_rest(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Earthshaker Khenra")[0];
    let c = s.game().characteristics(token);
    let id = s.game().state.permanents[token].as_ref().unwrap().id.0 as i32;
    let view = managym::agent::observation::Observation::for_player(
        s.game(),
        managym::state::game_object::PlayerId(0),
    );
    let row = view
        .agent_permanents
        .iter()
        .find(|row| row.id == id)
        .unwrap();
    assert_eq!(row.mana_value(), 0, "no mana cost");
    for t in ["Zombie", "Jackal", "Warrior"] {
        assert!(c.has_subtype(t), "{t}");
    }
}
