//! Tests for cards filed in `data/tmc.json`, in card order.

mod michelangelo {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::counters,
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    const MICHELANGELO: &str = "Michelangelo, the Heart";

    #[test]
    fn raid_in_the_second_main_phase_needs_an_attack_this_turn() {
        for (attacks, counters_expected, foods) in [(true, 1, 1), (false, 0, 0)] {
            let mut s = five_color_setup(&[MICHELANGELO]);
            let turtle = s.force_permanent_on_battlefield(0, MICHELANGELO);
            clear_summoning_sickness(&mut s, turtle);
            if attacks {
                s.advance_to_active_step(0, StepKind::DeclareAttackers);
                attack_with(&mut s, turtle);
                settle(&mut s);
            }
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            settle(&mut s);
            assert_eq!(counters(&s, turtle), counters_expected, "attacks={attacks}");
            assert_eq!(
                s.battlefield_permanents_named(0, "Food Token").len(),
                foods,
                "attacks={attacks}"
            );
        }
    }
}

/// Roadkill Rodney's Squad copies enter once per payment.
#[test]
fn roadkill_rodney_squad_makes_a_copy_per_payment_and_has_deathtouch() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::play::{cast_card, choose_mode, settle};
    use managym::state::card::Keyword;

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney"]);
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    let bodies = s.battlefield_permanents_named(0, "Roadkill Rodney");
    assert_eq!(bodies.len(), 3);
    assert!(s
        .game()
        .characteristics(bodies[0])
        .keywords
        .has(Keyword::Deathtouch));
}

/// Squad's token copies are created even if Rodney leaves the battlefield
/// before the squad trigger resolves (it uses last known information).
#[test]
fn roadkill_rodney_squad_trigger_still_copies_after_rodney_leaves() {
    use crate::support::game::{five_color_unfunded_setup, move_card, move_to_hand};
    use crate::support::inspect::card_of;
    use crate::support::play::{cast_card, choose_mode, resolve_top, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney"]);
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    resolve_top(&mut s);
    let rodney = s.battlefield_permanents_named(0, "Roadkill Rodney")[0];
    let rodney_card = card_of(&s, rodney);
    move_card(&mut s, rodney_card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Roadkill Rodney").len(),
        2
    );
}

/// Oracle ruling (2026-01-27): a permanent that has lost squad on the
/// battlefield does not trigger it. Dress Down strips Rodney's squad trigger
/// (CR 603.6a), so paying the squad cost twice still makes no copies.
#[test]
fn roadkill_rodney_entering_under_dress_down_makes_no_squad_copies() {
    use crate::support::game::{five_color_unfunded_setup, move_to_hand};
    use crate::support::play::{cast_card, choose_mode, settle};

    let mut s = five_color_unfunded_setup(&["Roadkill Rodney", "Dress Down"]);
    s.force_permanent_on_battlefield(1, "Dress Down");
    let card = move_to_hand(&mut s, "Roadkill Rodney");
    s.set_player_mana_pool(0, "8");
    cast_card(&mut s, card);
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Roadkill Rodney").len(),
        1
    );
}

/// Whenever Roadkill Rodney deals combat damage to a player, its controller
/// creates a Mutagen token; a blocked Rodney deals no damage to a player.
#[test]
fn roadkill_rodney_combat_damage_to_a_player_creates_a_mutagen_token() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&["Roadkill Rodney"]);
    let rodney = s.force_permanent_on_battlefield(0, "Roadkill Rodney");
    clear_summoning_sickness(&mut s, rodney);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, rodney);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert_eq!(s.battlefield_permanents_named(0, "Mutagen Token").len(), 1);
    assert!(s
        .battlefield_permanents_named(1, "Mutagen Token")
        .is_empty());
}
