#[test]
fn elvish_spirit_guide_pays_for_giant_growth_without_lands() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::zone_of,
        play::{cast_card, choose, settle},
    };
    use managym::{
        agent::action::Action,
        state::{game_object::Target, player::ManaPayment, zone::ZoneType},
    };

    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s =
            five_color_unfunded_setup(&["Elvish Spirit Guide", "Giant Growth", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = mode;
        s.game_mut().skip_trivial = false;
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let guide = move_to_hand(&mut s, "Elvish Spirit Guide");
        let growth = move_to_hand(&mut s, "Giant Growth");
        cast_card(&mut s, growth);
        assert!(s.choose_target(Target::Permanent(ogre)));
        if mode == ManaPayment::Manual {
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == guide),
            );
        }
        assert_eq!(zone_of(&s, guide), Some(ZoneType::Exile));
        assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
    }
}

#[test]
fn elvish_spirit_guide_cannot_exile_itself_to_pay_for_its_own_cast() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        play::castable_with_pool,
    };
    use managym::state::player::ManaPayment;

    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s = five_color_unfunded_setup(&["Elvish Spirit Guide"]);
        s.game_mut().mana_payment[0] = mode;
        let guide = move_to_hand(&mut s, "Elvish Spirit Guide");
        assert!(!castable_with_pool(&mut s, guide, "2"));
        assert!(castable_with_pool(&mut s, guide, "2G"));
    }
}

#[test]
fn cr_713_8c_false_demise_returns_both_meld_cards_under_its_control() {
    use crate::support::{
        cards::meld_chittering_host,
        game::five_color_setup,
        inspect::{permanent, permanent_of, zone_of},
        play::{cast, settle, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };

    let mut s = five_color_setup(&[
        "Graf Rats",
        "Midnight Scavengers",
        "False Demise",
        "Day of Judgment",
    ]);
    let (host, cards) = meld_chittering_host(&mut s, 1);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "4UWW");
    let demise = cast(&mut s, "False Demise");
    assert!(s.choose_target(Target::Permanent(host)));
    spend_colorless(&mut s);
    settle(&mut s);
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, demise), Some(ZoneType::Graveyard));
    assert!(s
        .battlefield_permanents_named(1, "Chittering Host")
        .is_empty());
    for card in cards {
        assert_eq!(
            permanent(&s, permanent_of(&s, card).unwrap()).controller,
            PlayerId(0)
        );
    }
}

#[test]
fn force_of_will_pays_life_and_exiles_a_blue_card_instead_of_mana() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::inspect::{now, offer_labels, zone_of};
    use crate::support::play::{cast_card, choose, select_card, settle};
    use managym::agent::action::Action;
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Force of Will", "Counterspell", "Opt", "Gray Ogre"]);
    clear_hand(&mut s, 0);
    let victim = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "RRR");
    cast_card(&mut s, victim);
    let force = move_to_hand(&mut s, "Force of Will");
    let spare = move_to_hand(&mut s, "Opt");
    let blue = move_to_hand(&mut s, "Counterspell");
    cast_card(&mut s, force);
    if offer_labels(&s)
        .iter()
        .any(|label| label.starts_with("Pay 1 life and exile"))
    {
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    }
    let spell = now(&s, victim);
    assert!(s.choose_target(Target::StackSpell(spell)));
    select_card(&mut s, blue);
    use managym::state::payment::{How, PaymentReceipt, Toward};
    let mut expected = PaymentReceipt::NONE;
    expected.pay_life(1);
    expected.contribute(now(&s, blue), How::Exiled, Toward::Alternative);
    assert_eq!(crate::support::inspect::top_spell(&s).spent, expected);
    settle(&mut s);
    s.assert_life(0, 19);
    assert_eq!(zone_of(&s, force), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, spare), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, blue), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
}

#[test]
fn force_of_will_cannot_exile_itself_to_pay() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::play::castable;

    let mut s = five_color_unfunded_setup(&["Force of Will", "Gray Ogre"]);
    clear_hand(&mut s, 0);
    let victim = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "RRR");
    crate::support::play::cast_card(&mut s, victim);
    let force = move_to_hand(&mut s, "Force of Will");
    assert!(!castable(&mut s, force));
    move_to_hand(&mut s, "Gray Ogre");
    move_to_hand(&mut s, "Gray Ogre");
    assert!(!castable(&mut s, force));
}

