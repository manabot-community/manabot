//! Streets of New Capenna triggers through the public decision interface.
use crate::support::game::Scenario;
use crate::support::game::{five_color_setup, move_card};
use crate::support::inspect::{card_of, keywords, observed};
use crate::support::play::stack_departures;
use crate::support::play::{cast, command, resolve_until_priority, settle};
use managym::agent::action::Action;
use managym::agent::observation::Observation;
use managym::state::card::Keyword;
use managym::state::game_object::{PlayerId, Target};
use managym::state::mana::Color;
use managym::state::zone::ZoneType;

#[test]
fn venom_connoisseur_commands_replay_old_and_new_resolutions() {
    let mut s = five_color_setup(&["Venom Connoisseur"]);
    let source = s.force_permanent_on_battlefield(0, "Venom Connoisseur");
    let player = PlayerId(0);
    let ally = s.game_mut().create_token("token.ally", player).unwrap();
    resolve_until_priority(&mut s);
    assert!(keywords(&s, source).has(Keyword::Deathtouch));
    assert!(!keywords(&s, ally).has(Keyword::Deathtouch));

    s.game_mut().create_token("token.ally", player);
    s.advance_until(
        |s| s.game().state.stack_objects.len() == 1,
        "original trigger on stack".into(),
    );
    let card = card_of(&s, source);
    let exiled = move_card(&mut s, card, ZoneType::Exile);
    let returned = move_card(&mut s, exiled, ZoneType::Battlefield);
    s.game_mut().create_token("token.ally", player);
    s.advance_until(
        |s| s.game().state.stack_objects.len() == 2,
        "both triggers on stack".into(),
    );
    let pass = |action: &Action| matches!(action, Action::PassPriority { .. });
    for remaining in [1, 0] {
        for _ in 0..2 {
            command(&mut s, pass);
            if s.game().state.stack_objects.len() == remaining {
                break;
            }
        }
        assert_eq!(s.game().state.stack_objects.len(), remaining);
        let observation = Observation::for_player(s.game(), player);
        let public = s.game().state.permanents[s.game().state.permanent_of(returned).unwrap()]
            .as_ref()
            .unwrap()
            .id;
        let live = observation
            .agent_permanents
            .iter()
            .find(|p| p.id == public.0 as i32)
            .unwrap();
        assert_eq!(live.ability_resolutions, [(0, 1)]);
        assert_eq!(keywords(&s, ally).has(Keyword::Deathtouch), remaining == 0);
    }
}

/// An Offer You Can't Refuse counters a noncreature spell, and that spell's
/// controller, not the Offer's caster, creates two Treasures; the Treasures
/// come even when the spell can't be countered. A creature spell is no
/// legal target.
#[test]
fn an_offer_you_cant_refuse_pays_the_targeted_spells_controller_two_treasures() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{top_spell, zone_of},
        play::{cast_card, castable, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment};
    let mut s = five_color_setup(&[
        "An Offer You Can't Refuse",
        "Lightning Bolt",
        "Rending Volley",
        "Spectral Sailor",
        "Gray Ogre",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let sailor = s.force_permanent_on_battlefield(1, "Spectral Sailor");
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    s.pass_priority();
    let offer = force_new_card_in_hand(&mut s, 1, "An Offer You Can't Refuse");
    assert!(!castable(&mut s, offer));
    settle(&mut s);
    for (name, target, countered, treasures) in [
        ("Lightning Bolt", Target::Player(PlayerId(1)), true, 2),
        ("Rending Volley", Target::Permanent(sailor), false, 4),
    ] {
        let card = force_new_card_in_hand(&mut s, 0, name);
        cast_card(&mut s, card);
        assert!(s.choose_target(target));
        let spell = top_spell(&s).object;
        s.pass_priority();
        let offer = force_new_card_in_hand(&mut s, 1, "An Offer You Can't Refuse");
        cast_card(&mut s, offer);
        assert!(s.choose_target(Target::StackSpell(spell)));
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Graveyard));
        assert_eq!(
            s.battlefield_permanents_named(0, "Treasure Token").len(),
            treasures
        );
        assert!(s
            .battlefield_permanents_named(1, "Treasure Token")
            .is_empty());
        if countered {
            s.assert_life(1, 20);
        }
    }
    assert!(
        s.game().state.permanents[sailor].is_none(),
        "Volley resolved"
    );
}

