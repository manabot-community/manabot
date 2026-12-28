//! Weatherlight card tests.

use crate::support::{
    game::{five_color_setup, move_card, pin_library_top, Scenario},
    inspect::{counters, library, now, offered_cards, permanent_of, zone_of},
    play::{attack_with, cast_owned, pass_until, resolve_top, select_card, settle},
};
use managym::{
    agent::{action::ActionSpaceKind, observation::Observation},
    flow::{event::GameEvent, turn::StepKind},
    state::{
        game_object::{ObjectId, PlayerId},
        zone::ZoneType,
    },
};

fn doomsday_pool(
    in_library: usize,
    buried: usize,
    life: i32,
) -> (Scenario, Vec<ObjectId>, ObjectId) {
    let mut s = five_color_setup(&["Doomsday", "Wan Shi Tong, Librarian", "Opposition Agent"]);
    let spell = cast_owned(&mut s, "Doomsday");
    s.game_mut().scenario_set_life(PlayerId(0), life);
    let names = [
        "Island", "Forest", "Plains", "Swamp", "Mountain", "Forest", "Island",
    ];
    let mut pool = pin_library_top(&mut s, 0, &names[..in_library + buried]);
    for card in library(&s, 0) {
        if !pool.contains(&card) {
            move_card(&mut s, card, ZoneType::Exile);
        }
    }
    for card in &mut pool[in_library..] {
        *card = move_card(&mut s, *card, ZoneType::Graveyard);
    }
    (s, pool, spell)
}

fn check_private_order(s: &Scenario) {
    let opponent = PlayerId(1);
    assert!(Observation::for_player(s.game(), opponent)
        .opponent
        .known_library
        .is_empty());
    let actual = library(s, 0);
    let mut varied = vec![false; actual.len()];
    for seed in 0..12 {
        let mut world = s.game().clone();
        world.determinize(opponent, seed).unwrap();
        assert!(world.state.fixture_library(0).public.is_empty());
        let sampled = world
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0));
        assert_eq!(sampled.len(), actual.len());
        for (rank, &card) in sampled.iter().enumerate() {
            varied[rank] |=
                world.state[card].definition_id != s.game().state[actual[rank]].definition_id;
        }
    }
    assert!(
        varied.iter().all(|&changed| changed),
        "varied ranks {varied:?}"
    );
}

#[test]
fn doomsday_orders_five_from_one_search() {
    let (mut s, pool, spell) = doomsday_pool(4, 3, 19);
    let wan = s.force_permanent_on_battlefield(1, "Wan Shi Tong, Librarian");
    let rng = s.game().state.rng.get_word_pos();
    resolve_top(&mut s);
    assert_eq!(offered_cards(&s).len(), 7);
    assert!(!s
        .game()
        .view(PlayerId(0))
        .unwrap()
        .unseen_objects(PlayerId(0))
        .contains(&pool[0]));
    assert!(s
        .game()
        .view(PlayerId(1))
        .unwrap()
        .unseen_objects(PlayerId(0))
        .contains(&pool[0]));
    select_card(&mut s, pool[5]);
    let mut other = s.clone();
    for i in [1, 2, 3, 4] {
        select_card(&mut other, pool[i]);
    }
    assert_eq!(zone_of(&other, now(&other, pool[0])), Some(ZoneType::Exile));
    s.assert_exact_restore(|s| {
        for i in [0, 2, 3, 4] {
            assert_eq!(offered_cards(s).len(), s.action_space().actions.len());
            select_card(s, pool[i]);
        }
    });
    for i in [1, 6] {
        assert_eq!(zone_of(&s, now(&s, pool[i])), Some(ZoneType::Exile));
    }
    assert_eq!(offered_cards(&s).len(), 5);
    check_private_order(&s);
    select_card(&mut s, pool[4]);
    check_private_order(&s);
    let mut other = s.clone();
    for i in [0, 2, 5, 3] {
        select_card(&mut other, pool[i]);
    }
    s.assert_exact_restore(|s| {
        for i in [3, 5, 2, 0] {
            select_card(s, pool[i]);
        }
        settle(s);
    });
    assert_ne!(library(&s, 0), library(&other, 0));
    assert_eq!(s.game().state.rng.get_word_pos(), rng);
    assert_eq!(
        s.game()
            .state
            .events
            .iter()
            .filter(|e| matches!(e, GameEvent::LibrarySearched { .. }))
            .count(),
        1
    );
    assert_eq!(counters(&s, wan), 1);
    assert_eq!(zone_of(&s, now(&s, spell)), Some(ZoneType::Graveyard));
    s.assert_life(0, 9);
    check_private_order(&s);
    for i in [4, 3, 5, 2, 0] {
        s.game_mut().draw_cards(PlayerId(0), 1);
        assert_eq!(zone_of(&s, now(&s, pool[i])), Some(ZoneType::Hand));
    }
}

