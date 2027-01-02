//! Shards of Alara card behavior.

#[test]
fn foundations_5d_death_baron() {
    use crate::support::game::{five_color_setup, move_card, until_end_of_turn};
    use crate::support::inspect::{card_of, keywords};
    use managym::state::card::Keyword;
    use managym::state::effect::Modification;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Death Baron", "Hungry Ghoul", "Gray Ogre"]);
    let zombie = s.force_permanent_on_battlefield(0, "Hungry Ghoul");
    let enemy = s.force_permanent_on_battlefield(1, "Hungry Ghoul");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let baron = s.force_permanent_on_battlefield(0, "Death Baron");
    assert_eq!(s.game().characteristics(baron).pt(), (2, 2));
    assert_eq!(s.game().characteristics(zombie).pt(), (3, 3));
    assert!(!keywords(&s, baron).has(Keyword::Deathtouch));
    until_end_of_turn(
        &mut s,
        zombie,
        Modification::AddSubtypes(vec!["Skeleton".into()]),
    );
    until_end_of_turn(
        &mut s,
        baron,
        Modification::AddSubtypes(vec!["Skeleton".into()]),
    );
    assert_eq!(s.game().characteristics(zombie).pt(), (3, 3));
    assert_eq!(s.game().characteristics(baron).pt(), (3, 3));
    assert!(keywords(&s, baron).has(Keyword::Deathtouch));
    assert!(keywords(&s, zombie).has(Keyword::Deathtouch));
    assert!(!keywords(&s, enemy).has(Keyword::Deathtouch));
    assert!(!keywords(&s, ogre).has(Keyword::Deathtouch));
    let source = card_of(&s, baron);
    move_card(&mut s, source, ZoneType::Graveyard);
    assert_eq!(s.game().characteristics(zombie).pt(), (2, 2));
    assert!(!keywords(&s, zombie).has(Keyword::Deathtouch));
}

/// Dragon Fodder creates two 1/1 red Goblin creature tokens.
#[test]
fn dragon_fodder_creates_two_goblin_tokens() {
    use crate::support::{game::five_color_setup, play::play_and_settle};
    let mut s = five_color_setup(&["Dragon Fodder"]);
    play_and_settle(&mut s, "Dragon Fodder");
    crate::assert_creature_tokens(
        &s,
        "Goblin",
        2,
        (1, 1),
        &[managym::state::mana::Color::Red],
        &[],
    );
}

