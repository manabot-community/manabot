#[test]
fn token_producer_imperious_perfect() {
    use crate::support::{
        game::five_color_setup,
        play::{activate, enter_and_settle, settle},
    };
    let mut s = five_color_setup(&["Imperious Perfect"]);
    enter_and_settle(&mut s, "Imperious Perfect");
    let source = crate::support::inspect::permanent_named(&s, "Imperious Perfect");
    crate::support::game::clear_summoning_sickness(&mut s, source);
    activate(&mut s, source, 0);
    settle(&mut s);
    crate::assert_creature_tokens(
        &s,
        "Elf Warrior",
        1,
        (2, 2),
        &[managym::state::mana::Color::Green],
        &[],
    );
}

#[test]
fn imperious_perfect_leaving_makes_marked_damage_lethal() {
    crate::support::cards::lord_departure_makes_marked_damage_lethal(
        "Imperious Perfect",
        "Dwynen's Elite",
    );
}

#[test]
fn cr_701_20c_silvergill_can_reveal_an_already_revealed_card() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, choose, command, settle, spend_colorless},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        flow::event::GameEvent,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Telepathy", "Silvergill Adept", "Brineborn Cutthroat"]);
    s.force_permanent_on_battlefield(1, "Telepathy");
    let merfolk = force_new_card_in_hand(&mut s, 0, "Brineborn Cutthroat");
    let island = force_new_card_in_hand(&mut s, 0, "Island");
    force_new_card_in_hand(&mut s, 1, "Plains");
    let view = Observation::for_player(s.game(), PlayerId(1));
    assert_eq!(
        view.opponent_cards
            .iter()
            .filter(|c| c.zone == ZoneType::Hand)
            .count(),
        2
    );
    assert!(Observation::for_player(s.game(), PlayerId(0))
        .opponent_cards
        .iter()
        .all(|c| c.zone != ZoneType::Hand));
    let definition = s.game().state[merfolk].definition_id;
    let mut world = s.game().clone();
    world.determinize(PlayerId(1), 507).unwrap();
    assert_eq!(world.state[merfolk].definition_id, definition);

    let spell = cast(&mut s, "Silvergill Adept");
    let event_cursor = s.game().state.events.len();
    let mut mana = s.clone();
    choose(&mut mana, |a| {
        matches!(a, Action::ChooseMode { mode: 1, .. })
    });
    spend_colorless(&mut mana);
    settle(&mut mana);
    assert!(mana
        .game()
        .state
        .events
        .iter()
        .skip(event_cursor)
        .all(|event| !matches!(event, GameEvent::CardRevealed { .. })));

    choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    assert!(s.action_space().actions.iter().all(
        |a| !matches!(a, Action::SelectCard { object, .. } if *object == island || *object == spell)
    ));
    let (mut replay, _) = command(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == merfolk),
    );
    for branch in [&mut s, &mut replay] {
        assert!(branch.game().state.events.iter().skip(event_cursor).any(|event|
            matches!(event, GameEvent::CardRevealed { owner: PlayerId(0), definition: id } if *id == definition)));
        spend_colorless(branch);
        settle(branch);
        assert!(branch
            .game()
            .state
            .zones
            .contains(merfolk, ZoneType::Hand, PlayerId(0)));
        assert_eq!(
            branch.game().state.zones.size(ZoneType::Hand, PlayerId(0)),
            3
        );
    }
}

#[test]
fn silvergill_adept_adds_the_mana_branch_before_cost_reductions() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::now,
        play::{cast_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Silvergill Adept", "Heartless Summoning"]);
    s.force_permanent_on_battlefield(0, "Heartless Summoning");
    let spell = move_to_hand(&mut s, "Silvergill Adept");
    s.set_player_mana_pool(0, "1U");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::CastSpell { object, .. } if *object == spell)));
    s.set_player_mana_pool(0, "2U");
    cast_card(&mut s, spell);
    assert!(s
        .action_space()
        .actions
        .iter()
        .all(|a| !matches!(a, Action::SelectCard { .. })));
    spend_colorless(&mut s);
    settle(&mut s);
    let zones = &s.game().state.zones;
    assert!(zones.contains(now(&s, spell), ZoneType::Graveyard, PlayerId(0)));
    assert_eq!(zones.size(ZoneType::Hand, PlayerId(0)), 1);
}

use crate::support::{
    game::{five_color_setup, Scenario},
    inspect::{card_of, zone_of},
    play::{cast, choose_mode, settle, spend_colorless},
};
use managym::state::{game_object::Target, zone::ZoneType};
/// Cast Austere Command choosing two bullets (indices from zero).
fn cast_austere_choosing(s: &mut Scenario, first: usize, second: usize) {
    cast(s, "Austere Command");
    choose_mode(s, first);
    choose_mode(s, second);
    spend_colorless(s);
    settle(s);
}

/// The chosen bullets are followed in printed order (CR 700.2, 608.2c):
/// destroying enchantments first exiles Necrodominance through its own
/// replacement, so the creatures the third bullet destroys afterward go
/// to the graveyard. Shivan Dragon (mana value 6) survives.
#[test]
fn austere_command_destroys_in_printed_order() {
    let mut s = five_color_setup(&[
        "Austere Command",
        "Necrodominance",
        "Gray Ogre",
        "Shivan Dragon",
    ]);
    let necro = s.force_permanent_on_battlefield(0, "Necrodominance");
    let necro = card_of(&s, necro);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine = card_of(&s, mine);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs = card_of(&s, theirs);
    s.force_permanent_on_battlefield(0, "Shivan Dragon");

    cast_austere_choosing(&mut s, 1, 2);
    assert_eq!(zone_of(&s, necro), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(0, "Shivan Dragon").len(), 1);
    let graveyard = s.game().state.zones.zone_objects(
        ZoneType::Graveyard,
        managym::state::game_object::PlayerId(0),
    );
    assert!(graveyard
        .iter()
        .any(|&object| s.game().state[object].name == "Austere Command"));
}