#[test]
fn doomsday_keeps_every_card_in_short_pools() {
    for (live, buried) in [(0, 0), (1, 0), (0, 1), (1, 2), (6, 0), (0, 6)] {
        let (mut s, pool, _) = doomsday_pool(live, buried, 20);
        resolve_top(&mut s);
        settle(&mut s);
        let kept = library(&s, 0);
        assert_eq!(kept.len(), pool.len().min(5));
        for card in pool {
            let card = now(&s, card);
            if !kept.contains(&card) {
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            }
        }
        s.assert_life(0, 10);
    }
    let (mut s, _, _) = doomsday_pool(0, 0, 1);
    resolve_top(&mut s);
    s.assert_winner(1);
}

#[test]
fn doomsday_opposition_agent_controls_both_zones() {
    let (mut s, pool, _) = doomsday_pool(4, 3, 19);
    s.force_permanent_on_battlefield(1, "Opposition Agent");
    resolve_top(&mut s);
    assert!(!s
        .game()
        .view(PlayerId(1))
        .unwrap()
        .unseen_objects(PlayerId(0))
        .contains(&pool[0]));
    for &card in &pool[..5] {
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        select_card(&mut s, card);
    }
    settle(&mut s);
    assert!(library(&s, 0).is_empty());
    s.assert_life(0, 9);
    for (i, card) in pool.into_iter().enumerate() {
        let card = now(&s, card);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert_eq!(
            s.game()
                .state
                .cast_permissions
                .grants
                .iter()
                .any(|grant| grant.object == card && grant.player == PlayerId(1)),
            i < 5
        );
    }
}

#[test]
fn fervor_lets_a_new_creature_attack_at_once() {
    let mut s = five_color_setup(&["Fervor", "Gray Ogre"]);
    let fervor = cast_owned(&mut s, "Fervor");
    settle(&mut s);
    let object = cast_owned(&mut s, "Gray Ogre");
    settle(&mut s);
    let ogre = permanent_of(&s, object).unwrap();
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ogre);
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        s.advance_default_action();
    }
    crate::support::game::move_card(&mut s, fervor, managym::state::zone::ZoneType::Graveyard);
    assert!(!s
        .game()
        .characteristics(ogre)
        .keywords
        .has(managym::state::card::Keyword::Haste));
    s.advance_to_step(StepKind::EndOfCombat);
    s.assert_life(1, 18);
}

/// Mind Stone taps for {C} and sacrifices itself with {1} to draw a card.
#[test]
fn mind_stone_sacrifices_to_draw() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, resolve_top, settle},
    };
    let mut s = five_color_setup(&["Mind Stone"]);
    let stone = s.force_permanent_on_battlefield(0, "Mind Stone");
    let before = hand(&s, 0).len();
    s.set_player_mana_pool(0, "1");
    activate(&mut s, stone, 0);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 1);
    assert!(s.battlefield_permanents_named(0, "Mind Stone").is_empty());
}

/// Let `mine` untap so its next activation is legal (scenario setup).
fn untap(s: &mut Scenario, id: managym::state::game_object::PermanentId) {
    s.game_mut().state.permanents[id].as_mut().unwrap().tapped = false;
    s.game_mut().scenario_refresh_priority().unwrap();
}

