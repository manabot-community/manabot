//! Tests for cards filed in `src/atq.rs`, in card order.

use crate::support::{
    game::{five_color_unfunded_setup, plant_in_graveyard},
    inspect::{card_of, top_activation, zone_of},
    play::{activate, settle},
};
use managym::{
    agent::observation::Observation,
    state::{
        game_object::PlayerId,
        payment::{How, Toward},
        zone::ZoneType,
    },
};

/// Feldon's Cane is exiled, not sacrificed, as its ability is activated: the
/// receipt says so, it is not in the graveyard its ability then shuffles into
/// the library, and it stays exiled.
#[test]
fn feldons_cane_is_exiled_as_a_cost_and_shuffles_the_graveyard_into_the_library() {
    let mut s = five_color_unfunded_setup(&["Feldon's Cane", "Gray Ogre", "Hill Giant"]);
    let cane = s.force_permanent_on_battlefield(0, "Feldon's Cane");
    let cane_card = card_of(&s, cane);
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    let library = s.zone_size(0, ZoneType::Library);
    activate(&mut s, cane, 0);
    assert_eq!(zone_of(&s, cane_card), Some(ZoneType::Exile));
    let paid = &top_activation(&s).paid;
    assert_eq!(paid.contributed(How::Exiled, Toward::Printed).count(), 1);
    assert_eq!(paid.contributed(How::Tapped, Toward::Printed).count(), 1);
    assert_eq!(paid.paid_as(How::Sacrificed).count(), 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
    settle(&mut s);
    s.assert_zone_size(0, ZoneType::Graveyard, 0);
    s.assert_zone_size(0, ZoneType::Library, library + 2);
    assert_eq!(zone_of(&s, cane_card), Some(ZoneType::Exile));
}

#[test]
fn strip_mine_destroys_any_land() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Strip Mine"]);
    let mine = s.force_permanent_on_battlefield(0, "Strip Mine");
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    activate(&mut s, mine, 0);
    assert!(s.choose_target(Target::Permanent(forest)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    assert!(s.battlefield_permanents_named(0, "Strip Mine").is_empty());
}

/// Mishra's Factory animates into a 2/2 Assembly-Worker artifact that is still
/// a land, and its tap ability pumps any Assembly-Worker, itself included.
#[test]
fn mishras_factory_animates_and_pumps_itself_once_untapped() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{activate, animate_land, settle},
    };
    use managym::state::target::Target;

    let mut s = five_color_setup(&["Mishra's Factory"]);
    let factory = s.force_permanent_on_battlefield(0, "Mishra's Factory");
    clear_summoning_sickness(&mut s, factory);
    animate_land(&mut s, factory, 0, "1");
    let view = s.game().characteristics(factory);
    assert!(view.is_creature() && view.is_land() && view.types.is_artifact());
    assert!(view.has_subtype("Assembly-Worker"));
    assert_eq!(view.pt(), (2, 2));
    drop(view);
    activate(&mut s, factory, 1);
    assert!(s.choose_target(Target::Permanent(factory)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(factory).pt(), (3, 3));
}

#[test]
fn mishras_factory_summoning_sickness_binds_once_it_is_a_creature() {
    crate::support::play::manland_summoning_sickness("Mishra's Factory", 0, "1");
}

/// CR 106.6, 601.2h: Mishra's Workshop's three colorless mana pays only for
/// artifact spells: it funds an artifact spell, not a creature spell.
#[test]
fn mishras_workshop_pays_only_for_artifact_spells() {
    use crate::support::{game::force_new_card_in_hand, play::castable};

    let mut s = five_color_unfunded_setup(&["Mishra's Workshop", "Pentad Prism", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let prism = force_new_card_in_hand(&mut s, 0, "Pentad Prism");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    assert!(castable(&mut s, prism), "an artifact spell is payable");
    assert!(!castable(&mut s, ogre), "a creature spell is not");
}

/// Ruling 2004-10-04: Workshop mana may not pay a cost imposed after the
/// spell is cast, such as Spell Pierce's "unless its controller pays {2}".
#[test]
fn mishras_workshop_mana_cannot_pay_a_resolving_cost() {
    use crate::support::{game::force_new_card_in_hand, inspect::top_spell, play::cast_card};
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, player::ManaPayment},
    };

    let mut s = five_color_unfunded_setup(&["Mishra's Workshop", "Pentad Prism", "Spell Pierce"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let prism = force_new_card_in_hand(&mut s, 0, "Pentad Prism");
    cast_card(&mut s, prism);
    let spell = top_spell(&s).object;
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    let pierce = force_new_card_in_hand(&mut s, 1, "Spell Pierce");
    cast_card(&mut s, pierce);
    assert!(s.choose_target(Target::StackSpell(spell)));
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(
        s.action_space().actions.len(),
        1,
        "only declining is offered"
    );
}

/// Ruling 2004-10-04: Workshop mana pays a cost printed in the artifact
/// spell's own text, here Walking Ballista's `{X}{X}` with X = 1.
#[test]
fn mishras_workshop_pays_the_x_cost_printed_in_an_artifact_spells_text() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{counters_of, permanent_named},
        play::{cast_card, choose_mode},
    };
    use managym::state::{permanent::CounterKind, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Mishra's Workshop", "Walking Ballista"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let ballista = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    cast_card(&mut s, ballista);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let ballista = permanent_named(&s, "Walking Ballista");
    assert_eq!(counters_of(&s, ballista, CounterKind::PlusOnePlusOne), 1);
}

/// Ruling 2004-10-04: Workshop mana pays additional costs of an artifact
/// spell, such as the {1} tax of Thalia, Guardian of Thraben on Pentad Prism.
#[test]
fn mishras_workshop_pays_a_cost_increase_on_an_artifact_spell() {
    use crate::support::{game::force_new_card_in_hand, play::castable};

    let mut s = five_color_unfunded_setup(&["Mishra's Workshop", "Pentad Prism"]);
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let prism = force_new_card_in_hand(&mut s, 0, "Pentad Prism");
    assert!(castable(&mut s, prism), "{{2}} is covered by three mana");
    let mut s = five_color_unfunded_setup(&[
        "Mishra's Workshop",
        "Pentad Prism",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let prism = force_new_card_in_hand(&mut s, 0, "Pentad Prism");
    assert!(castable(&mut s, prism), "the taxed {{3}} is still covered");
}

/// CR 106.6: Workshop mana cannot pay Relic of Sauron's `{3}, {T}` ability, so
/// with only Workshop mana the loot ability is not offered.
#[test]
fn mishras_workshop_mana_cannot_activate_an_artifact_ability() {
    use managym::agent::action::Action;

    let mut s = five_color_unfunded_setup(&["Mishra's Workshop", "Relic of Sauron"]);
    s.force_permanent_on_battlefield(0, "Mishra's Workshop");
    let relic = s.force_permanent_on_battlefield(0, "Relic of Sauron");
    s.game_mut().scenario_refresh_priority().unwrap();
    let loot = s.action_space().actions.iter().any(|a| {
        matches!(a, Action::ActivateAbility { permanent, ability_index: 1, .. } if *permanent == relic)
    });
    assert!(!loot, "Workshop mana is restricted to artifact spells");
}

/// The Rack's trigger belongs to the chosen player's upkeep (CR 607.2d, 503.1):
/// X is 3 minus their hand, and nothing happens at three or more cards.
#[test]
fn the_rack_damages_the_chosen_player_by_three_minus_their_hand() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::ValueChoice},
    };

    for (hand, damage) in [(0, 3), (1, 2), (2, 1), (3, 0), (4, 0)] {
        let mut s = five_color_setup(&["The Rack", "Gray Ogre"]);
        let rack = s.force_permanent_on_battlefield(0, "The Rack");
        s.game_mut().state.permanents[rack].as_mut().unwrap().chosen =
            Some(ValueChoice::Opponent(PlayerId(1)).into());
        s.game_mut().scenario_clear_hand(PlayerId(1));
        for _ in 0..hand {
            crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        let life = s.life(1);
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle(&mut s);
        s.assert_life(1, life - damage);
    }
}

/// The controller's own upkeep never triggers it, and a new controller's
/// upkeep is the chosen player's when the choice names them (2004-10-04).
#[test]
fn the_rack_keeps_its_chosen_player_when_control_changes() {
    use crate::support::{game::five_color_setup, play::cast};
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::ValueChoice,
        },
    };

    let mut s = five_color_setup(&["The Rack", "Harmless Offering"]);
    let rack = s.force_permanent_on_battlefield(0, "The Rack");
    s.game_mut().state.permanents[rack].as_mut().unwrap().chosen =
        Some(ValueChoice::Opponent(PlayerId(1)).into());
    s.game_mut().scenario_clear_hand(PlayerId(0));
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let (mine, theirs) = (s.life(0), s.life(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(1, theirs - 3);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(0, mine);
    s.assert_life(1, theirs - 3);

    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "2R");
    cast(&mut s, "Harmless Offering");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(rack)));
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[rack].as_ref().unwrap().controller,
        PlayerId(1)
    );
    s.game_mut().scenario_clear_hand(PlayerId(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    settle(&mut s);
    s.assert_life(1, theirs - 6);
    s.assert_life(0, mine);
}

/// CR 608.2h, 607.2d: the choice made as The Rack entered is its entry
/// choice, and the trigger still uses it when The Rack is destroyed with the
/// trigger on the stack.
#[test]
fn the_rack_enters_choosing_an_opponent_and_still_damages_after_leaving() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{play_and_settle, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::PlayerId, permanent::ValueChoice, zone::ZoneType},
    };

    let mut s = five_color_setup(&["The Rack"]);
    let rack = play_and_settle(&mut s, "The Rack");
    let permanent = s.battlefield_permanents_named(0, "The Rack")[0];
    assert_eq!(
        s.game().state.permanents[permanent]
            .as_ref()
            .unwrap()
            .chosen,
        Some(ValueChoice::Opponent(PlayerId(1)).into())
    );
    s.game_mut().scenario_clear_hand(PlayerId(1));
    let life = s.life(1);
    s.advance_to_active_step(1, StepKind::Upkeep);
    // The trigger is waiting; destroy The Rack before it resolves.
    let card = card_of(&s, permanent);
    crate::support::game::move_card(&mut s, rack, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert_eq!(
        crate::support::inspect::zone_of(&s, card),
        Some(ZoneType::Graveyard)
    );
    s.assert_life(1, life - 3);
}

