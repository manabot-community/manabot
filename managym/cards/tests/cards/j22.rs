//! Lita's vigilance, scoped untap, and Zeppelin activation.
use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, five_color_unfunded_setup},
    inspect::{card_of, observed, tapped},
    play::{activate, attack_with, choose, offers_ability, pass_until, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{card::Keyword, game_object::PlayerId, mana::Mana, zone::ZoneType},
};

const LITA: &str = "Lita, Mechanical Engineer";

#[test]
fn lita_attacks_without_tapping() {
    let mut s = five_color_setup(&[LITA]);
    let lita = s.force_permanent_on_battlefield(0, LITA);
    clear_summoning_sickness(&mut s, lita);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, lita);
    assert!(!tapped(&s, lita));
}

#[test]
fn lita_untaps_only_other_artifact_creatures_on_her_controllers_end_step() {
    let mut s = five_color_setup(&[LITA, "Gray Ogre"]);
    let lita = s.force_permanent_on_battlefield(0, LITA);
    let own = s
        .game_mut()
        .create_token("token.ballistic_boulder", PlayerId(0))
        .unwrap();
    let enemy = s
        .game_mut()
        .create_token("token.ballistic_boulder", PlayerId(1))
        .unwrap();
    let vehicle = s
        .game_mut()
        .create_token("token.zeppelin", PlayerId(0))
        .unwrap();
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    for turn in [1, 0] {
        s.advance_to_active_step(turn, StepKind::Main);
        for id in [lita, own, enemy, vehicle, ogre] {
            s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
        }
        s.advance_to_active_step(turn, StepKind::End);
        settle(&mut s);
        assert_eq!(tapped(&s, own), turn != 0);
        for id in [lita, enemy, vehicle, ogre] {
            assert!(tapped(&s, id));
        }
    }
}

#[test]
fn lita_creates_a_zeppelin_that_crews_until_end_of_turn() {
    let mut s = five_color_unfunded_setup(&[LITA, "Gray Ogre", "Llanowar Elves"]);
    let lita = s.force_permanent_on_battlefield(0, LITA);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, lita);
    s.set_player_mana_pool(0, "3W");
    activate(&mut s, lita, 0);
    assert!(tapped(&s, lita));
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool, Mana::default());
    let zeppelin = s.battlefield_permanents_named(0, "Zeppelin")[0];
    let view = s.game().characteristics(zeppelin);
    assert!(!view.is_creature());
    assert_eq!(view.pt(), (5, 5));
    assert!(view.keywords.has(Keyword::Flying));
    activate(&mut s, zeppelin, 0);
    for crew in [ogre, elf] {
        let card = card_of(&s, crew);
        choose(
            &mut s,
            |a| matches!(a, Action::SelectCard { object: c, .. } if *c == card),
        );
    }
    settle(&mut s);
    assert!(tapped(&s, ogre) && tapped(&s, elf));
    assert!(s.game().characteristics(zeppelin).is_creature());
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().characteristics(zeppelin).is_creature());
}

#[test]
fn foundations_spell_deadly_plot() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, permanent, permanent_of, zone_of};
    use crate::support::play::{cast, choose_mode, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Deadly Plot", "Gray Ogre", "Hungry Ghoul"]);
    let subject = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let object = card_of(&s, subject);
    let zombie = s.force_permanent_on_battlefield(0, "Hungry Ghoul");
    let zombie_card = card_of(&s, zombie);
    let grave = move_card(&mut s, zombie_card, ZoneType::Graveyard);
    cast(&mut s, "Deadly Plot");
    assert!(crate::support::inspect::mode_labels(&s)[1].contains("Zombie creature card"));
    choose_mode(&mut s, 0);
    assert!(s.choose_target(Target::Permanent(subject)));
    settle(&mut s);
    assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
    cast(&mut s, "Deadly Plot");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::GraveyardCard(grave)));
    settle(&mut s);
    assert!(permanent(&s, permanent_of(&s, grave).unwrap()).tapped);
}

