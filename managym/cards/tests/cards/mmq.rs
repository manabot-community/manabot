//! Tests for cards filed in `src/mmq.rs`, in card order.

use managym::{
    agent::{action::ActionSpaceKind, observation::Observation},
    state::{game_object::PlayerId, zone::ZoneType},
};

use crate::support::game::move_card;
use crate::support::inspect::{permanent_of, zone_of};
use crate::support::{
    game::five_color_setup,
    inspect::{card_of, library_card},
    play::{cast, resolve_top, select_card, settle, spend_colorless, target_opponent},
};

/// Bribery shows the searcher the opponent's library, not their hand, and
/// puts the chosen creature onto the battlefield under the caster's control.
#[test]
fn bribery_puts_a_creature_from_the_opponents_library_under_your_control() {
    let mut s = five_color_setup(&["Bribery", "Cloudblazer"]);
    let held = library_card(&s, 1, "Island");
    let held = move_card(&mut s, held, ZoneType::Hand);
    let creature = library_card(&s, 1, "Cloudblazer");
    cast(&mut s, "Bribery");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);

    let library = s.game().state.zones.size(ZoneType::Library, PlayerId(1));
    let observation = Observation::for_player(s.game(), PlayerId(0));
    let shown = |zone: ZoneType| {
        observation
            .opponent_cards
            .iter()
            .filter(|object| object.zone == zone)
            .count()
    };
    assert_eq!(shown(ZoneType::Library), library);
    assert_eq!(shown(ZoneType::Hand), 0, "the hand stays hidden");

    // The searched library is exact for the searcher, so a sampled world
    // keeps it (and the hidden hand it implies) in place.
    let zones = |game: &managym::flow::game::Game| {
        [ZoneType::Hand, ZoneType::Library]
            .map(|zone| game.state.zones.zone_objects(zone, PlayerId(1)).to_vec())
    };
    let mut sampled = s.game().clone();
    sampled.determinize(PlayerId(0), 7).unwrap();
    assert_eq!(zones(&sampled), zones(s.game()));

    let hands = [0, 1].map(|player| s.zone_size(player, ZoneType::Hand));
    select_card(&mut s, creature);
    settle(&mut s);
    let taken = permanent_of(&s, creature).expect("entered");
    let permanent = s.game().state.permanents[taken].as_ref().unwrap();
    assert_eq!(permanent.controller, PlayerId(0));
    assert_eq!(s.game().state[card_of(&s, taken)].owner, PlayerId(1));
    s.assert_zone_size(0, ZoneType::Hand, hands[0] + 2);
    s.assert_zone_size(1, ZoneType::Hand, hands[1]);
    s.assert_life(0, 22);
    s.assert_life(1, 20);
    assert_eq!(
        zone_of(&s, held),
        Some(ZoneType::Hand),
        "only the library is searched"
    );
}

#[test]
fn rishadan_port_can_make_mana_or_tap_another_land() {
    use crate::support::{
        inspect::tapped,
        play::{activate, tap_for_mana},
    };
    use managym::state::{game_object::Target, mana::Mana};

    let mut s = five_color_setup(&["Rishadan Port", "Gray Ogre"]);
    let port = s.force_permanent_on_battlefield(0, "Rishadan Port");
    let island = s.force_permanent_on_battlefield(1, "Island");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "0");
    let mut mana = s.clone();
    mana.allow_priority_floats();
    tap_for_mana(&mut mana, port);
    assert!(tapped(&mana, port));
    assert_eq!(
        mana.game().state.players[0].mana_pool.mana(),
        &Mana::parse("C")
    );
    assert!(!tapped(&mana, island));

    s.set_player_mana_pool(0, "1");
    activate(&mut s, port, 0);
    assert!(!s.choose_target(Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(island)));
    assert!(tapped(&s, port));
    assert!(!tapped(&s, island));
    settle(&mut s);
    assert!(tapped(&s, island));
}