#[test]
fn force_of_will_alternative_cost_takes_taxes_and_keeps_mana_value_five() {
    use crate::support::game::{clear_hand, five_color_unfunded_setup, move_to_hand};
    use crate::support::inspect::{now, stack_spell_card};
    use crate::support::play::{cast_card, castable, choose, spend_colorless};
    use managym::agent::action::Action;
    use managym::state::game_object::Target;

    let mut s = five_color_unfunded_setup(&[
        "Force of Will",
        "Counterspell",
        "Gray Ogre",
        "Thalia, Guardian of Thraben",
    ]);
    clear_hand(&mut s, 0);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let victim = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "RRR");
    cast_card(&mut s, victim);
    let force = move_to_hand(&mut s, "Force of Will");
    move_to_hand(&mut s, "Counterspell");
    assert!(!castable(&mut s, force));
    s.set_player_mana_pool(0, "R");
    assert!(castable(&mut s, force));
    cast_card(&mut s, force);
    if s.action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::PayCost { .. }))
    {
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    }
    let spell = now(&s, victim);
    s.choose_target(Target::StackSpell(spell));
    spend_colorless(&mut s);
    let force = stack_spell_card(&s, "Force of Will");
    assert_eq!(
        s.game().state[force]
            .mana_cost
            .as_ref()
            .unwrap()
            .mana_value_at(0),
        5
    );
}

/// Play Lake of the Dead from hand with the ordinary land action; returns
/// its card.
fn play_lake(s: &mut crate::support::game::Scenario) -> managym::state::game_object::ObjectId {
    use managym::agent::action::Action;
    let lake = crate::support::game::move_to_hand(s, "Lake of the Dead");
    let i = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == lake))
        .expect("land play offered");
    s.step_action(i);
    lake
}

/// CR 614.1a: Lake of the Dead enters only by sacrificing a Swamp; declining,
/// or having no Swamp, puts it into its owner's graveyard (CR 614.6), so it
/// never triggers as an entry.
#[test]
fn lake_of_the_dead_needs_a_sacrificed_swamp_or_goes_to_the_graveyard() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, now, zone_of},
        play::{choose, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let at = |s: &crate::support::game::Scenario, object| zone_of(s, now(s, object));

    // Paying: the Swamp is sacrificed and the Lake enters.
    let mut s = five_color_setup(&["Lake of the Dead", "Swamp"]);
    let swamp = s.force_permanent_on_battlefield(0, "Swamp");
    let swamp_card = card_of(&s, swamp);
    let lake = play_lake(&mut s);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == swamp_card),
    );
    settle(&mut s);
    assert_eq!(at(&s, lake), Some(ZoneType::Battlefield));
    assert_eq!(at(&s, swamp_card), Some(ZoneType::Graveyard));

    // Declining: the Lake goes to the graveyard and the Swamp stays.
    let mut s = five_color_setup(&["Lake of the Dead", "Swamp"]);
    let swamp = s.force_permanent_on_battlefield(0, "Swamp");
    let swamp_card = card_of(&s, swamp);
    let lake = play_lake(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(at(&s, lake), Some(ZoneType::Graveyard));
    assert_eq!(at(&s, swamp_card), Some(ZoneType::Battlefield));

    // No Swamp to sacrifice: straight to the graveyard.
    let mut s = five_color_setup(&["Lake of the Dead"]);
    let lake = play_lake(&mut s);
    settle(&mut s);
    assert_eq!(at(&s, lake), Some(ZoneType::Graveyard));
}

/// CR 605.1a, 118.12: `{T}, Sacrifice a Swamp: Add {B}{B}{B}{B}` is a mana
/// ability whose cost sacrifices the chosen Swamp and adds four black mana.
#[test]
fn lake_of_the_dead_taps_and_sacrifices_a_swamp_for_four_black() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, now, permanent_of, zone_of},
        play::{choose, settle, tap_for_mana},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};

    let mut s = five_color_setup(&["Lake of the Dead", "Swamp", "Phylactery Lich"]);
    let enter_swamp = s.force_permanent_on_battlefield(0, "Swamp");
    let enter_card = card_of(&s, enter_swamp);
    let lake = play_lake(&mut s);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == enter_card),
    );
    settle(&mut s);
    let swamp = s.force_permanent_on_battlefield(0, "Swamp");
    let swamp_card = card_of(&s, swamp);
    s.set_player_mana_pool(0, "");
    let lake_permanent = permanent_of(&s, lake).expect("Lake entered");
    // Cast a {B}{B}{B} spell so the mana ability is offered while paying.
    let lich = crate::support::game::force_new_card_in_hand(&mut s, 0, "Phylactery Lich");
    s.set_player_mana_pool(0, "");
    crate::support::play::cast_card(&mut s, lich);
    tap_for_mana(&mut s, lake_permanent);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == swamp_card),
    );
    settle(&mut s);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    assert_eq!(zone_of(&s, now(&s, swamp_card)), Some(ZoneType::Graveyard));
}