#[test]
fn austere_command_dies_triggers_see_earlier_and_same_mode_deaths_but_not_later_ones() {
    for (first, second, expected) in [(0, 2, 2), (2, 3, 1)] {
        let mut s = five_color_setup(&[
            "Austere Command",
            "Sephiroth, Fabled SOLDIER",
            "Juggernaut",
            "Gray Ogre",
        ]);
        let seph = s.force_permanent_on_battlefield(0, "Sephiroth, Fabled SOLDIER");
        let juggernaut = s.force_permanent_on_battlefield(0, "Juggernaut");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let cards = [seph, juggernaut, ogre].map(|id| card_of(&s, id));
        cast_austere_choosing(&mut s, first, second);
        for card in cards {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
        s.assert_life(0, 20 + expected);
        s.assert_life(1, 20 - expected);
    }
}

/// Banishing Light's exile ends as it leaves (CR 610.3c), so the
/// Shivan Dragon it held returns while Austere Command is still
/// resolving and the later "mana value 4 or greater" bullet destroys
/// it. Bullets that aren't chosen do nothing: Gray Ogre survives.
#[test]
fn austere_command_creature_freed_by_an_earlier_bullet_meets_a_later_one() {
    let mut s = five_color_setup(&[
        "Austere Command",
        "Banishing Light",
        "Shivan Dragon",
        "Gray Ogre",
    ]);
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    let dragon = card_of(&s, dragon);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Banishing Light");
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    let target = s.battlefield_permanents_named(1, "Shivan Dragon")[0];
    assert!(s.choose_target(Target::Permanent(target)));
    settle(&mut s);
    assert_eq!(zone_of(&s, dragon), Some(ZoneType::Exile));

    cast_austere_choosing(&mut s, 1, 3);
    assert!(s
        .battlefield_permanents_named(0, "Banishing Light")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(1, "Shivan Dragon")
        .is_empty());
    assert_eq!(zone_of(&s, dragon), Some(ZoneType::Graveyard));
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Nameless Inversion (CR 205.1a, 613.1d): +3/-3 and no creature types, though
/// the target stays a Changeling card with its keyword.
#[test]
fn nameless_inversion_strips_creature_types_but_keeps_changeling() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Nameless Inversion", "Chitinous Graspling"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let graspling = s.force_permanent_on_battlefield(1, "Chitinous Graspling");
    assert!(s.game().characteristics(graspling).has_subtype("Elf"));
    let spell = force_new_card_in_hand(&mut s, 0, "Nameless Inversion");
    s.set_player_mana_pool(0, "BB");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(graspling)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    let c = s.game().characteristics(graspling);
    assert_eq!((c.power, c.toughness), (6, 1));
    assert!(!c.has_subtype("Elf"), "all creature types are lost");
    assert!(
        c.has_all_creature_types() || c.keywords.has(managym::state::card::Keyword::Changeling)
    );
}

/// Crib Swap exiles the creature and its controller receives the changeling token.
#[test]
fn crib_swap_exiles_and_gives_the_controller_a_changeling_token() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Crib Swap", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let spell = force_new_card_in_hand(&mut s, 0, "Crib Swap");
    s.set_player_mana_pool(0, "WWW");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert!(s
        .battlefield_permanents_named(0, "Shapeshifter Token")
        .is_empty());
    let tokens = s.battlefield_permanents_named(1, "Shapeshifter Token");
    assert_eq!(tokens.len(), 1);
    assert!(s.game().characteristics(tokens[0]).has_subtype("Elf"));
}

/// A creature type granted after Nameless Inversion resolves still applies (CR 613.7
/// timestamp): Minsc's {X} ability makes the stripped Dragon a Giant with base X/X.
#[test]
fn nameless_inversion_does_not_strip_a_type_granted_later_this_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{activate, cast_card, choose_mode, pay_rest, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&[
        "Nameless Inversion",
        "Minsc, Beloved Ranger",
        "Shivan Dragon",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let minsc = s.force_permanent_on_battlefield(0, "Minsc, Beloved Ranger");
    let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
    assert!(s.game().characteristics(dragon).has_subtype("Dragon"));
    let spell = force_new_card_in_hand(&mut s, 0, "Nameless Inversion");
    s.set_player_mana_pool(0, "BB");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(dragon)));
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(!s.game().characteristics(dragon).has_subtype("Dragon"));

    s.set_player_mana_pool(0, "4");
    activate(&mut s, minsc, 0);
    choose_mode(&mut s, 4);
    assert!(s.choose_target(Target::Permanent(dragon)));
    pay_rest(&mut s);
    resolve_everything(&mut s);
    let c = s.game().characteristics(dragon);
    assert!(c.has_subtype("Giant"), "the later grant survives the strip");
    assert!(!c.has_subtype("Dragon"));
    assert_eq!((c.power, c.toughness), (7, 1), "base 4/4 plus +3/-3");
}

/// Crib Swap does nothing when its target is gone: no Shapeshifter is created.
#[test]
fn crib_swap_does_nothing_against_an_illegal_target() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_card},
        inspect::card_of,
        play::{cast_card, resolve_everything, spend_colorless},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Crib Swap", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    let spell = force_new_card_in_hand(&mut s, 0, "Crib Swap");
    s.set_player_mana_pool(0, "WWW");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(giant)));
    spend_colorless(&mut s);
    move_card(&mut s, giant_card, ZoneType::Hand);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(1, "Shapeshifter Token")
        .is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Shapeshifter Token")
        .is_empty());
}

/// Springleaf Drum taps itself and an untapped creature, even a
/// summoning-sick one, for one mana.
#[test]
fn springleaf_drum_taps_a_summoning_sick_creature_for_mana() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup},
        inspect::{card_of, tapped},
        play::{activate, choose, select_card},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_unfunded_setup(&["Springleaf Drum", "Gray Ogre"]);
    let drum = s.force_permanent_on_battlefield(0, "Springleaf Drum");
    clear_summoning_sickness(&mut s, drum);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().mana_floats[0] = managym::state::player::ManaFloats::All;
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    activate(&mut s, drum, 0);
    let ogre_card = card_of(&s, ogre);
    select_card(&mut s, ogre_card);
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose(&mut s, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
    }
    assert!(tapped(&s, ogre));
    assert!(tapped(&s, drum));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

