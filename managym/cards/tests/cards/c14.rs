//! Commander 2014 behavior through ordinary activation and combat.

use crate::support::{
    game::{five_color_setup, force_new_card_in_hand, layer_fixture, move_from_library, Scenario},
    inspect::{permanent_of, visible_permanent, zone_of},
    play::{cast, enter_and_settle, move_and_settle, play_and_settle, resolve_top, settle},
};
use managym::{
    agent::observation::Observation,
    flow::event::GameEvent,
    state::{
        card::{CardType, CardTypes, PrintedCharacteristics, StaticAbility, StaticScope},
        effect::Modification,
        game_object::{ObjectId, PlayerId, Target},
        predicate::CardPredicate,
        zone::ZoneType,
    },
};

#[test]
fn jazal_goldmane_pumps_only_attackers_by_the_attacker_count_until_end_of_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::keywords,
        play::{activate, settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::card::Keyword};

    let mut s = five_color_setup(&["Jazal Goldmane", "Gray Ogre"]);
    let jazal = s.force_permanent_on_battlefield(0, "Jazal Goldmane");
    assert!(keywords(&s, jazal).has(Keyword::FirstStrike));
    let ogres: Vec<_> = (0..3)
        .map(|_| {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            ogre
        })
        .collect();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    s.declare_attack();
    s.declare_attack();
    s.decline_attack();
    s.set_player_mana_pool(0, "3WW");
    activate(&mut s, jazal, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    let attacking = |s: &crate::support::game::Scenario,
                     id: managym::state::game_object::PermanentId| {
        s.game().state.permanents[id].as_ref().unwrap().attacking
    };
    let attackers: Vec<_> = ogres.iter().filter(|&&o| attacking(&s, o)).collect();
    assert_eq!(attackers.len(), 2);
    for &ogre in &ogres {
        let bonus = if attacking(&s, ogre) { 2 } else { 0 };
        assert_eq!(s.game().characteristics(ogre).pt(), (2 + bonus, 2 + bonus));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    for &ogre in &ogres {
        assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
    }
}

#[test]
fn dualcaster_mage_copies_a_spell_on_the_stack() {
    use crate::support::play::{cast, cast_only, settle, spend_colorless};
    let mut s = crate::support::game::five_color_setup(&["Deduce", "Dualcaster Mage"]);
    cast(&mut s, "Deduce");
    spend_colorless(&mut s);
    s.force_card_in_hand(1, "Dualcaster Mage");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    cast_only(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    assert_eq!(s.battlefield_permanents_named(1, "Clue Token").len(), 1);
}

/// Combat damage from a creature the caster doesn't control is prevented and
/// Comeuppance deals that much damage to that creature (CR 615.5), not to its
/// controller.
#[test]
fn comeuppance_prevents_combat_damage_and_deals_it_to_the_attacking_creature() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, permanent, zone_of},
        play::{attack_with_group, cast, settle, spend_colorless},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Comeuppance", "Llanowar Elves", "Gray Ogre"]);
    let attackers = ["Llanowar Elves", "Gray Ogre"].map(|name| {
        let attacker = s.force_permanent_on_battlefield(1, name);
        clear_summoning_sickness(&mut s, attacker);
        attacker
    });
    let cards = attackers.map(|id| card_of(&s, id));
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    s.pass_priority();
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Comeuppance");
    spend_colorless(&mut s);
    settle(&mut s);
    for id in attackers {
        assert_eq!(permanent(&s, id).damage, 0, "no damage on resolution");
    }
    s.advance_to_active_step(1, StepKind::EndOfCombat);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
    for card in cards {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }
}