/// CR 605.3b: Gemstone Mine's trailing "if there are no mining counters,
/// sacrifice it" runs inside the mana ability, so the third activation still
/// adds its mana as the land goes to the graveyard.
#[test]
fn gemstone_mine_enters_with_three_counters_and_sacrifices_on_the_last() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::counters_of,
        play::{activate, choose_mode, play_land},
    };
    use managym::state::{mana::Mana, permanent::CounterKind};

    let mut s = five_color_unfunded_setup(&["Gemstone Mine"]);
    s.allow_priority_floats();
    let mine = play_land(&mut s, "Gemstone Mine");
    assert_eq!(counters_of(&s, mine, CounterKind::Mining), 3);
    for (left, mode, color) in [(2, 0, "W"), (1, 1, "U"), (0, 2, "B")] {
        s.set_player_mana_pool(0, "");
        activate(&mut s, mine, 0);
        choose_mode(&mut s, mode);
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse(color));
        assert!(s.game().state.stack_objects.is_empty());
        if left > 0 {
            assert_eq!(counters_of(&s, mine, CounterKind::Mining), left);
            untap(&mut s, mine);
        }
    }
    assert!(s.game().state.permanents[mine].is_none(), "sacrificed");
    assert!(s
        .battlefield_permanents_named(0, "Gemstone Mine")
        .is_empty());
}

/// CR 614.1 + CR 122.6: Doubling Season doubles Gemstone Mine's mining
/// counters as it enters, so it survives six activations, not three.
#[test]
fn gemstone_mine_with_doubling_season_enters_with_six_counters() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::counters_of,
        play::{activate, choose_mode, play_land},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Gemstone Mine", "Doubling Season"]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(0, "Doubling Season");
    let mine = play_land(&mut s, "Gemstone Mine");
    assert_eq!(counters_of(&s, mine, CounterKind::Mining), 6);
    for left in (1..6).rev() {
        s.set_player_mana_pool(0, "");
        activate(&mut s, mine, 0);
        choose_mode(&mut s, 0);
        assert_eq!(counters_of(&s, mine, CounterKind::Mining), left);
        untap(&mut s, mine);
    }
    assert!(
        s.game().state.permanents[mine].is_some(),
        "still on the battlefield"
    );
}

/// Ruling 2004-10-04: counters removed by another effect do not sacrifice
/// Gemstone Mine, and with none left it can no longer be activated.
#[test]
fn gemstone_mine_with_no_counters_stays_and_cannot_be_activated() {
    use crate::support::game::{five_color_unfunded_setup, set_counters};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Gemstone Mine"]);
    let mine = s.force_permanent_on_battlefield(0, "Gemstone Mine");
    set_counters(&mut s, mine, CounterKind::Mining, 0);
    s.game_mut().scenario_refresh_priority().unwrap();
    settle(&mut s);
    assert!(s.game().state.permanents[mine].is_some(), "not sacrificed");
    let offered = s.action_space().actions.iter().any(|a| {
        matches!(a, managym::agent::action::Action::ActivateAbility { permanent, .. }
            | managym::agent::action::Action::TapForMana { permanent, .. } if *permanent == mine)
    });
    assert!(!offered, "no counter to remove, so no activation");
}

fn enchanted_mine_on_last_counter(s: &mut Scenario) -> managym::state::game_object::PermanentId {
    use crate::support::game::set_counters;
    use managym::state::{
        game_object::AttachmentTarget,
        mana::Color,
        permanent::{CounterKind, ValueChoice},
    };
    let mine = s.force_permanent_on_battlefield(0, "Gemstone Mine");
    set_counters(s, mine, CounterKind::Mining, 1);
    let host = s.game().state.permanents[mine].as_ref().unwrap().object;
    let aura = s.force_permanent_on_battlefield(0, "Shimmerwilds Growth");
    let aura = s.game_mut().state.permanents[aura].as_mut().unwrap();
    aura.attached_to = Some(AttachmentTarget::Permanent(host));
    aura.chosen = Some(std::sync::Arc::new(ValueChoice::Color(Color::Blue)));
    mine
}