#[test]
fn mild_mannered_librarian_becomes_a_werewolf_only_once() {
    let mut s = five_color_unfunded_setup(&["Mild-Mannered Librarian"]);
    let librarian = s.force_permanent_on_battlefield(0, "Mild-Mannered Librarian");
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "3G");
    activate(&mut s, librarian, 0);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    let view = s.game().characteristics(librarian);
    assert_eq!(view.pt(), (3, 3));
    assert_eq!(view.creature_types.listed(), ["Werewolf".to_string()]);
    let row = observed(&s, librarian);
    assert_eq!(row.used_abilities, [0]);
    assert_eq!(row.exhausted_abilities, 0, "not an exhaust ability");
    assert_eq!(row.creature_types, Some(vec!["Werewolf".to_string()]));

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "3G");
    assert!(!offers_ability(&mut s, librarian, 0), "activate only once");
    assert_eq!(s.game().characteristics(librarian).pt(), (3, 3));
}

/// Mill four is the "you may"; the return then sees the milled Rats as well as
/// the ones already in the graveyard, up to two.
#[test]
fn ashcoat_mills_four_then_returns_up_to_two_rats_including_milled_ones() {
    use crate::support::{
        game::{pin_top, plant_in_graveyard},
        inspect::hand,
        play::{choose_mode, select_card},
    };
    let mut s = five_color_setup(&["Ashcoat of the Shadow Swarm", "Graf Rats", "Plains"]);
    s.force_permanent_on_battlefield(0, "Ashcoat of the Shadow Swarm");
    let old = plant_in_graveyard(&mut s, 0, "Graf Rats");
    let top = pin_top(&mut s, &["Graf Rats", "Plains", "Plains", "Plains"]);
    s.advance_to_active_step(0, StepKind::End);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let before = hand(&s, 0).len();
    select_card(&mut s, top[0]);
    select_card(&mut s, old);
    settle(&mut s);
    assert_eq!(hand(&s, 0).len(), before + 2);
    assert!(
        s.zone_size(0, ZoneType::Graveyard) >= 3,
        "the Plains stay milled"
    );
}

#[test]
fn ashcoat_declining_the_mill_returns_nothing() {
    use crate::support::{game::plant_in_graveyard, inspect::hand, play::choose_mode};
    let mut s = five_color_setup(&["Ashcoat of the Shadow Swarm", "Graf Rats"]);
    s.force_permanent_on_battlefield(0, "Ashcoat of the Shadow Swarm");
    plant_in_graveyard(&mut s, 0, "Graf Rats");
    s.advance_to_active_step(0, StepKind::End);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
    assert!(hand(&s, 0).is_empty());
}

/// X counts every Rat you control, Ashcoat included, and is fixed on resolution.
#[test]
fn ashcoat_attacking_pumps_other_rats_by_the_number_of_rats() {
    let mut s = five_color_setup(&["Ashcoat of the Shadow Swarm", "Graf Rats", "Gray Ogre"]);
    let ashcoat = s.force_permanent_on_battlefield(0, "Ashcoat of the Shadow Swarm");
    let rat = s.force_permanent_on_battlefield(0, "Graf Rats");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ashcoat);
    pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
    attack_with(&mut s, ashcoat);
    settle(&mut s);
    assert_eq!(s.game().characteristics(rat).pt(), (4, 3), "2/1 +2/+2");
    assert_eq!(
        s.game().characteristics(ashcoat).pt(),
        (3, 4),
        "other Rats only"
    );
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2));
}

#[test]
fn ashcoat_offers_no_mill_from_a_short_library() {
    use crate::support::{
        game::{plant_in_graveyard, shorten_library},
        inspect::hand,
        play::{choose_mode, resolve_top, select_card},
    };
    for library in [3, 4] {
        let mut s = five_color_setup(&["Ashcoat of the Shadow Swarm", "Graf Rats"]);
        s.force_permanent_on_battlefield(0, "Ashcoat of the Shadow Swarm");
        let rats = plant_in_graveyard(&mut s, 0, "Graf Rats");
        shorten_library(&mut s, 0, library);
        s.advance_to_active_step(0, StepKind::End);
        resolve_top(&mut s);
        if library == 3 {
            assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.zone_size(0, ZoneType::Library), 3);
            assert!(hand(&s, 0).is_empty());
            continue;
        }
        choose_mode(&mut s, 0);
        select_card(&mut s, rats);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Library), 0);
        assert!(!hand(&s, 0).is_empty());
    }
}