/// Preventing damage can't happen while damage can't be prevented (CR
/// 615.12), so Comeuppance neither prevents nor retaliates.
#[test]
fn comeuppance_does_nothing_when_damage_cant_be_prevented() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::{attack_with, cast, settle, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            ability::DamageKind,
            effect::{Affected, EffectDuration, Modification},
            game_object::PlayerId,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&["Comeuppance", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    clear_summoning_sickness(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    s.game_mut().apply_continuous(
        None,
        PlayerId(1),
        [Affected::Player(PlayerId(1))],
        Modification::DamageCantBePrevented(DamageKind::Any),
        EffectDuration::EndOfTurn,
    );
    attack_with(&mut s, ogre);
    s.pass_priority();
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Comeuppance");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::EndOfCombat);
    s.assert_life(0, 18);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn comeuppance_deals_noncombat_damage_with_its_own_source() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, cast_card, resolve_top, spend_colorless},
    };
    use managym::{
        flow::event::{DamageTarget, GameEvent},
        state::game_object::{PlayerId, Target},
    };

    let mut s = five_color_setup(&["Comeuppance", "Lightning Bolt"]);
    let spell = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast(&mut s, "Comeuppance");
    let comeuppance = crate::support::inspect::top_spell(&s).object;
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.pass_priority();
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.assert_life(0, 20);
    s.assert_life(1, 17);
    let events = s.drain_events();
    assert!(events.iter().any(|event| matches!(event,
        GameEvent::DamageDealt {
            source: Some(source),
            target: DamageTarget::Player(PlayerId(1)),
            amount: 3,
            combat: false,
            ..
        } if *source == comeuppance
    )));
}

#[test]
fn comeuppance_on_both_sides_draws_when_spell_damage_repeats() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_top, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Comeuppance", "Lightning Bolt"]);
    let first = force_new_card_in_hand(&mut s, 0, "Comeuppance");
    let second = force_new_card_in_hand(&mut s, 1, "Comeuppance");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, first);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.pass_priority();
    cast_card(&mut s, second);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    resolve_top(&mut s);

    assert!(s.game().state.mandatory_loop_draw());
    s.assert_life(0, 20);
    s.assert_life(1, 20);
}

#[test]
fn comeuppance_protects_player_and_planeswalker_in_one_combat() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters},
        inspect::{card_of, permanent, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{
            game_object::{AttackTarget, PlayerId},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&[
        "Comeuppance",
        "Gray Ogre",
        "Vampire Nighthawk",
        "Kaito, Cunning Infiltrator",
    ]);
    let walker = s.force_permanent_on_battlefield(0, "Kaito, Cunning Infiltrator");
    let loyalty = 3;
    set_counters(&mut s, walker, CounterKind::Loyalty, loyalty);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let nighthawk = s.force_permanent_on_battlefield(1, "Vampire Nighthawk");
    clear_summoning_sickness(&mut s, ogre);
    clear_summoning_sickness(&mut s, nighthawk);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    for defender in [
        AttackTarget::Player(PlayerId(0)),
        AttackTarget::Permanent(permanent(&s, walker).object),
    ] {
        let index = s.action_space().actions.iter().position(|action| {
            matches!(action, Action::DeclareAttacker { attack: Some(target), .. } if *target == defender)
        }).unwrap();
        s.step_action(index);
    }
    s.pass_priority();
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Comeuppance");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::EndOfCombat);

    s.assert_life(0, 20);
    s.assert_life(1, 20);
    assert_eq!(
        permanent(&s, walker).counter_count(CounterKind::Loyalty),
        loyalty
    );
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    // Comeuppance's damage doesn't inherit the Nighthawk's deathtouch or lifelink.
    assert_eq!(permanent(&s, nighthawk).damage, 2);
}

#[test]
fn comeuppance_prevents_damage_from_a_sacrificed_creature_without_hitting_its_controller() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{activate, cast_card, resolve_top, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Comeuppance", "Fanatical Firebrand"]);
    let firebrand = s.force_permanent_on_battlefield(1, "Fanatical Firebrand");
    let spell = force_new_card_in_hand(&mut s, 0, "Comeuppance");
    cast_card(&mut s, spell);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.pass_priority();
    activate(&mut s, firebrand, 0);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    resolve_top(&mut s);
    s.assert_life(0, 20);
    s.assert_life(1, 20);
}

