//! Big Score card behavior.

/// Simulacrum Synthesizer makes a Construct only for another artifact you
/// control with mana value 3 or greater; the Construct counts every artifact
/// you control, itself included, and keeps counting as artifacts come and go.
#[test]
fn simulacrum_synthesizer_makes_constructs_for_big_artifacts_only() {
    use crate::support::{game::five_color_setup, inspect::observed, play::enter_and_settle};

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Sol Ring", "Fireshrieker"]);
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");

    enter_and_settle(&mut s, "Sol Ring");
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());

    enter_and_settle(&mut s, "Fireshrieker");
    let constructs = s.battlefield_permanents_named(0, "Construct Token");
    assert_eq!(constructs.len(), 1);
    // Synthesizer, Sol Ring, Fireshrieker and the Construct itself.
    let row = observed(&s, constructs[0]);
    assert_eq!((row.power, row.toughness), (4, 4));
}

/// An artifact cast with {X} has mana value 0 for X on the battlefield, so it
/// never meets Simulacrum Synthesizer's mana-value-3 threshold (CR 202.3e).
#[test]
fn simulacrum_synthesizer_reads_x_as_zero_for_an_artifact_cast_with_x() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&["Simulacrum Synthesizer", "Marketback Walker"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.force_permanent_on_battlefield(0, "Simulacrum Synthesizer");
    s.set_player_mana_pool(0, "8");
    cast(&mut s, "Marketback Walker");
    choose_mode(&mut s, 3);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Marketback Walker").len(),
        1
    );
    assert!(s
        .battlefield_permanents_named(0, "Construct Token")
        .is_empty());
}
/// Generous Plunderer's attack deals damage equal to the artifacts the
/// defending player controls.
#[test]
fn generous_plunderer_deals_damage_for_each_artifact_the_defender_controls() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&["Generous Plunderer", "Sol Ring"]);
    let plunderer = s.force_permanent_on_battlefield(0, "Generous Plunderer");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    s.force_permanent_on_battlefield(1, "Sol Ring");
    clear_summoning_sickness(&mut s, plunderer);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, plunderer);
    settle(&mut s);
    s.assert_life(1, 18);
}

/// Generous Plunderer ruling: no target is chosen when the first ability
/// triggers; creating the Treasure puts a separate reflexive ability on the
/// stack, targeted as it is put there, which the opponent may respond to.
#[test]
fn generous_plunderer_reflexive_trigger_targets_as_it_is_put_on_the_stack() {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{
        agent::action::ActionSpaceKind,
        flow::turn::StepKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_setup(&["Generous Plunderer"]);
    s.force_permanent_on_battlefield(0, "Generous Plunderer");
    s.advance_to_active_step(0, StepKind::Upkeep);
    // The triggered ability is on the stack without a target prompt.
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    s.step_action(0);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    // The reflexive ability is now its own stack object; the opponent has no Treasure yet.
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert!(s
        .battlefield_permanents_named(1, "Treasure Token")
        .is_empty());
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    s.pass_priority();
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Treasure Token").len(), 1);
}

/// Legion Extruder: two damage on entering, and a Golem for another artifact.
mod legion_extruder {
    use crate::support::{
        game::five_color_setup,
        inspect::{can_activate, permanent_named},
        play::{activate, enter_until_target, settle, target_opponent},
    };

    #[test]
    fn entering_deals_two_damage_to_any_target() {
        let mut s = five_color_setup(&["Legion Extruder"]);
        enter_until_target(&mut s, "Legion Extruder");
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 18);
    }

    #[test]
    fn cannot_sacrifice_itself_but_can_sacrifice_another_artifact() {
        let mut s = five_color_setup(&["Legion Extruder", "Sol Ring"]);
        enter_until_target(&mut s, "Legion Extruder");
        target_opponent(&mut s);
        settle(&mut s);
        let extruder = permanent_named(&s, "Legion Extruder");
        assert!(!can_activate(&s, extruder));
        s.force_permanent_on_battlefield(0, "Sol Ring");
        activate(&mut s, extruder, 0);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Golem Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    }
}

/// Nexus of Becoming draws, then exiles an artifact or creature card from
/// hand and makes a 3/3 Golem artifact creature copy of it.
#[test]
fn nexus_of_becoming_copies_an_exiled_hand_card_as_a_golem() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{observed, zone_of},
        play::{resolve_everything, select_card},
    };
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Nexus of Becoming", "Sol Ring", "Forest"]);
    s.force_permanent_on_battlefield(0, "Nexus of Becoming");
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    for _ in 0..8 {
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty()
            {
                break;
            }
            crate::support::play::resolve_top(&mut s);
        } else {
            select_card(&mut s, ring);
        }
    }
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, ring), Some(ZoneType::Exile));
    let [token] = s.battlefield_permanents_named(0, "Sol Ring")[..] else {
        panic!("one Sol Ring token");
    };
    let row = observed(&s, token);
    assert_eq!((row.power, row.toughness), (3, 3));
}

/// Vaultborn Tyrant gains 3 and draws for itself and for another creature with
/// power 4 or greater, and its token copy (an artifact) does not copy again.
#[test]
fn vaultborn_tyrant_triggers_on_big_creatures_and_leaves_one_artifact_copy() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{enter_and_settle, resolve_everything},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Vaultborn Tyrant", "Gray Ogre", "Craw Wurm"]);
    let life = s.game().state.players[0].life;
    enter_and_settle(&mut s, "Vaultborn Tyrant");
    s.assert_life(0, life + 3);
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(0, life + 3);
    enter_and_settle(&mut s, "Craw Wurm");
    s.assert_life(0, life + 6);

    let [tyrant] = s.battlefield_permanents_named(0, "Vaultborn Tyrant")[..] else {
        panic!("one Tyrant");
    };
    let card = card_of(&s, tyrant);
    crate::support::game::move_card(&mut s, card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    let tokens = s.battlefield_permanents_named(0, "Vaultborn Tyrant");
    assert_eq!(tokens.len(), 1);
    let token = s.game().characteristics(tokens[0]);
    assert!(token.types.is_artifact() && token.types.is_creature());
    // The token entering triggers its own enter ability.
    s.assert_life(0, life + 9);
    let token_card = card_of(&s, tokens[0]);
    crate::support::game::move_card(&mut s, token_card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Vaultborn Tyrant")
        .is_empty());
}

/// Drive Nexus of Becoming's beginning-of-combat trigger, exiling `card` from
/// player 0's hand, and settle the token it makes.
fn nexus_exile(
    s: &mut crate::support::game::Scenario,
    card: managym::state::game_object::ObjectId,
) {
    use crate::support::play::{resolve_everything, resolve_top, select_card};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    for _ in 0..8 {
        if s.action_space().kind == ActionSpaceKind::Priority {
            if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty()
            {
                break;
            }
            resolve_top(s);
        } else {
            select_card(s, card);
        }
    }
    resolve_everything(s);
}

/// Ruling: the token's enters-the-battlefield abilities trigger, and its
/// "enters with" replacement applies (CR 707.2, 614.12).
#[test]
fn nexus_of_becoming_token_copy_triggers_and_applies_enter_abilities() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::counters,
    };

    let mut s = five_color_setup(&["Nexus of Becoming", "Vaultborn Tyrant", "Walking Ballista"]);
    s.force_permanent_on_battlefield(0, "Nexus of Becoming");
    let tyrant = force_new_card_in_hand(&mut s, 0, "Vaultborn Tyrant");
    let life = s.game().state.players[0].life;
    nexus_exile(&mut s, tyrant);
    s.assert_life(0, life + 3);
    let [token] = s.battlefield_permanents_named(0, "Vaultborn Tyrant")[..] else {
        panic!("one Tyrant token");
    };
    assert_eq!(counters(&s, token), 0);
}

/// Ruling: X is 0 for the copy of an exiled card with {X} in its mana cost, so
/// Walking Ballista enters with no counters and survives only as a 3/3.
#[test]
fn nexus_of_becoming_copies_an_exiled_x_card_with_x_zero() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{counters, observed},
    };

    let mut s = five_color_setup(&["Nexus of Becoming", "Walking Ballista"]);
    s.force_permanent_on_battlefield(0, "Nexus of Becoming");
    let ballista = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    nexus_exile(&mut s, ballista);
    let [token] = s.battlefield_permanents_named(0, "Walking Ballista")[..] else {
        panic!("one Ballista token");
    };
    assert_eq!(counters(&s, token), 0);
    let row = observed(&s, token);
    assert_eq!((row.power, row.toughness), (3, 3));
}

/// Ruling: apart from the listed exceptions the token copies exactly the
/// printed card: Vaultborn Tyrant keeps trample and its Dinosaur type but is
/// a 3/3 Golem artifact creature.
#[test]
fn nexus_of_becoming_token_has_printed_abilities_plus_listed_exceptions() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{keywords, observed},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Nexus of Becoming", "Vaultborn Tyrant"]);
    s.force_permanent_on_battlefield(0, "Nexus of Becoming");
    let tyrant = force_new_card_in_hand(&mut s, 0, "Vaultborn Tyrant");
    nexus_exile(&mut s, tyrant);
    let [token] = s.battlefield_permanents_named(0, "Vaultborn Tyrant")[..] else {
        panic!("one Tyrant token");
    };
    let characteristics = s.game().characteristics(token);
    assert!(characteristics.types.is_artifact() && characteristics.types.is_creature());
    assert!(keywords(&s, token).has(Keyword::Trample));
    let row = observed(&s, token);
    assert_eq!((row.power, row.toughness), (3, 3));
}

