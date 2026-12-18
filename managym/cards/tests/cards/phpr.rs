//! Tests for HarperPrism Book Promos cards, in card order.

use crate::support::{
    game::five_color_setup,
    inspect::tapped,
    play::settle,
};
use managym::{
    flow::{event::GameEvent, turn::StepKind},
    state::game_object::PlayerId,
};

fn upkeep_flip_and_life(seed: u64, edgar: bool) -> (Option<bool>, i32) {
    let mut s = five_color_setup(&["Mana Crypt", "Edgar, King of Figaro"]);
    s.force_permanent_on_battlefield(0, "Mana Crypt");
    if edgar {
        s.force_permanent_on_battlefield(0, "Edgar, King of Figaro");
    }
    s.game_mut().reseed(seed);
    s.advance_to_active_step(0, StepKind::Upkeep);
    settle(&mut s);
    let flips: Vec<bool> = s
        .game()
        .state
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::CoinFlipped { player, won } => {
                assert_eq!(*player, PlayerId(0));
                Some(*won)
            }
            _ => None,
        })
        .collect();
    assert!(flips.len() <= 1, "one flip per upkeep");
    (flips.first().copied(), s.life(0))
}

/// CR 705.1, 120.3: the upkeep flip costs 3 life only when lost, with no
/// priority between the flip and the damage (ruling 2020-08-07); the rules
/// seed decides every flip, so replays agree.
#[test]
fn mana_crypt_deals_three_damage_only_on_a_lost_flip_and_replays_deterministically() {
    let outcomes: Vec<_> = (0..16).map(|seed| upkeep_flip_and_life(seed, false)).collect();
    for &(flip, life) in &outcomes {
        let won = flip.expect("the upkeep trigger flipped");
        assert_eq!(life, if won { 20 } else { 17 });
    }
    assert!(outcomes.iter().any(|&(flip, _)| flip == Some(true)));
    assert!(outcomes.iter().any(|&(flip, _)| flip == Some(false)));
    let replayed: Vec<_> = (0..16).map(|seed| upkeep_flip_and_life(seed, false)).collect();
    assert_eq!(replayed, outcomes);
}

/// Edgar wins the first flip each turn, so the upkeep flip never costs life.
#[test]
fn edgar_wins_mana_crypts_first_upkeep_flip() {
    for seed in 0..16 {
        assert_eq!(upkeep_flip_and_life(seed, true), (Some(true), 20));
    }
}

/// `{T}: Add {C}{C}` pays the whole `{2}` of a spell, automatically as the
/// only source.
#[test]
fn mana_crypt_taps_for_two_colorless_to_pay_a_spell() {
    use crate::support::{
        game::five_color_unfunded_setup,
        play::cast,
    };
    let mut s = five_color_unfunded_setup(&["Mana Crypt", "Pentad Prism"]);
    let crypt = s.force_permanent_on_battlefield(0, "Mana Crypt");
    s.set_player_mana_pool(0, "");
    cast(&mut s, "Pentad Prism");
    assert!(tapped(&s, crypt));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Pentad Prism").len(), 1);
}

/// Destroying Mana Crypt with its upkeep trigger on the stack does not stop
/// the trigger: it still flips and deals 3 damage on a loss (CR 603.10a,
/// CR 608.2h last-known information).
#[test]
fn mana_crypt_trigger_resolves_after_the_crypt_is_destroyed() {
    use crate::support::{game::move_card, inspect::card_of};
    use managym::state::zone::ZoneType;
    let mut lost = false;
    for seed in 0..16 {
        let mut s = five_color_setup(&["Mana Crypt"]);
        let crypt = s.force_permanent_on_battlefield(0, "Mana Crypt");
        s.game_mut().reseed(seed);
        s.advance_to_active_step(0, StepKind::Upkeep);
        let card = card_of(&s, crypt);
        move_card(&mut s, card, ZoneType::Graveyard);
        settle(&mut s);
        let flipped = s
            .game()
            .state
            .events
            .iter()
            .any(|e| matches!(e, GameEvent::CoinFlipped { .. }));
        assert!(flipped, "the trigger still flips");
        lost |= s.life(0) == 17;
    }
    assert!(lost, "some seed loses the flip and takes 3");
}