/// Candelabra of Tawnos untaps exactly X chosen lands, including an
/// opponent's, and taps itself as a cost.
#[test]
fn candelabra_of_tawnos_untaps_x_target_lands() {
    use crate::support::{game::five_color_setup, inspect::tapped};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Candelabra of Tawnos", "Forest"]);
    let candelabra = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let mine = s.force_permanent_on_battlefield(0, "Forest");
    let theirs = s.force_permanent_on_battlefield(1, "Forest");
    let untouched = s.force_permanent_on_battlefield(0, "Forest");
    for land in [mine, theirs, untouched] {
        s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, candelabra, 0);
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, candelabra));
    assert!(!tapped(&s, mine));
    assert!(!tapped(&s, theirs));
    assert!(tapped(&s, untouched));
}

/// Candelabra of Tawnos may target an untapped land, and its untap is a normal
/// ability: the tapped target stays tapped until the ability resolves
/// (WotC 2004-10-04).
#[test]
fn candelabra_of_tawnos_may_target_an_untapped_land_through_the_stack() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{activate, resolve_top},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Candelabra of Tawnos", "Forest"]);
    let candelabra = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let untapped = s.force_permanent_on_battlefield(0, "Forest");
    let spent = s.force_permanent_on_battlefield(0, "Forest");
    s.game_mut().state.permanents[spent]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, candelabra, 0);
    crate::support::play::choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::Permanent(untapped)));
    assert!(s.choose_target(Target::Permanent(spent)));
    crate::support::play::pay_rest(&mut s);
    assert!(tapped(&s, spent));
    resolve_top(&mut s);
    assert!(!tapped(&s, untapped));
    assert!(!tapped(&s, spent));
}