/// Ruling: power is read as the creature enters, so replacement effects count:
/// a kicked Gnarlid Colony (2/2 entering with two +1/+1 counters) and a Clone
/// entering as a 6/2 Craw Wurm trigger Vaultborn Tyrant; an unkicked Colony
/// does not.
#[test]
fn vaultborn_tyrant_reads_power_after_enter_replacements() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::{cast_card, cast_clone_as, choose, settle, spend_colorless},
    };
    use managym::agent::action::Action;

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Vaultborn Tyrant", "Gnarlid Colony"]);
        s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
        let life = s.game().state.players[0].life;
        let card = move_to_hand(&mut s, "Gnarlid Colony");
        cast_card(&mut s, card);
        if kicked {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        } else {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        spend_colorless(&mut s);
        settle(&mut s);
        s.assert_life(0, if kicked { life + 3 } else { life });
    }

    let mut s = five_color_setup(&["Vaultborn Tyrant", "Craw Wurm", "Clone"]);
    s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
    let wurm = s.force_permanent_on_battlefield(0, "Craw Wurm");
    let life = s.game().state.players[0].life;
    cast_clone_as(&mut s, wurm);
    s.assert_life(0, life + 3);
}

/// Ruling: once the trigger is on the stack, losing the creature does not stop
/// the life gain and draw.
#[test]
fn vaultborn_tyrant_trigger_resolves_after_the_creature_leaves() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{hand, library_card},
        play::{pass_until, resolve_everything},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Vaultborn Tyrant", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
    let life = s.game().state.players[0].life;
    let hand_size = hand(&s, 0).len();
    let wurm = library_card(&s, 0, "Craw Wurm");
    move_card(&mut s, wurm, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::Priority);
    if !s.game().state.pending_triggers.is_empty() {
        s.pass_priority();
    }
    assert!(!s.game().state.stack_objects.is_empty(), "trigger waits");
    let on_battlefield = crate::support::inspect::now(&s, wurm);
    move_card(&mut s, on_battlefield, ZoneType::Graveyard);
    resolve_everything(&mut s);
    s.assert_life(0, life + 3);
    assert_eq!(hand(&s, 0).len(), hand_size + 1);
}

/// Ruling: the dies-token copies only copiable values: a Tyrant with a
/// +1/+1 counter returns as a plain 6/6 with none, and a Clone copying Tyrant
/// leaves a token named Vaultborn Tyrant, not Clone.
#[test]
fn vaultborn_tyrant_token_copies_printed_values_and_what_it_copied() {
    use crate::support::{
        game::{five_color_setup, move_card, set_counters},
        inspect::{card_of, counters, observed},
        play::{cast_clone_as, resolve_everything},
    };
    use managym::state::{permanent::CounterKind, zone::ZoneType};

    let mut s = five_color_setup(&["Vaultborn Tyrant", "Clone"]);
    let tyrant = s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
    set_counters(&mut s, tyrant, CounterKind::PlusOnePlusOne, 1);
    assert_eq!(observed(&s, tyrant).power, 7);
    let card = card_of(&s, tyrant);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    let [token] = s.battlefield_permanents_named(0, "Vaultborn Tyrant")[..] else {
        panic!("one token");
    };
    assert_eq!(counters(&s, token), 0);
    assert_eq!(observed(&s, token).power, 6);

    let mut s = five_color_setup(&["Vaultborn Tyrant", "Clone"]);
    let tyrant = s.force_permanent_on_battlefield(0, "Vaultborn Tyrant");
    let clone = cast_clone_as(&mut s, tyrant);
    let clone = crate::support::inspect::permanent_of(&s, clone).expect("clone entered");
    let card = card_of(&s, clone);
    move_card(&mut s, card, ZoneType::Graveyard);
    resolve_everything(&mut s);
    assert!(s.battlefield_permanents_named(0, "Clone").is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Vaultborn Tyrant").len(),
        2
    );
}

mod bristlebud_farmer {
    use crate::support::{game::five_color_setup, play::enter_and_settle};

    #[test]
    fn entering_creates_two_food_tokens() {
        let mut s = five_color_setup(&["Bristlebud Farmer"]);
        enter_and_settle(&mut s, "Bristlebud Farmer");
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
    }

    fn attacking_farmer() -> crate::support::game::Scenario {
        use crate::support::{
            game::{clear_summoning_sickness, pin_top},
            play::{attack_with, pass_until},
        };
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup(&[
            "Bristlebud Farmer",
            "Lightning Bolt",
            "Gray Ogre",
            "Llanowar Elves",
        ]);
        enter_and_settle(&mut s, "Bristlebud Farmer");
        let farmer = s.battlefield_permanents_named(0, "Bristlebud Farmer")[0];
        clear_summoning_sickness(&mut s, farmer);
        pin_top(&mut s, &["Lightning Bolt", "Gray Ogre", "Llanowar Elves"]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
        attack_with(&mut s, farmer);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        s
    }

    /// Sacrificing a Food mills three; only permanent cards among them may go
    /// to hand, so the instant is never offered.
    #[test]
    fn attacking_sacrifices_a_food_to_mill_three_and_take_a_permanent() {
        use crate::support::{
            inspect::hand,
            play::{choose, select_card, settle},
        };
        use managym::{
            agent::action::{Action, ActionSpaceKind},
            state::zone::ZoneType,
        };
        let mut s = attacking_farmer();
        let library = s.zone_size(0, ZoneType::Library);
        let cards = hand(&s, 0).len();
        // The sacrifice is chosen by selecting the (single, folded) Food.
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        let mut names: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::SelectCard { object, .. } => Some(s.game().state[*object].name.to_string()),
                _ => None,
            })
            .collect();
        names.sort();
        assert_eq!(names, ["Gray Ogre", "Llanowar Elves"]);
        let ogre = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                Action::SelectCard { object, .. }
                    if s.game().state[*object].name == "Gray Ogre" =>
                {
                    Some(*object)
                }
                _ => None,
            })
            .unwrap();
        select_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
        assert_eq!(hand(&s, 0).len(), cards + 1);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
    }

    /// Declining the sacrifice keeps the Food and mills nothing.
    #[test]
    fn declining_the_sacrifice_mills_nothing() {
        use crate::support::play::{choose, settle};
        use managym::{agent::action::Action, state::zone::ZoneType};
        let mut s = attacking_farmer();
        let library = s.zone_size(0, ZoneType::Library);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 2);
        assert_eq!(s.zone_size(0, ZoneType::Library), library);
    }
}

/// Harvester of Misery's enter trigger gives every other creature -2/-2 until
/// end of turn, and only those already on the battlefield (CR 611.2c).
#[test]
fn harvester_of_misery_shrinks_only_creatures_already_present() {
    use crate::support::{
        game::five_color_setup,
        inspect::{observed, permanent_of},
        play::{enter_and_settle, play_and_settle},
    };

    let mut s = five_color_setup(&["Harvester of Misery", "Gray Ogre", "Hill Giant"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let harvester = play_and_settle(&mut s, "Harvester of Misery");
    assert!(s.game().state.permanents[ogre].is_none(), "2/2 dies");
    let row = observed(&s, giant);
    assert_eq!((row.power, row.toughness), (1, 1));
    let row = observed(&s, permanent_of(&s, harvester).unwrap());
    assert_eq!((row.power, row.toughness), (5, 4));
    let later = enter_and_settle(&mut s, "Gray Ogre");
    let row = observed(&s, permanent_of(&s, later).unwrap());
    assert_eq!(
        (row.power, row.toughness),
        (2, 2),
        "entered after the trigger"
    );
}

#[test]
fn harvester_of_misery_discards_itself_from_hand_for_minus_two() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::{observed, zone_of},
        play::{activate_card, settle},
    };
    use managym::state::{game_object::Target, player::ManaPayment, zone::ZoneType};

    let mut s = five_color_unfunded_setup(&["Harvester of Misery", "Hill Giant"]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Harvester of Misery");
    s.set_player_mana_pool(0, "1B");
    activate_card(&mut s, card, 0);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    let row = observed(&s, giant);
    assert_eq!((row.power, row.toughness), (1, 1));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Sandstorm Salvager makes a Golem, and its ability pumps and tramples only
/// creature tokens you control.
#[test]
fn sandstorm_salvager_counters_only_your_creature_tokens() {
    use crate::support::{
        game::{
            clear_summoning_sickness, enter_battlefield, five_color_setup, put_onto_battlefield,
        },
        inspect::counters,
        play::{activate, resolve_everything},
    };
    use managym::state::card::Keyword;

    let mut s = five_color_setup(&["Sandstorm Salvager", "Gray Ogre"]);
    let salvager = enter_battlefield(&mut s, "Sandstorm Salvager");
    resolve_everything(&mut s);
    let golem = s.battlefield_permanents_named(0, "Golem Token")[0];
    let ogre = put_onto_battlefield(&mut s, 0, "Gray Ogre");
    clear_summoning_sickness(&mut s, salvager);
    activate(&mut s, salvager, 0);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, golem), 1);
    assert_eq!(counters(&s, ogre), 0);
    assert_eq!(counters(&s, salvager), 0);
    assert_eq!(s.game().characteristics(golem).pt(), (4, 4));
    assert!(s
        .game()
        .characteristics(golem)
        .keywords
        .has(Keyword::Trample));
    assert!(!s
        .game()
        .characteristics(ogre)
        .keywords
        .has(Keyword::Trample));
}