#[test]
fn death_baron_leaving_makes_marked_damage_lethal() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Death Baron", "Hungry Ghoul", "Sorin's Thirst", "Unsummon"]);
    let baron = s.force_permanent_on_battlefield(0, "Death Baron");
    let ghoul = s.force_permanent_on_battlefield(0, "Hungry Ghoul");
    let card = card_of(&s, ghoul);
    cast(&mut s, "Sorin's Thirst");
    assert!(s.choose_target(Target::Permanent(ghoul)));
    settle(&mut s);
    assert_eq!(permanent(&s, ghoul).damage, 2);
    cast(&mut s, "Unsummon");
    assert!(s.choose_target(Target::Permanent(baron)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn ad_nauseam_repeats_while_chosen_and_pays_mana_value_each_time() {
    use crate::support::game::{five_color_setup, pin_top};
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, choose};
    use managym::agent::action::Action;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Ad Nauseam", "Hill Giant", "Gray Ogre", "Craw Wurm"]);
    let pinned = pin_top(&mut s, &["Hill Giant", "Gray Ogre", "Craw Wurm"]);
    cast(&mut s, "Ad Nauseam");
    crate::support::play::spend_colorless(&mut s);
    pass_to_choice(&mut s);
    // The first card is mandatory; declining stops the process there.
    s.assert_life(0, 16);
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    s.assert_life(0, 13);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    s.assert_life(0, 13);
    let hand = pinned
        .iter()
        .filter(|&&card| zone_of(&s, card) == Some(ZoneType::Hand))
        .count();
    assert_eq!(hand, 2);
}

#[test]
fn ad_nauseam_can_take_life_below_zero_before_the_player_loses() {
    use crate::support::game::{five_color_setup, pin_top};
    use crate::support::play::{cast, choose};
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Ad Nauseam", "Craw Wurm"]);
    s.game_mut().state.players[0].life = 3;
    pin_top(&mut s, &["Craw Wurm", "Craw Wurm"]);
    cast(&mut s, "Ad Nauseam");
    crate::support::play::spend_colorless(&mut s);
    pass_to_choice(&mut s);
    s.assert_life(0, -3);
    assert!(!s.game().is_game_over());
    choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    s.assert_life(0, -9);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    assert!(s.game().is_game_over());
}

/// Pass priority until a resolving spell asks for something.
fn pass_to_choice(s: &mut crate::support::game::Scenario) {
    while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority
        && !s.game().state.stack_objects.is_empty()
    {
        s.pass_priority();
    }
}

/// Tidehollow Sculler exiles the chosen nonland card from the revealed hand
/// (never a land) and returns it to its owner's hand when it leaves.
#[test]
fn tidehollow_sculler_takes_a_nonland_card_and_returns_it_when_it_leaves() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use crate::support::inspect::{card_of, hand, offered_cards, zone_of};
    use crate::support::play::{cast_card, resolve_top, select_card, settle, target_opponent};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Tidehollow Sculler", "Gray Ogre", "Forest"]);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let forest = force_new_card_in_hand(&mut s, 1, "Forest");
    let spell = force_new_card_in_hand(&mut s, 0, "Tidehollow Sculler");
    cast_card(&mut s, spell);
    resolve_top(&mut s);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        target_opponent(&mut s);
    }
    resolve_top(&mut s);
    assert_eq!(offered_cards(&s), vec![ogre], "lands are not choosable");
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert!(hand(&s, 1).contains(&forest));
    let [sculler] = s.battlefield_permanents_named(0, "Tidehollow Sculler")[..] else {
        panic!("Sculler did not resolve");
    };
    let sculler = card_of(&s, sculler);
    move_card(&mut s, sculler, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    settle(&mut s);
    assert_eq!(
        zone_of(&s, ogre),
        Some(ZoneType::Hand),
        "returned to its owner's hand"
    );
}

/// Ruling: if Sculler leaves before its enter ability resolves, the card is
/// exiled and never returns.
#[test]
fn tidehollow_sculler_leaving_first_exiles_the_card_for_good() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use crate::support::inspect::{card_of, offered_cards, zone_of};
    use crate::support::play::{cast_card, resolve_top, select_card, settle, target_opponent};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Tidehollow Sculler", "Gray Ogre"]);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let spell = force_new_card_in_hand(&mut s, 0, "Tidehollow Sculler");
    cast_card(&mut s, spell);
    resolve_top(&mut s);
    // Sculler is on the battlefield with its enter trigger on the stack.
    let [sculler] = s.battlefield_permanents_named(0, "Tidehollow Sculler")[..] else {
        panic!("Sculler did not resolve");
    };
    let sculler = card_of(&s, sculler);
    move_card(&mut s, sculler, ZoneType::Graveyard);
    for _ in 0..6 {
        if s.action_space().kind == ActionSpaceKind::ChooseTarget {
            target_opponent(&mut s);
        } else if !offered_cards(&s).is_empty()
            && s.action_space().kind != ActionSpaceKind::Priority
        {
            select_card(&mut s, ogre);
        } else {
            resolve_top(&mut s);
        }
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

mod ranger_of_eos {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards, zone_of},
        play::{choose_mode, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    /// Finds up to two creature cards with mana value 1 or less (ruling 2017-03-14).
    #[test]
    fn finds_two_cheap_creatures_but_not_a_costly_one() {
        let mut s = five_color_setup(&[
            "Ranger of Eos",
            "Llanowar Elves",
            "Mother of Runes",
            "Gray Ogre",
        ]);
        enter_battlefield(&mut s, "Ranger of Eos");
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 0);
        let elves = library_card(&s, 0, "Llanowar Elves");
        let mother = library_card(&s, 0, "Mother of Runes");
        let ogre = library_card(&s, 0, "Gray Ogre");
        assert!(!offered_cards(&s).contains(&ogre));
        select_card(&mut s, elves);
        select_card(&mut s, mother);
        settle(&mut s);
        assert_eq!(zone_of(&s, elves), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, mother), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Library));
    }
}