/// Pyrokinesis divides 4 damage among any number of target creatures at cast
/// time and may be cast by exiling a red card from hand.
#[test]
fn pyrokinesis_divides_four_damage_and_exiles_a_red_card_for_free() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::zone_of,
        play::{cast, choose_mode, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Pyrokinesis", "Lightning Bolt", "Gray Ogre"]);
    let first = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let second = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_card_in_hand(0, "Lightning Bolt");
    let bolt = crate::support::inspect::find_owned_card(&s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "");
    cast(&mut s, "Pyrokinesis");
    assert!(s.choose_target(Target::Permanent(first)));
    assert!(s.choose_target(Target::Permanent(second)));
    choose_mode(&mut s, 2);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Exile));
}

/// Cast Pyrokinesis free (exiling Lightning Bolt), assigning `first` of the 4
/// damage to the first Ogre and the rest to the second.
fn pyrokinesis_dividing(
    first: usize,
) -> (
    crate::support::game::Scenario,
    [managym::state::game_object::PermanentId; 2],
) {
    use crate::support::{game::five_color_unfunded_setup, play::cast};
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Pyrokinesis", "Lightning Bolt", "Gray Ogre"]);
    let ogres = [
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    s.force_card_in_hand(0, "Lightning Bolt");
    s.set_player_mana_pool(0, "");
    cast(&mut s, "Pyrokinesis");
    for ogre in ogres {
        assert!(s.choose_target(Target::Permanent(ogre)));
    }
    crate::support::play::choose_mode(&mut s, first);
    (s, ogres)
}

/// CR 601.2d: every target is assigned at least 1 damage, so with two targets
/// the first may take 1 to 3 of the 4.
#[test]
fn pyrokinesis_assigns_at_least_one_damage_to_each_target() {
    use managym::agent::action::ActionSpaceKind;
    let mut s = crate::support::game::five_color_unfunded_setup(&[
        "Pyrokinesis",
        "Lightning Bolt",
        "Gray Ogre",
    ]);
    let ogres = [
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
        s.force_permanent_on_battlefield(1, "Gray Ogre"),
    ];
    s.force_card_in_hand(0, "Lightning Bolt");
    s.set_player_mana_pool(0, "");
    crate::support::play::cast(&mut s, "Pyrokinesis");
    for ogre in ogres {
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    }
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    let modes: Vec<usize> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|a| match a {
            managym::agent::action::Action::ChooseMode { mode, .. } => Some(*mode),
            _ => None,
        })
        .collect();
    assert_eq!(modes, [1, 2, 3]);
}

/// CR 601.2d: the division is fixed at cast. When one target goes illegal the
/// other still takes only its assigned damage; with every target illegal
/// nothing happens.
#[test]
fn pyrokinesis_keeps_its_division_when_a_target_becomes_illegal() {
    use crate::support::{game::move_card, inspect::card_of, play::settle};
    use managym::state::zone::ZoneType;
    let (mut s, ogres) = pyrokinesis_dividing(1);
    let gone = card_of(&s, ogres[1]);
    move_card(&mut s, gone, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);

    let (mut s, ogres) = pyrokinesis_dividing(1);
    for ogre in ogres {
        let card = card_of(&s, ogre);
        move_card(&mut s, card, ZoneType::Graveyard);
    }
    settle(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
}

/// CR 118.9d: the alternative cost leaves additional costs and cost increases
/// in force: Thalia's tax still applies to a free-cast Pyrokinesis.
#[test]
fn pyrokinesis_alternative_cost_still_pays_cost_increases() {
    use crate::support::{game::five_color_unfunded_setup, play::castable_with_pool};
    let mut s = five_color_unfunded_setup(&[
        "Pyrokinesis",
        "Lightning Bolt",
        "Gray Ogre",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    s.force_card_in_hand(0, "Lightning Bolt");
    let pyro = crate::support::game::force_new_card_in_hand(&mut s, 0, "Pyrokinesis");
    assert!(!castable_with_pool(&mut s, "", pyro));
    assert!(castable_with_pool(&mut s, "1", pyro));
}