/// A creature token that can't have counters put on it still gains trample
/// from Sandstorm Salvager (ruling: it is unaffected only by the counter).
#[test]
fn sandstorm_salvager_counterless_token_still_gains_trample() {
    use crate::support::{
        game::{
            clear_summoning_sickness, enter_battlefield, five_color_setup, force_new_card_in_hand,
        },
        inspect::counters,
        play::{activate, cast_card, resolve_everything},
    };
    use managym::state::{card::Keyword, game_object::Target};

    let mut s = five_color_setup(&["Sandstorm Salvager", "Blossombind"]);
    let salvager = enter_battlefield(&mut s, "Sandstorm Salvager");
    resolve_everything(&mut s);
    let golem = s.battlefield_permanents_named(0, "Golem Token")[0];
    let aura = force_new_card_in_hand(&mut s, 0, "Blossombind");
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(golem)));
    resolve_everything(&mut s);
    clear_summoning_sickness(&mut s, salvager);
    activate(&mut s, salvager, 0);
    resolve_everything(&mut s);
    assert_eq!(counters(&s, golem), 0);
    assert!(s
        .game()
        .characteristics(golem)
        .keywords
        .has(Keyword::Trample));
}

/// Collector's Cage hides one of the top five cards and lets its controller
/// play it free only with three creatures of different powers (CR 702.75).
#[test]
fn collectors_cage_plays_the_hidden_card_only_with_three_different_powers() {
    use crate::support::{
        game::{five_color_setup, move_card, pin_top},
        inspect::{library_card, now, zone_of},
        play::{activate, pass_until, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::zone::ZoneType,
    };
    for (others, free) in [
        (["Serra Angel", "Craw Wurm"], true),
        (["Gray Ogre", "Gray Ogre"], false),
    ] {
        let mut s = five_color_setup(&[
            "Collector's Cage",
            "Lightning Bolt",
            "Gray Ogre",
            "Craw Wurm",
            "Serra Angel",
        ]);
        let top = pin_top(
            &mut s,
            &["Lightning Bolt", "Forest", "Forest", "Forest", "Forest"],
        );
        let entered = library_card(&s, 0, "Collector's Cage");
        move_card(&mut s, entered, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, top[0]);
        settle(&mut s);
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
        let cage = crate::support::inspect::permanent_of(&s, now(&s, entered)).expect("entered");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        for name in others {
            s.force_permanent_on_battlefield(0, name);
        }
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "RR");
        activate(&mut s, cage, 0);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::ChooseTarget { .. }));
        spend_colorless(&mut s);
        let _ = ogre;
        resolve_top(&mut s);
        let exiled = now(&s, top[0]);
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == exiled));
        assert_eq!(
            offered,
            free,
            "powers {others:?}: {:?}",
            s.action_space().actions
        );
    }
}

/// Collector's Cage rulings 2024-04-12 (CR 702.75a): the unchosen cards go to
/// the library bottom; the free-play condition is checked as the ability
/// resolves, after its +1/+1 counter, and the controller chooses then.
#[test]
fn collectors_cage_counts_powers_after_its_counter_and_bottoms_the_rest() {
    use crate::support::{
        game::{five_color_setup, move_card, pin_top},
        inspect::{library, library_card, now, zone_of},
        play::{activate, pass_until, resolve_top, select_card, settle, spend_colorless},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::Target, zone::ZoneType},
    };
    let mut s = five_color_setup(&[
        "Collector's Cage",
        "Lightning Bolt",
        "Gray Ogre",
        "Serra Angel",
    ]);
    let top = pin_top(
        &mut s,
        &["Lightning Bolt", "Forest", "Forest", "Forest", "Forest"],
    );
    let entered = library_card(&s, 0, "Collector's Cage");
    move_card(&mut s, entered, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[0]);
    settle(&mut s);
    let bottom: Vec<_> = library(&s, 0).into_iter().take(4).collect();
    for forest in &top[1..] {
        assert!(bottom.contains(&now(&s, *forest)));
    }
    let cage = crate::support::inspect::permanent_of(&s, now(&s, entered)).expect("entered");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.force_permanent_on_battlefield(0, "Serra Angel");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "RR");
    activate(&mut s, cage, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    let exiled = now(&s, top[0]);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == exiled)));
}

mod hostile_investigator {
    //! Discarding by either player investigates once, at most once each turn.
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast, enter_until_target, settle},
    };
    use managym::state::{
        game_object::{PlayerId, Target},
        player::ManaPayment,
        zone::ZoneType,
    };

    fn enter_with_opponent_holding(cards: &[&str]) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Hostile Investigator", "Duress", "Gray Ogre", "Shock"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        for name in cards {
            force_new_card_in_hand(&mut s, 1, name);
        }
        enter_until_target(&mut s, "Hostile Investigator");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s
    }

    #[test]
    fn its_own_enters_discard_investigates() {
        let s = enter_with_opponent_holding(&["Gray Ogre"]);
        assert_eq!(s.zone_size(1, ZoneType::Hand), 0);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    #[test]
    fn a_second_discard_the_same_turn_makes_no_second_clue() {
        let mut s = enter_with_opponent_holding(&["Gray Ogre", "Shock"]);
        s.set_player_mana_pool(0, "B");
        cast(&mut s, "Duress");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        assert_eq!(
            s.zone_size(1, ZoneType::Hand),
            0,
            "both cards were discarded"
        );
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }
}