/// Dolmen Gate prevents combat damage dealt to its controller's attacking
/// creatures but not the damage those creatures deal.
#[test]
fn dolmen_gate_protects_attacking_creatures_from_combat_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, zone_of},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    for gate_controller in [0, 1] {
        let mut s = five_color_setup(&["Dolmen Gate", "Gray Ogre"]);
        s.force_permanent_on_battlefield(gate_controller, "Dolmen Gate");
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        let blocker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (attacker_card, blocker_card) = (card_of(&s, attacker), card_of(&s, blocker));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        s.declare_block();
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        s.assert_life(0, 20);
        s.assert_life(1, 20);
        assert_eq!(zone_of(&s, blocker_card), Some(ZoneType::Graveyard));
        let expected = if gate_controller == 0 {
            ZoneType::Battlefield
        } else {
            ZoneType::Graveyard
        };
        assert_eq!(zone_of(&s, attacker_card), Some(expected));
    }
}

/// Heat Shimmer's token copy has haste and is exiled at the beginning of the
/// next end step.
#[test]
fn heat_shimmer_copy_has_haste_and_is_exiled_at_end_step() {
    use crate::support::{
        game::five_color_setup,
        inspect::keywords,
        play::{cast, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };

    let mut s = five_color_setup(&["Heat Shimmer", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Heat Shimmer");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    let copies = s.battlefield_permanents_named(0, "Gray Ogre");
    assert_eq!(copies.len(), 1);
    assert!(keywords(&s, copies[0]).has(Keyword::Haste));
    s.advance_to_step(StepKind::End);
    s.advance_to_step(StepKind::Cleanup);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
}

/// Thousand-Year Elixir lets summoning-sick creatures use `{T}` abilities and
/// untaps target creatures.
#[test]
fn thousand_year_elixir_lets_summoning_sick_creatures_tap_for_abilities() {
    use crate::support::{
        game::five_color_setup,
        inspect::{can_activate, tapped},
    };

    let mut with = five_color_setup(&["Thousand-Year Elixir", "Krenko, Mob Boss"]);
    with.force_permanent_on_battlefield(0, "Thousand-Year Elixir");
    let elves = with.force_permanent_on_battlefield(0, "Krenko, Mob Boss");
    with.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_activate(&with, elves));
    assert!(!tapped(&with, elves));

    let mut without = five_color_setup(&["Krenko, Mob Boss"]);
    let elves = without.force_permanent_on_battlefield(0, "Krenko, Mob Boss");
    without.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&without, elves));
}

/// Ruling 2007-10-01: Thousand-Year Elixir grants no haste, so a
/// summoning-sick creature still cannot attack, and its own `{1}, {T}` untaps
/// a target creature.
#[test]
fn thousand_year_elixir_grants_no_haste_and_untaps_a_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{keywords, tapped},
        play::{activate, settle},
    };
    use managym::{
        agent::action::Action,
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target},
    };
    let mut s = five_color_setup(&["Thousand-Year Elixir", "Gray Ogre"]);
    let elixir = s.force_permanent_on_battlefield(0, "Thousand-Year Elixir");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!keywords(&s, ogre).has(Keyword::Haste));

    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    s.set_player_mana_pool(0, "1");
    activate(&mut s, elixir, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert!(!tapped(&s, ogre), "the Elixir untapped the Ogre");
    assert!(tapped(&s, elixir), "the Elixir's cost tapped it");

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    assert!(
        !s.action_space().actions.iter().any(|action| matches!(
            action,
            Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == ogre
        )),
        "a summoning-sick creature cannot attack"
    );
}

/// Move Champion creature `name` onto the battlefield and stop at its
/// "exile another" choice (CR 702.72a).
fn enter_champion(s: &mut crate::support::game::Scenario, name: &str) {
    use crate::support::{game::move_card, inspect::library_card, play::pass_until};
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;
    let id = library_card(s, 0, name);
    move_card(s, id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(s, ActionSpaceKind::LookAndSelect);
}

/// CR 702.72a, 702.72c: championing a Faerie links it, then triggers
/// Mistbind Clique to tap the target player's lands; leaving returns it.
#[test]
fn mistbind_clique_champions_a_faerie_and_taps_lands() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{choose, settle},
    };
    use managym::{agent::action::Action, state::game_object::Target};
    let mut s = five_color_setup(&["Mistbind Clique", "Faerie Macabre", "Forest"]);
    let sprite = s.force_permanent_on_battlefield(0, "Faerie Macabre");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    enter_champion(&mut s, "Mistbind Clique");
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    for _ in 0..4 {
        if s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))) {
            break;
        }
        s.pass_priority();
    }
    settle(&mut s);
    assert!(s.game().state.permanents[sprite].is_none(), "Faerie exiled");
    assert!(tapped(&s, land));
    assert_eq!(
        s.battlefield_permanents_named(0, "Mistbind Clique").len(),
        1
    );
}

/// CR 702.72a: declining the exile sacrifices the Champion creature without
/// triggering its tap ability.
#[test]
fn mistbind_clique_without_a_faerie_is_sacrificed() {
    use crate::support::{game::five_color_setup, inspect::tapped, play::enter_and_settle};
    let mut s = five_color_setup(&["Mistbind Clique", "Forest"]);
    let land = s.force_permanent_on_battlefield(1, "Forest");
    enter_and_settle(&mut s, "Mistbind Clique");
    assert!(s
        .battlefield_permanents_named(0, "Mistbind Clique")
        .is_empty());
    assert!(!tapped(&s, land));
}