#[test]
fn dust_bowl_sacrifices_a_land_to_destroy_a_nonbasic_one() {
    use crate::support::{
        game::five_color_setup,
        inspect::offered_targets,
        play::{activate, pay_rest, settle, spend_colorless},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Dust Bowl", "Strip Mine"]);
    let bowl = s.force_permanent_on_battlefield(0, "Dust Bowl");
    s.force_permanent_on_battlefield(0, "Forest");
    let basic = s.force_permanent_on_battlefield(1, "Forest");
    let mine = s.force_permanent_on_battlefield(1, "Strip Mine");
    s.set_player_mana_pool(0, "3");
    activate(&mut s, bowl, 0);
    assert!(!offered_targets(&s).contains(&Target::Permanent(basic)));
    assert!(s.choose_target(Target::Permanent(mine)));
    spend_colorless(&mut s);
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Strip Mine").is_empty());
}

#[test]
fn high_market_gains_one_life_for_a_creature() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, offers_ability, settle},
    };

    let mut s = five_color_setup(&["High Market", "Gray Ogre"]);
    let market = s.force_permanent_on_battlefield(0, "High Market");
    assert!(
        !offers_ability(&mut s, market, 0),
        "no creature to sacrifice"
    );
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    activate(&mut s, market, 0);
    settle(&mut s);
    s.assert_life(0, 21);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// CR 605.3b: pay the exile cost, then choose an output without using the stack.
#[test]
fn food_chain_exiles_the_selected_creature_and_reads_its_mana_value() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode, selection_command},
    };
    use managym::state::mana::Color;

    let mut s = five_color_unfunded_setup(&["Food Chain", "Gray Ogre", "Marketback Walker"]);
    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let walker = s.force_permanent_on_battlefield(0, "Marketback Walker");
    crate::support::game::set_counters(
        &mut s,
        walker,
        managym::state::permanent::CounterKind::PlusOnePlusOne,
        1,
    );
    let opponent = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre = card_of(&s, ogre);
    let walker = card_of(&s, walker);
    s.game_mut().skip_trivial = true;
    s.allow_priority_floats();
    activate(&mut s, chain, 0);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().actions.len(), 2);
    let command = selection_command(&s, ogre);
    let mut zero = s.clone();
    s.assert_exact_restore(|s| {
        s.game_mut().execute_semantic_command(&command).unwrap();
        assert_eq!(zone_of(s, ogre), Some(ZoneType::Exile));
        assert!(s.game().state.stack_objects.is_empty());
        choose_mode(s, Color::Red as usize);
    });
    assert_eq!(s.game().state.players[0].mana_pool.total(), 4);
    assert_eq!(zone_of(&s, walker), Some(ZoneType::Battlefield));
    assert!(s.game().state.permanents[opponent].is_some());

    select_card(&mut zero, walker);
    choose_mode(&mut zero, Color::Green as usize);
    assert_eq!(zero.game().state.players[0].mana_pool.total(), 1);
}

/// Oracle 2004-10-04: restricted mana can pay the additional kicker cost.
#[test]
fn food_chain_mana_pays_creature_kicker() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, cast_card, choose, choose_mode, pay_rest},
    };
    use managym::{agent::action::Action, state::mana::Color};

    let mut s = five_color_unfunded_setup(&["Food Chain", "Hill Giant", "Gnarlid Colony"]);
    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let giant = card_of(&s, giant);
    let colony = crate::support::game::move_to_hand(&mut s, "Gnarlid Colony");
    cast_card(&mut s, colony);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    activate(&mut s, chain, 0);
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        select_card(&mut s, giant);
    }
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose_mode(&mut s, Color::Green as usize);
    }
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        pay_rest(&mut s);
    }
    settle(&mut s);
    let colony = permanent_of(&s, colony).unwrap();
    assert_eq!(crate::support::inspect::counters(&s, colony), 2);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
}