#[test]
fn foundations_5d_involuntary_employment() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::{keywords, permanent, tapped};
    use crate::support::play::{cast, settle};
    use managym::flow::turn::StepKind;
    use managym::state::card::Keyword;
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Involuntary Employment", "Gray Ogre"]);
    let id = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[id].as_mut().unwrap().tapped = true;
    cast(&mut s, "Involuntary Employment");
    assert!(s.choose_target(Target::Permanent(id)));
    settle(&mut s);
    assert!(!tapped(&s, id));
    assert_eq!(permanent(&s, id).controller, PlayerId(0));
    assert!(keywords(&s, id).has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(permanent(&s, id).controller, PlayerId(1));
    assert!(!keywords(&s, id).has(Keyword::Haste));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

#[test]
fn foundations_5f_inspiring_overseer() {
    use crate::support::game::five_color_setup;
    use crate::support::play::enter_and_settle;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Inspiring Overseer"]);
    let hand = s.zone_size(0, ZoneType::Hand);
    enter_and_settle(&mut s, "Inspiring Overseer");
    s.assert_life(0, 21);
    s.assert_zone_size(0, ZoneType::Hand, hand + 1);
}

/// Witness Protection on Juggernaut, an artifact creature that attacks each
/// combat: it is a green and white 1/1 Citizen creature named Legitimate
/// Businessperson with no abilities, no longer an artifact; removing the Aura
/// restores every printed characteristic.
#[test]
fn foundations_5f_witness_protection() {
    crate::assert_sets_juggernaut_characteristics(
        "Witness Protection",
        "Legitimate Businessperson",
        "Citizen",
        &[
            managym::state::mana::Color::Green,
            managym::state::mana::Color::White,
        ],
    );
}

#[test]
fn witness_protection_base_setter_respects_other_power_toughness_layers() {
    crate::assert_aura_power_toughness_layers("Witness Protection");
}

/// The Citizen keeps no other creature type, color, ability or name: a
/// flying Drake becomes a green and white 1/1 Legitimate Businessperson.
#[test]
fn witness_protection_renames_a_creature_a_green_white_citizen() {
    let mut s = five_color_setup(&["Witness Protection", "Wind Drake"]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    let view = s.game().characteristics(drake);
    assert_eq!(&*view.name, "Legitimate Businessperson");
    assert_eq!(view.subtypes.as_slice(), ["Citizen"]);
    assert_eq!(
        view.colors.iter().copied().collect::<Vec<_>>(),
        vec![Color::White, Color::Green]
    );
    assert_eq!(view.pt(), (1, 1));
    assert!(
        !view.keywords.has(managym::state::card::Keyword::Flying),
        "no flying"
    );
    let row = observed(&s, drake);
    assert_eq!(row.name.as_deref(), Some("Legitimate Businessperson"));
    assert_eq!(row.creature_types, Some(vec!["Citizen".to_string()]));
    assert!(row.temp_subtypes.is_empty());
}

/// A copy takes copiable values only (CR 707.2): Clone copying a protected
/// Drake enters as a flying Wind Drake, not a Legitimate Businessperson.
#[test]
fn clone_copies_the_drake_under_witness_protection_not_the_citizen() {
    use crate::support::{
        inspect::permanent_of,
        play::{resolve_top, spend_colorless},
    };
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Witness Protection", "Wind Drake", "Clone"]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    let clone = cast(&mut s, "Clone");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    let copy = permanent_of(&s, clone).expect("entered");
    let view = s.game().characteristics(copy);
    assert_eq!(&*view.name, "Wind Drake");
    assert!(view.keywords.has(Keyword::Flying));
    assert_eq!(view.pt(), (2, 2));
    assert_eq!(observed(&s, copy).name, None);
    assert_eq!(
        &*s.game().characteristics(drake).name,
        "Legitimate Businessperson"
    );
}

/// Witness Protection's ability loss applies as the Aura enters (CR 613.1,
/// 603.6a), so the enchanted creature's "whenever an enchantment you control
/// enters" ability never sees it enter. An injected trigger stands in for
/// Gremlin Tamer's Eerie.
#[test]
fn witness_protection_removes_the_enchantment_trigger_it_would_cause() {
    use crate::support::game::inject_ability;
    use managym::state::{
        ability::{Effect, TriggerCondition, TriggerSubject, TriggeredAbility},
        card::CardType,
        predicate::CardPredicate,
    };
    for protect in [true, false] {
        let mut s = five_color_setup(&["Witness Protection", "Wind Drake", "Pacifism"]);
        let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
        let drake_card = card_of(&s, drake);
        inject_ability(
            &mut s,
            drake_card,
            TriggeredAbility {
                condition: TriggerCondition::EntersTheBattlefield {
                    subject: TriggerSubject::you_control(CardPredicate::card_type(
                        CardType::Enchantment,
                    )),
                    per: managym_state::ability::Per::Object,
                },
                intervening_if: None,
                program: vec![Effect::draw_cards(1.into())].into(),
            },
        );
        let library = s.zone_size(0, ZoneType::Library);
        cast(
            &mut s,
            if protect {
                "Witness Protection"
            } else {
                "Pacifism"
            },
        );
        assert!(s.choose_target(Target::Permanent(drake)));
        settle(&mut s);
        let drawn = usize::from(!protect);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 1 - drawn);
        let view = s.game().characteristics(drake);
        assert_eq!(view.pt(), if protect { (1, 1) } else { (2, 2) });
    }
}

#[test]
fn fake_your_own_death_returns_the_owners_card_gives_the_treasure_and_ends_with_the_appearance() {
    use crate::support::{
        game::enter_battlefield,
        inspect::{permanent_of, tapped, zone_of},
        play::{cast, command},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::game_object::Target,
    };
    let mut s = five_color_setup(&["Fake Your Own Death", "Gray Ogre", "Agent of Treachery"]);
    let root = s.snapshot();

    // A stolen creature returns tapped to its owner; the trigger's controller
    // gets the Treasure.
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_battlefield(&mut s, "Agent of Treachery");
    if s.action_space().kind != ActionSpaceKind::ChooseTarget {
        s.pass_priority();
    }
    command(
        &mut s,
        |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == ogre),
    );
    settle(&mut s);
    let controller = |s: &Scenario, id: managym::state::game_object::PermanentId| {
        s.game().state.permanents[id].as_ref().unwrap().controller
    };
    assert_eq!(controller(&s, ogre), PlayerId(0));
    let card = card_of(&s, ogre);
    cast(&mut s, "Fake Your Own Death");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(ogre).pt(), (4, 2));
    move_card(&mut s, card, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    let returned = permanent_of(&s, card).unwrap();
    assert_eq!(controller(&s, returned), PlayerId(1));
    assert!(tapped(&s, returned));
    assert_eq!(s.game().characteristics(returned).pt(), (2, 2));
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    // The grant belonged to the departed appearance.
    move_card(&mut s, card, ZoneType::Graveyard);
    stack_departures(&mut s);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));

    // A dying token cannot return, but still makes Treasure.
    s.restore(&root);
    let token = s
        .game_mut()
        .create_token("token.flying_spirit", PlayerId(1))
        .unwrap();
    let token_object = card_of(&s, token);
    cast(&mut s, "Fake Your Own Death");
    assert!(s.choose_target(Target::Permanent(token)));
    settle(&mut s);
    s.game_mut().move_object(token_object, ZoneType::Graveyard);
    stack_departures(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Spirit Token").is_empty());
    assert!(s
        .battlefield_permanents_named(0, "Treasure Token")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
}

#[test]
fn witness_protection_strips_an_animated_vehicles_artifact_subtype() {
    crate::assert_vehicle_subtype_replaced("Witness Protection", "Citizen");
}

#[test]
fn witness_protections_battlefield_name_is_not_a_card_name() {
    use managym::cards::content_pack::default_content_pack;

    let mut s = five_color_setup(&["Witness Protection", "Wind Drake"]);
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    cast(&mut s, "Witness Protection");
    assert!(s.choose_target(Target::Permanent(drake)));
    settle(&mut s);
    let view = s.game().characteristics(drake);
    assert_eq!(&*view.name, "Legitimate Businessperson");
    let pack = default_content_pack();
    let names = pack.name_candidates();
    assert!(!names.iter().any(|candidate| candidate.name == view.name));
    assert!(names.iter().any(|candidate| candidate.name == "Wind Drake"));
}

#[test]
fn an_offer_you_cant_refuse_creates_no_treasure_if_its_spell_leaves_the_stack() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::{top_spell, zone_of},
        play::{cast_card, resolve_top},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "An Offer You Can't Refuse",
        "Lightning Bolt",
        "Counterspell",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    cast(&mut s, "Lightning Bolt");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let bolt = top_spell(&s).object;
    let offer = cast(&mut s, "An Offer You Can't Refuse");
    assert!(s.choose_target(Target::StackSpell(bolt)));
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(bolt)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, offer), Some(ZoneType::Graveyard));
    for seat in 0..2 {
        assert!(s
            .battlefield_permanents_named(seat, "Treasure Token")
            .is_empty());
    }
}

#[test]
fn big_score_discards_as_a_cost_then_draws_two_and_makes_two_treasures() {
    let mut s = five_color_setup(&["Big Score", "Gray Ogre"]);
    crate::support::game::clear_hand(&mut s, 0);
    crate::support::game::force_new_card_in_hand(&mut s, 0, "Big Score");
    let ogre = crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast(&mut s, "Big Score");
    crate::support::play::select_card(&mut s, ogre);
    for _ in 0..4 {
        crate::support::play::spend_colorless(&mut s);
    }
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
    s.assert_zone_size(0, ZoneType::Graveyard, 2);
}