/// CR 702.72a, 607.2a: when the Champion creature leaves, the exiled card
/// returns under its owner's control; Bitterblossom is a legal Faerie to
/// champion though it is not a creature.
#[test]
fn mistbind_clique_leaving_returns_the_championed_permanent() {
    use crate::support::{
        game::five_color_setup,
        play::{choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Mistbind Clique", "Bitterblossom"]);
    s.force_permanent_on_battlefield(0, "Bitterblossom");
    enter_champion(&mut s, "Mistbind Clique");
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    for _ in 0..4 {
        if s.choose_target(Target::Player(PlayerId(1))) {
            break;
        }
        s.pass_priority();
    }
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Bitterblossom")
        .is_empty());
    let clique = s.battlefield_permanents_named(0, "Mistbind Clique")[0];
    let object = s.game().permanent_object(clique).unwrap();
    crate::support::play::move_and_settle(&mut s, object, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(0, "Bitterblossom").len(), 1);
}

/// CR 702.72a: Wanderwine Prophets champions a Merfolk, and its combat-damage
/// trigger may sacrifice a Merfolk for an extra turn.
#[test]
fn wanderwine_prophets_sacrifices_a_merfolk_for_an_extra_turn() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, choose, pass_until, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Wanderwine Prophets", "Tatyova, Benthic Druid"]);
    let merfolk = s.force_permanent_on_battlefield(0, "Tatyova, Benthic Druid");
    enter_champion(&mut s, "Wanderwine Prophets");
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[merfolk].is_none());
    let prophets = s.battlefield_permanents_named(0, "Wanderwine Prophets")[0];
    let other = s.force_permanent_on_battlefield(0, "Tatyova, Benthic Druid");
    clear_summoning_sickness(&mut s, prophets);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, prophets);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let fodder = s.game().permanent_object(other).unwrap();
    crate::support::play::select_card(&mut s, fodder);
    settle(&mut s);
    assert!(s.game().state.permanents[other].is_none());
    assert!(s.game().state.permanents[prophets].is_some());
    let turn = s.game().state.turn.turn_number;
    s.advance_until(
        |s| {
            s.game().state.turn.turn_number > turn
                && s.current_step() == managym::flow::turn::StepKind::Main
        },
        "no next turn".into(),
    );
    assert_eq!(s.active_player(), 0, "the extra turn is the controller's");
}

/// CR 113.6, 702.72a: if Mistbind Clique leaves before its champion ability
/// resolves, a Faerie it still exiles is not championed with it, so no lands
/// are tapped, and the exiled card stays exiled.
#[test]
fn mistbind_clique_gone_before_champion_resolves_taps_nothing() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{library_card, tapped},
        play::{choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    let mut s = five_color_setup(&["Mistbind Clique", "Faerie Macabre", "Forest"]);
    let faerie = s.force_permanent_on_battlefield(0, "Faerie Macabre");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    let clique = library_card(&s, 0, "Mistbind Clique");
    let clique = move_card(&mut s, clique, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    move_card(&mut s, clique, ZoneType::Graveyard);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[faerie].is_none());
    assert!(!tapped(&s, land));
}

/// Wanderwine Prophets attacks with a second Merfolk on board and stops at
/// the optional sacrifice choice.
fn wanderwine_at_sacrifice_choice() -> (
    crate::support::game::Scenario,
    managym::state::game_object::PermanentId,
    managym::state::game_object::PermanentId,
) {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, pass_until, select_card, settle},
    };
    use managym::agent::action::ActionSpaceKind;
    let mut s = five_color_setup(&["Wanderwine Prophets", "Mindspring Merfolk"]);
    let championed = s.force_permanent_on_battlefield(0, "Mindspring Merfolk");
    let other = s.force_permanent_on_battlefield(0, "Mindspring Merfolk");
    let exiled = s.game().permanent_object(championed).unwrap();
    enter_champion(&mut s, "Wanderwine Prophets");
    select_card(&mut s, exiled);
    settle(&mut s);
    assert!(s.game().state.permanents[championed].is_none());
    assert!(s.game().state.permanents[other].is_some());
    let prophets = s.battlefield_permanents_named(0, "Wanderwine Prophets")[0];
    clear_summoning_sickness(&mut s, prophets);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, prophets);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    (s, prophets, other)
}

fn next_turn_owner(s: &mut crate::support::game::Scenario) -> usize {
    let turn = s.game().state.turn.turn_number;
    s.advance_until(
        |s| {
            s.game().state.turn.turn_number > turn
                && s.current_step() == managym::flow::turn::StepKind::Main
        },
        "no next turn".into(),
    );
    s.active_player()
}

/// "You may sacrifice a Merfolk": declining sacrifices nothing and takes no
/// extra turn.
#[test]
fn wanderwine_prophets_declining_the_sacrifice_takes_no_extra_turn() {
    use crate::support::play::{choose, settle};
    use managym::agent::action::Action;
    let (mut s, prophets, other) = wanderwine_at_sacrifice_choice();
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s.game().state.permanents[other].is_some());
    assert!(s.game().state.permanents[prophets].is_some());
    assert_eq!(next_turn_owner(&mut s), 1);
}

/// Wanderwine Prophets is itself a Merfolk, so it may sacrifice itself; the
/// championed Merfolk then returns and the extra turn is taken.
#[test]
fn wanderwine_prophets_may_sacrifice_itself_returning_the_championed_merfolk() {
    use crate::support::play::{select_card, settle};
    let (mut s, prophets, _other) = wanderwine_at_sacrifice_choice();
    let object = s.game().permanent_object(prophets).unwrap();
    select_card(&mut s, object);
    settle(&mut s);
    assert!(s.game().state.permanents[prophets].is_none());
    assert_eq!(
        s.battlefield_permanents_named(0, "Mindspring Merfolk")
            .len(),
        2,
        "the championed Merfolk returned beside the other"
    );
    assert_eq!(next_turn_owner(&mut s), 0);
}

/// CR 702.72a, 111.7: a Faerie token may be championed; it ceases to exist in
/// exile, so nothing returns when Mistbind Clique leaves.
#[test]
fn mistbind_clique_championing_a_token_returns_nothing() {
    use crate::support::{
        game::five_color_setup,
        play::{move_and_settle, resolve_top, select_card, settle},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Mistbind Clique", "Bitterblossom"]);
    s.force_permanent_on_battlefield(0, "Bitterblossom");
    s.advance_to_active_step(0, StepKind::Upkeep);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Faerie Rogue Token")
            .len(),
        1
    );
    enter_champion(&mut s, "Mistbind Clique");
    let before = s.battlefield_permanents_named(0, "Faerie Rogue Token");
    assert_eq!(before.len(), 1);
    let token = s.game().permanent_object(before[0]).unwrap();
    select_card(&mut s, token);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Faerie Rogue Token")
        .is_empty());
    let clique = s.battlefield_permanents_named(0, "Mistbind Clique")[0];
    let object = s.game().permanent_object(clique).unwrap();
    move_and_settle(&mut s, object, ZoneType::Graveyard);
    assert!(s
        .battlefield_permanents_named(0, "Faerie Rogue Token")
        .is_empty());
}