/// Oracle 2004-10-04: later resolution payments have no creature casting purpose.
#[test]
fn food_chain_mana_cannot_pay_after_the_creature_is_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand},
        inspect::stack_spell_card,
        play::{activate, cast_card, choose_mode},
    };
    use managym::{
        agent::action::Action,
        state::{
            card::CardType,
            game_object::Target,
            mana::{Color, ManaCost, SpendingContext},
        },
    };

    let mut s = five_color_unfunded_setup(&[
        "Food Chain",
        "Gray Ogre",
        "Lightning Bolt",
        "Rishadan Port",
        "Syncopate",
    ]);
    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    let payer = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let payer = card_of(&s, payer);
    let port = s.force_permanent_on_battlefield(0, "Rishadan Port");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    s.allow_priority_floats();
    activate(&mut s, chain, 0);
    select_card(&mut s, payer);
    choose_mode(&mut s, Color::Red as usize);

    let pool = s.game().state.players[0].mana_pool.mana();
    let mut cost = ManaCost::parse("{1}");
    assert!(!pool.can_pay(&cost));
    cost.purpose = SpendingContext::ability([]);
    assert!(!pool.can_pay(&cost));
    cost.purpose = SpendingContext::cast([], [CardType::Creature]);
    assert!(pool.can_pay(&cost));

    assert!(!s.action_space().actions.iter().any(|action| match action {
        Action::CastSpell { object, .. } => *object == bolt,
        Action::ActivateAbility {
            permanent,
            ability_index: 0,
            ..
        } => *permanent == port,
        _ => false,
    }));

    let port = card_of(&s, port);
    move_card(&mut s, port, ZoneType::Graveyard);
    let ogre = cast(&mut s, "Gray Ogre");
    crate::support::play::pay_rest(&mut s);
    let spell = stack_spell_card(&s, "Gray Ogre");
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    s.pass_priority();
    s.set_player_mana_pool(1, "1U");
    let syncopate = force_new_card_in_hand(&mut s, 1, "Syncopate");
    cast_card(&mut s, syncopate);
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(spell)));
    s.pass_priority();
    s.pass_priority();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::PayCost { .. })));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

/// The same appearance may produce mana first and then leave as a cost.
#[test]
fn food_chain_can_exile_a_creature_after_it_produces_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, ready},
        play::{activate, cast_card, castable, choose_mode, pay_rest, tap_for_mana},
    };
    use managym::{agent::action::Action, state::mana::Color};

    let mut s = five_color_unfunded_setup(&["Food Chain", "Llanowar Elves", "Gray Ogre"]);
    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    let elf_card = card_of(&s, elf);
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    assert!(!castable(&mut s, ogre));
    ready(&mut s, "Llanowar Elves");
    cast_card(&mut s, ogre);
    assert!(!s.action_space().actions.iter().any(|action| {
        matches!(action, Action::ActivateAbility { permanent, .. } if *permanent == chain)
    }));
    tap_for_mana(&mut s, elf);
    activate(&mut s, chain, 0);
    if s.action_space().kind == ActionSpaceKind::LookAndSelect {
        select_card(&mut s, elf_card);
    }
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose_mode(&mut s, Color::Red as usize);
    }
    if s.action_space().kind == ActionSpaceKind::PayOrNot {
        pay_rest(&mut s);
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, elf_card), Some(ZoneType::Exile));
}

#[test]
fn food_chain_reads_copies_and_creature_tokens_as_they_left() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::permanent_named,
        play::{activate, cast_clone_as, choose_mode, pay_rest},
    };
    use managym::state::mana::Color;

    let mut s = five_color_unfunded_setup(&["Food Chain", "Clone", "Gray Ogre", "Dragon Fodder"]);
    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3U");
    let clone = cast_clone_as(&mut s, ogre);
    s.set_player_mana_pool(0, "1R");
    cast(&mut s, "Dragon Fodder");
    pay_rest(&mut s);
    settle(&mut s);
    let goblin = card_of(&s, permanent_named(&s, "Goblin Token"));

    assert_eq!(zone_of(&s, clone), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(0, "Goblin Token").len(), 2);
    s.allow_priority_floats();
    activate(&mut s, chain, 0);
    select_card(&mut s, clone);
    choose_mode(&mut s, Color::Black as usize);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 4);
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Exile));

    activate(&mut s, chain, 0);
    select_card(&mut s, goblin);
    choose_mode(&mut s, Color::Black as usize);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 5);
}