mod oltec_matterweaver {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, pay_rest, resolve_top, settle},
    };

    fn cast_creature(s: &mut crate::support::game::Scenario, mode: usize) {
        cast(s, "Gray Ogre");
        pay_rest(s);
        choose_mode(s, mode);
        settle(s);
    }

    /// Mode one makes a Gnome; mode two copies an artifact token, so the second
    /// creature spell doubles the Gnome.
    #[test]
    fn makes_a_gnome_then_copies_it() {
        let mut s = five_color_setup(&["Oltec Matterweaver", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Oltec Matterweaver");
        cast_creature(&mut s, 0);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
        cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        choose_mode(&mut s, 1);
        let gnome = s.battlefield_permanents_named(0, "Gnome Token")[0];
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(gnome)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 2);
    }

    /// The copy has the token's original characteristics, not its counters.
    #[test]
    fn the_copy_does_not_inherit_counters() {
        use crate::support::{game::set_counters, inspect::counters_of};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Oltec Matterweaver", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Oltec Matterweaver");
        cast_creature(&mut s, 0);
        let gnome = s.battlefield_permanents_named(0, "Gnome Token")[0];
        set_counters(&mut s, gnome, CounterKind::PlusOnePlusOne, 2);
        cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(gnome)));
        settle(&mut s);
        let gnomes = s.battlefield_permanents_named(0, "Gnome Token");
        assert_eq!(gnomes.len(), 2);
        let copy = *gnomes.iter().find(|id| **id != gnome).unwrap();
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        assert_eq!(s.game().characteristics(copy).pt(), (1, 1));
        assert_eq!(counters_of(&s, gnome, CounterKind::PlusOnePlusOne), 2);
    }

    /// Make a Nexus of Becoming token copy of `name` for player 0, then move to
    /// the second main phase with Oltec Matterweaver ready to copy it.
    fn nexus_token(
        names: &[&str],
        name: &str,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        use crate::support::play::{resolve_everything, resolve_top};
        use crate::support::{game::force_new_card_in_hand, play::select_card};
        use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

        let mut s = five_color_setup(names);
        s.force_permanent_on_battlefield(0, "Nexus of Becoming");
        s.force_permanent_on_battlefield(0, "Oltec Matterweaver");
        let card = force_new_card_in_hand(&mut s, 0, name);
        s.advance_to_active_step(0, StepKind::BeginningOfCombat);
        for _ in 0..8 {
            if s.action_space().kind == ActionSpaceKind::Priority {
                if s.game().state.stack_objects.is_empty()
                    && s.game().state.pending_triggers.is_empty()
                {
                    break;
                }
                resolve_top(&mut s);
            } else {
                select_card(&mut s, card);
            }
        }
        resolve_everything(&mut s);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        let token = s.battlefield_permanents_named(0, name)[0];
        (s, token)
    }

    fn copy_with_ogre(
        s: &mut crate::support::game::Scenario,
        token: managym::state::game_object::PermanentId,
    ) {
        s.force_card_in_hand(0, "Gray Ogre");
        cast(s, "Gray Ogre");
        pay_rest(s);
        choose_mode(s, 1);
        assert!(s.choose_target(managym::state::game_object::Target::Permanent(token)));
        settle(s);
    }

    /// Ruling: the copied token's enters-the-battlefield abilities trigger for
    /// the new token (Vaultborn Tyrant gains 3 life when the copy enters).
    #[test]
    fn copy_of_token_triggers_its_enters_abilities() {
        let (mut s, token) = nexus_token(
            &[
                "Nexus of Becoming",
                "Oltec Matterweaver",
                "Vaultborn Tyrant",
                "Gray Ogre",
            ],
            "Vaultborn Tyrant",
        );
        let life = s.game().state.players[0].life;
        copy_with_ogre(&mut s, token);
        assert_eq!(
            s.battlefield_permanents_named(0, "Vaultborn Tyrant").len(),
            2
        );
        s.assert_life(0, life + 3);
    }

    /// Ruling: copying a token that is itself a copy yields whatever that
    /// token copied, so a copy of the Nexus Tyrant token is a Tyrant again.
    #[test]
    fn copy_of_a_copy_token_is_what_it_copied() {
        let (mut s, token) = nexus_token(
            &[
                "Nexus of Becoming",
                "Oltec Matterweaver",
                "Vaultborn Tyrant",
                "Gray Ogre",
            ],
            "Vaultborn Tyrant",
        );
        copy_with_ogre(&mut s, token);
        let tokens = s.battlefield_permanents_named(0, "Vaultborn Tyrant");
        assert_eq!(tokens.len(), 2);
        for id in tokens {
            assert_eq!(s.game().characteristics(id).pt(), (3, 3));
        }
    }

    /// Ruling: a copied token with {X} in its cost has X = 0, so the Walking
    /// Ballista copy enters with no counters.
    #[test]
    fn copy_of_x_cost_token_has_x_zero() {
        use crate::support::inspect::counters;
        let (mut s, token) = nexus_token(
            &[
                "Nexus of Becoming",
                "Oltec Matterweaver",
                "Walking Ballista",
                "Gray Ogre",
            ],
            "Walking Ballista",
        );
        copy_with_ogre(&mut s, token);
        let tokens = s.battlefield_permanents_named(0, "Walking Ballista");
        assert_eq!(tokens.len(), 2);
        for id in tokens {
            assert_eq!(counters(&s, id), 0);
        }
    }

    /// The trigger resolves before the cast creature spell does.
    #[test]
    fn trigger_resolves_before_the_spell() {
        let mut s = five_color_setup(&["Oltec Matterweaver", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Oltec Matterweaver");
        cast(&mut s, "Gray Ogre");
        pay_rest(&mut s);
        choose_mode(&mut s, 0);
        resolve_top(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gnome Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }
}

/// Ancient Cornucopia gains 1 life per color of a cast colored spell, at most
/// once per turn: declining leaves the trigger available, accepting spends it.
#[test]
fn ancient_cornucopia_gains_life_once_each_turn_when_accepted() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest, target_opponent},
    };

    let mut s = five_color_setup(&["Ancient Cornucopia", "Lightning Bolt", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Ancient Cornucopia");
    for (accept, expected) in [(false, 20), (true, 21), (true, 21)] {
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        target_opponent(&mut s);
        pay_rest(&mut s);
        for _ in 0..40 {
            let space = s.action_space();
            if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty()
            {
                break;
            }
            if space.kind == managym::agent::action::ActionSpaceKind::PayOrNot {
                crate::support::play::pay_or_decline(&mut s, accept);
            } else {
                s.pass_priority();
            }
        }
        s.assert_life(0, expected);
    }
    let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
    cast_card(&mut s, ring);
    crate::support::play::settle(&mut s);
    s.assert_life(0, 21);
}

/// Ancient Cornucopia counts a spell's colors (not symbols), resolves before
/// the spell, and still gains life when the spell is countered (CR 603.4,
/// last known information).
#[test]
fn ancient_cornucopia_counts_colors_and_gains_even_if_the_spell_is_countered() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::top_spell,
        play::{cast_card, pay_rest},
    };
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&[
        "Ancient Cornucopia",
        "Terminate",
        "Gray Ogre",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cornucopia");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let helix = force_new_card_in_hand(&mut s, 0, "Terminate");
    cast_card(&mut s, helix);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    let helix = top_spell(&s).object;
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(helix)));
    pay_rest(&mut s);
    for _ in 0..40 {
        if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty() {
            break;
        }
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::PayOrNot {
            crate::support::play::pay_or_decline(&mut s, true);
        } else {
            s.pass_priority();
        }
    }
    s.assert_life(0, 22);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Ancient Cornucopia counts colors, not colored mana symbols: a {U}{U}
/// spell is one color and gains 1 life.
#[test]
fn ancient_cornucopia_gains_one_life_for_a_monocolor_multi_pip_spell() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, pay_rest},
    };

    let mut s = five_color_unfunded_setup(&["Ancient Cornucopia", "Lord of Atlantis"]);
    s.force_permanent_on_battlefield(0, "Ancient Cornucopia");
    s.set_player_mana_pool(0, "UU");
    let lord = force_new_card_in_hand(&mut s, 0, "Lord of Atlantis");
    cast_card(&mut s, lord);
    pay_rest(&mut s);
    for _ in 0..40 {
        if s.game().state.stack_objects.is_empty() && s.game().state.pending_triggers.is_empty() {
            break;
        }
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::PayOrNot {
            crate::support::play::pay_or_decline(&mut s, true);
        } else {
            s.pass_priority();
        }
    }
    s.assert_life(0, 21);
}

/// Lost Jitte: one charge counter per combat damage, spent for its three
/// modes — untap a land (even an untapped one), a creature that can't block,
/// or a +1/+1 counter on the equipped creature.
mod lost_jitte {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, set_counters, Scenario},
        inspect::{counters_of, tapped},
        play::{activate, attack_with, choose_mode, settle, tap},
    };
    use managym::{
        flow::turn::StepKind,
        state::{
            game_object::{AttachmentTarget, PermanentId, Target},
            permanent::CounterKind,
        },
    };

    fn equipped_setup() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup(&["Lost Jitte", "Gray Ogre", "Forest"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let jitte = s.force_permanent_on_battlefield(0, "Lost Jitte");
        let donor = crate::support::inspect::card_of(&s, ogre);
        s.game_mut().state.permanents[jitte]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        clear_summoning_sickness(&mut s, ogre);
        (s, jitte, ogre)
    }

    #[test]
    fn combat_damage_adds_one_charge_counter() {
        let (mut s, jitte, ogre) = equipped_setup();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        settle(&mut s);
        assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 1);
    }

    #[test]
    fn counter_mode_grows_the_equipped_creature() {
        let (mut s, jitte, ogre) = equipped_setup();
        set_counters(&mut s, jitte, CounterKind::Charge, 1);
        activate(&mut s, jitte, 0);
        choose_mode(&mut s, 2);
        settle(&mut s);
        assert_eq!(s.game().characteristics(ogre).pt(), (3, 3));
        assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 0);
    }

    #[test]
    fn untap_mode_untaps_a_tapped_land() {
        let (mut s, jitte, _ogre) = equipped_setup();
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        tap(&mut s, forest);
        set_counters(&mut s, jitte, CounterKind::Charge, 1);
        activate(&mut s, jitte, 0);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        assert!(!tapped(&s, forest));
    }

    /// Ruling 2024-04-12: the untap mode may target a land that is already
    /// untapped; the charge counter is still spent and the land stays untapped.
    #[test]
    fn lost_jitte_can_target_untapped_land() {
        let (mut s, jitte, _ogre) = equipped_setup();
        let forest = s.force_permanent_on_battlefield(0, "Forest");
        set_counters(&mut s, jitte, CounterKind::Charge, 1);
        activate(&mut s, jitte, 0);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::Permanent(forest)));
        settle(&mut s);
        assert!(!tapped(&s, forest));
        assert_eq!(counters_of(&s, jitte, CounterKind::Charge), 0);
    }

    /// Ruling 2024-04-12: targeting an already-declared blocker with the
    /// "can't block" mode does not remove it from combat, so the attacker
    /// stays blocked and trades with it instead of hitting the player.
    #[test]
    fn lost_jitte_cant_block_mode_leaves_a_declared_blocker_blocking() {
        use crate::support::play::{choose, pass_until};
        use managym::agent::action::{Action, ActionSpaceKind};
        let (mut s, jitte, ogre) = equipped_setup();
        let attacker = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        set_counters(&mut s, jitte, CounterKind::Charge, 1);
        s.advance_to_active_step(1, StepKind::DeclareAttackers);
        attack_with(&mut s, attacker);
        s.advance_to_active_step(1, StepKind::DeclareBlockers);
        choose(&mut s, |a| {
            matches!(a, Action::DeclareBlocker { blocker, attacker: Some(t), .. }
                if *blocker == ogre && *t == attacker)
        });
        pass_until(&mut s, ActionSpaceKind::Priority);
        if !s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == jitte))
        {
            s.pass_priority();
        }
        activate(&mut s, jitte, 0);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::EndOfCombat);
        s.assert_life(0, 20);
        assert!(s.game().state.permanents[attacker].is_none());
    }
}