/// CR 702.72a: a stolen Faerie championed by Mistbind Clique returns to its owner's battlefield.
#[test]
fn mistbind_clique_returns_a_stolen_faerie_to_its_owner() {
    use crate::support::{
        game::five_color_setup,
        play::{move_and_settle, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Mistbind Clique", "Bitterblossom", "Unsummon"]);
    let steal = crate::support::game::force_new_card_in_hand(&mut s, 0, "Unsummon");
    let blossom = s.force_permanent_on_battlefield(1, "Bitterblossom");
    {
        use crate::support::play::{cast_card, resolve_everything};
        use managym::state::{
            ability::{Actor, Effect, ObjectClause, ObjectSelector, PlayerSelector, Whose},
            effect::EffectDuration,
            predicate::CardPredicate,
            zone::ZoneSet,
        };
        s.game_mut().state[steal].spell_effects = vec![Effect::GainControl {
            player: PlayerSelector::You,
            what: ObjectSelector::each(ObjectClause {
                whose: Whose::controlled_by(Actor::Opponent),
                ..ObjectClause::new(
                    ZoneSet::of(&[ZoneType::Battlefield]),
                    CardPredicate::default(),
                )
            }),
            duration: EffectDuration::EndOfTurn,
        }]
        .into();
        s.set_player_mana_pool(0, "U");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, steal);
        resolve_everything(&mut s);
    }
    enter_champion(&mut s, "Mistbind Clique");
    let object = s.game().permanent_object(blossom).unwrap();
    select_card(&mut s, object);
    settle(&mut s);
    let clique = s.battlefield_permanents_named(0, "Mistbind Clique")[0];
    let clique_object = s.game().permanent_object(clique).unwrap();
    move_and_settle(&mut s, clique_object, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(1, "Bitterblossom").len(), 1);
    assert!(s
        .battlefield_permanents_named(0, "Bitterblossom")
        .is_empty());
}

/// CR 702.72a: declining the exile with an eligible Faerie on the battlefield
/// still sacrifices Mistbind Clique, taps no lands and leaves the Faerie.
#[test]
fn mistbind_clique_declined_with_a_faerie_available_is_sacrificed() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{choose, settle},
    };
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Mistbind Clique", "Faerie Macabre", "Forest"]);
    let sprite = s.force_permanent_on_battlefield(0, "Faerie Macabre");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    enter_champion(&mut s, "Mistbind Clique");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Mistbind Clique")
        .is_empty());
    assert!(s.game().state.permanents[sprite].is_some());
    assert!(!tapped(&s, land));
}

/// The pending champion ability exiles the Faerie. While Mistbind Clique has
/// lost its abilities, neither its tap trigger nor its return trigger fires.
#[test]
fn mistbind_clique_losing_abilities_during_its_champion_trigger_returns_nothing() {
    use crate::support::{
        game::{five_color_setup, until_end_of_turn},
        inspect::tapped,
        play::{choose, move_and_settle, settle},
    };
    use managym::{
        agent::action::Action,
        state::{effect::Modification, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Mistbind Clique", "Bitterblossom", "Forest"]);
    s.force_permanent_on_battlefield(0, "Bitterblossom");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    enter_champion(&mut s, "Mistbind Clique");
    let clique = s.battlefield_permanents_named(0, "Mistbind Clique")[0];
    until_end_of_turn(&mut s, clique, Modification::LoseAllAbilities);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(!tapped(&s, land));
    let object = s.game().permanent_object(clique).unwrap();
    move_and_settle(&mut s, object, ZoneType::Graveyard);
    assert!(s
        .battlefield_permanents_named(0, "Bitterblossom")
        .is_empty());
}

#[test]
fn cryptic_command_taps_opposing_creatures_and_draws_without_targets() {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{cast, choose_mode, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Cryptic Command", "Badgermole Cub"]);
    let bear = s.force_permanent_on_battlefield(1, "Badgermole Cub");
    cast(&mut s, "Cryptic Command");
    choose_mode(&mut s, 2);
    choose_mode(&mut s, 3);
    settle(&mut s);
    assert!(tapped(&s, bear), "opposing creature is tapped");
    s.assert_zone_size(0, ZoneType::Hand, 1);
}

/// Ruling 2017-11-17: both modes are chosen as Cryptic Command is cast, and
/// the chosen modes decide which targets it needs (bounce asks for one,
/// tap-and-draw asks for none).
#[test]
fn cryptic_command_chooses_both_modes_on_cast_and_targets_follow_the_modes() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Cryptic Command", "Badgermole Cub"]);
    let bear = s.force_permanent_on_battlefield(1, "Badgermole Cub");
    cast(&mut s, "Cryptic Command");
    choose_mode(&mut s, 1);
    choose_mode(&mut s, 3);
    assert_eq!(
        s.action_space().kind,
        ActionSpaceKind::ChooseTarget,
        "the bounce mode needs a target as the spell is cast"
    );
    assert!(s.choose_target(Target::Permanent(bear)));
    settle(&mut s);
    s.assert_zone_size(1, ZoneType::Hand, 1);
    s.assert_zone_size(0, ZoneType::Hand, 1);
}

#[test]
fn ponder_orders_before_optional_shuffle_and_draw() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::hand,
        play::{cast, choose_mode, resolve_top, settle},
    };
    let mut s = five_color_setup(&["Ponder"]);
    let [first, second, third] = pin_top(&mut s, &["Island", "Swamp", "Forest"])
        .try_into()
        .unwrap();
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Ponder");
    resolve_top(&mut s);
    let order = [second, third, first]
        .map(|object| managym::experience::ObjectRenderId {
            entity: s.game().state[object].id.0,
            incarnation: object.generation(),
        })
        .to_vec();
    s.game_mut()
        .submit(
            None,
            &managym::flow::decision_group::DecisionChoice::OrderLibrary { order },
        )
        .unwrap();
    let mut shuffled = s.clone();
    choose_mode(&mut s, 1);
    assert_eq!(hand(&s, 0).len(), 1);
    assert_eq!(s.game().state[hand(&s, 0)[0]].name, "Swamp");
    assert_eq!(
        s.game().state[crate::support::inspect::library(&s, 0)
            .last()
            .copied()
            .unwrap()]
        .name,
        "Forest"
    );
    choose_mode(&mut shuffled, 0);
    settle(&mut shuffled);
    assert_eq!(hand(&shuffled, 0).len(), 1);
    assert!(shuffled.game().state.players[0].known_library.is_empty());
}