/// CR 119.7 and the 2020-08-07 ruling. A prohibition removes the alternative;
/// replacing the gain with zero still pays it.
#[test]
fn invigorate_requires_a_forest_and_distinguishes_prohibition_from_replacement() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{pt_modifications, top_spell},
        play::{cast_card, castable, choose},
    };
    use managym::{
        agent::action::Action,
        state::{
            ability::Actor, card::ReplacementEffect, game_object::Target, player::ManaPayment,
        },
    };

    for (forest, prevention, replacement, gain) in [
        (false, false, false, None),
        (true, true, false, None),
        (true, false, false, Some(3)),
        (true, false, true, Some(0)),
    ] {
        let mut s = five_color_unfunded_setup(&["Invigorate", "Gray Ogre", "Giant Cindermaw"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let target = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Forest");
        if forest {
            s.force_permanent_on_battlefield(0, "Forest");
        }
        if prevention {
            s.force_permanent_on_battlefield(1, "Giant Cindermaw");
        }
        if replacement {
            let watcher = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
            s.game_mut().state[watcher].replacement_effects =
                vec![ReplacementEffect::ModifyLifeGain {
                    who: Actor::You,
                    multiplier: 0,
                    additional: 0,
                }]
                .into();
            move_card(&mut s, watcher, ZoneType::Battlefield);
        }
        let card = force_new_card_in_hand(&mut s, 0, "Invigorate");
        assert_eq!(castable(&mut s, card), gain.is_some());
        if let Some(gain) = gain {
            let life = s.life(1);
            cast_card(&mut s, card);
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::PayCost { .. }))
            {
                choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            }
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseTarget { .. }))
            {
                assert!(s.choose_target(Target::Permanent(target)));
            }
            s.assert_life(1, life + gain);
            assert_eq!(top_spell(&s).spent.total(), 0);
            resolve_top(&mut s);
            assert_eq!(pt_modifications(&s, target), (4, 4));
        }
    }
}

/// CR 601.2f and the 2020-08-07 ruling: Thalia increases the committed
/// alternative price. A nonbasic Forest still enables it.
#[test]
fn invigorate_pays_tax_on_the_alternative_and_keeps_its_mana_value() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, castable, pay_rest},
    };
    use managym::state::player::ManaPayment;

    let mut s =
        five_color_unfunded_setup(&["Invigorate", "Dryad Arbor", "Thalia, Guardian of Thraben"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let target = s.force_permanent_on_battlefield(0, "Dryad Arbor");
    assert!(
        s.game().state.permanents[target]
            .as_ref()
            .unwrap()
            .without_continuous_control
    );
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let card = force_new_card_in_hand(&mut s, 0, "Invigorate");
    assert!(!castable(&mut s, card));
    s.set_player_mana_pool(0, "1");
    let life = s.life(1);
    cast_card(&mut s, card);
    pay_rest(&mut s);
    s.assert_life(1, life + 3);
    assert_eq!(
        Observation::for_player(s.game(), PlayerId(0)).stack_objects[0].effective_mana_value(),
        Some(3)
    );
    assert_eq!(top_spell(&s).spent.total(), 1);
}

#[test]
fn crucible_misdirection_redirects_a_single_target_spell_to_itself() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_to_hand},
        inspect::zone_of,
        play::{cast, cast_card, pay_rest, settle, target_opponent},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Misdirection", "Counterspell", "Lightning Bolt"]);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    let blue = move_to_hand(&mut s, "Counterspell");
    let bolt = cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    s.pass_priority();
    cast_card(&mut s, counter);
    pay_rest(&mut s);
    s.pass_priority();
    let misdirection = cast(&mut s, "Misdirection");
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, blue), Some(ZoneType::Exile));
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert!(s.choose_target(Target::StackSpell(misdirection)));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    s.assert_life(1, 17);
}

#[test]
fn crucible_misdirection_keeps_the_target_when_no_other_is_legal() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, cast_card, pay_rest, settle},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Giant Growth", "Gray Ogre", "Misdirection"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let misdirection = force_new_card_in_hand(&mut s, 1, "Misdirection");
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    cast_card(&mut s, misdirection);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
}

#[test]
fn crucible_misdirection_moves_a_spell_off_an_illegal_target_and_triggers_the_new_one() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::card_of,
        play::{cast, cast_card, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&[
        "Lightning Bolt",
        "Gray Ogre",
        "Bonecrusher Giant",
        "Misdirection",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let giant = s.force_permanent_on_battlefield(1, "Bonecrusher Giant");
    let giant_card = card_of(&s, giant);
    let misdirection = force_new_card_in_hand(&mut s, 1, "Misdirection");
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Permanent(ogre)));
    move_card(&mut s, ogre_card, ZoneType::Graveyard);
    s.pass_priority();
    cast_card(&mut s, misdirection);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    s.assert_life(0, 18);
    assert_eq!(
        crate::support::inspect::zone_of(&s, giant_card),
        Some(ZoneType::Graveyard)
    );
}