/// Relic of Progenitus: the targeted player (not Relic's controller) chooses
/// which of their own graveyard cards to exile; the second ability exiles
/// every graveyard and draws even when they are empty.
#[test]
fn relic_of_progenitus_exiles_one_card_from_the_targeted_players_graveyard() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate, settle, settle_targeting_opponent};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Relic of Progenitus", "Gray Ogre"]);
    let relic = s.force_permanent_on_battlefield(0, "Relic of Progenitus");
    let mine = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let theirs = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    activate(&mut s, relic, 0);
    settle_targeting_opponent(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
}

#[test]
fn relic_of_progenitus_second_ability_exiles_all_graveyards_and_draws_even_when_empty() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate, settle, spend_colorless};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Relic of Progenitus", "Gray Ogre"]);
    let relic = s.force_permanent_on_battlefield(0, "Relic of Progenitus");
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "1");
    activate(&mut s, relic, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);
    assert!(s
        .battlefield_permanents_named(0, "Relic of Progenitus")
        .is_empty());

    let mut s = five_color_setup(&["Relic of Progenitus", "Gray Ogre"]);
    let relic = s.force_permanent_on_battlefield(0, "Relic of Progenitus");
    let a = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let b = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.set_player_mana_pool(0, "1");
    activate(&mut s, relic, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, a), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, b), Some(ZoneType::Exile));
}

/// Relic of Progenitus: with two or more cards in the targeted graveyard, the
/// targeted player (not Relic's controller) picks which one is exiled as the
/// ability resolves.
#[test]
fn relic_of_progenitus_targeted_player_chooses_among_several_graveyard_cards() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate, select_card, settle, target_opponent};
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Relic of Progenitus", "Gray Ogre", "Hill Giant"]);
    let relic = s.force_permanent_on_battlefield(0, "Relic of Progenitus");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let giant = plant_in_graveyard(&mut s, 1, "Hill Giant");
    activate(&mut s, relic, 0);
    target_opponent(&mut s);
    for _ in 0..6 {
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, managym::agent::action::Action::SelectCard { .. }))
        {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(
        s.action_space().player,
        Some(PlayerId(1)),
        "the targeted player chooses"
    );
    select_card(&mut s, giant);
    settle(&mut s);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

#[test]
fn elspeth_knight_errant_loyalty_abilities() {
    use crate::support::{
        game::{clear_summoning_sickness, enter_battlefield, five_color_setup, set_counters},
        inspect::keywords,
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind, target::Target},
    };

    let mut s = five_color_setup(&["Elspeth, Knight-Errant", "Gray Ogre", "Plains"]);
    let elspeth = enter_battlefield(&mut s, "Elspeth, Knight-Errant");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let land = s.force_permanent_on_battlefield(0, "Plains");
    clear_summoning_sickness(&mut s, ogre);

    // +1: Soldier token.
    activate(&mut s, elspeth, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Soldier Token").len(), 1);

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    // +1: +3/+3 and flying until end of turn.
    activate(&mut s, elspeth, 1);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
    assert!(keywords(&s, ogre).has(Keyword::Flying));

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(s.game().characteristics(ogre).pt(), (2, 2), "expired");
    assert!(!keywords(&s, ogre).has(Keyword::Flying));

    // -8: emblem grants indestructible to artifacts, creatures, enchantments and lands.
    assert!(!keywords(&s, ogre).has(Keyword::Indestructible));
    set_counters(&mut s, elspeth, CounterKind::Loyalty, 8);
    activate(&mut s, elspeth, 2);
    settle(&mut s);
    assert!(keywords(&s, ogre).has(Keyword::Indestructible));
    assert!(keywords(&s, land).has(Keyword::Indestructible));
}

#[test]
fn each_tidehollow_sculler_returns_only_its_own_card_in_either_order() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{permanent_of, zone_of},
        play::{bolt, cast, resolve_top, select_card, settle, target_opponent},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    const SCULLER: &str = "Tidehollow Sculler";
    for first in [0, 1] {
        let mut s = five_color_setup(&[SCULLER, "Lightning Bolt", "Gray Ogre", "Savannah Lions"]);
        let cards =
            ["Gray Ogre", "Savannah Lions"].map(|name| force_new_card_in_hand(&mut s, 1, name));
        let scullers = cards.map(|card| {
            let spell = cast(&mut s, SCULLER);
            resolve_top(&mut s);
            if s.action_space().kind == ActionSpaceKind::ChooseTarget {
                target_opponent(&mut s);
            }
            resolve_top(&mut s);
            select_card(&mut s, card);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            permanent_of(&s, spell).unwrap()
        });
        bolt(&mut s, scullers[first]);
        settle(&mut s);
        assert_eq!(zone_of(&s, cards[first]), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, cards[1 - first]), Some(ZoneType::Exile));
        bolt(&mut s, scullers[1 - first]);
        settle(&mut s);
        assert_eq!(zone_of(&s, cards[1 - first]), Some(ZoneType::Hand));
    }
}