#[test]
fn ponder_looks_at_one_card_in_a_short_library_before_offering_shuffle() {
    use crate::support::{
        game::{five_color_setup, shorten_library},
        inspect::library,
        play::{cast_card, resolve_top, settle},
    };
    let mut s = five_color_setup(&["Ponder"]);
    s.force_card_in_hand(0, "Ponder");
    shorten_library(&mut s, 0, 1);
    let top = library(&s, 0)[0];
    let definition = s.game().state[top].definition_id;
    s.set_player_mana_pool(0, "U");
    let ponder = crate::support::inspect::hand(&s, 0)[0];
    cast_card(&mut s, ponder);
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.players[0].known_library.own.get(&0),
        Some(&definition)
    );
    assert!(s.game().state.players[0].known_library.public.is_empty());
    settle(&mut s);
    assert_eq!(crate::support::inspect::hand(&s, 0).len(), 1);
}

#[test]
fn cryptic_command_draw_depends_on_its_final_counter_target() {
    use crate::support::{
        game::five_color_setup,
        inspect::{top_spell, zone_of},
        play::{cast, choose_mode, resolve_top, settle, spend_colorless, target_opponent},
    };
    use managym::state::zone::ZoneType;

    for redirect in [false, true] {
        let mut s = five_color_setup(&[
            "Lightning Bolt",
            "Shock",
            "Cryptic Command",
            "Reprieve",
            "Redirect",
        ]);
        s.set_player_mana_pool(0, "5UUUUUWRR");
        cast(&mut s, "Lightning Bolt");
        target_opponent(&mut s);
        let bolt = top_spell(&s).object;
        if redirect {
            cast(&mut s, "Shock");
            target_opponent(&mut s);
        }
        let second = top_spell(&s).object;
        cast(&mut s, "Cryptic Command");
        choose_mode(&mut s, 0);
        choose_mode(&mut s, 3);
        assert!(s.choose_target(Target::StackSpell(bolt)));
        spend_colorless(&mut s);
        let command = top_spell(&s).object;
        if redirect {
            cast(&mut s, "Redirect");
            assert!(s.choose_target(Target::StackSpell(command)));
            resolve_top(&mut s);
            assert!(s.choose_target(Target::StackSpell(second)));
            settle(&mut s);
            s.assert_life(1, 17);
            s.assert_zone_size(0, ZoneType::Hand, 1);
        } else {
            cast(&mut s, "Reprieve");
            assert!(s.choose_target(Target::StackSpell(bolt)));
            spend_colorless(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
            s.assert_life(1, 20);
            s.assert_zone_size(0, ZoneType::Hand, 2);
        }
        assert_eq!(zone_of(&s, command), Some(ZoneType::Graveyard));
    }
}

/// X is read at resolution of the enters trigger: with Sprite itself the
/// only Faerie, a mana value 1 spell is countered.
#[test]
fn spellstutter_sprite_counts_itself_and_counters_a_cheap_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Spellstutter Sprite", "Lightning Bolt"]);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
    pay_rest(&mut s);
    let sprite = force_new_card_in_hand(&mut s, 0, "Spellstutter Sprite");
    cast_card(&mut s, sprite);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert_eq!(
        s.action_space().actions.len(),
        1,
        "only the cheap spell is a legal target"
    );
    s.step_action(0);
    resolve_everything(&mut s);
    s.assert_life(1, 20);
}

/// X is read when the trigger is put on the stack (to choose a target) and
/// again on resolution (2007-10-01 ruling): with two Faeries a mana value 2
/// spell is targetable, but if the other Faerie leaves in response, X is 1,
/// the target is illegal, and the spell resolves uncountered.
#[test]
fn spellstutter_sprite_rechecks_its_target_when_a_faerie_leaves_in_response() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::permanent_of,
        play::{cast_card, pay_rest, resolve_everything},
    };
    let mut s = five_color_setup(&["Spellstutter Sprite", "Runeclaw Bear"]);
    let other = s.force_permanent_on_battlefield(0, "Spellstutter Sprite");
    let other_card = card_of(&s, other);
    let bear = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
    cast_card(&mut s, bear);
    pay_rest(&mut s);
    let sprite = force_new_card_in_hand(&mut s, 0, "Spellstutter Sprite");
    cast_card(&mut s, sprite);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert_eq!(
        s.action_space().actions.len(),
        1,
        "with two Faeries the mana value 2 spell is a legal target"
    );
    s.step_action(0);
    move_card(&mut s, other_card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert!(
        permanent_of(&s, bear).is_some(),
        "X dropped to 1 on resolution, so the Bear was not countered"
    );
}

/// Changelings are Faeries (CR 702.73a), so Unsettled Mariner raises X.
#[test]
fn spellstutter_sprite_counts_a_changeling_as_a_faerie() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest},
    };
    let mut s = five_color_setup(&["Spellstutter Sprite", "Unsettled Mariner", "Runeclaw Bear"]);
    s.force_permanent_on_battlefield(0, "Unsettled Mariner");
    let bear = force_new_card_in_hand(&mut s, 0, "Runeclaw Bear");
    cast_card(&mut s, bear);
    pay_rest(&mut s);
    let sprite = force_new_card_in_hand(&mut s, 0, "Spellstutter Sprite");
    cast_card(&mut s, sprite);
    pay_rest(&mut s);
    crate::support::play::pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::ChooseTarget,
    );
    assert_eq!(s.action_space().actions.len(), 1);
}