#[test]
fn crucible_void_rend_destroys_an_owned_nonland() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, offered_targets, zone_of},
        play::{cast, pay_rest, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Void Rend", "Sol Ring", "Gray Ogre"]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let land = s.force_permanent_on_battlefield(1, "Forest");
    let card = card_of(&s, ring);
    cast(&mut s, "Void Rend");
    assert!(offered_targets(&s).contains(&Target::Permanent(ogre)));
    assert!(!offered_targets(&s).contains(&Target::Permanent(land)));
    assert!(s.choose_target(Target::Permanent(ring)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Gala Greeters picks a bullet not yet chosen this turn for each creature
/// that enters (CR 700.2): the counter, then a tapped Treasure.
#[test]
fn gala_greeters_chooses_distinct_modes_each_turn() {
    use crate::support::{
        game::five_color_setup,
        play::{choose_mode, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::permanent::CounterKind,
    };
    let enter_to_modal = |s: &mut crate::support::game::Scenario| {
        let id = crate::support::inspect::library_card(s, 0, "Gray Ogre");
        crate::support::game::move_card(s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
    };
    let mut s = five_color_setup(&["Gala Greeters", "Gray Ogre"]);
    let greeters = s.force_permanent_on_battlefield(0, "Gala Greeters");
    enter_to_modal(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[greeters]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::PlusOnePlusOne),
        1
    );
    enter_to_modal(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert!(
        !s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ChooseMode { mode: 0, .. })),
        "the counter bullet was already chosen this turn"
    );
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Four creatures entering at once leave Gala Greeters one unchosen bullet
/// fewer than triggers: the fourth trigger has no mode to choose and is
/// removed from the stack (CR 700.2, CR 603.3c).
#[test]
fn gala_greeters_fourth_simultaneous_entry_has_no_mode_left() {
    use crate::support::game::five_color_setup;
    use managym::agent::action::{Action, ActionSpaceKind};
    let mut s = five_color_setup(&["Gala Greeters", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Gala Greeters");
    for _ in 0..4 {
        let id = crate::support::inspect::library_card(&s, 0, "Gray Ogre");
        crate::support::game::move_card(&mut s, id, ZoneType::Battlefield);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    let mut chosen = 0;
    for _ in 0..40 {
        match s.action_space().kind {
            ActionSpaceKind::Modal => {
                let index = s
                    .action_space()
                    .actions
                    .iter()
                    .position(|a| matches!(a, Action::ChooseMode { .. }))
                    .unwrap();
                s.step_action(index);
                chosen += 1;
            }
            ActionSpaceKind::OrderTriggers => s.step_action(0),
            ActionSpaceKind::Priority if chosen > 0 && s.game().state.stack_objects.is_empty() => {
                break
            }
            _ => s.pass_priority(),
        }
    }
    assert_eq!(
        chosen, 3,
        "three bullets, so only three triggers choose a mode"
    );
    assert!(s.game().state.stack_objects.is_empty());
}

#[test]
fn jewel_thief_makes_a_treasure_and_has_vigilance_and_trample() {
    use crate::support::{game::five_color_setup, inspect::keywords, play::enter_and_settle};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Jewel Thief"]);
    enter_and_settle(&mut s, "Jewel Thief");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    let id = crate::support::inspect::permanent_named(&s, "Jewel Thief");
    let k = keywords(&s, id);
    assert!(k.has(Keyword::Vigilance) && k.has(Keyword::Trample));
}

/// Disciplined Duelist enters with a shield counter.
#[test]
fn disciplined_duelist_enters_with_a_shield_counter() {
    use crate::support::inspect::counters_of;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Disciplined Duelist"]);
    cast(&mut s, "Disciplined Duelist");
    settle(&mut s);
    let duelist = s.battlefield_permanents_named(0, "Disciplined Duelist")[0];
    assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 1);
}

mod triomes {
    //! Triomes enter tapped, tap for any of their three colors, and cycle for {3} only from
    //! hand (CR 614.1c, 305.6, 702.29a).
    use crate::support::cards::{self as shared, Triome};

    const LANDS: [Triome; 5] = [
        ("Jetmir's Garden", ["Mountain", "Forest", "Plains"], "RGW"),
        ("Raffine's Tower", ["Plains", "Island", "Swamp"], "WUB"),
        (
            "Spara's Headquarters",
            ["Forest", "Plains", "Island"],
            "GWU",
        ),
        ("Xander's Lounge", ["Island", "Swamp", "Mountain"], "UBR"),
        (
            "Ziatora's Proving Ground",
            ["Swamp", "Mountain", "Forest"],
            "BRG",
        ),
    ];

    #[test]
    fn enter_tapped_tap_for_three_colors_and_are_nonbasic() {
        shared::triomes_enter_tapped_and_tap_for_three_colors(&LANDS);
    }

    #[test]
    fn cycle_for_three_from_hand_only() {
        shared::triomes_cycle_for_three_from_hand_only(&LANDS);
    }

    #[test]
    fn cycling_can_be_stifled() {
        shared::triomes_cycling_can_be_stifled(&LANDS);
    }

    #[test]
    fn cycling_discards_and_costs_less_under_zirda() {
        shared::triomes_cycle_with_discard_triggers_and_zirda(&LANDS);
    }

    #[test]
    fn become_mountains_under_magus_of_the_moon() {
        shared::triomes_become_mountains_under_magus_of_the_moon(&LANDS);
    }
}

#[test]
fn stomp_removes_the_shield_even_though_it_deals_damage() {
    use crate::support::{
        game::{move_to_hand, set_counters},
        inspect::permanent,
        play::{cast_profile, pay_rest},
    };
    use managym::state::{card::SpellProfile, permanent::CounterKind};

    for extra in [0, 2] {
        let mut s = five_color_setup(&["Disciplined Duelist", "Bonecrusher Giant"]);
        cast(&mut s, "Disciplined Duelist");
        settle(&mut s);
        let duelist = s.battlefield_permanents_named(0, "Disciplined Duelist")[0];
        let card = card_of(&s, duelist);
        set_counters(&mut s, duelist, PlusOnePlusOne, extra);
        let giant = move_to_hand(&mut s, "Bonecrusher Giant");
        cast_profile(&mut s, giant, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Permanent(duelist)));
        pay_rest(&mut s);
        settle(&mut s);
        if extra == 0 {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        } else {
            // Surviving makes the extra effect of prevention observable (CR 615.12).
            assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 0);
            assert_eq!(permanent(&s, duelist).damage, 2);
        }
    }
}

#[test]
fn murder_removes_only_one_shield_counter() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Disciplined Duelist", "Murder"]);
    let duelist = s.force_permanent_on_battlefield(1, "Disciplined Duelist");
    set_counters(&mut s, duelist, CounterKind::Shield, 2);
    cast(&mut s, "Murder");
    assert!(s.choose_target(Target::Permanent(duelist)));
    settle(&mut s);
    assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 1);
}

#[test]
fn disciplined_duelist_spends_its_shield_in_regular_combat_damage() {
    use crate::support::inspect::permanent;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Disciplined Duelist", "Hill Giant"]);
    cast(&mut s, "Disciplined Duelist");
    settle(&mut s);
    let duelist = s.battlefield_permanents_named(0, "Disciplined Duelist")[0];
    clear_summoning_sickness(&mut s, duelist);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let giant_card = card_of(&s, giant);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[duelist]);
    pass_until(&mut s, ActionSpaceKind::DeclareBlocker);
    s.declare_block();
    s.advance_to_step(StepKind::EndOfCombat);
    assert_eq!(zone_of(&s, giant_card), Some(ZoneType::Graveyard));
    assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 0);
    assert_eq!(permanent(&s, duelist).damage, 0);
}

/// The shield counter absorbs the first damage (removed instead); the second
/// Bolt kills the Duelist (CR 122.1c).
#[test]
fn disciplined_duelist_shield_absorbs_one_bolt_then_dies_to_the_next() {
    use crate::support::{
        inspect::{counters_of, permanent},
        play::bolt,
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Disciplined Duelist", "Lightning Bolt"]);
    cast(&mut s, "Disciplined Duelist");
    settle(&mut s);
    let duelist = s.battlefield_permanents_named(0, "Disciplined Duelist")[0];
    bolt(&mut s, duelist);
    assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 0);
    assert_eq!(permanent(&s, duelist).damage, 0);
    bolt(&mut s, duelist);
    assert!(s
        .battlefield_permanents_named(0, "Disciplined Duelist")
        .is_empty());
}

use crate::support::{
    game::{clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand, pin_top},
    inspect::{counters_of, hand, now, offered_cards, zone_of},
    play::{attack_with_group, pass_until, select_card, selection_command},
};
use managym::{
    agent::action::ActionSpaceKind,
    flow::{event::GameEvent, turn::StepKind},
    state::{game_object::PermanentId, permanent::CounterKind::PlusOnePlusOne},
};