/// Candelabra of Tawnos with X = 0 chooses no targets, still taps itself as a
/// cost, and leaves every tapped land tapped.
#[test]
fn candelabra_of_tawnos_with_x_zero_has_no_targets_and_untaps_nothing() {
    use crate::support::{game::five_color_setup, inspect::tapped};

    let mut s = five_color_setup(&["Candelabra of Tawnos", "Forest"]);
    let candelabra = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let land = s.force_permanent_on_battlefield(0, "Forest");
    s.game_mut().state.permanents[land].as_mut().unwrap().tapped = true;
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, candelabra, 0);
    crate::support::play::choose_mode(&mut s, 0);
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert!(tapped(&s, candelabra));
    assert!(tapped(&s, land));
}

/// Cast Transmute Artifact sacrificing Candelabra of Tawnos (mana value 1) and
/// finding `found`; `answer` answers the owed `{X}` with the action label that
/// contains it. Returns where the sacrificed card and the found card ended.
fn transmute(found: &str, answer: Option<&str>) -> (Option<ZoneType>, Option<ZoneType>) {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::library_card,
        play::{cast_card, choose, pass_until, pay_rest, resolve_top, select_card},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Transmute Artifact", "Candelabra of Tawnos", found]);
    let sacrificed = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let sacrificed = card_of(&s, sacrificed);
    let spell = force_new_card_in_hand(&mut s, 0, "Transmute Artifact");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    select_card(&mut s, sacrificed);
    let artifact = library_card(&s, 0, found);
    select_card(&mut s, artifact);
    if let Some(answer) = answer {
        choose(&mut s, |a| format!("{a:?}").contains(answer));
        pay_rest(&mut s);
    }
    settle(&mut s);
    (zone_of(&s, sacrificed), zone_of(&s, artifact))
}