/// Lotus Ring: the equipped creature gets +3/+3 and vigilance, and may tap
/// and sacrifice itself for three mana of one color; the Ring stays behind.
mod lotus_ring {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{cast, settle, tap_for_mana},
    };
    use managym::state::game_object::AttachmentTarget;

    #[test]
    fn equipped_creature_gets_size_and_sacrifices_for_three_mana() {
        let mut s = five_color_setup(&["Lotus Ring", "Gray Ogre", "Sol Ring"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let ring = s.force_permanent_on_battlefield(0, "Lotus Ring");
        let donor = card_of(&s, ogre);
        s.game_mut().state.permanents[ring]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        clear_summoning_sickness(&mut s, ogre);
        assert_eq!(s.game().characteristics(ogre).pt(), (5, 5));
        cast(&mut s, "Sol Ring");
        tap_for_mana(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert!(s.game().state.permanents[ogre].is_none());
        assert!(s.game().state.permanents[ring].is_some());
    }
}

/// Sword of Wealth and Power: +2/+2, a Treasure on combat damage to a player,
/// and a copy of the next instant or sorcery cast this turn.
mod sword_of_wealth_and_power {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::card_of,
        play::{attack_with, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::AttachmentTarget};

    #[test]
    fn combat_damage_to_a_player_makes_a_treasure() {
        let mut s = five_color_setup(&["Sword of Wealth and Power", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sword = s.force_permanent_on_battlefield(0, "Sword of Wealth and Power");
        let donor = card_of(&s, ogre);
        s.game_mut().state.permanents[sword]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        clear_summoning_sickness(&mut s, ogre);
        assert_eq!(s.game().characteristics(ogre).pt(), (4, 4));
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        settle(&mut s);
        s.assert_life(1, 16);
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// Ruling 2023-11-10: protection from instants and from sorceries stops
    /// both instant and sorcery spells from targeting the equipped creature.
    #[test]
    fn equipped_creature_cannot_be_targeted_by_instants_or_sorceries() {
        use crate::support::{game::move_to_hand, play::cast_card};
        use managym::state::game_object::{PlayerId, Target};
        let mut s = five_color_setup(&[
            "Sword of Wealth and Power",
            "Gray Ogre",
            "Lightning Bolt",
            "Flame Slash",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sword = s.force_permanent_on_battlefield(0, "Sword of Wealth and Power");
        let donor = card_of(&s, ogre);
        s.game_mut().state.permanents[sword]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "RR");
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, bolt);
        assert!(!s.choose_target(Target::Permanent(ogre)), "instant");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.set_player_mana_pool(0, "R");
        let slash = move_to_hand(&mut s, "Flame Slash");
        s.game_mut().scenario_refresh_priority().unwrap();
        // Its only legal target would be the protected creature.
        assert!(!crate::support::inspect::can_cast(&s, slash), "sorcery");
    }

    /// Ruling 2023-11-10: the copy is created on the stack, not cast, so
    /// "whenever you cast" triggers (Guttersnipe) see only the original spell.
    #[test]
    fn the_copy_is_not_cast() {
        use crate::support::{
            game::move_to_hand,
            inspect::has_action,
            play::{cast_card, choose, target_opponent},
        };
        use managym::agent::action::{Action, ActionSpaceKind};
        let mut s = five_color_setup(&[
            "Sword of Wealth and Power",
            "Gray Ogre",
            "Guttersnipe",
            "Lightning Bolt",
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sword = s.force_permanent_on_battlefield(0, "Sword of Wealth and Power");
        s.force_permanent_on_battlefield(0, "Guttersnipe");
        let donor = card_of(&s, ogre);
        s.game_mut().state.permanents[sword]
            .as_mut()
            .unwrap()
            .attached_to = Some(AttachmentTarget::Permanent(donor));
        clear_summoning_sickness(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, ogre);
        s.advance_to_active_step(0, StepKind::EndOfCombat);
        settle(&mut s);
        s.assert_life(1, 16);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.set_player_mana_pool(0, "R");
        let bolt = move_to_hand(&mut s, "Lightning Bolt");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, bolt);
        assert!(s.choose_target(managym::state::game_object::Target::Player(
            managym::state::game_object::PlayerId(1)
        )));
        for _ in 0..24 {
            if s.game().state.stack_objects.is_empty()
                && s.game().state.pending_triggers.is_empty()
                && s.game().state.suspended_decision.is_none()
            {
                break;
            }
            match s.action_space().kind {
                ActionSpaceKind::OrderTriggers => s.step_action(0),
                ActionSpaceKind::Priority => s.pass_priority(),
                ActionSpaceKind::PayOrNot => {
                    choose(&mut s, |a| matches!(a, Action::PayCost { .. }))
                }
                _ if has_action(&s, |a| matches!(a, Action::Decline { .. })) => {
                    choose(&mut s, |a| matches!(a, Action::Decline { .. }))
                }
                _ => target_opponent(&mut s),
            }
        }
        // Guttersnipe: 2 once for the cast Bolt; 3 each from Bolt and its copy.
        s.assert_life(1, 8);
    }
}

/// Worldwalker Helm: every artifact token you create arrives with an extra
/// Map; creature-only tokens do not.
mod worldwalker_helm {
    use crate::support::game::five_color_setup;
    use managym::state::game_object::PlayerId;

    #[test]
    fn artifact_token_creation_adds_a_map() {
        let mut s = five_color_setup(&["Worldwalker Helm"]);
        s.force_permanent_on_battlefield(0, "Worldwalker Helm");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }

    #[test]
    fn non_map_artifact_tokens_and_only_the_controllers_tokens_count() {
        let mut s = five_color_setup(&["Worldwalker Helm"]);
        s.force_permanent_on_battlefield(0, "Worldwalker Helm");
        s.game_mut()
            .create_token("token.clue", PlayerId(0))
            .unwrap();
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
        s.game_mut()
            .create_token("token.clue", PlayerId(1))
            .unwrap();
        assert_eq!(s.battlefield_permanents_named(1, "Clue Token").len(), 1);
        assert!(s.battlefield_permanents_named(1, "Map Token").is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Map Token").len(), 1);
    }

    /// Ruling 2023-11-10: the extra Map has only a Map's own abilities, not
    /// those of the token that prompted it.
    #[test]
    fn extra_map_has_none_of_the_other_tokens_abilities() {
        let mut s = five_color_setup(&["Worldwalker Helm"]);
        s.force_permanent_on_battlefield(0, "Worldwalker Helm");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        let extra = s.battlefield_permanents_named(0, "Map Token")[0];
        s.game_mut().create_token("token.map", PlayerId(1)).unwrap();
        let plain = s.battlefield_permanents_named(1, "Map Token")[0];
        let extra_abilities = s.game().characteristics(extra).activated_abilities.len();
        let plain_abilities = s.game().characteristics(plain).activated_abilities.len();
        assert_eq!(extra_abilities, plain_abilities);
    }
}

/// Molten Duplication: a hasty artifact copy that is sacrificed at the next
/// end step.
mod molten_duplication {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle},
    };
    use managym::{flow::turn::StepKind, state::game_object::Target};

    #[test]
    fn copy_is_an_artifact_with_haste_and_is_sacrificed_at_end_step() {
        let mut s = five_color_setup(&["Molten Duplication", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Molten Duplication");
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|p| **p != ogre).unwrap();
        let types = s.game().characteristics(copy).types;
        assert!(types
            .types
            .contains(&managym::state::card::CardType::Artifact));
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), [ogre]);
    }

    /// Ruling 2024-04-12: the copy takes printed characteristics only, not
    /// the original's tapped status.
    #[test]
    fn copy_does_not_copy_tapped_status() {
        let mut s = five_color_setup(&["Molten Duplication", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        s.game_mut().state.permanents[ring].as_mut().unwrap().tapped = true;
        let card = force_new_card_in_hand(&mut s, 0, "Molten Duplication");
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(ring)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Sol Ring");
        assert_eq!(copies.len(), 2);
        let copy = *copies.iter().find(|p| **p != ring).unwrap();
        assert!(!s.game().state.permanents[copy].as_ref().unwrap().tapped);
        assert!(s.game().state.permanents[ring].as_ref().unwrap().tapped);
    }

    /// Ruling 2024-04-12: copying a permanent that is itself a copy yields
    /// whatever that permanent copied.
    #[test]
    fn copy_of_a_copy_is_the_original_card() {
        let mut s = five_color_setup(&["Molten Duplication", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let first = force_new_card_in_hand(&mut s, 0, "Molten Duplication");
        cast_card(&mut s, first);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let copy = *s
            .battlefield_permanents_named(0, "Gray Ogre")
            .iter()
            .find(|p| **p != ogre)
            .unwrap();
        let second = force_new_card_in_hand(&mut s, 0, "Molten Duplication");
        cast_card(&mut s, second);
        assert!(s.choose_target(Target::Permanent(copy)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 3);
    }

    #[test]
    fn copying_a_token_copies_its_original_characteristics() {
        let mut s = five_color_setup(&["Molten Duplication"]);
        let clue = s
            .game_mut()
            .create_token("token.clue", managym::state::game_object::PlayerId(0))
            .unwrap();
        let _ = clue;
        let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
        let card = force_new_card_in_hand(&mut s, 0, "Molten Duplication");
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(clue)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 2);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token"), [clue]);
    }
}

/// Territory Forge: exiles an artifact or land when cast and borrows its
/// activated abilities.
mod territory_forge {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, settle, tap_for_mana},
    };
    use managym::state::game_object::Target;

    #[test]
    fn cast_exiles_a_target_and_copies_its_mana_ability() {
        let mut s = five_color_setup(&["Territory Forge", "Sol Ring", "Sol Ring"]);
        let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
        let card = force_new_card_in_hand(&mut s, 0, "Territory Forge");
        cast_card(&mut s, card);
        settle_to_trigger(&mut s);
        settle_to_target(&mut s, ring);
        assert!(s.battlefield_permanents_named(1, "Sol Ring").is_empty());
        let forge = s.battlefield_permanents_named(0, "Territory Forge")[0];
        s.game_mut().state.players[0].mana_pool = Default::default();
        crate::support::play::cast(&mut s, "Sol Ring");
        tap_for_mana(&mut s, forge);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert!(s.game().state.permanents[forge].as_ref().unwrap().tapped);
    }

    /// Ruling 2024-04-12: Territory Forge gains only activated abilities.
    #[test]
    fn gains_only_activated_abilities() {
        let mut s = five_color_setup(&["Territory Forge", "Lost Jitte", "Territory Forge"]);
        let plain = s.force_permanent_on_battlefield(0, "Territory Forge");
        let base = s.game().characteristics(plain);
        let (activated, triggered) = (
            base.activated_abilities.len(),
            base.triggered_abilities.len(),
        );
        let jitte = s.force_permanent_on_battlefield(1, "Lost Jitte");
        let card = force_new_card_in_hand(&mut s, 0, "Territory Forge");
        cast_card(&mut s, card);
        settle_to_trigger(&mut s);
        settle_to_target(&mut s, jitte);
        let forge = *s
            .battlefield_permanents_named(0, "Territory Forge")
            .iter()
            .find(|p| **p != plain)
            .unwrap();
        let after = s.game().characteristics(forge);
        assert!(after.activated_abilities.len() > activated);
        assert_eq!(after.triggered_abilities.len(), triggered);
    }

    fn settle_to_trigger(s: &mut crate::support::game::Scenario) {
        use crate::support::play::choose_mode;
        use managym::agent::action::ActionSpaceKind;
        while s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(s, 0);
        }
        s.pass_priority();
        s.pass_priority();
    }

    fn settle_to_target(
        s: &mut crate::support::game::Scenario,
        p: managym::state::game_object::PermanentId,
    ) {
        assert!(s.choose_target(Target::Permanent(p)));
        settle(s);
    }
}

/// Greed's Gambit: a big entry payoff, and a bigger bill when it leaves.
mod greeds_gambit {
    use crate::support::{game::five_color_setup, inspect::hand, play::enter_and_settle};

    #[test]
    fn entering_draws_gains_and_makes_three_bats() {
        let mut s = five_color_setup(&["Greed's Gambit"]);
        let before = hand(&s, 0).len();
        let life = s.life(0);
        enter_and_settle(&mut s, "Greed's Gambit");
        assert_eq!(s.battlefield_permanents_named(0, "Bat Token").len(), 3);
        assert_eq!(s.life(0), life + 6);
        assert_eq!(hand(&s, 0).len(), before + 3);
    }

    /// Text: at your end step you discard a card, lose 2 life and sacrifice a
    /// creature; the opponent's end step does nothing.
    #[test]
    fn your_end_step_discards_loses_two_and_sacrifices_a_creature() {
        use crate::support::play::settle;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Greed's Gambit", "Gray Ogre", "Lightning Bolt"]);
        s.force_permanent_on_battlefield(0, "Greed's Gambit");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_card_in_hand(0, "Lightning Bolt");
        let hand_before = hand(&s, 0).len();
        let life = s.life(0);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.life(0), life - 2);
        assert_eq!(hand(&s, 0).len(), hand_before - 1);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        s.advance_to_active_step(1, StepKind::End);
        settle(&mut s);
        assert_eq!(s.life(0), life - 2);
    }

    /// Discarding a same-named card from hand still leaves the battlefield
    /// copy as the one sacrificed.
    #[test]
    fn discarding_a_same_named_hand_card_still_sacrifices_the_permanent() {
        use crate::support::play::settle;
        use managym::flow::turn::StepKind;
        let mut s = five_color_setup(&["Greed's Gambit", "Gray Ogre", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Greed's Gambit");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        crate::support::game::force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let life = s.life(0);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.life(0), life - 2);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }

    /// Text: when it leaves, discard three, lose 6 and sacrifice three
    /// creatures; with fewer than three creatures, all of them are sacrificed.
    #[test]
    fn leaving_discards_three_loses_six_and_sacrifices_up_to_three_creatures() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{move_and_settle, settle},
        };
        use managym::state::zone::ZoneType;
        let mut s = five_color_setup(&[
            "Greed's Gambit",
            "Gray Ogre",
            "Gray Ogre",
            "Gray Ogre",
            "Lightning Bolt",
        ]);
        let gambit = s.force_permanent_on_battlefield(0, "Greed's Gambit");
        let object = s.game().state.permanents[gambit].as_ref().unwrap().object;
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        for _ in 0..2 {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        s.force_card_in_hand(0, "Lightning Bolt");
        let hand_before = hand(&s, 0).len();
        let life = s.life(0);
        move_and_settle(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(s.life(0), life - 6);
        assert_eq!(hand(&s, 0).len(), hand_before - 3);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    }
}

/// Tarnation Vista: enters tapped with a chosen color.
mod tarnation_vista {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::choose_mode,
    };
    use managym::agent::action::{Action, ActionSpaceKind};

    #[test]
    fn enters_tapped_after_choosing_a_color() {
        let mut s = five_color_setup(&["Tarnation Vista"]);
        let card = force_new_card_in_hand(&mut s, 0, "Tarnation Vista");
        s.game_mut().scenario_refresh_priority().unwrap();
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::PlayLand { object, .. } if *object == card))
            .unwrap();
        s.step_action(i);
        while s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(&mut s, 0);
        }
        let vista = s.battlefield_permanents_named(0, "Tarnation Vista")[0];
        assert!(s.game().state.permanents[vista].as_ref().unwrap().tapped);
    }

    /// CR 605.1a: the second ability is a mana ability; it resolves without
    /// the stack, one mana per color among monocolored permanents (at most five).
    #[test]
    fn colors_ability_is_a_stack_free_mana_ability() {
        use crate::support::play::activate;
        use managym::state::mana::Mana;
        let mut s = five_color_setup(&["Tarnation Vista", "Gray Ogre", "Sol Ring"]);
        let vista = s.force_permanent_on_battlefield(0, "Tarnation Vista");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Sol Ring");
        s.game_mut().mana_floats = [managym::state::player::ManaFloats::All; 2];
        s.set_player_mana_pool(0, "1");
        activate(&mut s, vista, 1);
        assert!(s.game().state.stack_objects.is_empty());
        s.step_action(0); // PayCost from the floating {1}
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
            crate::support::play::choose_mode(&mut s, 0);
        }
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.game().state.players[0].mana_pool, Mana::parse("R"));
    }

    /// CR 605.1a / ruling 2024-04-12: the color ability produces one mana per
    /// color among monocolored permanents, at most five.
    #[test]
    fn tarnation_vista_colors_ability_makes_at_most_five_mana() {
        use managym::state::mana::Mana;
        let mut s = five_color_setup(&[
            "Tarnation Vista",
            "Savannah Lions",
            "Wind Drake",
            "Vampire Nighthawk",
            "Gray Ogre",
            "Craw Wurm",
            "Llanowar Elves",
        ]);
        let vista = s.force_permanent_on_battlefield(0, "Tarnation Vista");
        for name in [
            "Savannah Lions",
            "Wind Drake",
            "Vampire Nighthawk",
            "Gray Ogre",
            "Craw Wurm",
            "Llanowar Elves",
            "Gray Ogre",
        ] {
            s.force_permanent_on_battlefield(0, name);
        }
        s.game_mut().mana_floats = [managym::state::player::ManaFloats::All; 2];
        s.set_player_mana_pool(0, "1");
        crate::support::play::activate(&mut s, vista, 1);
        s.step_action(0);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Modal {
            crate::support::play::choose_mode(&mut s, 0);
        }
        let pool = s.game().state.players[0].mana_pool.clone();
        assert_eq!(pool, Mana::parse("WURGB"));
    }
}

/// Fomori Vault: look at the top X cards (X = artifacts), keep one.
mod fomori_vault {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::hand,
        play::{activate, select_cost_cards, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn one_artifact_takes_the_top_card_and_discards_to_pay() {
        let mut s = five_color_setup(&["Fomori Vault", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Sol Ring");
        let vault = s.force_permanent_on_battlefield(0, "Fomori Vault");
        force_new_card_in_hand(&mut s, 0, "Sol Ring");
        let library = s.zone_size(0, ZoneType::Library);
        let cards = hand(&s, 0).len();
        activate(&mut s, vault, 1);
        select_cost_cards(&mut s);
        select_cost_cards(&mut s);
        settle(&mut s);
        // One card discarded as a cost, one taken from the single looked-at card.
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
        assert_eq!(hand(&s, 0).len(), cards);
    }
}

/// Loot, the Key to Everything: exile X cards at upkeep, X = card types among
/// other nonland permanents.
mod loot_the_key_to_everything {
    use crate::support::{game::five_color_setup, play::settle};
    use managym::{flow::turn::StepKind, state::zone::ZoneType};

    #[test]
    fn upkeep_exiles_one_card_per_other_nonland_type() {
        let mut s = five_color_setup(&["Loot, the Key to Everything", "Sol Ring", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Loot, the Key to Everything");
        s.force_permanent_on_battlefield(0, "Sol Ring");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Mountain");
        let library = s.zone_size(0, ZoneType::Library);
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        // Loot is excluded and the land is disregarded: artifact + creature = 2.
        assert_eq!(s.zone_size(0, ZoneType::Exile), 2);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
    }

    /// Ruling 2024-04-12: X is determined as the ability resolves, so a
    /// permanent that arrives while the trigger is on the stack counts.
    #[test]
    fn x_is_read_as_the_trigger_resolves() {
        use crate::support::play::resolve_top;
        let mut s = five_color_setup(&["Loot, the Key to Everything", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Loot, the Key to Everything");
        s.advance_to_active_step(0, StepKind::Upkeep);
        s.force_permanent_on_battlefield(0, "Sol Ring");
        resolve_top(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    /// Ruling 2024-04-12: exiled cards follow normal timing; an exiled land
    /// is not playable in the upkeep but is playable in the main phase.
    #[test]
    fn exiled_land_is_playable_only_in_a_main_phase() {
        use crate::support::{game::pin_library_top, inspect::can_play_land, play::resolve_top};
        let mut s = five_color_setup(&["Loot, the Key to Everything", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Loot, the Key to Everything");
        s.force_permanent_on_battlefield(0, "Sol Ring");
        let top = pin_library_top(&mut s, 0, &["Forest", "Forest"]);
        s.advance_to_active_step(0, StepKind::Upkeep);
        resolve_top(&mut s);
        assert_eq!(
            crate::support::inspect::zone_of(&s, top[0]),
            Some(ZoneType::Exile)
        );
        assert!(!can_play_land(&s, top[0]));
        s.advance_to_active_step(0, StepKind::Main);
        assert!(can_play_land(&s, top[0]));
    }
}

/// Omenpath Journey: exile up to five differently named lands, then put one
/// at random onto the battlefield at the end step.
mod omenpath_journey {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::library_card,
        play::{pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    #[test]
    fn exiles_distinct_lands_on_entering() {
        let mut s = five_color_setup(&["Omenpath Journey"]);
        let id = library_card(&s, 0, "Omenpath Journey");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let land = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                managym::agent::action::Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .unwrap();
        select_card(&mut s, land);
        settle(&mut s);
        let exiled = s.zone_size(0, ZoneType::Exile);
        assert!((1..=5).contains(&exiled));
    }

    /// Ruling 2024-04-12: you may exile only one land; the selection can end
    /// after the first pick.
    #[test]
    fn may_exile_only_one_land() {
        use managym::agent::action::Action;
        let mut s = five_color_setup(&["Omenpath Journey"]);
        let id = library_card(&s, 0, "Omenpath Journey");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let land = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .unwrap();
        select_card(&mut s, land);
        let done = s
            .action_space()
            .actions
            .iter()
            .position(|a| !matches!(a, Action::SelectCard { .. }))
            .expect("selection can stop after one land");
        s.step_action(done);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), 1);
    }

    #[test]
    fn end_step_puts_one_exiled_land_onto_battlefield_tapped() {
        let mut s = five_color_setup(&["Omenpath Journey"]);
        let id = library_card(&s, 0, "Omenpath Journey");
        move_card(&mut s, id, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        let land = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                managym::agent::action::Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .unwrap();
        select_card(&mut s, land);
        settle(&mut s);
        let exiled = s.zone_size(0, ZoneType::Exile);
        let battlefield = s.zone_size(0, ZoneType::Battlefield);
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Exile), exiled - 1);
        assert_eq!(s.zone_size(0, ZoneType::Battlefield), battlefield + 1);
    }
}

/// Transmutation Font: token of choice, or three artifact tokens with
/// different names (CR 201.2) for a tutor.
mod transmutation_font {
    use crate::support::{
        game::five_color_setup,
        play::{activate, offers_ability, select_cost_cards, settle},
    };
    use managym::state::player::ManaPayment;

    fn board(
        tokens: &[&str],
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_setup(&["Transmutation Font", "Sol Ring"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let font = s.force_permanent_on_battlefield(0, "Transmutation Font");
        for key in tokens {
            s.game_mut()
                .create_token(key, managym::state::game_object::PlayerId(0))
                .unwrap();
        }
        s.set_player_mana_pool(0, "3");
        (s, font)
    }

    fn fetch_sol_ring(s: &mut crate::support::game::Scenario) {
        use managym::agent::action::{Action, ActionSpaceKind};
        crate::support::play::pass_until(s, ActionSpaceKind::LookAndSelect);
        let card = s
            .action_space()
            .actions
            .iter()
            .find_map(|a| match a {
                Action::SelectCard { object, .. } => Some(*object),
                _ => None,
            })
            .unwrap();
        crate::support::play::select_card(s, card);
        settle(s);
    }

    #[test]
    fn three_different_names_sacrifice_to_fetch_an_artifact() {
        let (mut s, font) = board(&["token.blood", "token.clue", "token.food"]);
        assert!(offers_ability(&mut s, font, 1));
        activate(&mut s, font, 1);
        select_cost_cards(&mut s);
        fetch_sol_ring(&mut s);
        for name in ["Blood Token", "Clue Token", "Food Token"] {
            assert!(s.battlefield_permanents_named(0, name).is_empty(), "{name}");
        }
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
    }

    #[test]
    fn two_names_among_three_tokens_is_not_enough() {
        let (mut s, font) = board(&["token.clue", "token.clue", "token.food"]);
        assert!(!offers_ability(&mut s, font, 1));
    }

    #[test]
    fn a_duplicate_name_is_hidden_after_its_twin_is_chosen() {
        let (mut s, font) = board(&["token.clue", "token.clue", "token.blood", "token.food"]);
        assert!(offers_ability(&mut s, font, 1));
        activate(&mut s, font, 1);
        select_cost_cards(&mut s);
        fetch_sol_ring(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Sol Ring").len(), 1);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// A Treasure that must pay the last {1} cannot also be the third name:
    /// the two Clues share one name, leaving only Treasure and Food.
    #[test]
    fn a_treasure_paying_mana_cannot_also_be_a_distinct_sacrifice() {
        let (mut s, font) = board(&["token.treasure", "token.clue", "token.clue", "token.food"]);
        s.set_player_mana_pool(0, "2");
        assert!(!offers_ability(&mut s, font, 1));
    }

    #[test]
    fn a_spare_name_lets_a_treasure_pay_mana() {
        let (mut s, font) = board(&["token.treasure", "token.blood", "token.clue", "token.food"]);
        s.set_player_mana_pool(0, "2");
        assert!(offers_ability(&mut s, font, 1));
    }

    /// A Treasure the {1} still needs cannot be sacrificed as a name: with
    /// `{2}` in the pool, the first sacrifice choice never leaves the ability
    /// short of mana or of distinct names.
    #[test]
    fn a_needed_treasure_is_not_offered_as_the_first_sacrifice() {
        use managym::agent::action::Action;
        let (mut s, font) = board(&[
            "token.treasure",
            "token.clue",
            "token.blood",
            "token.clue",
            "token.food",
        ]);
        s.set_player_mana_pool(0, "2");
        let clues = s.battlefield_permanents_named(0, "Clue Token");
        // Distinguish the two legal picks even though they exclude the same name.
        s.game_mut().state.permanents[clues[1]]
            .as_mut()
            .unwrap()
            .tapped = true;
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, font, 1);
        let blood = s.battlefield_permanents_named(0, "Blood Token")[0];
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        let expected = [clues[0], blood, clues[1], food].map(|id| Action::SelectCard {
            player: managym::state::game_object::PlayerId(0),
            object: s.game().state.permanents[id].as_ref().unwrap().object,
        });
        assert_eq!(s.action_space().actions, expected);
    }

    /// Ruling: the tutor ability is sorcery-speed only.
    #[test]
    fn the_tutor_ability_is_not_offered_outside_a_main_phase() {
        let (mut s, font) = board(&["token.blood", "token.clue", "token.food"]);
        s.advance_to_active_step(0, managym::flow::turn::StepKind::End);
        assert!(!offers_ability(&mut s, font, 1));
    }

    /// Choosing a Clue creates the token; it does not "investigate" (CR 701.16a).
    #[test]
    fn choosing_a_clue_creates_it_without_investigating() {
        use crate::support::play::{choose_mode, pass_until};
        use managym::flow::event::GameEvent;
        let (mut s, font) = board(&[]);
        activate(&mut s, font, 0);
        pass_until(&mut s, managym::agent::action::ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Blood Token").is_empty());
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
        assert!(
            !s.game()
                .state
                .events
                .iter()
                .any(|e| matches!(e, GameEvent::Investigated { .. })),
            "a Clue created by Font's choice is not investigating"
        );
    }

    /// The first ability needs no other artifacts and makes a token of choice.
    #[test]
    fn the_first_ability_is_offered_with_no_tokens() {
        let (mut s, font) = board(&[]);
        assert!(offers_ability(&mut s, font, 0));
        assert!(!offers_ability(&mut s, font, 1));
    }
}

/// Esoteric Duplicator: pay {2} when you sacrifice another artifact and the
/// end step makes a token copy of what it last was (CR 603.7, 608.2h, 707.2).
mod esoteric_duplicator {
    use crate::support::{
        game::five_color_setup,
        play::{activate, choose, pass_until, settle},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::turn::StepKind,
        state::{game_object::PlayerId, player::ManaPayment},
    };

    fn sacrifice_clue(pool: &str) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Esoteric Duplicator"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Esoteric Duplicator");
        s.game_mut()
            .create_token("token.clue", PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, pool);
        let clue = s.battlefield_permanents_named(0, "Clue Token")[0];
        activate(&mut s, clue, 0);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        s
    }

    #[test]
    fn paying_two_copies_the_sacrificed_token_at_the_end_step() {
        let mut s = sacrifice_clue("4");
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    }

    /// Ruling 2024-04-12: the copy of an artifact with {X} in its cost has
    /// X = 0 (Engineered Explosives, so its sunburst copy enters with no
    /// charge counters).
    #[test]
    fn copy_of_an_x_cost_artifact_has_x_zero() {
        use crate::support::{inspect::counters_of, play::spend_colorless};
        use managym::state::permanent::CounterKind;
        let mut s = five_color_setup(&["Esoteric Duplicator", "Engineered Explosives"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.force_permanent_on_battlefield(0, "Esoteric Duplicator");
        let bomb = s.force_permanent_on_battlefield(0, "Engineered Explosives");
        crate::support::game::set_counters(&mut s, bomb, CounterKind::Charge, 3);
        s.set_player_mana_pool(0, "4");
        activate(&mut s, bomb, 0);
        spend_colorless(&mut s);
        pass_until(&mut s, ActionSpaceKind::PayOrNot);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Engineered Explosives")
            .is_empty());
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        let copies = s.battlefield_permanents_named(0, "Engineered Explosives");
        assert_eq!(copies.len(), 1);
        assert_eq!(counters_of(&s, copies[0], CounterKind::Charge), 0);
    }

    #[test]
    fn declining_the_payment_makes_no_copy() {
        let mut s = sacrifice_clue("4");
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    }
}

mod memory_vessel {
    use crate::support::{
        game::{five_color_setup, pin_library_top, Scenario},
        inspect::{can_cast, can_play_land, hand, now, zone_of},
        play::{activate, resolve_top, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{game_object::ObjectId, zone::ZoneType},
    };

    /// Player 0 has Memory Vessel on the battlefield in their main phase with
    /// seven known cards on top of each library and a Gray Ogre in hand.
    fn activated() -> (Scenario, Vec<ObjectId>, Vec<ObjectId>) {
        let mut s = five_color_setup(&[
            "Memory Vessel",
            "Forest",
            "Lightning Bolt",
            "Gray Ogre",
            "Faithless Looting",
        ]);
        s.force_permanent_on_battlefield(0, "Memory Vessel");
        s.force_card_in_hand(0, "Gray Ogre");
        s.force_card_in_hand(1, "Gray Ogre");
        let mine = pin_library_top(
            &mut s,
            0,
            &[
                "Forest",
                "Forest",
                "Lightning Bolt",
                "Lightning Bolt",
                "Lightning Bolt",
                "Gray Ogre",
                "Gray Ogre",
            ],
        );
        let theirs = pin_library_top(
            &mut s,
            1,
            &[
                "Forest",
                "Forest",
                "Lightning Bolt",
                "Lightning Bolt",
                "Lightning Bolt",
                "Gray Ogre",
                "Gray Ogre",
            ],
        );
        s.advance_to_active_step(0, StepKind::Main);
        let vessel = s.battlefield_permanents_named(0, "Memory Vessel")[0];
        activate(&mut s, vessel, 0);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        (s, mine, theirs)
    }

    /// Ruling: only the seven cards exiled from each library are playable,
    /// not Memory Vessel itself, which was exiled as a cost.
    #[test]
    fn memory_vessel_exiled_cost_card_is_not_playable() {
        let (s, mine, theirs) = activated();
        for card in mine.iter().chain(&theirs) {
            assert_eq!(zone_of(&s, *card), Some(ZoneType::Exile));
        }
        let grants = &s.game().state.cast_permissions.grants;
        assert_eq!(grants.len(), 14);
        let vessel = grants
            .iter()
            .any(|g| s.game().state[g.object].name == "Memory Vessel");
        assert!(!vessel);
    }

    /// Hand cards can't be played by either player; exiled cards follow
    /// normal timing (a land only in the owner's main phase).
    #[test]
    fn memory_vessel_exiled_cards_follow_normal_costs_and_timing() {
        let (mut s, mine, theirs) = activated();
        let ogre = hand(&s, 0)[0];
        let forest = crate::support::game::move_to_hand(&mut s, "Forest");
        assert!(!can_cast(&s, ogre));
        assert!(!can_play_land(&s, forest));
        assert!(can_play_land(&s, mine[0]));
        assert!(can_cast(&s, mine[2]));
        assert!(!can_play_land(&s, theirs[0]));
        // Their instant is castable on my turn once they have priority.
        s.pass_priority();
        assert!(can_cast(&s, theirs[2]));
        assert!(!can_cast(&s, hand(&s, 1)[0]));
        // On their own turn their land is playable and mine is not.
        s.advance_to_active_step(1, StepKind::Main);
        assert!(can_play_land(&s, theirs[0]));
        assert!(!can_cast(&s, hand(&s, 1)[0]));
        // Both seats' grants end when my next turn begins.
        s.advance_to_active_step(0, StepKind::Main);
        assert!(s.game().state.cast_permissions.grants.is_empty());
        assert!(!can_play_land(&s, now(&s, mine[1])));
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, ogre));
        assert!(can_play_land(&s, forest));
    }

    /// Ruling: the bar covers only the hand. Flashback from the graveyard
    /// and the exiled library cards stay playable under it.
    #[test]
    fn memory_vessel_bars_only_the_hand_not_the_graveyard() {
        let (mut s, mine, _) = activated();
        let looting = crate::support::game::plant_in_graveyard(&mut s, 0, "Faithless Looting");
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, hand(&s, 0)[0]));
        assert!(can_cast(&s, looting));
        assert!(can_cast(&s, mine[2]));
    }

    /// Resolution windows obey the bar too: Brazen Bluff, cast from exile
    /// under the Vessel, offers no hand cast for the noncreature Bolt in hand.
    #[test]
    fn memory_vessel_bars_resolution_time_casts_from_hand() {
        use crate::support::{
            game::force_new_card_in_hand,
            play::{cast_card, choose_mode, pass_until, settle},
        };
        use managym::{
            agent::action::ActionSpaceKind,
            state::game_object::{PlayerId, Target},
        };
        let mut s = five_color_setup(&[
            "Memory Vessel",
            "Forest",
            "Lightning Bolt",
            "Brazen Bluff",
            "Gray Ogre",
        ]);
        s.force_permanent_on_battlefield(0, "Memory Vessel");
        let mine = pin_library_top(
            &mut s,
            0,
            &[
                "Brazen Bluff",
                "Forest",
                "Forest",
                "Forest",
                "Forest",
                "Gray Ogre",
                "Gray Ogre",
            ],
        );
        let theirs = pin_library_top(
            &mut s,
            1,
            &[
                "Forest",
                "Forest",
                "Lightning Bolt",
                "Forest",
                "Forest",
                "Gray Ogre",
                "Gray Ogre",
            ],
        );
        s.advance_to_active_step(0, StepKind::Main);
        let vessel = s.battlefield_permanents_named(0, "Memory Vessel")[0];
        activate(&mut s, vessel, 0);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let in_hand = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, in_hand));
        s.pass_priority();
        cast_card(&mut s, theirs[2]);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        spend_colorless(&mut s);
        s.pass_priority();
        cast_card(&mut s, mine[0]);
        assert!(s.choose_target(Target::StackSpell(now(&s, theirs[2]))));
        spend_colorless(&mut s);
        s.pass_priority();
        pass_until(&mut s, ActionSpaceKind::Modal);
        choose_mode(&mut s, 1);
        assert_ne!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, in_hand)), Some(ZoneType::Hand));
    }
}

/// Pest Control: destroy all nonland permanents with mana value 1 or less.
mod pest_control {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, zone_of},
        play::{cast_card, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;

    #[test]
    fn destroys_cheap_nonland_permanents_only() {
        let mut s = five_color_setup(&["Pest Control", "Llanowar Elves", "Gray Ogre"]);
        let elves_p = s.force_permanent_on_battlefield(1, "Llanowar Elves");
        let elves = card_of(&s, elves_p);
        let ogre_p = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let ogre = card_of(&s, ogre_p);
        let spell = force_new_card_in_hand(&mut s, 0, "Pest Control");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, elves), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Battlefield));
    }

    /// Lands are spared even at mana value 0.
    #[test]
    fn spares_a_land() {
        let mut s = five_color_setup(&["Pest Control", "Forest"]);
        let land = s.force_permanent_on_battlefield(0, "Forest");
        let land_card = card_of(&s, land);
        let spell = force_new_card_in_hand(&mut s, 0, "Pest Control");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, land_card), Some(ZoneType::Battlefield));
    }

    /// Cycling {2}: discard from hand, draw a card.
    #[test]
    fn cycling_draws_a_card() {
        use crate::support::{game::five_color_unfunded_setup, play::choose};
        use managym::agent::action::Action;
        let mut s = five_color_unfunded_setup(&["Pest Control", "Forest"]);
        let card = force_new_card_in_hand(&mut s, 0, "Pest Control");
        s.set_player_mana_pool(0, "2");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card),
        );
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }
}