const RAFFINE: &str = "Raffine, Scheming Seer";

fn raffine_attack(count: usize, extra: &[&str]) -> (Scenario, Vec<PermanentId>) {
    let mut names = vec![RAFFINE, "Gray Ogre", "Lightning Bolt", "Hill Giant"];
    names.extend_from_slice(extra);
    let mut s = five_color_unfunded_setup(&names);
    let seer = s.force_permanent_on_battlefield(0, RAFFINE);
    assert!(keywords(&s, seer).has(Keyword::Flying));
    let attackers: Vec<_> = (0..count)
        .map(|_| {
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            clear_summoning_sickness(&mut s, ogre);
            ogre
        })
        .collect();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &attackers);
    assert!(!s.choose_target(Target::Permanent(seer)));
    assert!(s.choose_target(Target::Permanent(attackers[0])));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    (s, attackers)
}

fn connivers(s: &Scenario) -> Vec<PlayerId> {
    s.game()
        .state
        .events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Connived { player } => Some(*player),
            _ => None,
        })
        .collect()
}

#[test]
fn raffine_draws_all_then_discards_together_and_adds_one_counter_batch() {
    let (mut s, attackers) = raffine_attack(3, &["Ozolith, the Shattered Spire"]);
    s.force_permanent_on_battlefield(0, "Ozolith, the Shattered Spire");
    let keep = force_new_card_in_hand(&mut s, 0, "Forest");
    let drawn = pin_top(&mut s, &["Lightning Bolt", "Island", "Hill Giant"]);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert_eq!(offered_cards(&s).len(), 4);
    select_card(&mut s, drawn[0]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    assert_eq!(offered_cards(&s).len(), 3);
    assert!(connivers(&s).is_empty());
    let owner = Observation::for_player(s.game(), PlayerId(0));
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    for &card in &drawn {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Hand));
        let id = s.game().state[now(&s, card)].id.0 as i32;
        assert!(owner.agent_cards.iter().any(|c| c.id == id));
        assert!(opponent.opponent_cards.iter().all(|c| c.id != id));
    }
    let start = s.snapshot();
    let mut alternative = s.clone();
    let mut commands = vec![];
    for &card in &drawn[1..] {
        assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
        assert_eq!(hand(&s, 0).len(), 4);
        assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 0);
        let cmd = selection_command(&s, now(&s, card));
        s.game_mut().execute_semantic_command(&cmd).unwrap();
        commands.push(cmd);
    }
    assert_eq!(connivers(&s), [PlayerId(0)]);
    assert_eq!(hand(&s, 0), [keep]);
    assert!(drawn
        .iter()
        .all(|&c| zone_of(&s, c) == Some(ZoneType::Graveyard)));
    // Ozolith adds one to the batch of two, only once.
    assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 3);
    let end = s.snapshot();
    s.restore(&start);
    for cmd in commands {
        s.game_mut().execute_semantic_command(&cmd).unwrap();
    }
    assert_eq!(s.snapshot().state_digest(), end.state_digest());
    select_card(&mut alternative, drawn[1]);
    select_card(&mut alternative, keep);
    assert_eq!(counters_of(&alternative, attackers[0], PlusOnePlusOne), 2);
    assert_ne!(alternative.snapshot().state_digest(), end.state_digest());
}

#[test]
fn raffine_rechecks_target_and_attacker_count_on_resolution() {
    for removed in [0, 1] {
        let (mut s, attackers) = raffine_attack(2, &[]);
        let card = card_of(&s, attackers[removed]);
        move_card(&mut s, card, ZoneType::Exile);
        let top = pin_top(&mut s, &["Lightning Bolt", "Hill Giant"]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
        if removed == 0 {
            assert!(connivers(&s).is_empty());
            assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
        } else {
            assert_eq!(connivers(&s), [PlayerId(0)]);
            assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 1);
        }
    }
}

#[test]
fn raffine_connives_even_when_eruth_replaces_every_draw() {
    for partial in [false, true] {
        let (mut s, attackers) = raffine_attack(2, &["Eruth, Tormented Prophet"]);
        s.force_permanent_on_battlefield(0, "Eruth, Tormented Prophet");
        if partial {
            force_new_card_in_hand(&mut s, 0, "Hill Giant");
        }
        let before = s.zone_size(0, ZoneType::Exile);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), before + 4);
        assert!(hand(&s, 0).is_empty());
        assert_eq!(connivers(&s), [PlayerId(0)]);
        assert_eq!(
            counters_of(&s, attackers[0], PlusOnePlusOne),
            i32::from(partial)
        );
    }
}

/// Leader replaces the whole connive event with one draw and a plain connive, so the counted
/// connive does not pass its count on (CR 614.6, 701.50a, 701.50d).
#[test]
fn raffine_replaced_by_leader_draws_one_then_connives_one() {
    let (mut s, attackers) = raffine_attack(3, &["Leader, Super-Genius"]);
    s.force_permanent_on_battlefield(0, "Leader, Super-Genius");
    let top = pin_top(&mut s, &["Island", "Hill Giant", "Forest"]);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert_eq!(hand(&s, 0).len(), 2);
    select_card(&mut s, top[1]);
    assert_eq!(hand(&s, 0).len(), 1);
    assert_eq!(connivers(&s), [PlayerId(0)]);
    assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 1);
}

#[test]
fn raffine_counts_public_but_not_hidden_redirected_discards() {
    use managym::state::{ability::Actor, card::ReplacementEffect};
    let (mut s, attackers) = raffine_attack(2, &[]);
    let top = pin_top(&mut s, &["Lightning Bolt", "Hill Giant"]);
    for (&card, to) in top.iter().zip([ZoneType::Exile, ZoneType::Library]) {
        s.game_mut().state[card]
            .replacement_effects
            .push(ReplacementEffect::DiscardedInstead {
                by: Actor::AnyPlayer,
                to,
                yours: false,
                optional: false,
            });
    }
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Library));
    assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 1);
}

#[test]
fn raffine_counts_tokens_that_enter_attacking_after_targeting() {
    use managym::flow::combat::AttackTarget;
    let (mut s, attackers) = raffine_attack(2, &[]);
    s.game_mut()
        .create_token_attacking(
            "token.soldier",
            PlayerId(0),
            AttackTarget::Player(PlayerId(1)),
        )
        .unwrap();
    pin_top(&mut s, &["Hill Giant", "Hill Giant", "Lightning Bolt"]);
    settle(&mut s);
    assert_eq!(connivers(&s), [PlayerId(0)]);
    assert_eq!(counters_of(&s, attackers[0], PlusOnePlusOne), 3);
}

#[test]
fn raffine_ward_costs_one_mana() {
    use crate::support::{game::force_lands, inspect::permanent, play::cast_only};
    use managym::agent::action::ActionType;
    for pay in [false, true] {
        let mut s = five_color_unfunded_setup(&[RAFFINE, "Lightning Strike"]);
        let seer = s.force_permanent_on_battlefield(0, RAFFINE);
        force_lands(&mut s, 1, "Mountain", 3);
        s.force_card_in_hand(1, "Lightning Strike");
        s.advance_to_active_step(1, StepKind::Main);
        cast_only(&mut s);
        assert!(s.choose_target(Target::Permanent(seer)));
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(s.take_action_by_type(if pay {
            ActionType::PayCost
        } else {
            ActionType::DeclineChoice
        }));
        settle(&mut s);
        assert_eq!(permanent(&s, seer).damage, if pay { 3 } else { 0 });
    }
}