/// An artifact of equal or lesser mana value enters with no payment prompt.
#[test]
fn transmute_artifact_puts_an_artifact_of_equal_value_onto_the_battlefield() {
    let (sacrificed, found) = transmute("The Rack", None);
    assert_eq!(sacrificed, Some(ZoneType::Graveyard));
    assert_eq!(found, Some(ZoneType::Battlefield));
}

/// While Transmute Artifact waits on the optional payment of the difference,
/// the opponent's observation does not expose the found artifact in the owner's
/// library (CR 401.5), and the owner's observation round-trips through JSON.
#[test]
fn transmute_artifact_suspended_on_the_payment_hides_the_found_artifact() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::library_card,
        play::{cast_card, pass_until, pay_rest, resolve_top, select_card},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&[
        "Transmute Artifact",
        "Candelabra of Tawnos",
        "Ravenous Amulet",
    ]);
    let sacrificed = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let sacrificed = card_of(&s, sacrificed);
    let spell = force_new_card_in_hand(&mut s, 0, "Transmute Artifact");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    select_card(&mut s, sacrificed);
    let artifact = library_card(&s, 0, "Ravenous Amulet");
    select_card(&mut s, artifact);
    assert!(s.game().state.suspended_decision.is_some());
    let id = s.game().state[artifact].id.0 as i32;
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(opponent.opponent_cards.iter().all(|card| card.id != id));
    assert!(opponent.agent_cards.iter().all(|card| card.id != id));
    let owner = Observation::for_player(s.game(), PlayerId(0));
    let restored: Observation = serde_json::from_str(&owner.to_json()).unwrap();
    assert_eq!(restored.to_json(), owner.to_json());
}