/// Snuff Out: with a Swamp it may be cast for 4 life; without one it cannot.
/// It destroys a nonblack creature and cannot target a black one.
#[test]
fn snuff_out_needs_a_swamp_for_its_life_cost_and_destroys_a_nonblack_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, castable, choose},
    };
    use managym::{agent::action::Action, state::game_object::Target};

    for swamp in [false, true] {
        let mut s = five_color_unfunded_setup(&["Snuff Out", "Gray Ogre"]);
        let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if swamp {
            s.force_permanent_on_battlefield(0, "Swamp");
        }
        let card = force_new_card_in_hand(&mut s, 0, "Snuff Out");
        assert_eq!(castable(&mut s, card), swamp);
        if swamp {
            let life = s.life(0);
            cast_card(&mut s, card);
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::PayCost { .. }))
            {
                choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            }
            assert!(s.choose_target(Target::Permanent(target)));
            s.assert_life(0, life - 4);
            resolve_top(&mut s);
            assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        }
    }
}

/// Snuff Out cannot target a black creature, so with one opposing creature
/// that is black it has no legal target and cannot be cast.
#[test]
fn snuff_out_cannot_target_a_black_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };

    let mut s = five_color_unfunded_setup(&["Snuff Out", "Skithiryx, the Blight Dragon"]);
    s.force_permanent_on_battlefield(1, "Skithiryx, the Blight Dragon");
    s.force_permanent_on_battlefield(0, "Swamp");
    let card = force_new_card_in_hand(&mut s, 0, "Snuff Out");
    assert!(!castable(&mut s, card));
}

/// Snuff Out says the creature can't be regenerated: a regeneration shield
/// does not save it.
#[test]
fn snuff_out_destroys_a_creature_that_has_a_regeneration_shield() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, until_end_of_turn},
        play::{cast_card, choose},
    };
    use managym::{
        agent::action::Action,
        state::{card::ReplacementEffect, effect::Modification, game_object::Target},
    };

    let mut s = five_color_unfunded_setup(&["Snuff Out", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::Replacement(Box::new(ReplacementEffect::Regenerate)),
    );
    s.force_permanent_on_battlefield(0, "Swamp");
    let card = force_new_card_in_hand(&mut s, 0, "Snuff Out");
    cast_card(&mut s, card);
    if s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. }))
    {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    }
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
}

/// Gush may be cast by returning two Islands instead of paying its mana
/// cost; a dual land with the Island subtype counts, one Island is not enough.
#[test]
fn gush_returns_two_islands_instead_of_paying_and_draws_two() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::offer_labels,
        play::{cast_only, castable},
    };

    let mut s = five_color_unfunded_setup(&["Gush", "Tropical Island"]);
    s.force_permanent_on_battlefield(0, "Island");
    let card = force_new_card_in_hand(&mut s, 0, "Gush");
    assert!(!castable(&mut s, card), "one Island cannot pay for Gush");

    s.force_permanent_on_battlefield(0, "Tropical Island");
    assert!(castable(&mut s, card));
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_only(&mut s);
    let labels = offer_labels(&s);
    assert_eq!(
        labels,
        ["Return Island to hand", "Return Tropical Island to hand"]
    );
    s.step_action(0);
    s.step_action(0);
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(0, "Island").is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Tropical Island")
        .is_empty());
    // Gush left the hand, both lands came back, and two cards were drawn.
    s.assert_zone_size(0, ZoneType::Hand, hand - 1 + 2 + 2);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Under Thalia, floating {U} pays the {1} tax; both Islands are
/// then returned for Gush's alternative cost and two cards are drawn. With the
/// Islands tapped and no mana floating, the tax cannot be paid.
#[test]
fn gush_pays_thalias_tax_with_a_tapped_island_then_returns_both() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_only, castable},
    };

    let mut s = five_color_unfunded_setup(&["Gush", "Thalia, Guardian of Thraben"]);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let first = s.force_permanent_on_battlefield(0, "Island");
    let second = s.force_permanent_on_battlefield(0, "Island");
    let card = force_new_card_in_hand(&mut s, 0, "Gush");

    assert!(
        castable(&mut s, card),
        "an untapped Island can fund the tax"
    );
    for island in [first, second] {
        s.game_mut().state.permanents[island]
            .as_mut()
            .unwrap()
            .tapped = true;
    }
    assert!(
        !castable(&mut s, card),
        "tapped Islands with no floating mana cannot pay Thalia's tax"
    );
    s.set_player_mana_pool(0, "U");
    assert!(castable(&mut s, card));
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_only(&mut s);
    s.step_action(0);
    s.step_action(0);
    resolve_top(&mut s);
    assert!(s.battlefield_permanents_named(0, "Island").is_empty());
    s.assert_zone_size(0, ZoneType::Hand, hand - 1 + 2 + 2);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Drive the stack to rest, answering each optional trigger with `accept`.