#[test]
fn ledger_shredder_counts_spells_cast_before_it_entered() {
    use crate::support::{
        inspect::counters,
        play::{settle_targeting_opponent, target_opponent},
    };

    let first_spell = |s: &mut Scenario| {
        cast(s, "Lightning Bolt");
        settle_targeting_opponent(s);
    };
    for already_cast in [false, true] {
        let mut s = five_color_setup(&["Ledger Shredder", "Lightning Bolt", "Gray Ogre"]);
        if already_cast {
            first_spell(&mut s);
        }
        let shredder = s.force_permanent_on_battlefield(0, "Ledger Shredder");
        if !already_cast {
            first_spell(&mut s);
        }
        assert_eq!(counters(&s, shredder), 0);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);

        let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
        cast(&mut s, "Lightning Bolt");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        target_opponent(&mut s);
        pass_until(&mut s, ActionSpaceKind::Discard);
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 3);
        assert_eq!(counters(&s, shredder), 1);
    }
}

/// Tenacious Underdog: blitz from the graveyard (CR 702.152a).
mod tenacious_underdog {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, move_card},
        inspect::zone_of,
        play::{cast_card, castable, choose, resolve_everything, spend_colorless},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::zone::ZoneType};

    /// The graveyard cast costs {2}{B}{B} and 2 life, and the creature
    /// returns to the graveyard at the end step.
    #[test]
    fn graveyard_blitz_pays_life_and_is_sacrificed() {
        let mut s = five_color_setup(&["Tenacious Underdog"]);
        let card = force_new_card_in_hand(&mut s, 0, "Tenacious Underdog");
        let card = move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::Main);
        let life = s.game().state.players[0].life;
        assert!(castable(&mut s, card));
        cast_card(&mut s, card);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Tenacious Underdog")
                .len(),
            1
        );
        assert_eq!(s.game().state.players[0].life, life - 2);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Tenacious Underdog")
            .is_empty());
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// From hand, blitz is an offered alternative: declining pays the mana
    /// cost and the Underdog stays; paying it sacrifices it at the end step.
    #[test]
    fn hand_cast_offers_blitz_and_normal() {
        for blitz in [false, true] {
            let mut s = five_color_setup(&["Tenacious Underdog"]);
            let card = force_new_card_in_hand(&mut s, 0, "Tenacious Underdog");
            s.advance_to_active_step(0, StepKind::Main);
            let life = s.game().state.players[0].life;
            cast_card(&mut s, card);
            choose(&mut s, |a| {
                if blitz {
                    matches!(a, Action::PayCost { .. })
                } else {
                    matches!(a, Action::Decline { .. })
                }
            });
            spend_colorless(&mut s);
            resolve_everything(&mut s);
            assert_eq!(
                s.game().state.players[0].life,
                if blitz { life - 2 } else { life }
            );
            s.advance_to_active_step(0, StepKind::End);
            resolve_everything(&mut s);
            assert_eq!(
                s.battlefield_permanents_named(0, "Tenacious Underdog")
                    .len(),
                usize::from(!blitz)
            );
        }
    }

    /// The graveyard cast pays 2 life: at 1 life the Underdog is not castable.
    #[test]
    fn graveyard_blitz_needs_the_life() {
        let mut s = five_color_setup(&["Tenacious Underdog"]);
        let card = force_new_card_in_hand(&mut s, 0, "Tenacious Underdog");
        let card = move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(castable(&mut s, card));
        s.game_mut().state.players[0].life = 1;
        assert!(!castable(&mut s, card));
    }

    /// Cast from the graveyard twice in one game: the second cast works
    /// after the first Underdog was sacrificed back to the graveyard.
    #[test]
    fn graveyard_blitz_can_be_cast_again_next_turn() {
        let mut s = five_color_setup(&["Tenacious Underdog"]);
        let card = force_new_card_in_hand(&mut s, 0, "Tenacious Underdog");
        let card = move_card(&mut s, card, ZoneType::Graveyard);
        s.advance_to_active_step(0, StepKind::Main);
        cast_card(&mut s, card);
        if s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
        {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        spend_colorless(&mut s);
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::End);
        resolve_everything(&mut s);
        let again = s
            .game()
            .state
            .zones
            .zone_objects(
                ZoneType::Graveyard,
                managym::state::game_object::PlayerId(0),
            )
            .iter()
            .next()
            .copied()
            .expect("underdog returned to the graveyard");
        s.advance_to_active_step(0, StepKind::Main);
        assert!(crate::support::play::castable_with_pool(
            &mut s, "2BB", again
        ));
    }
}

mod unlicensed_hearse {
    use crate::support::game::Scenario;
    use crate::support::game::{five_color_setup, force_new_card_in_hand, move_card};
    use crate::support::inspect::observed;
    use crate::support::play::{activate, settle};
    use managym::state::game_object::Target;
    use managym::state::zone::ZoneType;

    fn bear(
        s: &mut Scenario,
        player: usize,
        zone: ZoneType,
    ) -> managym::state::game_object::ObjectId {
        let card = force_new_card_in_hand(s, player, "Lightning Bolt");
        move_card(s, card, zone)
    }

    fn pt(s: &Scenario, hearse: managym::state::game_object::PermanentId) -> (i32, i32) {
        let data = observed(s, hearse);
        (data.power, data.toughness)
    }

    /// CR 604.3, 607.2a: power and toughness count the cards exiled with it,
    /// updating live (XMage `UnlicensedHearseTest`); a card leaving exile
    /// shrinks it; and a cross-graveyard pair is not one legal target set.
    #[test]
    fn counts_cards_exiled_with_it_and_rejects_two_graveyards() {
        let mut s = five_color_setup(&["Unlicensed Hearse", "Lightning Bolt"]);
        let hearse = s.force_permanent_on_battlefield(0, "Unlicensed Hearse");
        let (a, b) = (
            bear(&mut s, 0, ZoneType::Graveyard),
            bear(&mut s, 0, ZoneType::Graveyard),
        );
        let theirs = bear(&mut s, 1, ZoneType::Graveyard);
        assert_eq!(pt(&s, hearse), (0, 0));

        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, hearse, 0);
        assert!(s.choose_target(Target::GraveyardCard(a)));
        assert!(
            !s.choose_target(Target::GraveyardCard(theirs)),
            "second target must come from the same graveyard"
        );
        assert!(s.choose_target(Target::GraveyardCard(b)));
        settle(&mut s);
        assert_eq!(pt(&s, hearse), (2, 2));