/// A greater artifact enters if its owner pays the difference (the sacrificed
/// artifact's last-known mana value, 1), else it goes to the graveyard.
#[test]
fn transmute_artifact_pays_the_difference_or_sends_the_artifact_to_the_graveyard() {
    assert_eq!(
        transmute("Ravenous Amulet", Some("Pay")).1,
        Some(ZoneType::Battlefield)
    );
    assert_eq!(
        transmute("Ravenous Amulet", Some("Decline")).1,
        Some(ZoneType::Graveyard)
    );
}

/// With no artifact to sacrifice, "if you do" fails: nothing is searched for
/// (Forge `Transmute Artifact` script, CR 608.2c) and no selection is offered.
#[test]
fn transmute_artifact_without_an_artifact_to_sacrifice_does_nothing() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::library_card,
        play::{cast_card, pass_until, pay_rest, resolve_top},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Transmute Artifact", "The Rack"]);
    let spell = force_new_card_in_hand(&mut s, 0, "Transmute Artifact");
    let rack = library_card(&s, 0, "The Rack");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, rack), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
}

/// Failing to find an artifact still completes the spell after the sacrifice.
#[test]
fn transmute_artifact_with_no_artifact_in_the_library_still_sacrifices() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pass_until, pay_rest, resolve_top, select_card},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Transmute Artifact", "Candelabra of Tawnos"]);
    let sacrificed = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let sacrificed = card_of(&s, sacrificed);
    let spell = force_new_card_in_hand(&mut s, 0, "Transmute Artifact");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    resolve_top(&mut s);
    select_card(&mut s, sacrificed);
    settle(&mut s);
    assert_eq!(zone_of(&s, sacrificed), Some(ZoneType::Graveyard));
}

/// The sacrifice is an effect of the resolving spell, only one artifact is
/// sacrificed, and the artifact put onto the battlefield is not cast.
#[test]
fn transmute_artifact_sacrifice_is_an_effect_of_one_artifact_and_nothing_is_cast() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::library_card,
        play::{cast_card, pass_until, pay_rest, resolve_top, select_card},
    };
    use managym::{agent::action::ActionSpaceKind, flow::event::GameEvent};

    let mut s = five_color_setup(&["Transmute Artifact", "Candelabra of Tawnos", "The Rack"]);
    let first = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let second = s.force_permanent_on_battlefield(0, "Candelabra of Tawnos");
    let (first, second) = (card_of(&s, first), card_of(&s, second));
    let spell = force_new_card_in_hand(&mut s, 0, "Transmute Artifact");
    cast_card(&mut s, spell);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::Priority);
    assert_eq!(
        zone_of(&s, first),
        Some(ZoneType::Battlefield),
        "not a cost"
    );
    assert_eq!(
        zone_of(&s, second),
        Some(ZoneType::Battlefield),
        "not a cost"
    );
    resolve_top(&mut s);
    select_card(&mut s, first);
    let found = library_card(&s, 0, "The Rack");
    select_card(&mut s, found);
    settle(&mut s);
    assert_eq!(zone_of(&s, first), Some(ZoneType::Graveyard));
    assert_eq!(
        zone_of(&s, second),
        Some(ZoneType::Battlefield),
        "only one sacrificed"
    );
    assert_eq!(zone_of(&s, found), Some(ZoneType::Battlefield));
    let casts = s
        .drain_events()
        .into_iter()
        .filter(|e| matches!(e, GameEvent::SpellCast { .. }))
        .count();
    assert_eq!(casts, 1, "only Transmute Artifact itself was cast");
}