mod primeval_herald {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards, permanent_of, tapped, zone_of},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    /// Entering offers basic lands only and puts the chosen one onto the
    /// battlefield tapped.
    #[test]
    fn enters_fetching_a_basic_land_tapped() {
        let mut s = five_color_setup(&["Primeval Herald", "Forest", "Gray Ogre"]);
        enter_battlefield(&mut s, "Primeval Herald");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        let forest = library_card(&s, 0, "Forest");
        let ogre = library_card(&s, 0, "Gray Ogre");
        assert!(offered_cards(&s).contains(&forest));
        assert!(!offered_cards(&s).contains(&ogre));
        select_card(&mut s, forest);
        settle(&mut s);
        let land = permanent_of(&s, crate::support::inspect::now(&s, forest)).expect("fetched");
        assert!(tapped(&s, land));
    }

    /// Declining the "may" leaves the library alone.
    #[test]
    fn may_decline_fetches_nothing() {
        let mut s = five_color_setup(&["Primeval Herald", "Forest"]);
        enter_battlefield(&mut s, "Primeval Herald");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle(&mut s);
        let forest = library_card(&s, 0, "Forest");
        assert_eq!(zone_of(&s, forest), Some(ZoneType::Library));
    }
}

/// Cranial Insertion 4318#q18: removing the Librarian (as Murder does) with
/// its ability on the stack still draws, but puts no counters on it.
#[test]
fn mild_mannered_librarian_still_draws_when_destroyed_in_response() {
    use crate::support::{game::move_card, play::resolve_top};
    let mut s = five_color_unfunded_setup(&["Mild-Mannered Librarian"]);
    let librarian = s.force_permanent_on_battlefield(0, "Mild-Mannered Librarian");
    let card = crate::support::inspect::card_of(&s, librarian);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "3G");
    activate(&mut s, librarian, 0);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Mild-Mannered Librarian")
            .len(),
        0
    );
}

/// Cranial Insertion 3912#q1: Kogla's ability needs a Human, so it only saves
/// Kogla when the Librarian's becomes-a-Werewolf ability resolves after it.
#[test]
fn kogla_returns_the_librarian_only_while_it_is_still_a_human() {
    use managym::state::game_object::Target;
    for kogla_first in [true, false] {
        let mut s = five_color_unfunded_setup(&["Mild-Mannered Librarian", "Kogla, the Titan Ape"]);
        let librarian = s.force_permanent_on_battlefield(0, "Mild-Mannered Librarian");
        let kogla = s.force_permanent_on_battlefield(0, "Kogla, the Titan Ape");
        s.set_player_mana_pool(0, if kogla_first { "1G" } else { "3G" });
        let hand = s.zone_size(0, ZoneType::Hand);
        let kogla_ability = |s: &mut crate::support::game::Scenario| {
            activate(s, kogla, 0);
            assert!(s.choose_target(Target::Permanent(librarian)));
            while s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {
                s.step_action(0);
            }
        };
        if kogla_first {
            kogla_ability(&mut s);
            s.set_player_mana_pool(0, "3G");
            activate(&mut s, librarian, 0);
        } else {
            activate(&mut s, librarian, 0);
            s.set_player_mana_pool(0, "1G");
            kogla_ability(&mut s);
        }
        settle(&mut s);
        let back = s
            .battlefield_permanents_named(0, "Mild-Mannered Librarian")
            .is_empty();
        assert_eq!(back, !kogla_first, "kogla_first={kogla_first}");
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1 + usize::from(back));
    }
}