        let exiled = crate::support::inspect::now(&s, a);
        move_card(&mut s, exiled, ZoneType::Hand);
        assert_eq!(pt(&s, hearse), (1, 1));
    }

    /// Oracle ruling 2022-04-29 (CR 702.122, 704.5f): crewing a Hearse that has
    /// exiled nothing makes it a 0/0 creature, and it dies as a state-based action.
    #[test]
    fn crewed_at_zero_cards_is_a_zero_zero_creature_that_dies() {
        use crate::support::{inspect::card_of, play::select_card};
        let mut s = five_color_setup(&["Unlicensed Hearse", "Gray Ogre"]);
        let hearse = s.force_permanent_on_battlefield(0, "Unlicensed Hearse");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let hearse_card = card_of(&s, hearse);
        assert_eq!(pt(&s, hearse), (0, 0));
        activate(&mut s, hearse, 1);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, hearse_card),
            Some(ZoneType::Graveyard)
        );
    }

    /// CR 613.6, 604.3: a crewed Hearse that loses all abilities loses its
    /// characteristic-defining ability too, so it is a 0/0 and dies.
    #[test]
    fn losing_all_abilities_removes_the_power_toughness_ability() {
        use crate::support::{game::until_end_of_turn, inspect::card_of, play::select_card};
        use managym::state::effect::Modification;
        let mut s = five_color_setup(&["Unlicensed Hearse", "Lightning Bolt", "Gray Ogre"]);
        let hearse = s.force_permanent_on_battlefield(0, "Unlicensed Hearse");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let (a, b) = (
            bear(&mut s, 0, ZoneType::Graveyard),
            bear(&mut s, 0, ZoneType::Graveyard),
        );
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, hearse, 0);
        assert!(s.choose_target(Target::GraveyardCard(a)));
        assert!(s.choose_target(Target::GraveyardCard(b)));
        settle(&mut s);
        activate(&mut s, hearse, 1);
        let ogre_card = card_of(&s, ogre);
        select_card(&mut s, ogre_card);
        settle(&mut s);
        assert_eq!(pt(&s, hearse), (2, 2));

        until_end_of_turn(&mut s, hearse, Modification::LoseAllAbilities);
        assert_eq!(pt(&s, hearse), (0, 0));
        assert!(s.game().characteristics(hearse).is_creature());
    }

    /// CR 400.7, 607.2a: a Hearse that leaves and re-enters the battlefield is a
    /// new object that remembers none of the cards its old self exiled.
    #[test]
    fn re_entering_the_battlefield_forgets_exiled_cards() {
        let mut s = five_color_setup(&["Unlicensed Hearse", "Lightning Bolt"]);
        let hearse = s.force_permanent_on_battlefield(0, "Unlicensed Hearse");
        let a = bear(&mut s, 0, ZoneType::Graveyard);
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, hearse, 0);
        assert!(s.choose_target(Target::GraveyardCard(a)));
        settle(&mut s);
        assert_eq!(pt(&s, hearse), (1, 1));

        let card = crate::support::inspect::card_of(&s, hearse);
        let in_hand = move_card(&mut s, card, ZoneType::Hand);
        let back = move_card(&mut s, in_hand, ZoneType::Battlefield);
        assert_eq!(s.game().object_pt(back), (0, 0));
    }

    /// CR 604.3, 607.2a: a characteristic-defining ability that counts cards
    /// exiled with a source reads zero in every zone with no source.
    #[test]
    fn off_battlefield_hearse_has_no_exiled_cards_to_count() {
        let mut s = five_color_setup(&["Unlicensed Hearse"]);
        let card = force_new_card_in_hand(&mut s, 0, "Unlicensed Hearse");
        assert_eq!(s.game().object_pt(card), (0, 0));
        let card = move_card(&mut s, card, ZoneType::Graveyard);
        assert_eq!(s.game().object_pt(card), (0, 0));
        let card = move_card(&mut s, card, ZoneType::Exile);
        assert_eq!(s.game().object_pt(card), (0, 0));
    }
}

/// Make Disappear: printed casualty 1 (CR 702.153a) and "counter unless its
/// controller pays {2}".
mod make_disappear {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, move_to_hand, Scenario},
        inspect::{card_of, top_spell},
        play::{cast_card, choose, pay_rest, resolve_top, select_card, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::{game_object::Target, stack_object::StackObject},
    };

    const SILVERQUILL: &str = "Silverquill, the Disputant";

    /// Player 0's Gray Ogre is on the stack; player 1 holds Make Disappear
    /// beside `creatures` on the battlefield, with {1}{U} to cast it.
    fn setup(creatures: &[&str]) -> (Scenario, managym::state::game_object::ObjectId) {
        let mut s = five_color_unfunded_setup(&[
            "Gray Ogre",
            "Make Disappear",
            "Savannah Lions",
            "Wall of Omens",
            SILVERQUILL,
        ]);
        s.set_player_mana_pool(0, "2R");
        s.set_player_mana_pool(1, "1U");
        let ogre = move_to_hand(&mut s, "Gray Ogre");
        let answer = force_new_card_in_hand(&mut s, 1, "Make Disappear");
        for name in creatures {
            s.force_permanent_on_battlefield(1, name);
        }
        cast_card(&mut s, ogre);
        pay_rest(&mut s);
        let target = top_spell(&s).object;
        s.pass_priority();
        cast_card(&mut s, answer);
        (s, target)
    }

    fn pay(s: &mut Scenario, pay: bool) {
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
        choose(s, |action| match action {
            Action::PayCost { .. } => pay,
            Action::Decline { .. } => !pay,
            _ => false,
        });
    }

    fn sacrifice(s: &mut Scenario, name: &str) {
        let victim = s.battlefield_permanents_named(1, name)[0];
        let object = card_of(s, victim);
        select_card(s, object);
    }

    fn triggers(s: &Scenario) -> usize {
        (s.game().state.stack_objects.iter())
            .filter(|object| matches!(object, StackObject::TriggeredAbility(_)))
            .count()
    }

    /// CR 702.153a: paying copies the spell, the copy takes a new target and
    /// resolves first, and neither is a second cast (rulings 2022-04-29).
    #[test]
    fn paid_casualty_copies_the_spell_without_casting_it() {
        let (mut s, ogre) = setup(&["Savannah Lions"]);
        pay(&mut s, true);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        sacrifice(&mut s, "Savannah Lions");
        pay_rest(&mut s);
        assert_eq!(triggers(&s), 1);
        resolve_top(&mut s);
        // The copy may take a new target; keeping the Ogre is the decline.
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        assert_eq!(s.game().state.turn.casts.this_turn[1].len(), 1);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(1, "Savannah Lions")
            .is_empty());
        assert!(
            s.battlefield_permanents_named(0, "Gray Ogre").is_empty(),
            "{:?}",
            s.game().state.stack_objects
        );
    }

    #[test]
    fn declined_casualty_sacrifices_nothing_and_makes_no_copy() {
        let (mut s, ogre) = setup(&["Savannah Lions"]);
        pay(&mut s, false);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        pay_rest(&mut s);
        assert_eq!(triggers(&s), 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Savannah Lions").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    /// A creature with power 0 cannot pay casualty 1, so it is never offered.
    #[test]
    fn casualty_is_not_offered_without_a_creature_of_enough_power() {
        let (mut s, ogre) = setup(&["Wall of Omens"]);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        pay_rest(&mut s);
        assert_eq!(triggers(&s), 0);
    }

    /// One printed instance sacrifices one creature (ruling 2022-04-29).
    #[test]
    fn one_printed_casualty_sacrifices_a_single_creature() {
        let (mut s, ogre) = setup(&["Savannah Lions", "Savannah Lions"]);
        pay(&mut s, true);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        sacrifice(&mut s, "Savannah Lions");
        pay_rest(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Savannah Lions").len(), 1);
        assert_eq!(triggers(&s), 1);
    }

    /// CR 702.153b: casualty granted by a static is a second instance beside
    /// the printed one, each with its own sacrifice and copy.
    #[test]
    fn printed_and_granted_casualty_are_paid_independently() {
        let (mut s, ogre) = setup(&["Savannah Lions", "Savannah Lions", SILVERQUILL]);
        pay(&mut s, true);
        pay(&mut s, true);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        sacrifice(&mut s, "Savannah Lions");
        choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
        pay_rest(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::OrderTriggers);
        assert_eq!(s.action_space().actions.len(), 2);
    }
}

mod raffines_informant {
    use crate::support::{
        game::{clear_hand, five_color_setup, pin_top},
        inspect::counters_of,
        play::{enter_and_settle, settle},
    };
    use managym::state::permanent::CounterKind;

    fn connives_over(drawn: &str) -> i32 {
        let mut s = five_color_setup(&["Raffine's Informant", drawn]);
        clear_hand(&mut s, 0);
        pin_top(&mut s, &[drawn]);
        enter_and_settle(&mut s, "Raffine's Informant");
        settle(&mut s);
        let informant = s.battlefield_permanents_named(0, "Raffine's Informant")[0];
        counters_of(&s, informant, CounterKind::PlusOnePlusOne)
    }

    /// Discarding a nonland card earns the counter; a land does not.
    #[test]
    fn counter_only_for_a_nonland_discard() {
        assert_eq!(connives_over("Gray Ogre"), 1);
        assert_eq!(connives_over("Forest"), 0);
    }
}

const OB_NIXILIS: &str = "Ob Nixilis, the Adversary";

/// Cast Ob Nixilis with 1BR, declining casualty or paying it by sacrificing
/// Craw Wurm (power 6) for `x`.
fn cast_ob_nixilis(s: &mut Scenario, casualty_x: Option<usize>) {
    use crate::support::play::{cast_owned, choose};
    s.set_player_mana_pool(0, "1BR");
    cast_owned(s, OB_NIXILIS);
    match casualty_x {
        None => choose(s, |a| matches!(a, Action::Decline { .. })),
        Some(x) => {
            choose(s, |a| matches!(a, Action::PayCost { .. }));
            choose(
                s,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == x),
            );
            let wurm = s.battlefield_permanents_named(0, "Craw Wurm")[0];
            crate::support::play::select_card(s, card_of(s, wurm));
        }
    }
}

fn loyalties(s: &Scenario) -> Vec<i32> {
    use managym::state::permanent::CounterKind;
    let mut found: Vec<_> = s
        .battlefield_permanents_named(0, OB_NIXILIS)
        .into_iter()
        .map(|id| crate::support::inspect::counters_of(s, id, CounterKind::Loyalty))
        .collect();
    found.sort();
    found
}

/// CR 702.153a, 707.9b: casualty X offers X up to the sacrificed creature's
/// power; the copy is cast-copied as a token with starting loyalty X and
/// isn't legendary, so it and the original coexist (XMage
/// `testVariableCasualtyOnCreature`).
#[test]
fn ob_nixilis_casualty_x_copies_with_that_starting_loyalty_and_no_legend_rule() {
    use crate::support::play::{resolve_top, settle};
    let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_ob_nixilis(&mut s, Some(6));
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "spell and casualty trigger"
    );
    resolve_top(&mut s);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "copy above the original"
    );
    settle(&mut s);
    assert_eq!(loyalties(&s), [3, 6]);
}