/// With only Sprite as a Faerie, a mana value 3 spell is not a legal target.
#[test]
fn spellstutter_sprite_cannot_target_a_larger_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, resolve_everything},
    };
    let mut s = five_color_setup(&["Spellstutter Sprite", "Gray Ogre"]);
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    let sprite = force_new_card_in_hand(&mut s, 0, "Spellstutter Sprite");
    cast_card(&mut s, sprite);
    pay_rest(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(
        s.battlefield_permanents_named(0, "Spellstutter Sprite")
            .len(),
        1
    );
}

/// Thoughtseize takes a chosen nonland card and costs 2 life (CR 701.9a),
/// including when there is nothing in the revealed hand to take.
#[test]
fn thoughtseize_takes_a_nonland_card_and_loses_two_life_regardless() {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand},
        inspect::{offered_cards, zone_of},
        play::{cast, pass_until, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&["Thoughtseize", "Gray Ogre"]);
    clear_hand(&mut s, 1);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let forest = force_new_card_in_hand(&mut s, 1, "Forest");
    cast(&mut s, "Thoughtseize");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(offered_cards(&s), vec![ogre]);
    select_card(&mut s, ogre);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Hand));
    s.assert_life(0, 18);

    let mut s = five_color_setup(&["Thoughtseize"]);
    clear_hand(&mut s, 1);
    force_new_card_in_hand(&mut s, 1, "Forest");
    cast(&mut s, "Thoughtseize");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(0, 18);
}

mod tarfire {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, resolve_top},
    };
    use managym::state::game_object::{PlayerId, Target};

    /// Tarfire is a Kindred Goblin instant dealing 2 damage (CR 308).
    #[test]
    fn deals_two_damage_to_any_target() {
        let mut s = five_color_setup(&["Tarfire"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Tarfire");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        s.assert_life(1, 18);
    }
}

use crate::support::{
    game::{five_color_unfunded_setup, move_card, pin_top, shorten_library},
    inspect::{library, library_card, now, offered_cards, permanent_of, tapped},
    play::{activate, command, pass_until, resolve_top, select_card},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::game_object::{ObjectId, PermanentId},
};

fn hide_with_shelldock(s: &mut Scenario, isle: ObjectId, card: ObjectId) -> PermanentId {
    let entered = move_card(s, isle, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(s, ActionSpaceKind::LookAndSelect);
    select_card(s, card);
    settle(s);
    let land = permanent_of(s, entered).unwrap();
    assert!(tapped(s, land));
    assert_eq!(zone_of(s, now(s, card)), Some(ZoneType::Exile));
    land
}

fn activate_shelldock(s: &mut Scenario, isle: PermanentId) {
    s.game_mut().state.permanents[isle].as_mut().unwrap().tapped = false;
    s.set_player_mana_pool(0, "U");
    activate(s, isle, 0);
    resolve_top(s);
}

/// Ruling 2007-10-01. Either library enables the free land play at twenty cards.
#[test]
fn shelldock_isle_is_enabled_by_either_library_at_twenty_cards() {
    for player in [0, 1] {
        let mut s = five_color_setup(&["Shelldock Isle", "Forest", "Gray Ogre", "Elixir"]);
        let forest = pin_top(&mut s, &["Forest", "Gray Ogre", "Elixir", "Gray Ogre"])[0];
        let entered = library_card(&s, 0, "Shelldock Isle");
        let isle = hide_with_shelldock(&mut s, entered, forest);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(library(&s, 1 - player).len() > 20);
        shorten_library(&mut s, player, 21);
        activate_shelldock(&mut s, isle);
        let exiled = now(&s, forest);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);

        shorten_library(&mut s, player, 20);
        activate_shelldock(&mut s, isle);
        command(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == exiled),
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, forest)), Some(ZoneType::Battlefield));
    }
}

/// Hideaway 4 reminder text: look at the top four, exile one face down, put the
/// rest on the bottom of the library. The opponent never sees the exiled card.
#[test]
fn shelldock_isle_hideaway_exiles_one_face_down_and_bottoms_the_other_three() {
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    let mut s = five_color_setup(&["Shelldock Isle", "Forest", "Gray Ogre", "Elixir"]);
    let top = pin_top(&mut s, &["Forest", "Gray Ogre", "Elixir", "Gray Ogre"]);
    let entered = library_card(&s, 0, "Shelldock Isle");
    hide_with_shelldock(&mut s, entered, top[0]);
    let cards = library(&s, 0);
    let bottom = &cards[..3];
    for other in &top[1..] {
        assert!(
            bottom.contains(&now(&s, *other)),
            "unchosen card goes to the library bottom"
        );
    }
    let id = s.game().state[now(&s, top[0])].id.0 as i32;
    let shown = |viewer: usize| {
        let view = Observation::for_player(s.game(), PlayerId(viewer));
        view.agent_cards
            .iter()
            .chain(&view.opponent_cards)
            .find(|card| card.id == id)
            .map(|card| card.face_down)
    };
    assert_ne!(shown(1), Some(false), "opponent never sees the hidden card");
}