#[test]
fn comeuppance_retaliation_respects_protection_from_white() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::permanent,
        play::{attack_with, cast, settle, spend_colorless},
    };
    use managym::flow::turn::StepKind;

    let dragon = "Ureni, the Song Unending";
    let mut s = five_color_setup(&["Comeuppance", dragon]);
    let attacker = s.force_permanent_on_battlefield(1, dragon);
    clear_summoning_sickness(&mut s, attacker);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, attacker);
    s.pass_priority();
    s.set_player_mana_pool(0, "3W");
    cast(&mut s, "Comeuppance");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::EndOfCombat);

    s.assert_life(0, 20);
    s.assert_life(1, 20);
    assert_eq!(permanent(&s, attacker).damage, 0);
}

#[test]
fn comeuppance_leaves_own_damage_and_damage_to_own_creatures_alone() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, resolve_top, spend_colorless},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Comeuppance", "Lightning Bolt", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let creature = card_of(&s, ogre);
    let shield = force_new_card_in_hand(&mut s, 0, "Comeuppance");
    let own_bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    let opposing_bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, shield);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    cast_card(&mut s, own_bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    s.pass_priority();
    cast_card(&mut s, opposing_bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);

    s.assert_life(0, 17);
    s.assert_life(1, 20);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Graveyard));
}

const PURPHOROS: &str = "Purphoros, God of the Forge";

fn priest_with_tremors(cards: &[&str]) -> Scenario {
    let mut deck = vec!["Containment Priest", "Impact Tremors"];
    deck.extend_from_slice(cards);
    let mut s = five_color_setup(&deck);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    s.force_permanent_on_battlefield(0, "Impact Tremors");
    s
}

fn assert_visible_enchantment(s: &Scenario, card: ObjectId, is_creature: bool) {
    let id = permanent_of(s, card).unwrap();
    assert_eq!(s.game().characteristics(id).is_creature(), is_creature);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let types = &visible_permanent(s.game(), &view, id)
            .characteristics
            .card_types;
        assert!(types.is_enchantment);
        assert_eq!(types.is_creature, is_creature);
    }
}

fn animate_artifacts(s: &mut Scenario) {
    // March of the Machines' type change, with fixed P/T so a Clue survives.
    layer_fixture(
        s,
        "Gray Ogre",
        PrintedCharacteristics {
            name: "Artifact animation".into(),
            types: CardTypes::new([CardType::Enchantment]),
            statics: vec![StaticAbility::continuous(
                StaticScope::all(
                    CardPredicate::card_type(CardType::Artifact)
                        .and_not(CardPredicate::card_type(CardType::Creature)),
                ),
                None,
                vec![
                    Modification::BecomeCreature,
                    Modification::SetBasePt {
                        power: Some(2.into()),
                        toughness: Some(2.into()),
                    },
                ],
            )],
            ..Default::default()
        },
    );
}

fn priest_exiles_from_hand(s: &mut Scenario, name: &str) {
    let hand = force_new_card_in_hand(s, 0, name);
    let printed = s.game().state[hand].types;
    s.drain_events();
    let exiled = move_and_settle(s, hand, ZoneType::Battlefield);
    assert_eq!(zone_of(s, exiled), Some(ZoneType::Exile));
    // CR 614.6: no intervening battlefield appearance or enter trigger.
    let moves: Vec<_> = s
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            GameEvent::CardMoved {
                from,
                to,
                object_id,
                ..
            } => Some((from, to, object_id)),
            _ => None,
        })
        .collect();
    assert_eq!(moves, [(Some(ZoneType::Hand), ZoneType::Exile, exiled)]);
    s.assert_life(1, 20);
    for viewer in [PlayerId(0), PlayerId(1)] {
        let view = Observation::for_player(s.game(), viewer);
        let card = view
            .agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .find(|c| c.id == s.game().state[exiled].id.0 as i32)
            .unwrap();
        assert_eq!(card.zone, ZoneType::Exile);
        assert!(!card.face_down);
        assert_eq!(card.characteristics.name, name);
        let types = &card.characteristics.card_types;
        assert_eq!(types.is_creature, printed.is_creature());
        assert_eq!(types.is_artifact, printed.is_artifact());
    }
}