#[test]
fn ob_nixilis_declined_casualty_makes_one_legendary_walker() {
    use crate::support::play::settle;
    let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_ob_nixilis(&mut s, None);
    settle(&mut s);
    assert_eq!(loyalties(&s), [3]);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
}

/// CR 702.153a: casualty triggers only when its cost was paid, so declining
/// leaves the spell alone on the stack (no phantom trigger), and paying leaves
/// the cast unkicked: casualty is not kicker (CR 702.33).
#[test]
fn ob_nixilis_casualty_triggers_only_when_paid_and_never_kicks() {
    for paid in [false, true] {
        let mut s = five_color_setup(&["Ob Nixilis, the Adversary", "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        cast_ob_nixilis(&mut s, paid.then_some(6));
        let stack = &s.game().state.stack_objects;
        assert_eq!(stack.len(), if paid { 2 } else { 1 });
        assert!(stack.iter().all(|object| !object.kicked()));
    }
}

/// CR 702.153a, 707.10: the copy is not cast, so it never triggers casualty
/// again; one payment makes exactly one copy.
#[test]
fn ob_nixilis_casualty_copy_does_not_copy_itself() {
    use crate::support::play::{resolve_top, settle};
    let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_ob_nixilis(&mut s, Some(4));
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2, "original and copy");
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 1, "no copy of the copy");
    settle(&mut s);
    assert_eq!(loyalties(&s), [3, 4]);
}

/// CR 702.153a: a creature with power below zero is below every X, so it
/// cannot be sacrificed and casualty is not offered.
#[test]
fn ob_nixilis_casualty_is_not_offered_for_a_negative_power_creature() {
    use crate::support::play::cast_owned;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[OB_NIXILIS, "Wall of Stone"]);
    let wall = s.force_permanent_on_battlefield(0, "Wall of Stone");
    crate::support::game::set_counters(&mut s, wall, CounterKind::MinusOneMinusOne, 1);
    s.set_player_mana_pool(0, "1BR");
    cast_owned(&mut s, OB_NIXILIS);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(s.battlefield_permanents_named(0, "Wall of Stone").len(), 1);
}

/// X may be less than the sacrificed creature's power (CR 702.153a), down to
/// zero: a zero-loyalty copy dies to state-based actions.
#[test]
fn ob_nixilis_casualty_x_can_underpay_down_to_a_zero_loyalty_copy() {
    use crate::support::play::settle;
    for (x, expected) in [(0, vec![3]), (2, vec![2, 3])] {
        let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm"]);
        s.force_permanent_on_battlefield(0, "Craw Wurm");
        cast_ob_nixilis(&mut s, Some(x));
        settle(&mut s);
        assert_eq!(loyalties(&s), expected);
    }
}

/// CR 702.153a: casualty may be paid only once per cast, even with several
/// creatures to sacrifice (XMage `testCanOnlyPayCasualtyOnce`).
#[test]
fn ob_nixilis_casualty_is_paid_at_most_once_with_two_creatures() {
    use crate::support::play::{resolve_top, settle};
    let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast_ob_nixilis(&mut s, Some(2));
    assert_eq!(
        s.game().state.stack_objects.len(),
        2,
        "spell and one trigger"
    );
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(loyalties(&s), [2, 3]);
    assert_eq!(
        s.battlefield_permanents_named(0, "Craw Wurm").len()
            + s.battlefield_permanents_named(0, "Gray Ogre").len(),
        1
    );
}

/// CR 707.9b, 707.2: the "except it's not legendary" exception becomes part of
/// the casualty copy's copiable values, so a Clever Impersonator copying that
/// copy is nonlegendary too and the legend rule leaves all three in play.
#[test]
fn clever_impersonator_copying_the_casualty_copy_stays_nonlegendary() {
    use crate::support::play::{cast_owned, resolve_top, settle};
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&[OB_NIXILIS, "Craw Wurm", "Clever Impersonator"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    cast_ob_nixilis(&mut s, Some(5));
    resolve_top(&mut s);
    settle(&mut s);
    let copy = s
        .battlefield_permanents_named(0, OB_NIXILIS)
        .into_iter()
        .find(|id| {
            crate::support::inspect::counters_of(
                &s,
                *id,
                managym::state::permanent::CounterKind::Loyalty,
            ) == 5
        })
        .expect("casualty copy");
    assert!(!s.game().characteristics(copy).is_legendary);
    s.set_player_mana_pool(0, "2UU");
    cast_owned(&mut s, "Clever Impersonator");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(copy)));
    settle(&mut s);
    let walkers = s.battlefield_permanents_named(0, OB_NIXILIS);
    assert_eq!(loyalties(&s), [3, 5, 5]);
    let legendary = walkers
        .iter()
        .filter(|id| s.game().characteristics(**id).is_legendary)
        .count();
    assert_eq!(legendary, 1);
}