/// CR 106.12a, 605.3b: an Aura on Gemstone Mine triggers when the land is
/// tapped, before the land sacrifices itself on its last counter, so the
/// enchanted-land bonus still adds its mana.
#[test]
fn gemstone_mine_last_counter_still_triggers_an_attached_mana_aura() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::{activate, choose_mode},
    };
    use managym::state::mana::Mana;
    let mut s = five_color_unfunded_setup(&["Shimmerwilds Growth", "Gemstone Mine"]);
    let mine = enchanted_mine_on_last_counter(&mut s);
    s.allow_priority_floats();
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Upkeep);
    s.set_player_mana_pool(0, "");
    activate(&mut s, mine, 0);
    choose_mode(&mut s, 0);
    assert!(s.game().state.permanents[mine].is_none(), "sacrificed");
    assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("WU"));
}

/// CR 605.3b, 601.2h: paying a two-mana spell with Gemstone Mine on its last
/// counter still collects Shimmerwilds Growth's bonus mana, whether the
/// caster taps by hand or lets the engine choose the sources.
#[test]
fn gemstone_mine_last_counter_pays_a_two_mana_spell_in_either_payment_mode() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, tap_for_mana},
    };
    use managym::state::player::ManaPayment;
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s =
            five_color_unfunded_setup(&["Mind Stone", "Shimmerwilds Growth", "Gemstone Mine"]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
        s.game_mut().skip_trivial = true;
        s.game_mut().mana_payment[0] = payment;
        let mine = enchanted_mine_on_last_counter(&mut s);
        let spell = force_new_card_in_hand(&mut s, 0, "Mind Stone");
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, spell);
        if payment == ManaPayment::Manual && s.game().state.permanents[mine].is_some() {
            tap_for_mana(&mut s, mine);
        }
        pay_rest(&mut s);
        assert!(
            s.game().state.permanents[mine].is_none(),
            "payment={payment:?}: the mine was sacrificed while paying"
        );
        let on_battlefield = s.battlefield_permanents_named(0, "Mind Stone").len();
        assert_eq!(
            on_battlefield + s.game().state.stack_objects.len(),
            1,
            "payment={payment:?}: the spell was cast"
        );
    }
}

fn disrupt_against(
    target: &str,
    spare: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::stack_spell_card,
        play::{cast, cast_card},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Disrupt", target]);
    s.set_player_mana_pool(0, "2RG");
    let spell = move_to_hand(&mut s, target);
    cast_card(&mut s, spell);
    crate::support::play::target_opponent(&mut s);
    let spell = stack_spell_card(&s, target);
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Disrupt");
    assert!(s.choose_target(Target::StackSpell(spell)));
    s.set_player_mana_pool(0, &spare.to_string());
    s.pass_priority();
    s.pass_priority();
    (s, spell)
}

/// [2008-04-01] Disrupt draws a card whether or not the spell's controller pays {1}.
#[test]
fn disrupt_counters_an_instant_unless_one_is_paid_and_always_draws() {
    use crate::support::{
        inspect::zone_of,
        play::{settle, spend_colorless},
    };
    use managym::{agent::action::ActionType, state::zone::ZoneType};
    let (mut s, bolt) = disrupt_against("Lightning Bolt", 1);
    let library = s.zone_size(0, ZoneType::Library);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 20);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
    let (mut s, bolt) = disrupt_against("Lightning Bolt", 1);
    let library = s.zone_size(0, ZoneType::Library);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.life(1), 17, "the paid-for Lightning Bolt resolved");
    let _ = bolt;
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}

#[test]
fn disrupt_cannot_target_a_creature_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::{cast_card, castable},
    };
    let mut s = five_color_unfunded_setup(&["Disrupt", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, ogre);
    s.set_player_mana_pool(0, "U");
    let disrupt = move_to_hand(&mut s, "Disrupt");
    assert!(!castable(&mut s, disrupt));
}