/// CR 614.12: check the entrant as it would exist on the battlefield.
#[test]
fn containment_priest_judges_an_uncast_entrant_by_its_prospective_creature_type() {
    let mut s = priest_with_tremors(&["Gray Ogre", "Sol Ring", PURPHOROS]);
    animate_artifacts(&mut s);
    let hidden = force_new_card_in_hand(&mut s, 0, "Forest");
    priest_exiles_from_hand(&mut s, "Sol Ring");
    assert_eq!(zone_of(&s, hidden), Some(ZoneType::Hand));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(!opponent
        .opponent_cards
        .iter()
        .any(|c| c.zone == ZoneType::Hand));

    let god = enter_and_settle(&mut s, PURPHOROS);
    assert_visible_enchantment(&s, god, false);
    s.assert_life(1, 20);
}

#[test]
fn containment_priest_spares_unanimated_artifacts_cast_artifacts_and_tokens() {
    let mut s = priest_with_tremors(&["Gray Ogre", "Sol Ring", "Deduce"]);
    let mut plain = s.clone();
    let ring = enter_and_settle(&mut plain, "Sol Ring");
    let ring = permanent_of(&plain, ring).unwrap();
    let unanimated = plain.game().characteristics(ring);
    assert!(unanimated.types.is_artifact() && !unanimated.is_creature());
    plain.assert_life(1, 20);

    animate_artifacts(&mut s);
    for (spell, entrant) in [("Sol Ring", "Sol Ring"), ("Deduce", "Clue Token")] {
        let mut branch = s.clone();
        play_and_settle(&mut branch, spell);
        branch.assert_life(1, 19);
        let id = branch.battlefield_permanents_named(0, entrant)[0];
        for viewer in [PlayerId(0), PlayerId(1)] {
            let view = Observation::for_player(branch.game(), viewer);
            let permanent = visible_permanent(branch.game(), &view, id);
            assert_eq!(permanent.is_token, entrant == "Clue Token");
            let c = &permanent.characteristics;
            assert!(c.card_types.is_artifact && c.card_types.is_creature);
            assert_eq!((c.power, c.toughness), (2, 2));
            assert!(!view
                .agent_cards
                .iter()
                .chain(&view.opponent_cards)
                .any(|c| c.zone == ZoneType::Exile));
        }
    }
}