/// +1: the opponent loses 2 life unless they discard; a Devil or Demon you
/// control gains you 2. -2 makes the Devil; -7 draws seven and loses seven.
#[test]
fn ob_nixilis_loyalty_abilities_compose_with_the_devil_it_makes() {
    use crate::support::{
        game::planeswalker_with_loyalty,
        play::{activate, choose, resolve_top, settle},
    };
    for discard in [false, true] {
        let mut s = five_color_setup(&[OB_NIXILIS, "Gray Ogre"]);
        let walker = planeswalker_with_loyalty(&mut s, OB_NIXILIS, 3);
        crate::support::game::force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        activate(&mut s, walker, 0);
        resolve_top(&mut s);
        choose(&mut s, |a| {
            if discard {
                matches!(a, Action::SelectCard { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (20, if discard { 20 } else { 18 }));
    }
    let mut s = five_color_setup(&[OB_NIXILIS]);
    let walker = planeswalker_with_loyalty(&mut s, OB_NIXILIS, 7);
    activate(&mut s, walker, 1);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Devil Token").len(), 1);
    // With the Devil out, +1 also gains 2 life.
    s.game_mut().state.permanents[walker]
        .as_mut()
        .unwrap()
        .loyalty_activated_this_turn = false;
    activate(&mut s, walker, 0);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (22, 18));
}

mod titan_of_industry {
    use crate::support::{
        game::{five_color_setup, move_card, Scenario},
        inspect::{card_of, counters_of, library_card, zone_of},
        play::{choose_mode, pass_until, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };

    fn enter(s: &mut Scenario, modes: [usize; 2]) {
        let titan = library_card(s, 0, "Titan of Industry");
        move_card(s, titan, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(s, ActionSpaceKind::Modal);
        for mode in modes {
            choose_mode(s, mode);
        }
    }

    /// Modes 3 and 4 target nothing: a 4/4 Rhino Warrior, and a shield
    /// counter on a creature you control.
    #[test]
    fn untargeted_modes_make_a_rhino_and_shield_a_creature() {
        let mut s = five_color_setup(&["Titan of Industry"]);
        enter(&mut s, [2, 3]);
        settle(&mut s);
        let rhinos = s.battlefield_permanents_named(0, "Rhino Warrior Token");
        assert_eq!(rhinos.len(), 1);
        assert_eq!(s.game().characteristics(rhinos[0]).pt(), (4, 4));
        let titan = s.battlefield_permanents_named(0, "Titan of Industry")[0];
        let shields = counters_of(&s, titan, CounterKind::Shield)
            + counters_of(&s, rhinos[0], CounterKind::Shield);
        assert_eq!(shields, 1);
    }

    #[test]
    fn a_shield_does_not_save_deaths_shadow_from_already_marked_damage() {
        use crate::support::play::select_card;

        let mut s = five_color_setup(&["Titan of Industry", "Death's Shadow"]);
        s.game_mut().state.players[0].life = 7;
        let shadow = s.force_permanent_on_battlefield(0, "Death's Shadow");
        let card = card_of(&s, shadow);
        s.game_mut().state.permanents[shadow]
            .as_mut()
            .unwrap()
            .damage = 1;
        enter(&mut s, [1, 3]);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, card);
        settle(&mut s);
        s.assert_life(0, 12);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

    /// Modes 1 and 2: destroy an artifact or enchantment, and a chosen
    /// player gains 5 life. The ruling that a missing sole target makes the
    /// whole trigger fizzle is covered by the mode 2 pairing below.
    #[test]
    fn destroys_a_permanent_and_gains_five_life() {
        let mut s = five_color_setup(&["Titan of Industry", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ring_card = card_of(&s, ring);
        enter(&mut s, [0, 1]);
        assert!(s.choose_target(Target::Permanent(ring)));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Graveyard));
        assert_eq!(s.life(0), 25);
    }

    /// Pairing a targeted mode with an untargeted one: if the only target
    /// is illegal on resolution, the whole trigger does nothing.
    #[test]
    fn a_missing_sole_target_fizzles_the_whole_trigger() {
        let mut s = five_color_setup(&["Titan of Industry", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let ring_card = card_of(&s, ring);
        enter(&mut s, [0, 2]);
        assert!(s.choose_target(Target::Permanent(ring)));
        move_card(&mut s, ring_card, ZoneType::Graveyard);
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Rhino Warrior Token")
            .is_empty());
    }
}

mod illuminator_virtuoso {
    use super::*;
    use crate::support::inspect::hand;
    use crate::support::play::spend_colorless;
    use managym::agent::action::ActionSpaceKind;

    /// Targeting it with a spell you control connives: draw, then discard.
    #[test]
    fn own_targeting_spell_makes_it_connive() {
        let mut s = five_color_setup(&["Illuminator Virtuoso", "Giant Growth", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Illuminator Virtuoso");
        cast(&mut s, "Giant Growth");
        let before = hand(&s, 0).len();
        s.choose_target_named("Illuminator Virtuoso");
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
        assert_eq!(hand(&s, 0).len(), before + 1, "drew before discarding");
        s.step_action(0);
        assert_eq!(hand(&s, 0).len(), before);
    }

    /// An opponent's spell targeting it is not a spell you control.
    #[test]
    fn opponents_targeting_spell_does_not_connive() {
        let mut s = five_color_setup(&["Illuminator Virtuoso", "Giant Growth"]);
        s.force_permanent_on_battlefield(1, "Illuminator Virtuoso");
        cast(&mut s, "Giant Growth");
        let before = hand(&s, 0).len();
        s.choose_target_named("Illuminator Virtuoso");
        spend_colorless(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before, "no draw or discard");
    }
}

/// Hideaway 5, then the combat trigger: the +1/+1 counter lands first, so a
/// 6-power creature reaches 7 and unlocks the free play of the hidden land.
fn fight_rigging_at_combat(
    counters: i32,
    hidden: &str,
) -> (Scenario, managym::state::game_object::ObjectId) {
    use crate::support::game::pin_top;
    use crate::support::play::{pass_until, select_card};
    let mut s = five_color_setup(&["Fight Rigging", "Gray Ogre", "Gray Ogre", "Plains"]);
    let top = pin_top(&mut s, &[hidden, "Gray Ogre", "Plains", "Island", "Swamp"]);
    let rigging = crate::support::inspect::library_card(&s, 0, "Fight Rigging");
    move_card(&mut s, rigging, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(
        &mut s,
        managym::agent::action::ActionSpaceKind::LookAndSelect,
    );
    select_card(&mut s, top[0]);
    settle(&mut s);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(
        &mut s,
        ogre,
        managym::state::permanent::CounterKind::PlusOnePlusOne,
        counters,
    );
    s.advance_to_active_step(0, managym::flow::turn::StepKind::BeginningOfCombat);
    (s, top[0])
}

#[test]
fn fight_rigging_plays_the_hidden_land_only_once_a_creature_reaches_power_seven() {
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::resolve_top;
    for (counters, plays) in [(3, false), (4, true)] {
        let (mut s, card) = fight_rigging_at_combat(counters, "Forest");
        assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Exile));
        crate::support::play::choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        resolve_top(&mut s);
        let exiled = now(&s, card);
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PlayLand { object, .. } if *object == exiled));
        assert_eq!(offered, plays, "{counters} counters before the trigger");
    }
}

/// The hidden card may also be a nonland spell, cast without paying its mana
/// cost once a creature reaches power seven (and not before).
#[test]
fn fight_rigging_casts_a_hidden_spell_for_free_only_at_power_seven() {
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::resolve_top;
    for (counters, casts) in [(3, false), (4, true)] {
        let (mut s, card) = fight_rigging_at_combat(counters, "Gray Ogre");
        crate::support::play::choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        resolve_top(&mut s);
        let exiled = now(&s, card);
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == exiled));
        assert_eq!(offered, casts, "{counters} counters before the trigger");
        if casts {
            crate::support::play::select_card(&mut s, exiled);
            settle(&mut s);
            assert_eq!(zone_of(&s, now(&s, card)), Some(ZoneType::Battlefield));
        } else {
            assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));
        }
    }
}