/// The hidden card is played without paying its mana cost, so a spell is cast
/// for free (CR 118.9): only the activation's {U} leaves the pool.
#[test]
fn shelldock_isle_casts_a_hidden_creature_for_free() {
    let mut s =
        five_color_unfunded_setup(&["Shelldock Isle", "Forest", "Gray Ogre", "Elixir", "Island"]);
    let top = pin_top(&mut s, &["Gray Ogre", "Forest", "Elixir", "Island"]);
    let entered = library_card(&s, 0, "Shelldock Isle");
    let isle = hide_with_shelldock(&mut s, entered, top[0]);
    s.advance_to_active_step(0, StepKind::Main);
    shorten_library(&mut s, 0, 20);
    activate_shelldock(&mut s, isle);
    let exiled = now(&s, top[0]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, exiled);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

/// A flickered Shelldock Isle is a new object: it hides a new card, and the
/// card the old object exiled can no longer be played with it.
#[test]
fn shelldock_isle_flickered_hides_a_new_card_and_forgets_the_old_one() {
    let mut s =
        five_color_unfunded_setup(&["Shelldock Isle", "Forest", "Gray Ogre", "Elixir", "Island"]);
    let first = pin_top(&mut s, &["Forest", "Gray Ogre", "Elixir", "Island"]);
    let entered = library_card(&s, 0, "Shelldock Isle");
    hide_with_shelldock(&mut s, entered, first[0]);
    move_card(&mut s, entered, ZoneType::Exile);
    let second = pin_top(&mut s, &["Gray Ogre", "Elixir", "Island", "Gray Ogre"]);
    let isle = hide_with_shelldock(&mut s, entered, second[0]);
    assert_eq!(zone_of(&s, now(&s, first[0])), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::Main);
    shorten_library(&mut s, 0, 20);
    activate_shelldock(&mut s, isle);
    assert_eq!(offered_cards(&s), [now(&s, second[0])]);
}

/// Hideaway with fewer than four cards looks at what is there: two cards hide
/// one and bottom the other; an empty library hides nothing and asks nothing.
#[test]
fn shelldock_isle_hideaway_with_a_library_under_four_cards() {
    for kept in [2usize, 0] {
        let mut s = five_color_unfunded_setup(&["Shelldock Isle", "Forest", "Gray Ogre", "Elixir"]);
        let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
        let entered = library_card(&s, 0, "Shelldock Isle");
        for card in library(&s, 0) {
            if card != entered && !top[..kept].contains(&card) {
                move_card(&mut s, card, ZoneType::Graveyard);
            }
        }
        move_card(&mut s, entered, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(library(&s, 0).len(), kept);
        if kept == 0 {
            settle(&mut s);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            continue;
        }
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, top[0])), Some(ZoneType::Exile));
        assert_eq!(library(&s, 0), [now(&s, top[1])], "{kept} cards seen");
    }
}

mod pestermite {
    use crate::support::{
        game::five_color_setup,
        inspect::tapped,
        play::{choose_mode, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PermanentId, Target},
    };

    /// Enters Pestermite aimed at a Forest and answers its modal with `mode`.
    fn pestermite_at(s: &mut crate::support::game::Scenario, forest: PermanentId, mode: usize) {
        crate::support::game::enter_battlefield(s, "Pestermite");
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(forest)));
        pass_until(s, ActionSpaceKind::Modal);
        choose_mode(s, mode);
        settle(s);
    }

    /// The enter trigger may tap, untap, or do nothing to the target permanent.
    #[test]
    fn taps_untaps_or_declines() {
        let mut s = five_color_setup(&["Pestermite", "Pestermite", "Pestermite", "Forest"]);
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        pestermite_at(&mut s, forest, 2);
        assert!(!tapped(&s, forest), "decline leaves it untapped");
        pestermite_at(&mut s, forest, 0);
        assert!(tapped(&s, forest), "tap");
        pestermite_at(&mut s, forest, 2);
        assert!(tapped(&s, forest), "decline leaves it tapped");
        pestermite_at(&mut s, forest, 1);
        assert!(!tapped(&s, forest), "untap");
    }
}

#[test]
fn garruk_wildspeaker_loyalty_abilities() {
    use crate::support::{
        game::{clear_summoning_sickness, enter_battlefield, five_color_setup, set_counters},
        inspect::keywords,
        play::{activate, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, permanent::CounterKind, target::Target},
    };

    let mut s = five_color_setup(&["Garruk Wildspeaker", "Gray Ogre", "Forest"]);
    let garruk = enter_battlefield(&mut s, "Garruk Wildspeaker");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let f1 = s.force_permanent_on_battlefield(0, "Forest");
    let f2 = s.force_permanent_on_battlefield(0, "Forest");
    for f in [f1, f2] {
        s.game_mut().state.permanents[f].as_mut().unwrap().tapped = true;
    }

    // +1: untap two target lands.
    activate(&mut s, garruk, 0);
    assert!(s.choose_target(Target::Permanent(f1)));
    assert!(s.choose_target(Target::Permanent(f2)));
    settle(&mut s);
    assert!(!crate::support::inspect::tapped(&s, f1) && !crate::support::inspect::tapped(&s, f2));

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    // -1: 3/3 Beast.
    activate(&mut s, garruk, 1);
    settle(&mut s);
    let beasts = s.battlefield_permanents_named(0, "Beast Token");
    assert_eq!(beasts.len(), 1);
    assert_eq!(s.game().characteristics(beasts[0]).pt(), (3, 3));

    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    // -4: creatures you control get +3/+3 and trample until end of turn.
    set_counters(&mut s, garruk, CounterKind::Loyalty, 4);
    activate(&mut s, garruk, 2);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
    assert_eq!(s.game().characteristics(beasts[0]).pt(), (6, 6));
    assert!(keywords(&s, ogre).has(Keyword::Trample));
}

#[test]
fn garruk_wildspeaker_untaps_any_two_lands_and_pumps_only_current_creatures() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup, set_counters},
        play::{activate, settle},
    };
    use managym::state::{permanent::CounterKind, target::Target};

    let mut s = five_color_setup(&["Garruk Wildspeaker", "Gray Ogre", "Forest"]);
    let garruk = enter_battlefield(&mut s, "Garruk Wildspeaker");
    let f1 = s.force_permanent_on_battlefield(0, "Forest");
    let f2 = s.force_permanent_on_battlefield(0, "Forest");
    // Untapped lands are legal targets for the first ability.
    activate(&mut s, garruk, 0);
    assert!(s.choose_target(Target::Permanent(f1)));
    assert!(s.choose_target(Target::Permanent(f2)));
    settle(&mut s);

    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    set_counters(&mut s, garruk, CounterKind::Loyalty, 4);
    activate(&mut s, garruk, 2);
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
    // A creature that arrives after resolution is not affected.
    let late = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert_eq!(s.game().characteristics(late).pt(), (2, 2));
}