#[test]
fn containment_priest_checks_midnight_manglers_own_type_grant_off_turn() {
    let mut s = five_color_setup(&["Containment Priest", "Midnight Mangler"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    for (owner, expected) in [(1, ZoneType::Exile), (0, ZoneType::Battlefield)] {
        let vehicle = move_from_library(&mut s, owner, "Midnight Mangler", ZoneType::Battlefield);
        assert_eq!(zone_of(&s, vehicle), Some(expected));
    }
}

#[test]
fn containment_priest_checks_devotion_before_purphoros_counts_itself() {
    let mut s = priest_with_tremors(&["Wall of Stone", "Monastery Swiftspear", PURPHOROS]);
    // Four red symbols before entry, including one from Impact Tremors.
    s.force_permanent_on_battlefield(0, "Wall of Stone");
    s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    let mut four = s.clone();
    s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    let mut five = s.clone();
    priest_exiles_from_hand(&mut five, PURPHOROS);

    // CR 614.12, 603.6a (ruling 9f3879e10ba1): only arrival includes the God.
    let uncast = enter_and_settle(&mut four, PURPHOROS);
    let cast = play_and_settle(&mut s, PURPHOROS);
    for (scenario, god) in [(&four, uncast), (&s, cast)] {
        scenario.assert_life(1, 19);
        assert_visible_enchantment(scenario, god, true);
    }
}

#[test]
fn containment_priest_spares_a_creature_entering_as_an_enchantment() {
    let mut s = priest_with_tremors(&["Gray Ogre"]);
    layer_fixture(
        &mut s,
        "Gray Ogre",
        PrintedCharacteristics {
            name: "Creatures become enchantments".into(),
            types: CardTypes::new([CardType::Enchantment]),
            statics: vec![StaticAbility::continuous(
                StaticScope::all(CardPredicate::card_type(CardType::Creature)),
                None,
                vec![Modification::SetTypes {
                    types: vec![CardType::Enchantment],
                    subtypes: vec![],
                }],
            )],
            ..Default::default()
        },
    );
    let ogre = enter_and_settle(&mut s, "Gray Ogre");
    assert_visible_enchantment(&s, ogre, false);
    s.assert_life(1, 20);
}

/// CR 616.1c, 616.1f: apply the copy first, then evaluate the resulting types.
#[test]
fn containment_priest_rechecks_the_animated_type_after_copying() {
    let mut s = five_color_setup(&[
        "Containment Priest",
        "Sol Ring",
        "Reanimate",
        "Clever Impersonator",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let grave = move_from_library(&mut s, 0, "Clever Impersonator", ZoneType::Graveyard);
    for animated in [false, true] {
        let mut branch = s.clone();
        if animated {
            animate_artifacts(&mut branch);
        }
        branch.set_player_mana_pool(0, "B");
        cast(&mut branch, "Reanimate");
        assert!(branch.choose_target(Target::GraveyardCard(grave)));
        resolve_top(&mut branch);
        if !animated {
            let mut declined = branch.clone();
            settle(&mut declined);
            assert_eq!(zone_of(&declined, grave), Some(ZoneType::Exile));
        }
        assert!(branch.choose_target(Target::Permanent(ring)));
        settle(&mut branch);
        if animated {
            assert_eq!(zone_of(&branch, grave), Some(ZoneType::Exile));
        } else {
            let copy = permanent_of(&branch, grave).unwrap();
            assert_eq!(branch.game().characteristics(copy).name, "Sol Ring");
        }
    }
}

#[test]
fn containment_priest_exiles_both_players_exhume_choices() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Containment Priest", "Exhume", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    let creatures = [0, 1].map(|owner| plant_in_graveyard(&mut s, owner, "Gray Ogre"));
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, "Exhume");
    settle(&mut s);
    for card in creatures {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
}

#[test]
fn containment_priest_exiles_an_uncast_nontoken_creature_but_not_a_cast_one() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{now, zone_of},
        play::{cast_card, enter_and_settle, resolve_top, settle, spend_colorless},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Containment Priest", "Gray Ogre", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    // CR 614.1a: put onto the battlefield by an effect, not cast.
    let uncast = enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!(zone_of(&s, now(&s, uncast)), Some(ZoneType::Exile));

    // CR 601.2a, 608.3: a cast creature spell resolves normally.
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, ogre);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, ogre)), Some(ZoneType::Battlefield));
}

/// CR 601.2a, 614.12: a creature cast from the graveyard is a spell, so
/// Containment Priest does not exile it as it enters.
#[test]
fn containment_priest_spares_a_creature_cast_from_the_graveyard() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{now, zone_of},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Containment Priest", "Gravecrawler", "Rotting Rats"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    s.force_permanent_on_battlefield(0, "Rotting Rats");
    let card = plant_in_graveyard(&mut s, 0, "Gravecrawler");
    s.set_player_mana_pool(0, "B");
    cast_card(&mut s, card);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Battlefield));
}