fn settle_choosing(s: &mut crate::support::game::Scenario, accept: bool) {
    for _ in 0..40 {
        let space = s.action_space();
        if space.kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
            && s.game().state.pending_triggers.is_empty()
        {
            return;
        }
        match space.kind {
            ActionSpaceKind::Modal => crate::support::play::choose_mode(s, usize::from(!accept)),
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            _ => s.pass_priority(),
        }
    }
    panic!("stack did not settle");
}

/// Squee returns from the graveyard at its owner's upkeep only if the owner
/// says so.
#[test]
fn squee_goblin_nabob_returns_to_hand_at_your_upkeep_only_if_you_choose() {
    use crate::support::game::plant_in_graveyard;
    use managym::flow::turn::StepKind;

    for accept in [false, true] {
        let mut s = five_color_setup(&["Squee, Goblin Nabob"]);
        let squee = plant_in_graveyard(&mut s, 0, "Squee, Goblin Nabob");
        s.advance_to_active_step(1, StepKind::Upkeep);
        settle_choosing(&mut s, accept);
        assert_eq!(
            zone_of(&s, squee),
            Some(ZoneType::Graveyard),
            "the opponent's upkeep does not trigger it"
        );
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle_choosing(&mut s, accept);
        let expected = if accept {
            ZoneType::Hand
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(zone_of(&s, squee), Some(expected), "accept {accept}");
    }
}

/// A Squee that arrives after the upkeep began has nothing to trigger.
#[test]
fn squee_goblin_nabob_does_not_trigger_when_it_arrives_after_upkeep_began() {
    use crate::support::game::plant_in_graveyard;
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Squee, Goblin Nabob"]);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle_choosing(&mut s, true);
    let squee = plant_in_graveyard(&mut s, 0, "Squee, Goblin Nabob");
    settle_choosing(&mut s, true);
    assert_eq!(zone_of(&s, squee), Some(ZoneType::Graveyard));
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn misdirection_returns_the_casters_creature_instead_of_the_opponents() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast, cast_card, pass_until, pay_rest, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Unsummon", "Gray Ogre", "Misdirection"]);
    let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let other = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let returned = card_of(&s, own);
    let saved = card_of(&s, other);
    let misdirection = force_new_card_in_hand(&mut s, 1, "Misdirection");
    let bounce = cast(&mut s, "Unsummon");
    assert!(s.choose_target(Target::Permanent(other)));
    s.pass_priority();
    cast_card(&mut s, misdirection);
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(own)));
    settle(&mut s);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, saved), Some(ZoneType::Battlefield));
    for spell in [bounce, misdirection] {
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
    }
}

#[test]
fn misdirection_cannot_redirect_opponent_only_discard_to_the_caster() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{
            cast, cast_card, pass_until, pay_rest, select_card, settle, spend_colorless,
            target_opponent,
        },
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    for redirect in [false, true] {
        let mut s = five_color_setup(&[
            "Heartless Pillage",
            "Gray Ogre",
            "Hill Giant",
            "Misdirection",
        ]);
        let keep = force_new_card_in_hand(&mut s, 1, "Hill Giant");
        let discard = [0, 1].map(|_| force_new_card_in_hand(&mut s, 1, "Gray Ogre"));
        let response = redirect.then(|| force_new_card_in_hand(&mut s, 1, "Misdirection"));
        cast(&mut s, "Heartless Pillage");
        target_opponent(&mut s);
        spend_colorless(&mut s);
        if let Some(spell) = response {
            s.pass_priority();
            cast_card(&mut s, spell);
            pay_rest(&mut s);
        }
        for card in discard {
            pass_until(&mut s, ActionSpaceKind::Discard);
            select_card(&mut s, card);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, keep), Some(ZoneType::Hand));
        for card in discard {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
    }
}