/// The opponent sacrifices, discards three and loses 5; you return a creature
/// from your graveyard, draw three and gain 5, in that order.
#[test]
fn cruel_ultimatum_resolves_both_halves_in_order() {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, resolve_top, select_cost_cards, settle, spend_colorless, target_opponent},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Cruel Ultimatum", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_hand(&mut s, 1);
    for _ in 0..3 {
        force_new_card_in_hand(&mut s, 1, "Hill Giant");
    }
    let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
    cast(&mut s, "Cruel Ultimatum");
    let library = s.zone_size(0, ZoneType::Library);
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_cost_cards(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    let _ = ogre;
    assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
    assert_eq!(s.life(1), 15);
    assert_eq!(s.life(0), 25);
    assert_eq!(zone_of(&s, giant), Some(ZoneType::Hand));
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
}

/// [2017-03-14] The halves resolve in order, so the creature returned in the
/// second half may be one the opponent's sacrifice put into your graveyard:
/// here the opponent sacrifices your own creature, stolen with Control Magic.
#[test]
fn cruel_ultimatum_returns_the_creature_the_opponent_sacrificed() {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{now, offered_cards, zone_of},
        play::{
            cast, cast_card, pass_until, resolve_top, select_card, settle, spend_colorless,
            target_opponent,
        },
    };
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let select_cost_cards_once = |s: &mut crate::support::game::Scenario| s.step_action(0);
    let mut s = five_color_setup(&[
        "Cruel Ultimatum",
        "Control Magic",
        "Gray Ogre",
        "Hill Giant",
    ]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = s.game().permanent_object(ogre).expect("ogre object");
    s.advance_to_active_step(1, StepKind::Main);
    let control_magic = force_new_card_in_hand(&mut s, 1, "Control Magic");
    s.set_player_mana_pool(1, "2UU");
    cast_card(&mut s, control_magic);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    s.advance_to_active_step(0, StepKind::Main);
    clear_hand(&mut s, 1);
    for _ in 0..3 {
        force_new_card_in_hand(&mut s, 1, "Hill Giant");
    }
    let decoy = plant_in_graveyard(&mut s, 0, "Hill Giant");
    s.set_player_mana_pool(0, "UUBBBRR");
    cast(&mut s, "Cruel Ultimatum");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    // Discard the three Giants; then the graveyard offers both creatures,
    // including the Ogre the opponent just sacrificed.
    while !offered_cards(&s).contains(&now(&s, decoy)) {
        select_cost_cards_once(&mut s);
    }
    assert!(offered_cards(&s).contains(&now(&s, decoy)), "a real choice");
    select_card(&mut s, ogre_card);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, decoy), Some(ZoneType::Graveyard));
}

/// [2024-04-12] The only target is a player. When the opponent answers with
/// Veil of Summer (hexproof from black) or Teferi's Protection (protection
/// from everything), Cruel Ultimatum's target is illegal and none of its
/// effects happen: nothing is sacrificed, discarded, lost, returned or drawn.
#[test]
fn cruel_ultimatum_fizzles_when_the_opponent_protects_themselves() {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast, cast_card, resolve_everything, settle, spend_colorless, target_opponent},
    };
    use managym::state::zone::ZoneType;
    for protection in ["Veil of Summer", "Teferi's Protection"] {
        let mut s = five_color_setup(&[
            "Cruel Ultimatum",
            "Veil of Summer",
            "Teferi's Protection",
            "Gray Ogre",
            "Hill Giant",
        ]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_hand(&mut s, 1);
        for _ in 0..3 {
            force_new_card_in_hand(&mut s, 1, "Hill Giant");
        }
        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");
        cast(&mut s, "Cruel Ultimatum");
        let library = s.zone_size(0, ZoneType::Library);
        target_opponent(&mut s);
        spend_colorless(&mut s);
        s.pass_priority();
        let answer = force_new_card_in_hand(&mut s, 1, protection);
        s.set_player_mana_pool(
            1,
            if protection == "Veil of Summer" {
                "G"
            } else {
                "2WW"
            },
        );
        cast_card(&mut s, answer);
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").len(),
            1,
            "{protection}"
        );
        // Veil of Summer draws off the opponent's black spell.
        let hand = if protection == "Veil of Summer" { 4 } else { 3 };
        assert_eq!(s.zone_size(1, ZoneType::Hand), hand, "{protection}");
        assert_eq!((s.life(0), s.life(1)), (20, 20), "{protection}");
        assert_eq!(
            zone_of(&s, giant),
            Some(ZoneType::Graveyard),
            "{protection}"
        );
        assert_eq!(s.zone_size(0, ZoneType::Library), library, "{protection}");
    }
}