#[test]
fn containment_priest_lets_creature_tokens_enter() {
    use crate::support::{game::five_color_setup, play::play_and_settle};

    // CR 614.12, Oracle ruling: Containment Priest says "nontoken", so
    // creature tokens created by an effect enter normally.
    let mut s = five_color_setup(&["Containment Priest", "Heroic Reinforcements"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    play_and_settle(&mut s, "Heroic Reinforcements");
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 2);
}

#[test]
fn containment_priest_exiles_creatures_entering_together_but_spares_a_noncreature_god() {
    use crate::support::{
        cards::resolve_genesis_wave_into,
        game::five_color_unfunded_setup,
        inspect::{now, zone_of},
        play::enter_and_settle,
    };
    use managym::state::zone::ZoneType;

    // CR 614.1a, 614.12: each uncast creature in the same entry event is replaced.
    let mut s = five_color_unfunded_setup(&[
        "Containment Priest",
        "Genesis Wave",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    s.set_player_mana_pool(0, "4GGG");
    let entering = resolve_genesis_wave_into(&mut s, &["Gray Ogre", "Hill Giant"], 4);
    for card in entering {
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
    }

    // CR 614.12: a God that is not a creature as it would enter is not replaced.
    let mut s = five_color_unfunded_setup(&["Containment Priest", "Purphoros, God of the Forge"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    let god = enter_and_settle(&mut s, "Purphoros, God of the Forge");
    assert_eq!(zone_of(&s, now(&s, god)), Some(ZoneType::Battlefield));
}

/// CR 614.12: Containment Priest entering with other creatures (here via
/// Genesis Wave) is not yet on the battlefield, so it neither exiles them nor
/// itself.
#[test]
fn containment_priest_entering_with_other_creatures_exiles_nothing() {
    use crate::support::{
        cards::resolve_genesis_wave_into,
        game::five_color_unfunded_setup,
        inspect::{now, zone_of},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Genesis Wave", "Containment Priest", "Gray Ogre"]);
    s.set_player_mana_pool(0, "4GGG");
    let entering = resolve_genesis_wave_into(&mut s, &["Containment Priest", "Gray Ogre"], 4);
    for card in entering {
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Battlefield));
    }
}

/// CR 614.6: an uncast Phylactery Lich sent to exile by Containment Priest
/// never enters, so it puts no phylactery counter on an artifact.
#[test]
fn containment_priest_exiling_an_uncast_phylactery_lich_places_no_counter() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, now, zone_of},
        play::{enter_and_settle, settle},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Containment Priest", "Phylactery Lich", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Containment Priest");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let lich = enter_and_settle(&mut s, "Phylactery Lich");
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, lich)), Some(ZoneType::Exile));
    assert_eq!(counters_of(&s, ring, CounterKind::Phylactery), 0);
}

/// Titania, Protector of Argoth: land recursion and Elementals.
mod titania_protector_of_argoth {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{card_of, offered_targets},
        play::{enter_and_settle, enter_until_target, move_and_settle, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    #[test]
    fn returns_the_targeted_land_card_and_makes_an_elemental() {
        let mut s = five_color_setup(&["Titania, Protector of Argoth", "Forest"]);
        let forest = plant_in_graveyard(&mut s, 0, "Forest");
        enter_until_target(&mut s, "Titania, Protector of Argoth");
        let target = offered_targets(&s)
            .into_iter()
            .find(|t| matches!(t, Target::GraveyardCard(o) if *o == forest))
            .expect("the graveyard Forest is offered");
        assert!(s.choose_target(target));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
    }

    #[test]
    fn a_land_dying_creates_a_five_three_elemental() {
        let mut s = five_color_setup(&["Titania, Protector of Argoth"]);
        enter_and_settle(&mut s, "Titania, Protector of Argoth");
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        let card = card_of(&s, forest);
        move_and_settle(&mut s, card, ZoneType::Graveyard);
        assert_eq!(
            s.battlefield_permanents_named(0, "Elemental Token").len(),
            1
        );
    }
}