/// [2017-03-14] With the opponent at 5 or less and two cards in your library,
/// Cruel Ultimatum's life loss and your failed third draw are both resolved
/// before state-based actions, so both players lose and the game is a draw.
#[test]
fn cruel_ultimatum_draws_the_game_when_both_players_would_lose() {
    use crate::support::{
        game::{clear_hand, five_color_setup, move_to_hand, shorten_library},
        play::{
            cast_card, resolve_top, select_cost_cards, settle, spend_colorless, target_opponent,
        },
    };
    use managym::flow::game::{GameOutcome, GameProcedure};
    use managym::state::game_object::PlayerId;
    let mut s = five_color_setup(&["Cruel Ultimatum"]);
    clear_hand(&mut s, 1);
    s.game_mut().scenario_set_life(PlayerId(1), 5);
    let spell = move_to_hand(&mut s, "Cruel Ultimatum");
    shorten_library(&mut s, 0, 2);
    cast_card(&mut s, spell);
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    select_cost_cards(&mut s);
    settle(&mut s);
    assert!(matches!(
        s.game().state.procedure,
        GameProcedure::Finished(GameOutcome::Losses { losses })
            if losses[0].deck_empty && losses[1].life_total
    ));
    assert_eq!(s.game().winner_index(), None);
}

/// Wild Nacatl checks the Mountain and Plains subtypes, so a dual land with
/// both (Sacred Foundry) grants both bonuses, and an opponent's land does not.
#[test]
fn wild_nacatl_checks_land_subtypes_on_dual_land() {
    use crate::support::game::five_color_unfunded_setup;

    let mut s = five_color_unfunded_setup(&["Wild Nacatl", "Mountain", "Plains", "Sacred Foundry"]);
    let cat = s.force_permanent_on_battlefield(0, "Wild Nacatl");
    s.force_permanent_on_battlefield(1, "Mountain");
    assert_eq!(s.game().characteristics(cat).pt(), (1, 1));
    s.force_permanent_on_battlefield(0, "Mountain");
    assert_eq!(s.game().characteristics(cat).pt(), (2, 2));
    s.force_permanent_on_battlefield(0, "Plains");
    assert_eq!(s.game().characteristics(cat).pt(), (3, 3));

    let mut s = five_color_unfunded_setup(&["Wild Nacatl", "Sacred Foundry"]);
    let cat = s.force_permanent_on_battlefield(0, "Wild Nacatl");
    s.force_permanent_on_battlefield(0, "Sacred Foundry");
    assert_eq!(s.game().characteristics(cat).pt(), (3, 3));
}

mod mtgo_pioneer_3 {
    #[allow(unused_imports)]
    use crate::support::{game::*, inspect::*, play::*};
    #[allow(unused_imports)]
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    #[test]
    fn white_orchid_searches_for_a_plains_only_when_behind_on_lands() {
        for behind in [false, true] {
            let mut s = five_color_setup(&["Knight of the White Orchid"]);
            if behind {
                force_lands(&mut s, 1, "Island", 1);
            }
            enter_battlefield(&mut s, "Knight of the White Orchid");
            s.pass_priority();
            settle_answering_may(&mut s, true);
            assert_eq!(
                s.battlefield_permanents_named(0, "Plains").len(),
                usize::from(behind)
            );
        }
    }
}
