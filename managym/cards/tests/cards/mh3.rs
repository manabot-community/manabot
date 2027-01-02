//! Modern Horizons 3 card behavior.

use crate::support::{
    game::{
        clear_summoning_sickness, five_color_setup, five_color_unfunded_setup,
        force_new_card_in_hand, move_card, move_from_library, pin_top, player_effect, Scenario,
    },
    inspect::{
        card_of, counters_of, hand, keywords, library, offer_labels, offered_targets,
        permanent_named, stack_spell_card, tapped, top_spell, zone_of,
    },
    play::{
        activate, activate_first, attack_with_group, bolt, cast, cast_card, cast_profile, choose,
        choose_mode, enter_and_settle, pay_rest, resolve_top, settle, spend_colorless,
        target_opponent,
    },
};
use managym::{
    agent::{
        action::{Action, ActionSpaceKind},
        observation::Observation,
    },
    flow::turn::StepKind,
    state::{
        card::{Keyword, SpellProfile, TextSwap},
        effect::{EffectDuration, MaxHandSize, Modification},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        permanent::CounterKind,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

fn necrodominance_setup(extra: &[&str]) -> Scenario {
    let names: Vec<&str> = ["Necrodominance"].iter().chain(extra).copied().collect();
    let mut s = five_color_setup(&names);
    s.force_permanent_on_battlefield(0, "Necrodominance");
    s
}

/// Reach the controller's end step and put the life payment in front of
/// them.
fn to_life_payment(s: &mut Scenario) {
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(s);
}

/// "Skip your draw step" (CR 614.10): the controller's turn passes from
/// upkeep to the main phase with no draw, while the opponent draws as
/// usual. Once Necrodominance leaves during upkeep, the draw step returns.
#[test]
fn necrodominance_skips_its_controllers_draw_step_while_on_the_battlefield() {
    let mut s = necrodominance_setup(&[]);
    s.advance_to_active_step(1, StepKind::Upkeep);
    let theirs = hand(&s, 1).len();
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(hand(&s, 1).len(), theirs + 1, "the opponent still draws");

    s.advance_to_active_step(0, StepKind::Upkeep);
    let (mine, deck) = (hand(&s, 0).len(), library(&s, 0).len());
    s.advance_until(
        |s| s.current_step() != StepKind::Upkeep,
        "upkeep ends".into(),
    );
    assert_eq!(s.current_step(), StepKind::Main, "no draw step");
    assert_eq!((hand(&s, 0).len(), library(&s, 0).len()), (mine, deck));

    s.advance_to_active_step(0, StepKind::Upkeep);
    let object = card_of(&s, permanent_named(&s, "Necrodominance"));
    move_card(&mut s, object, ZoneType::Exile);
    let mine = hand(&s, 0).len();
    s.advance_to_active_step(0, StepKind::Main);
    assert_eq!(hand(&s, 0).len(), mine + 1, "the draw step returns");
}

/// "Your maximum hand size is five" sets the maximum in timestamp order
/// (CR 402.2, 613.11): an earlier "no maximum hand size" or reduction is
/// overwritten, a later one applies on top. Cleanup discards down to five,
/// and the discarded cards are exiled.
#[test]
fn necrodominance_sets_maximum_hand_size_five_in_timestamp_order() {
    let mut s = five_color_setup(&["Necrodominance", "Proft's Eidetic Memory"]);
    let mut earlier_memory = s.clone();
    earlier_memory.force_permanent_on_battlefield(0, "Proft's Eidetic Memory");
    earlier_memory.force_permanent_on_battlefield(0, "Necrodominance");
    assert_eq!(
        earlier_memory.game().maximum_hand_size(PlayerId(0)),
        Some(5)
    );

    s.force_permanent_on_battlefield(0, "Necrodominance");
    assert_eq!(s.game().maximum_hand_size(PlayerId(0)), Some(5));
    let mut later_memory = s.clone();
    later_memory.force_permanent_on_battlefield(0, "Proft's Eidetic Memory");
    assert_eq!(later_memory.game().maximum_hand_size(PlayerId(0)), None);

    for (change, later_maximum) in [
        (MaxHandSize::Adjust(-3), Some(2)),
        (MaxHandSize::Unlimited, None),
        (MaxHandSize::Set(8), Some(8)),
    ] {
        let change = Modification::MaxHandSize(change);
        let mut earlier = five_color_setup(&["Necrodominance"]);
        player_effect(&mut earlier, 0, change.clone(), EffectDuration::Indefinite);
        earlier.force_permanent_on_battlefield(0, "Necrodominance");

        let mut later = s.clone();
        player_effect(&mut later, 0, change, EffectDuration::Indefinite);
        for (scenario, expected) in [(earlier, Some(5)), (later, later_maximum)] {
            assert_eq!(scenario.game().maximum_hand_size(PlayerId(0)), expected);
            let observation = Observation::for_player(scenario.game(), PlayerId(0));
            assert_eq!(observation.agent.no_maximum_hand_size, expected.is_none());
        }
    }

    for _ in 0..7 {
        force_new_card_in_hand(&mut s, 0, "Plains");
    }
    let exiled = s.zone_size(0, ZoneType::Exile);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(hand(&s, 0).len(), 5);
    assert_eq!(s.zone_size(0, ZoneType::Exile), exiled + 2);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
}

/// "If a card or token would be put into your graveyard from anywhere,
/// exile it instead" reads ownership (CR 400.3): the controller's dying
/// creature and token, resolved spell and the enchantment itself are
/// exiled; the opponent's creature dies normally. A spell its owner casts
/// to destroy Necrodominance goes to the graveyard, because Necrodominance
/// has left by the time the spell finishes resolving (CR 608.2n).
#[test]
fn necrodominance_exiles_what_its_controller_owns_instead_of_the_graveyard() {
    let mut s = necrodominance_setup(&["Gray Ogre", "Disenchant", "Lightning Bolt"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine_card = card_of(&s, mine);
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs_card = card_of(&s, theirs);
    let token = s
        .game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();

    bolt(&mut s, mine);
    bolt(&mut s, theirs);
    bolt(&mut s, token);
    settle(&mut s);
    assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    // The Ogre and the three Lightning Bolts; the token ceased to exist.
    assert_eq!(s.zone_size(0, ZoneType::Exile), 4);

    let disenchant = force_new_card_in_hand(&mut s, 0, "Disenchant");
    cast_card(&mut s, disenchant);
    s.choose_target_named("Necrodominance");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Necrodominance")
        .is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Exile), 5, "Necrodominance");
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1, "Disenchant");
}

/// "You may pay any amount of life. If you do, draw that many cards"
/// (CR 119.4): one offer per payable amount from zero, the payment is a
/// life loss, and drawing follows.
#[test]
fn necrodominance_pays_any_amount_of_life_to_draw_that_many() {
    let mut s = necrodominance_setup(&[]);
    to_life_payment(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    let labels = offer_labels(&s);
    assert_eq!(labels.len(), 21);
    assert_eq!(
        (labels[0].as_str(), labels[20].as_str()),
        ("Pay 0 life", "Pay 20 life")
    );

    let mut five = s.clone();
    let index = labels.iter().position(|l| l == "Pay 5 life").unwrap();
    let (cards, deck) = (hand(&five, 0).len(), library(&five, 0).len());
    five.step_action(index);
    settle(&mut five);
    assert_eq!(five.life(0), 15);
    assert_eq!(hand(&five, 0).len(), cards + 5);
    assert_eq!(library(&five, 0).len(), deck - 5);

    let mut nothing = s.clone();
    nothing.step_action(0);
    settle(&mut nothing);
    assert_eq!((nothing.life(0), hand(&nothing, 0).len()), (20, cards));

    s.step_action(20);
    settle(&mut s);
    assert!(s.game().is_game_over(), "paying all 20 life loses");
}

#[test]
fn necrodominance_projects_paid_life_during_draw_replacement() {
    use crate::support::inspect::assert_execution_tokens;
    use managym::cards::tokens::TokenKind::{Structure, Variant};

    let cards = ["Bard, King of Dale", "Eruth, Tormented Prophet"];
    let mut s = necrodominance_setup(&cards);
    for card in cards {
        s.force_permanent_on_battlefield(0, card);
    }
    to_life_payment(&mut s);
    assert_execution_tokens(&s, &[(Variant, "EntryChoiceKind::LifeToPay")]);
    pay_life(&mut s, 1);
    assert_eq!(s.life(0), 19);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
    let replacements = offer_labels(&s);
    assert_eq!(replacements.len(), 2);
    assert!(replacements.iter().any(|label| label.contains("Bard")));
    assert!(replacements.iter().any(|label| label.contains("Eruth")));
    assert_execution_tokens(
        &s,
        &[
            (Variant, "EntryChoice::Number"),
            (Structure, "/EntryChoice::Number"),
        ],
    );
}

/// Choose "Pay `amount` life" from the offered amounts, descending into the
/// group of at most 64 that holds it when the amounts are grouped.
fn pay_life(s: &mut Scenario, amount: u32) {
    let leaf = format!("Pay {amount} life");
    let labels = offer_labels(s);
    assert!(labels.len() <= 64, "{labels:?}");
    if let Some(index) = labels.iter().position(|label| *label == leaf) {
        s.step_action(index);
        return;
    }
    let group = labels
        .iter()
        .position(|label| {
            label
                .strip_prefix("Pay ")
                .and_then(|l| l.strip_suffix(" life"))
                .and_then(|l| l.split_once(" through "))
                .is_some_and(|(lo, hi)| {
                    (lo.parse::<u32>().unwrap()..=hi.parse::<u32>().unwrap()).contains(&amount)
                })
        })
        .unwrap_or_else(|| panic!("{amount} not offered: {labels:?}"));
    s.step_action(group);
    pay_life(s, amount);
}

/// A life total that can't change pays only zero (CR 119.8), so no choice
/// is offered and nothing is drawn. Above 63 life the amounts are offered
/// in groups of at most 64, and every amount up to the life total is
/// payable (CR 119.4), past 255 included.
#[test]
fn necrodominance_life_payment_respects_locked_and_large_life_totals() {
    let mut locked = necrodominance_setup(&[]);
    player_effect(
        &mut locked,
        0,
        Modification::LifeTotalCantChange,
        EffectDuration::Indefinite,
    );
    let cards = hand(&locked, 0).len();
    locked.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!((locked.life(0), hand(&locked, 0).len()), (20, cards));

    let mut rich = necrodominance_setup(&[]);
    rich.game_mut().scenario_set_life(PlayerId(0), 100);
    to_life_payment(&mut rich);
    let cards = hand(&rich, 0).len();
    pay_life(&mut rich, 75);
    settle(&mut rich);
    assert_eq!((rich.life(0), hand(&rich, 0).len()), (25, cards + 75));

    for amount in [256, 300] {
        let mut richer = necrodominance_setup(&[]);
        richer.game_mut().scenario_set_life(PlayerId(0), 300);
        to_life_payment(&mut richer);
        let top = offer_labels(&richer).last().cloned().unwrap();
        assert!(top.ends_with(" 300 life"), "{top}");
        pay_life(&mut richer, amount);
        settle(&mut richer);
        assert_eq!(richer.life(0), 300 - amount as i32);
    }
}

fn consign_setup() -> Scenario {
    five_color_setup(&[
        "Consign to Memory",
        "Monastery Swiftspear",
        "Shivan Dragon",
        "Sol Ring",
        "Lightning Bolt",
    ])
}

/// Build a stack, bottom to top: Sol Ring (a colorless spell), Monastery
/// Swiftspear's prowess trigger, Shivan Dragon's firebreathing activation,
/// Lightning Bolt (a red spell) at the opponent and its prowess trigger.
fn consign_stack(s: &mut Scenario) -> ObjectId {
    s.force_permanent_on_battlefield(0, "Monastery Swiftspear");
    let dragon = s.force_permanent_on_battlefield(0, "Shivan Dragon");
    cast(s, "Sol Ring");
    spend_colorless(s);
    activate(s, dragon, 0);
    cast(s, "Lightning Bolt");
    target_opponent(s);
    stack_spell_card(s, "Sol Ring")
}

/// The ids of the stacked triggered abilities, newest first.
fn stacked_triggers(s: &Scenario) -> Vec<Target> {
    s.game()
        .state
        .stack_objects
        .iter()
        .rev()
        .filter(|object| matches!(object, StackObject::TriggeredAbility(_)))
        .map(|object| Target::StackAbility(object.id()))
        .collect()
}

/// Take the offer whose label contains `text`.
fn choose_labeled(s: &mut Scenario, text: &str) {
    let labels = offer_labels(s);
    let index = labels
        .iter()
        .position(|label| label.contains(text))
        .unwrap_or_else(|| panic!("no offer with {text:?}: {labels:?}"));
    s.step_action(index);
}

/// Pay a pending {U} from blue when the payment is still open.
fn spend_blue(s: &mut Scenario) {
    if let Some(index) = offer_labels(s)
        .iter()
        .position(|label| label.starts_with("Spend {U}"))
    {
        s.step_action(index);
    }
}

fn swiftspear_power(s: &Scenario) -> i32 {
    let swiftspear = permanent_named(s, "Monastery Swiftspear");
    s.game().characteristics(swiftspear).power
}

/// "Counter target triggered ability or colorless spell" (CR 113.3c,
/// 105.2c): both prowess triggers and Sol Ring are offered; Shivan Dragon's
/// activated ability and the red Lightning Bolt are not. Countering Sol
/// Ring leaves the rest of the stack to resolve.
#[test]
fn consign_to_memory_targets_triggered_abilities_and_colorless_spells() {
    let mut s = consign_setup();
    let sol_ring = consign_stack(&mut s);
    let mut expected = stacked_triggers(&s);
    cast(&mut s, "Consign to Memory");
    choose_mode(&mut s, 0);
    expected.push(Target::StackSpell(sol_ring));
    assert_eq!(offered_targets(&s), expected);
    assert!(s.choose_target(Target::StackSpell(sol_ring)));
    spend_blue(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, sol_ring), Some(ZoneType::Graveyard));
    assert!(s.battlefield_permanents_named(0, "Sol Ring").is_empty());
    assert_eq!(s.life(1), 17, "Lightning Bolt resolved");
    assert_eq!(swiftspear_power(&s), 4, "three prowess triggers resolved");
}

#[test]
fn consign_to_memory_rechecks_the_chosen_replicate_payment() {
    let mut s = consign_setup();
    let ring = consign_stack(&mut s);
    s.set_player_mana_pool(0, "3U");
    cast(&mut s, "Consign to Memory");
    let maximum = s
        .action_space()
        .actions
        .iter()
        .position(|a| matches!(a, Action::ChooseMode { mode: 3, .. }))
        .unwrap();

    // The issued count is now one beyond what this caster can pay.
    s.set_player_mana_pool(0, "2U");
    let error = s.game_mut().step(maximum).unwrap_err();
    assert_eq!(error.0, "illegal value of X");
    choose_mode(&mut s, 2);
    assert!(s.choose_target(Target::StackSpell(ring)));
}

/// Replicate {1} copies Consign to Memory once; the copy takes a new
/// target, Lightning Bolt's prowess trigger, while the original counters
/// Sol Ring.
#[test]
fn consign_to_memory_replicate_copy_retargets_a_triggered_ability() {
    let mut s = consign_setup();
    let sol_ring = consign_stack(&mut s);
    let bolt_prowess = stacked_triggers(&s)[0];
    cast(&mut s, "Consign to Memory");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(sol_ring)));
    spend_blue(&mut s);
    choose_labeled(&mut s, "Whenever you cast");
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(bolt_prowess));
    settle(&mut s);
    assert_eq!(zone_of(&s, sol_ring), Some(ZoneType::Graveyard));
    assert_eq!(
        swiftspear_power(&s),
        3,
        "Sol Ring's and Consign's prowess resolved; Bolt's was countered"
    );
}

/// Replicate is a triggered ability (CR 702.56a), so the opponent's own
/// Consign to Memory can counter it: no copy is made and the original
/// still counters Sol Ring.
#[test]
fn consign_to_memory_counters_another_consigns_replicate_trigger() {
    let mut s = consign_setup();
    let sol_ring = consign_stack(&mut s);
    let theirs = force_new_card_in_hand(&mut s, 1, "Consign to Memory");
    cast(&mut s, "Consign to Memory");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(Target::StackSpell(sol_ring)));
    spend_blue(&mut s);
    choose_labeled(&mut s, "Whenever you cast");
    let replicate = stacked_triggers(&s)[0];
    s.pass_priority();
    cast_card(&mut s, theirs);
    choose_mode(&mut s, 0);
    assert!(s.choose_target(replicate));
    spend_blue(&mut s);
    resolve_top(&mut s);
    assert!(!stacked_triggers(&s).contains(&replicate));
    settle(&mut s);
    assert_eq!(zone_of(&s, sol_ring), Some(ZoneType::Graveyard));
    assert_eq!(
        swiftspear_power(&s),
        4,
        "all three prowess triggers resolved"
    );
}

/// A creature Necrodominance exiles instead of putting into its owner's
/// graveyard never dies (CR 700.4), so only the opponent's creature
/// triggers a "whenever another creature dies" ability. An injected life
/// trigger stands in for The Meathook Massacre.
#[test]
fn necrodominance_exiled_creatures_do_not_die() {
    use crate::support::game::inject_ability;
    use managym::state::{
        ability::{Effect, TriggerCondition, TriggerSubject, TriggeredAbility},
        predicate::CardPredicate,
    };

    let mut s = necrodominance_setup(&["Gray Ogre", "Lightning Bolt"]);
    let necro = card_of(&s, permanent_named(&s, "Necrodominance"));
    inject_ability(
        &mut s,
        necro,
        TriggeredAbility {
            condition: TriggerCondition::dies(TriggerSubject::another(CardPredicate::creature())),
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        },
    );
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let mine_card = card_of(&s, mine);
    bolt(&mut s, mine);
    settle(&mut s);
    assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Exile));
    s.assert_life(0, 20);
    bolt(&mut s, theirs);
    settle(&mut s);
    s.assert_life(0, 21);

    // Necrodominance says "If a card or token would be put into your graveyard
    // from anywhere, exile it instead": your token is exiled without dying
    // (CR 700.4), while an opponent's token still dies and triggers dies.
    let my_token = s
        .game_mut()
        .create_token("token.saproling", PlayerId(0))
        .unwrap();
    let their_token = s
        .game_mut()
        .create_token("token.saproling", PlayerId(1))
        .unwrap();
    bolt(&mut s, my_token);
    settle(&mut s);
    s.assert_life(0, 21);
    bolt(&mut s, their_token);
    settle(&mut s);
    s.assert_life(0, 22);
}

#[test]
fn countering_a_replicated_spell_or_its_copy_leaves_the_other_on_the_stack() {
    use crate::support::{
        inspect::{now, top_spell},
        play::{choose, pay_rest},
    };

    let mut s = five_color_setup(&["Consign to Memory", "Counterspell", "Sol Ring"]);
    let ring = cast(&mut s, "Sol Ring");
    spend_colorless(&mut s);
    let target = Target::StackSpell(now(&s, ring));
    let original = cast(&mut s, "Consign to Memory");
    choose_mode(&mut s, 1);
    assert!(s.choose_target(target));
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |action| matches!(action, Action::Decline { .. }));
    let original = now(&s, original);
    let copy = top_spell(&s).object;
    assert_ne!(copy, original);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    for (countered, survivor) in [(original, copy), (copy, original)] {
        let mut branch = s.clone();
        branch.pass_priority();
        cast_card(&mut branch, counter);
        assert!(branch.choose_target(Target::StackSpell(countered)));
        pay_rest(&mut branch);
        resolve_top(&mut branch);
        assert_eq!(top_spell(&branch).object, survivor);
        assert_eq!(zone_of(&branch, ring), Some(ZoneType::Stack));
        settle(&mut branch);
        assert_eq!(zone_of(&branch, ring), Some(ZoneType::Graveyard));
    }
}

/// Flare of Fortitude rulings [2024-06-07]: your life total can't change
/// until end of turn.
#[test]
fn flare_of_fortitude_locks_your_life_total() {
    let mut s = five_color_setup(&["Flare of Fortitude", "Shock"]);
    s.set_player_mana_pool(0, "2WWR");
    cast(&mut s, "Flare of Fortitude");
    spend_colorless(&mut s);
    settle(&mut s);
    cast(&mut s, "Shock");
    assert!(s.choose_target(managym::state::game_object::Target::Player(
        managym::state::game_object::PlayerId(0)
    )));
    settle(&mut s);
    assert_eq!(s.life(0), 20);
}

/// Flare of Fortitude [2024-06-07]: lifelink damage to a locked player still
/// gains life for its controller, and a locked player's lifelink gains nothing.
#[test]
fn flare_of_fortitude_lock_changes_lifelink_results_without_preventing_damage() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    for (locked, mine, theirs) in [(1, 21, 20), (0, 20, 19)] {
        let mut s = five_color_setup(&["Healer's Hawk"]);
        let hawk = s.force_permanent_on_battlefield(0, "Healer's Hawk");
        clear_summoning_sickness(&mut s, hawk);
        player_effect(
            &mut s,
            locked,
            Modification::LifeTotalCantChange,
            EffectDuration::EndOfTurn,
        );
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, hawk);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        s.assert_life(0, mine);
        s.assert_life(1, theirs);
    }
}

/// Flare of Fortitude [2024-06-07]: "set your life total" does nothing.
#[test]
fn flare_of_fortitude_lock_ignores_set_life_total() {
    for (locked, expected) in [(false, 10), (true, 15)] {
        let mut s = five_color_setup(&["The Endstone"]);
        s.force_permanent_on_battlefield(0, "The Endstone");
        s.game_mut().scenario_set_life(PlayerId(0), 15);
        if locked {
            player_effect(
                &mut s,
                0,
                Modification::LifeTotalCantChange,
                EffectDuration::Indefinite,
            );
        }
        s.advance_to_active_step(0, StepKind::Cleanup);
        s.assert_life(0, expected);
    }
}

/// Flare of Fortitude [2024-06-07]: a cost that includes paying life can't be
/// paid while your life total can't change.
#[test]
fn flare_of_fortitude_lock_forbids_paying_life() {
    use crate::support::{game::move_to_hand, play::castable_with_pool};
    let mut s = five_color_setup(&["Dismember", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let dismember = move_to_hand(&mut s, "Dismember");
    assert!(
        castable_with_pool(&mut s, "1", dismember),
        "life pays Phyrexian mana"
    );
    player_effect(
        &mut s,
        0,
        Modification::LifeTotalCantChange,
        EffectDuration::EndOfTurn,
    );
    assert!(!castable_with_pool(&mut s, "1", dismember));
    assert!(castable_with_pool(&mut s, "1BB", dismember));
}

/// Flare of Fortitude [2024-06-07]: damage dealt to a locked player is still
/// dealt, so "whenever a creature deals damage to you" abilities still trigger.
#[test]
fn flare_of_fortitude_lock_still_triggers_damage_to_you_abilities() {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    let mut s = five_color_setup(&["No Mercy", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "No Mercy");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    player_effect(
        &mut s,
        0,
        Modification::LifeTotalCantChange,
        EffectDuration::Indefinite,
    );
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    s.assert_life(0, 20);
    assert!(
        s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
        "No Mercy still destroys the creature that dealt the damage"
    );
}

/// Harbinger of the Seas: nonbasic lands become Islands; basics keep their type.
#[test]
fn harbinger_of_the_seas_makes_nonbasic_lands_islands() {
    let mut s = five_color_setup(&["Harbinger of the Seas", "Dark Depths", "Forest"]);
    s.force_permanent_on_battlefield(0, "Harbinger of the Seas");
    let depths = s.force_permanent_on_battlefield(1, "Dark Depths");
    let forest = s.force_permanent_on_battlefield(0, "Forest");
    let subtypes = |s: &Scenario, id| -> Vec<String> {
        s.game()
            .characteristics(id)
            .subtypes
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(subtypes(&s, depths), ["Island"]);
    assert_eq!(subtypes(&s, forest), ["Forest"]);
}

/// Harbinger of the Seas: a nonbasic land loses its other land types and
/// abilities, but keeps its name and legendary supertype.
#[test]
fn harbinger_of_the_seas_keeps_the_name_and_supertype_of_the_lands_it_changes() {
    let mut s = five_color_setup(&["Harbinger of the Seas", "Dark Depths"]);
    s.force_permanent_on_battlefield(0, "Harbinger of the Seas");
    let depths = s.force_permanent_on_battlefield(1, "Dark Depths");
    let characteristics = s.game().characteristics(depths);
    assert!(characteristics.is_legendary);
    assert!(!characteristics.name_set);
    assert!(characteristics.abilities_lost);
    assert_eq!(s.battlefield_permanents_named(1, "Dark Depths"), [depths]);
}

/// Harbinger of the Seas losing its abilities does not stop it: subtype changes
/// apply before ability removal (CR 613.1d, 613.1f), whatever the timestamps.
#[test]
fn harbinger_of_the_seas_keeps_making_islands_after_losing_its_abilities() {
    use managym::state::effect::Modification;
    let mut s = five_color_setup(&["Harbinger of the Seas", "Dark Depths"]);
    let harbinger = s.force_permanent_on_battlefield(0, "Harbinger of the Seas");
    let depths = s.force_permanent_on_battlefield(1, "Dark Depths");
    crate::support::game::until_end_of_turn(&mut s, harbinger, Modification::LoseAllAbilities);
    let characteristics = s.game().characteristics(depths);
    assert_eq!(characteristics.subtypes.as_slice(), ["Island"]);
}

#[test]
fn marionette_apprentice_fabricate_resolves_after_entry_and_uses_its_controller() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::{card_of, counters, permanent_named},
        play::{cast, choose_mode, resolve_top, settle},
    };
    use managym::state::{
        card::Restriction, effect::Modification, player::ManaPayment, zone::ZoneType,
    };

    for (mode, depart, prohibit) in [
        (0, false, false),
        (1, false, false),
        (0, true, false),
        (0, false, true),
    ] {
        let mut s = five_color_setup(&["Marionette Apprentice"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        cast(&mut s, "Marionette Apprentice");
        resolve_top(&mut s);
        let apprentice = permanent_named(&s, "Marionette Apprentice");
        assert_eq!(counters(&s, apprentice), 0);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        if depart {
            let object = card_of(&s, apprentice);
            move_card(&mut s, object, ZoneType::Graveyard);
        }
        if prohibit {
            until_end_of_turn(
                &mut s,
                apprentice,
                Modification::Restriction(Restriction::CantHaveCountersPutOnIt),
            );
        }
        resolve_top(&mut s);
        if !depart && !prohibit {
            choose_mode(&mut s, mode);
        }
        settle(&mut s);
        let servo = mode == 1 || depart || prohibit;
        assert_eq!(
            s.battlefield_permanents_named(0, "Servo Token").len(),
            usize::from(servo)
        );
        if !depart {
            assert_eq!(counters(&s, apprentice), i32::from(!servo));
        }
        s.assert_life(1, 20);
    }
}

#[test]
fn marionette_apprentice_counts_artifact_creatures_once_and_other_artifacts_too() {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::card_of,
        play::{settle, stack_departures},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Marionette Apprentice", "Burnished Hart", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Marionette Apprentice");
    for (seat, name, expected_life) in [
        (0, "Burnished Hart", 19),
        (0, "Sol Ring", 18),
        (1, "Sol Ring", 18),
    ] {
        let permanent = s.force_permanent_on_battlefield(seat, name);
        let object = card_of(&s, permanent);
        move_card(&mut s, object, ZoneType::Graveyard);
        stack_departures(&mut s);
        settle(&mut s);
        s.assert_life(1, expected_life);
    }
}

#[test]
fn marionette_apprentice_sees_other_permanents_in_its_own_destruction_batch() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        play::{cast_card, settle},
    };
    use managym::state::{
        ability::{Effect, ObjectClause, ObjectSelector},
        card::CardType,
        player::ManaPayment,
        predicate::CardPredicate,
    };

    let mut s = five_color_setup(&[
        "Marionette Apprentice",
        "Gray Ogre",
        "Burnished Hart",
        "Sylvan Library",
        "Day of Judgment",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.force_permanent_on_battlefield(0, "Marionette Apprentice");
    for player in [0, 1] {
        for name in ["Gray Ogre", "Burnished Hart", "Sylvan Library"] {
            for _ in 0..2 {
                s.force_permanent_on_battlefield(player, name);
            }
        }
    }
    // XMage's Akroma's Vengeance scenario uses one destruction batch.
    let wrath = move_to_hand(&mut s, "Day of Judgment");
    s.game_mut().state[wrath].spell_effects = vec![Effect::destroy(ObjectSelector::each(
        ObjectClause::permanent(CardPredicate::default().with(|fields| {
            fields.card_types_any = vec![
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
            ]
        })),
    ))]
    .into();
    cast_card(&mut s, wrath);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Marionette Apprentice")
        .is_empty());
    s.assert_life(1, 16);
}

#[test]
fn furnace_hellkite_counts_artifact_lands_and_keeps_its_red_pips() {
    use crate::support::{
        game::five_color_unfunded_setup, inspect::observed, play::castable_with_pool,
    };
    let mut s =
        five_color_unfunded_setup(&["Furnace Hellkite", "Treasure Vault", "Colossus Hammer"]);
    s.force_permanent_on_battlefield(0, "Treasure Vault");
    s.force_permanent_on_battlefield(0, "Colossus Hammer");
    let hellkite = force_new_card_in_hand(&mut s, 0, "Furnace Hellkite");
    assert!(!castable_with_pool(&mut s, "4R", hellkite));
    assert!(castable_with_pool(&mut s, "3RR", hellkite));
    cast_card(&mut s, hellkite);
    settle(&mut s);
    let dragon = permanent_named(&s, "Furnace Hellkite");
    let starting_power = observed(&s, dragon).power;
    s.set_player_mana_pool(0, "R");
    activate(&mut s, dragon, 0);
    settle(&mut s);
    assert_eq!(observed(&s, dragon).power, starting_power + 1);
}

#[test]
fn warren_soultrader_pays_life_and_sacrifices_another_creature() {
    use crate::support::play::select_card;
    let mut s = five_color_setup(&["Warren Soultrader", "Gray Ogre"]);
    let trader = s.force_permanent_on_battlefield(0, "Warren Soultrader");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, ogre);
    activate(&mut s, trader, 0);
    if s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }))
    {
        select_card(&mut s, card);
    }
    assert_eq!(s.life(0), 19);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

fn flip_ajani(
    s: &mut Scenario,
    ajani: managym::state::game_object::PermanentId,
) -> managym::state::game_object::PermanentId {
    use crate::support::inspect::permanent_of;
    let front = card_of(s, ajani);
    bolt(s, permanent_named(s, "Cat Warrior Token"));
    resolve_top(s);
    choose_mode(s, 0);
    settle(s);
    permanent_of(s, front).expect("Ajani returned transformed")
}

#[test]
fn ajani_enters_and_returns_with_loyalty_then_strengthens_cats() {
    use crate::support::inspect::current_object;
    use managym::state::{card::CardType, mana::Color, permanent::CounterKind};

    let mut s = five_color_setup(&[
        "Ajani, Nacatl Pariah",
        "Lightning Bolt",
        "Hill Giant",
        "Savannah Lions",
    ]);
    let front = cast(&mut s, "Ajani, Nacatl Pariah");
    spend_colorless(&mut s);
    assert!(current_object(&s, front)
        .types
        .types
        .contains(&CardType::Creature));
    settle(&mut s);
    let lion = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lion_card = card_of(&s, lion);
    bolt(&mut s, lion);
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, lion_card), Some(ZoneType::Graveyard));
    let avenger = crate::support::inspect::permanent_of(&s, front).unwrap();
    assert_eq!(avenger, permanent_named(&s, "Ajani, Nacatl Avenger"));
    let back = current_object(&s, front);
    assert!(back.types.types.contains(&CardType::Planeswalker));
    assert!(!back.types.types.contains(&CardType::Creature));
    assert!(back.colors().contains(&Color::Red));
    assert!(back.colors().contains(&Color::White));
    assert_eq!(back.mana_value_with_x(0), 2);
    let cat = s
        .game_mut()
        .create_token("token.cat_warrior_2_1_w", PlayerId(0))
        .unwrap();
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    let opponent_cat = s
        .game_mut()
        .create_token("token.cat_warrior_2_1_w", PlayerId(1))
        .unwrap();
    activate(&mut s, avenger, 0);
    settle(&mut s);
    for (id, kind, count) in [
        (avenger, CounterKind::Loyalty, 5),
        (cat, CounterKind::PlusOnePlusOne, 1),
        (opponent_cat, CounterKind::PlusOnePlusOne, 0),
        (giant, CounterKind::PlusOnePlusOne, 0),
    ] {
        assert_eq!(
            s.game().state.permanents[id]
                .as_ref()
                .unwrap()
                .counter_count(kind),
            count
        );
    }
    let walker = card_of(&s, avenger);
    move_card(&mut s, walker, ZoneType::Graveyard);
    let departed = current_object(&s, front);
    assert_eq!(departed.name, "Ajani, Nacatl Pariah");
    assert!(departed.types.types.contains(&CardType::Creature));
    assert!(!departed.colors().contains(&Color::Red));
}

#[test]
fn ajani_zero_targets_after_each_committed_cat_and_rechecks_red() {
    use crate::support::play::{choose, enter_and_settle};
    use managym::state::{
        card::{ReplacementEffect, TokenReplacement},
        predicate::CardPredicate,
    };

    for (doubled, red, remove_red, replace_cat) in [
        (false, false, false, false),
        (false, true, false, false),
        (true, true, false, false),
        (true, true, true, false),
        (false, true, false, true),
    ] {
        let mut s = five_color_setup(&[
            "Ajani, Nacatl Pariah",
            "Lightning Bolt",
            "Hill Giant",
            "Doubling Season",
        ]);
        enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
        let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
        let avenger = flip_ajani(&mut s, ajani);
        if doubled {
            s.force_permanent_on_battlefield(0, "Doubling Season");
        }
        let red_source = red.then(|| s.force_permanent_on_battlefield(0, "Hill Giant"));
        if replace_cat {
            let source = card_of(&s, red_source.unwrap());
            s.game_mut().state[source].replacement_effects.push(
                ReplacementEffect::ReplaceTokenCreation {
                    with: TokenReplacement::Token("token.flying_spirit".into()),
                    optional: false,
                    predicate: CardPredicate::default(),
                },
            );
        }
        activate(&mut s, avenger, 1);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        resolve_top(&mut s);
        let cat_count = if replace_cat {
            0
        } else if doubled {
            2
        } else {
            1
        };
        for _ in 0..if red { cat_count } else { 0 } {
            if s.action_space()
                .actions
                .iter()
                .any(|a| matches!(a, Action::ChooseTrigger { .. }))
            {
                choose(&mut s, |a| matches!(a, Action::ChooseTrigger { .. }));
            }
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        }
        if replace_cat {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert!(s.game().state.stack_objects.is_empty());
            assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
        }
        if remove_red {
            let source = card_of(&s, red_source.unwrap());
            move_card(&mut s, source, ZoneType::Graveyard);
        }
        settle(&mut s);
        let damage = if red && !remove_red {
            cat_count * (cat_count + 1)
        } else {
            0
        };
        s.assert_life(1, 20 - damage);
        assert_eq!(
            s.game()
                .state
                .permanents
                .iter()
                .flatten()
                .filter(|p| { s.game().state[p.object].name == "Cat Warrior Token" })
                .count(),
            cat_count as usize
        );
    }
}

#[test]
fn ajani_ultimate_keeps_one_per_category_with_overlap_and_cold_replay() {
    use crate::support::{
        game::set_counters,
        play::{enter_and_settle, selection_command},
    };
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&[
        "Ajani, Nacatl Pariah",
        "Lightning Bolt",
        "Sol Ring",
        "Marketback Walker",
        "Hill Giant",
        "Power Depot",
    ]);
    enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
    let avenger = flip_ajani(&mut s, ajani);
    set_counters(&mut s, avenger, CounterKind::Loyalty, 5);
    let keep = s.force_permanent_on_battlefield(1, "Marketback Walker");
    set_counters(&mut s, keep, CounterKind::PlusOnePlusOne, 1);
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let land = s.force_permanent_on_battlefield(1, "Power Depot");
    activate(&mut s, avenger, 2);
    resolve_top(&mut s);
    let keep_card = card_of(&s, keep);
    let mut cold = s.clone();
    cold.restore(&s.snapshot());
    for expected in [ring, giant] {
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        assert!(s.action_space().actions.contains(&Action::SelectCard {
            player: PlayerId(1),
            object: card_of(&s, expected),
        }));
        assert!(!s.action_space().actions.contains(&Action::SelectCard {
            player: PlayerId(1),
            object: card_of(&s, land),
        }));
        let command = selection_command(&s, keep_card);
        s.game_mut().execute_semantic_command(&command).unwrap();
        cold.game_mut().execute_semantic_command(&command).unwrap();
    }
    for branch in [&s, &cold] {
        for (id, survives) in [(ring, false), (giant, false), (keep, true), (land, true)] {
            assert_eq!(branch.game().state.permanents[id].is_some(), survives);
        }
    }
}

#[test]
fn ajani_direct_transform_has_no_loyalty_and_combat_return_waits_for_main() {
    use crate::support::play::enter_and_settle;
    use managym::flow::zones::TransformCause;

    let mut s = five_color_setup(&["Ajani, Nacatl Pariah", "Lightning Bolt"]);
    let front = enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
    let mut direct = s.clone();
    direct
        .game_mut()
        .transform_permanent(ajani, TransformCause::Instruction);
    direct.pass_priority();
    assert_eq!(zone_of(&direct, front), Some(ZoneType::Graveyard));

    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    let avenger = flip_ajani(&mut s, ajani);
    assert!(!s.action_space().actions.iter().any(|a| matches!(
        a, Action::ActivateAbility { permanent, .. } if *permanent == avenger
    )));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    activate(&mut s, avenger, 0);
    settle(&mut s);
}

#[test]
fn ajani_single_faced_clone_stays_exiled() {
    use crate::support::play::enter_and_settle;

    let mut s = five_color_setup(&["Ajani, Nacatl Pariah", "Clone", "Lightning Bolt"]);
    enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "3UR");
    let clone = force_new_card_in_hand(&mut s, 1, "Clone");
    cast_card(&mut s, clone);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(ajani)));
    settle(&mut s);

    let cat = s.battlefield_permanents_named(1, "Cat Warrior Token")[0];
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(cat)));
    resolve_top(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Exile));
    assert!(s.game().state.permanents[ajani].is_some());
}

#[test]
fn ajani_triggers_once_when_two_other_cats_die_together() {
    use crate::support::play::enter_and_settle;

    let mut s = five_color_setup(&["Ajani, Nacatl Pariah", "Giant Growth", "Pyroclasm"]);
    enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
    let card = card_of(&s, ajani);
    s.game_mut()
        .create_token("token.cat_warrior_2_1_w", PlayerId(0))
        .unwrap();
    cast(&mut s, "Giant Growth");
    assert!(s.choose_target(Target::Permanent(ajani)));
    settle(&mut s);
    cast(&mut s, "Pyroclasm");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Cat Warrior Token")
        .is_empty());
    assert!(matches!(
        &s.game().state.stack_objects[..],
        [StackObject::TriggeredAbility(_)]
    ));
    resolve_top(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(card_of(&s, ajani), card);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
}

#[test]
fn ajani_stays_in_graveyard_without_a_choice_when_cat_dies_with_him() {
    let mut s = five_color_setup(&["Ajani, Nacatl Pariah", "Savannah Lions", "Day of Judgment"]);
    let ajani = s.force_permanent_on_battlefield(0, "Ajani, Nacatl Pariah");
    let front = card_of(&s, ajani);
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    cast(&mut s, "Day of Judgment");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(matches!(
        &s.game().state.stack_objects[..],
        [StackObject::TriggeredAbility(_)]
    ));
    assert_eq!(zone_of(&s, front), Some(ZoneType::Graveyard));
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(zone_of(&s, front), Some(ZoneType::Graveyard));
}

#[test]
fn ajani_returns_transformed_when_cat_is_sacrificed_to_goblin_bombardment() {
    use crate::support::{
        inspect::permanent_of,
        play::{enter_and_settle, select_card},
    };

    let mut s = five_color_setup(&[
        "Ajani, Nacatl Pariah",
        "Goblin Bombardment",
        "Guide of Souls",
    ]);
    s.force_permanent_on_battlefield(0, "Guide of Souls");
    let front = enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    let cat = permanent_named(&s, "Cat Warrior Token");
    let cat_card = card_of(&s, cat);
    s.assert_life(0, 22);
    let outlet = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
    activate(&mut s, outlet, 0);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_card(&mut s, cat_card);
    resolve_top(&mut s);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert!(permanent_of(&s, cat_card).is_none());
    assert_eq!(
        permanent_of(&s, front),
        Some(permanent_named(&s, "Ajani, Nacatl Avenger"))
    );
    s.assert_life(1, 19);
}

#[test]
fn crucible_fanatic_of_rhonas_eternalizes_as_four_power() {
    use crate::support::game::{five_color_setup, plant_in_graveyard};
    use crate::support::inspect::zone_of;
    use crate::support::play::{activate_card, pay_rest, settle};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Fanatic of Rhonas"]);
    let card = plant_in_graveyard(&mut s, 0, "Fanatic of Rhonas");
    activate_card(&mut s, card, 2);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    settle(&mut s);
    let copies = s.battlefield_permanents_named(0, "Fanatic of Rhonas");
    assert_eq!(copies.len(), 1);
    let copy = &s.game().state[crate::support::inspect::card_of(&s, copies[0])];
    assert_eq!(copy.kind(), managym::state::game_object::ObjectKind::Token);
    assert_eq!(
        copy.colors(),
        [managym::state::mana::Color::Black].into_iter().collect()
    );
    assert!(["Zombie", "Snake", "Druid"]
        .into_iter()
        .all(|subtype| copy.has_subtype(subtype)));
    assert!(copy.mana_cost.is_none());
    assert_eq!(s.game().characteristics(copies[0]).pt(), (4, 4));
}

#[test]
fn crucible_phlage_from_hand_still_deals_damage_and_gains_life() {
    use crate::support::game::five_color_setup;
    use crate::support::inspect::zone_of;
    use crate::support::play::{cast, pay_rest, settle_targeting_opponent};
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Phlage, Titan of Fire's Fury"]);
    let card = cast(&mut s, "Phlage, Titan of Fire's Fury");
    pay_rest(&mut s);
    settle_targeting_opponent(&mut s);
    s.assert_life(0, 23);
    s.assert_life(1, 17);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

#[test]
fn crucible_emperor_adapts_and_returns_its_linked_card_with_finality() {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard, set_counters},
        inspect::{keywords, permanent_of, zone_of},
        play::{activate, pay_rest, settle},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::Target, permanent::CounterKind, zone::ZoneType},
    };
    let mut s = five_color_setup(&["Emperor of Bones", "Gray Ogre"]);
    let emperor = s.force_permanent_on_battlefield(0, "Emperor of Bones");
    let ogre = plant_in_graveyard(&mut s, 1, "Gray Ogre");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "1B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, emperor, 0);
    pay_rest(&mut s);
    settle(&mut s);
    let permanent = permanent_of(&s, ogre).unwrap();
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre"), [permanent]);
    assert!(keywords(&s, permanent).has(Keyword::Haste));
    assert_eq!(
        s.game().state.permanents[permanent]
            .as_ref()
            .unwrap()
            .counters
            .get(CounterKind::Finality),
        1
    );
    s.set_player_mana_pool(0, "1B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, emperor, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(emperor).pt(), (4, 4));
    set_counters(&mut s, emperor, CounterKind::PlusOnePlusOne, 0);
    s.set_player_mana_pool(0, "1B");
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, emperor, 0);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(s.game().characteristics(emperor).pt(), (4, 4));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
}

#[test]
fn crucible_sink_into_stupor_bounces_an_uncounterable_spell() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::zone_of,
        play::{cast, cast_card, pay_rest, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Sink into Stupor", "Carnage Tyrant"]);
    let sink = force_new_card_in_hand(&mut s, 1, "Sink into Stupor");
    let tyrant = cast(&mut s, "Carnage Tyrant");
    pay_rest(&mut s);
    s.pass_priority();
    cast_card(&mut s, sink);
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, tyrant), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, sink), Some(ZoneType::Graveyard));
}

#[test]
fn crucible_soporific_springs_offers_to_pay_three_life_to_enter_untapped() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent_of, tapped},
        play::choose,
    };
    use managym::agent::action::Action;

    for paid in [false, true] {
        let mut s = five_color_setup(&["Sink into Stupor"]);
        let card = move_to_hand(&mut s, "Sink into Stupor");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
        );
        choose(&mut s, |a| {
            if paid {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        let springs = permanent_of(&s, card).unwrap();
        assert_eq!(s.game().characteristics(springs).name, "Soporific Springs");
        assert_eq!(tapped(&s, springs), !paid);
        s.assert_life(0, if paid { 17 } else { 20 });
    }
}

/// Doorkeeper Thrull stops creature entry triggers, but Ajani still returns
/// transformed as a planeswalker with its loyalty (CR 712.14).
#[test]
fn doorkeeper_thrull_does_not_block_ajani_returning_transformed() {
    use crate::support::play::enter_and_settle;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&[
        "Ajani, Nacatl Pariah",
        "Lightning Bolt",
        "Doorkeeper Thrull",
    ]);
    s.force_permanent_on_battlefield(0, "Doorkeeper Thrull");
    enter_and_settle(&mut s, "Ajani, Nacatl Pariah");
    // The Thrull suppresses Ajani's own entry trigger, so no Cat arrives.
    assert!(s
        .battlefield_permanents_named(0, "Cat Warrior Token")
        .is_empty());
    s.game_mut().create_token(
        "token.cat_warrior_2_1_w",
        managym::state::game_object::PlayerId(0),
    );
    settle(&mut s);
    let ajani = permanent_named(&s, "Ajani, Nacatl Pariah");
    let avenger = flip_ajani(&mut s, ajani);
    assert!(s.game().characteristics(avenger).types.is_planeswalker());
    assert_eq!(
        s.game().state.permanents[avenger]
            .as_ref()
            .unwrap()
            .counter_count(CounterKind::Loyalty),
        3
    );
}

/// Writhing Chrysalis's devoid (CR 702.114a) makes it colorless in every zone,
/// its cast trigger creates two Spawn, and sacrificing a Spawn grows it.
#[test]
fn writhing_chrysalis_is_colorless_makes_spawn_and_grows_when_one_is_sacrificed() {
    let mut s = five_color_setup(&["Writhing Chrysalis", "Hedron Archive"]);
    let card = crate::support::game::move_to_hand(&mut s, "Writhing Chrysalis");
    let hand_colors = |s: &Scenario| {
        Observation::new(s.game(), [])
            .agent_cards
            .iter()
            .find(|card| card.name == "Writhing Chrysalis")
            .map(|card| (card.zone, card.colors.clone()))
    };
    let (zone, colors) = hand_colors(&s).expect("in hand");
    assert_eq!(zone, ZoneType::Hand);
    assert!(colors.map_or(true, |c| c.is_empty()), "colorless in hand");

    cast_card(&mut s, card);
    spend_colorless(&mut s);
    settle(&mut s);
    let chrysalis = permanent_named(&s, "Writhing Chrysalis");
    assert!(s.game().characteristics(chrysalis).colors.is_empty());
    let spawn = s.battlefield_permanents_named(0, "Eldrazi Spawn Token");
    assert_eq!(spawn.len(), 2);

    let before = s.game().characteristics(chrysalis).power;
    // The Spawn pay the rest of a {4} artifact; sacrificing them grows it.
    let archive = force_new_card_in_hand(&mut s, 0, "Hedron Archive");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, archive);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Eldrazi Spawn Token")
        .is_empty());
    assert_eq!(s.game().characteristics(chrysalis).power, before + 2);
}

/// Devoid is a characteristic-defining ability (CR 604.3), but the colorless
/// state is the card's own, so losing all abilities leaves it colorless; a
/// granted color is added on top (CR 105.3).
#[test]
fn writhing_chrysalis_stays_colorless_without_abilities_and_takes_a_granted_color() {
    use crate::support::game::until_end_of_turn;
    use managym::state::mana::Color;
    let mut s = five_color_setup(&["Writhing Chrysalis"]);
    let chrysalis = s.force_permanent_on_battlefield(0, "Writhing Chrysalis");
    until_end_of_turn(&mut s, chrysalis, Modification::LoseAllAbilities);
    assert!(s.game().characteristics(chrysalis).colors.is_empty());
    until_end_of_turn(
        &mut s,
        chrysalis,
        Modification::AddColors([Color::Red].into()),
    );
    let colors = s.game().characteristics(chrysalis).colors.clone();
    assert!(colors.contains(&Color::Red));
    assert!(!colors.contains(&Color::Green));
}

/// Writhing Chrysalis's cast trigger is independent of the spell (CR 603.2):
/// countering the spell leaves the trigger on the stack and it still resolves.
#[test]
fn writhing_chrysalis_cast_trigger_resolves_after_the_spell_is_countered() {
    use crate::support::{inspect::now, play::pay_rest};
    let mut s = five_color_setup(&["Writhing Chrysalis", "Counterspell"]);
    let card = crate::support::game::move_to_hand(&mut s, "Writhing Chrysalis");
    cast_card(&mut s, card);
    spend_colorless(&mut s);
    let spell = Target::StackSpell(now(&s, card));
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.pass_priority();
    cast_card(&mut s, counter);
    assert!(s.choose_target(spell));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Writhing Chrysalis")
        .is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Eldrazi Spawn Token")
            .len(),
        2
    );
}

#[test]
fn disruptor_flute_taxes_and_locks_the_chosen_name_for_both_players() {
    use crate::support::play::{castable_with_pool, choose_entry_value, offers_ability};
    let mut s = five_color_setup(&["Disruptor Flute", "Lightning Bolt", "Giant Koi"]);
    let koi = s.force_permanent_on_battlefield(0, "Giant Koi");
    let bolt_card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast(&mut s, "Disruptor Flute");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Lightning Bolt");
    assert!(
        !castable_with_pool(&mut s, "R", bolt_card),
        "Bolt costs {{3}} more"
    );
    assert!(castable_with_pool(&mut s, "RRRR", bolt_card));
    assert!(offers_ability(&mut s, koi, 1), "other names are unaffected");
}

/// Writhing Chrysalis ruling 2024-06-07: devoid works in every zone, so the
/// card is colorless in hand (CR 702.114a).
#[test]
fn writhing_chrysalis_is_colorless_in_hand() {
    let pack = managym::cards::content_pack::default_content_pack();
    let id = pack.definition_id("Writhing Chrysalis").unwrap();
    assert!(pack.definition(id).unwrap().printed.colors().is_empty());
}

/// Disruptor Flute ruling 2024-06-07: any card name can be chosen, but a token
/// name only if a card shares it.
#[test]
fn disruptor_flute_cannot_name_a_token_unless_a_card_shares_its_name() {
    let names = managym::cards::content_pack::default_content_pack().name_candidates();
    let has = |name: &str| names.iter().any(|row| row.name == name);
    assert!(has("Lightning Bolt"));
    assert!(!has("Treasure Token"));
    assert!(!has("Eldrazi Spawn Token"));
}

/// Disruptor Flute ruling 2024-06-07: an adventure's other name is a separate
/// choice; naming one leaves the other face unaffected.
#[test]
fn disruptor_flute_offers_each_printed_name_of_an_adventure_card() {
    crate::support::cards::assert_nameable_inset("Diviner of Victory", "Unwind History");
}

/// Disruptor Flute ruling 2024-06-07: a named permanent's mana abilities still
/// work; its other activated abilities do not (CR 605.1a).
#[test]
fn disruptor_flute_leaves_the_named_cards_mana_ability_unlocked() {
    use crate::support::play::{castable, choose_entry_value, offers_ability};
    let mut s = five_color_setup(&["Disruptor Flute", "Fields of Strife", "Lightning Bolt"]);
    let fields = s.force_permanent_on_battlefield(0, "Fields of Strife");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    assert!(offers_ability(&mut s, fields, 1));
    cast(&mut s, "Disruptor Flute");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Fields of Strife");
    assert!(!offers_ability(&mut s, fields, 1));
    s.set_player_mana_pool(0, "");
    assert!(castable(&mut s, bolt), "Fields still taps for {{R}}");
}

/// Disruptor Flute ruling 2024-06-07: increases apply before reductions and
/// the mana value never changes.
#[test]
fn disruptor_flute_tax_applies_before_reductions_and_keeps_mana_value() {
    use crate::support::{
        inspect::top_spell,
        play::{castable_with_pool, choose_entry_value},
    };
    let mut s = five_color_setup(&["Disruptor Flute", "Lightning Bolt", "Archmage of Runes"]);
    let bolt_card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.force_permanent_on_battlefield(0, "Archmage of Runes");
    cast(&mut s, "Disruptor Flute");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_entry_value(&mut s, "Lightning Bolt");
    // {R} + {3} - {1} = {2}{R}: reducing first would leave {3}{R}.
    assert!(!castable_with_pool(&mut s, "RR", bolt_card));
    assert!(castable_with_pool(&mut s, "RRR", bolt_card));
    cast_card(&mut s, bolt_card);
    let spell = top_spell(&s);
    assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 1);
}

const BESTOWED: SpellProfile = SpellProfile::Swapped(TextSwap::Bestow);

/// A funded scenario with a Bear Cub for Springheart Nantuko to enchant and
/// the Nantuko in hand.
fn springheart_setup() -> (Scenario, PermanentId, ObjectId) {
    let mut s = five_color_unfunded_setup(&[
        "Springheart Nantuko",
        "Bear Cub",
        "Forest",
        "Authority of the Consuls",
    ]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let nantuko = force_new_card_in_hand(&mut s, 0, "Springheart Nantuko");
    s.set_player_mana_pool(0, "1G");
    (s, cub, nantuko)
}

/// CR 601.3b: an Aura timing permission sees the proposed bestowed spell.
#[test]
fn aura_flash_permission_allows_only_bestow_during_upkeep() {
    use crate::support::play::cast_profiles;
    use managym::state::{card::StaticAbility, predicate::CardPredicate};

    let mut s = five_color_setup(&["Springheart Nantuko", "Bear Cub"]);
    s.advance_to_active_step(0, StepKind::Upkeep);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let nantuko = force_new_card_in_hand(&mut s, 0, "Springheart Nantuko");
    s.set_player_mana_pool(0, "1G");
    assert!(cast_profiles(&mut s, nantuko).is_empty());
    let source = card_of(&s, cub);
    s.game_mut().state[source].statics = vec![StaticAbility::CastSpellsAsThoughFlash {
        predicate: CardPredicate::subtype("Aura"),
        owned: false,
        condition: None,
    }];
    assert_eq!(cast_profiles(&mut s, nantuko), [BESTOWED]);
}

/// CR 702.103d: a creature casting prohibition checks the proposed spell.
#[test]
fn creature_casting_prohibition_allows_bestow() {
    use crate::support::play::cast_profiles;
    use managym::state::predicate::CardPredicate;

    let (mut s, _, nantuko) = springheart_setup();
    player_effect(
        &mut s,
        0,
        Modification::CantCast(Box::new(CardPredicate::creature())),
        EffectDuration::EndOfTurn,
    );
    assert_eq!(cast_profiles(&mut s, nantuko), [BESTOWED]);
}

/// CR 702.103a-b: the bestowed spell is an Aura spell with enchant creature,
/// keeping its mana value; on the battlefield it is an Aura, not a creature,
/// and the enchanted creature gets +1/+1 (CR 702.103c).
#[test]
fn springheart_nantuko_bestowed_is_an_aura_that_pumps_its_host() {
    let (mut s, cub, nantuko) = springheart_setup();
    cast_profile(&mut s, nantuko, BESTOWED);
    let spell = top_spell(&s).object;
    assert_eq!(s.game().state[spell].mana_value_with_x(0), 2);
    let on_stack = &s.game().state[spell];
    assert!(!on_stack.types.is_creature());
    assert!(on_stack.subtypes.iter().any(|subtype| subtype == "Aura"));
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);

    let nantuko = permanent_named(&s, "Springheart Nantuko");
    let view = s.game().characteristics(nantuko);
    assert!(!view.is_creature());
    assert!(view.has_subtype("Aura") && !view.has_subtype("Insect"));
    let host = s.game().characteristics(cub);
    assert_eq!((host.power, host.toughness), (3, 3));
}

/// CR 702.103e: with its target illegal on resolution a bestowed spell is not
/// countered; it resolves as a creature spell.
#[test]
fn springheart_nantuko_bestowed_on_a_vanished_target_resolves_as_a_creature() {
    let (mut s, cub, nantuko) = springheart_setup();
    cast_profile(&mut s, nantuko, BESTOWED);
    assert!(s.choose_target(Target::Permanent(cub)));
    let cub_card = card_of(&s, cub);
    move_card(&mut s, cub_card, ZoneType::Graveyard);
    settle(&mut s);

    let nantuko = permanent_named(&s, "Springheart Nantuko");
    let view = s.game().characteristics(nantuko);
    assert!(view.is_creature() && view.has_subtype("Insect"));
    assert!(!view.has_subtype("Aura"));
}

/// CR 702.103f: when the enchanted creature leaves, the permanent stays and
/// is a creature again.
#[test]
fn springheart_nantuko_becomes_a_creature_when_its_host_leaves() {
    let (mut s, cub, nantuko) = springheart_setup();
    cast_profile(&mut s, nantuko, BESTOWED);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    let cub_card = card_of(&s, cub);
    move_card(&mut s, cub_card, ZoneType::Graveyard);
    settle(&mut s);

    let nantuko = permanent_named(&s, "Springheart Nantuko");
    assert!(s.game().characteristics(nantuko).is_creature());
}

/// An ordinary cast is a creature spell and never an Aura.
#[test]
fn springheart_nantuko_cast_normally_is_a_creature() {
    let (mut s, _cub, nantuko) = springheart_setup();
    cast_profile(&mut s, nantuko, SpellProfile::Front);
    settle(&mut s);
    let view = s
        .game()
        .characteristics(permanent_named(&s, "Springheart Nantuko"));
    assert!(view.is_creature() && !view.has_subtype("Aura"));
}

fn count_named(s: &Scenario, name: &str) -> usize {
    (0..s.game().state.permanents.len())
        .filter_map(|index| s.game().state.permanents[PermanentId(index)].as_ref())
        .filter(|permanent| s.game().state[permanent.object].name == name)
        .count()
}

/// Bestow Springheart Nantuko onto the Bear Cub, then play a land with
/// `{1}{G}` available and resolve the landfall trigger up to its payment.
fn springheart_landfall(bestow_onto_cub: bool) -> Scenario {
    let (mut s, cub, nantuko) = springheart_setup();
    if bestow_onto_cub {
        cast_profile(&mut s, nantuko, BESTOWED);
        assert!(s.choose_target(Target::Permanent(cub)));
    } else {
        cast_profile(&mut s, nantuko, SpellProfile::Front);
    }
    settle(&mut s);
    s.set_player_mana_pool(0, "1G");
    crate::support::play::play_land(&mut s, "Forest");
    s.pass_priority();
    s.pass_priority();
    s
}

/// Landfall with the Nantuko enchanting a creature you control: paying
/// {1}{G} makes a token copy of that creature and no Insect (CR 707.2).
#[test]
fn springheart_nantuko_landfall_paying_copies_the_enchanted_creature() {
    let mut s = springheart_landfall(true);
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::PayCost { .. })
    });
    crate::support::play::pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(count_named(&s, "Bear Cub"), 2);
    assert_eq!(count_named(&s, "Insect Token"), 0);
}

/// Declining the payment creates the 1/1 Insect instead.
#[test]
fn springheart_nantuko_landfall_declining_creates_an_insect() {
    let mut s = springheart_landfall(true);
    crate::support::play::choose(&mut s, |a| {
        matches!(a, managym::agent::action::Action::Decline { .. })
    });
    settle(&mut s);
    assert_eq!(count_named(&s, "Bear Cub"), 1);
    assert_eq!(count_named(&s, "Insect Token"), 1);
}

/// Not attached: no payment is offered and the trigger makes the Insect.
#[test]
fn springheart_nantuko_landfall_unattached_creates_an_insect() {
    let mut s = springheart_landfall(false);
    settle(&mut s);
    assert_eq!(count_named(&s, "Bear Cub"), 1);
    assert_eq!(count_named(&s, "Insect Token"), 1);
}

/// Bestowed onto an opponent's creature, the Nantuko still enchants it but
/// the landfall payment is not offered: there is no creature "you control" to
/// copy, so the trigger makes the Insect.
#[test]
fn springheart_nantuko_landfall_on_an_opponents_creature_creates_an_insect() {
    let mut s = five_color_unfunded_setup(&["Springheart Nantuko", "Bear Cub", "Forest"]);
    let cub = s.force_permanent_on_battlefield(1, "Bear Cub");
    let nantuko = force_new_card_in_hand(&mut s, 0, "Springheart Nantuko");
    s.set_player_mana_pool(0, "1G");
    cast_profile(&mut s, nantuko, BESTOWED);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    s.set_player_mana_pool(0, "1G");
    crate::support::play::play_land(&mut s, "Forest");
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    assert_eq!(count_named(&s, "Bear Cub"), 1);
    assert_eq!(count_named(&s, "Insect Token"), 1);
}

/// Cast Crabomination from hand with `pool` mana and an artifact of mana
/// value 2 (Disruptor Flute) in play; only emerge is payable from `pool`.
fn emerge_crabomination(pool: &str) -> (Scenario, ObjectId, ObjectId) {
    let mut s = five_color_unfunded_setup(&["Crabomination", "Disruptor Flute", "Forest"]);
    let flute = s.force_permanent_on_battlefield(0, "Disruptor Flute");
    let flute = card_of(&s, flute);
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    s.set_player_mana_pool(0, pool);
    cast_card(&mut s, card);
    (s, card, flute)
}

/// CR 702.119b: the sacrificed artifact's mana value (2) reduces only the
/// generic part of {5}{B}{B}; the rest is paid with {3}{B}{B} and the spell's
/// mana value stays 6.
#[test]
fn crabomination_emerge_sacrifices_an_artifact_and_pays_the_reduced_cost() {
    let (mut s, card, flute) = emerge_crabomination("3BB");
    crate::support::play::pay_rest(&mut s);
    assert_eq!(zone_of(&s, flute), Some(ZoneType::Graveyard));
    let spell = stack_spell_card(&s, "Crabomination");
    assert_eq!(
        s.game().state[spell]
            .mana_value_cost()
            .map(|cost| cost.mana_value),
        Some(6)
    );
    let _ = card;
}

/// CR 702.119b: the reduction is only the sacrificed artifact's mana value, so
/// {2}{B}{B} cannot pay {5}{B}{B} with a mana value 2 artifact, while
/// {3}{B}{B} can.
#[test]
fn crabomination_emerge_does_not_reduce_below_the_sacrificed_mana_value() {
    let mut s = five_color_unfunded_setup(&["Crabomination", "Disruptor Flute", "Forest"]);
    s.force_permanent_on_battlefield(0, "Disruptor Flute");
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "2BB", card
    ));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "3BB", card
    ));
}

/// Without an artifact to sacrifice, emerge is not offered.
#[test]
fn crabomination_without_an_artifact_has_no_emerge_prompt() {
    let mut s = five_color_unfunded_setup(&["Crabomination"]);
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    s.set_player_mana_pool(0, "20BB");
    cast_card(&mut s, card);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. } | Action::Decline { .. })));
}

/// CR 601.2g-h, 702.119a: an artifact that taps for mana while the spell is
/// paid can still be sacrificed to emerge. Sol Ring (mana value 1) leaves
/// {4}{B}{B}, and {B}{B} plus its {C}{C} is only four mana.
#[test]
fn crabomination_emerge_sacrifices_an_artifact_that_tapped_for_mana() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Crabomination", "Sol Ring", "Forest"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    assert!(!castable_with_pool(&mut s, "BB", card));
    assert!(castable_with_pool(&mut s, "2BB", card));
}

/// Crabomination's enters trigger exiles the top card of the target
/// opponent's library, a random card of their graveyard and a random card of
/// their hand.
#[test]
fn crabomination_enters_exiles_three_cards_from_the_target_opponent() {
    let mut s = five_color_setup(&["Crabomination", "Gray Ogre", "Forest"]);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    let forest = force_new_card_in_hand(&mut s, 1, "Forest");
    let forest = move_card(&mut s, forest, ZoneType::Graveyard);
    let library_before = library(&s, 1).len();
    let crab = force_new_card_in_hand(&mut s, 0, "Crabomination");
    cast_card(&mut s, crab);
    crate::support::play::pay_rest(&mut s);
    for _ in 0..12 {
        if s.choose_target(Target::Player(PlayerId(1))) {
            break;
        }
        s.pass_priority();
    }
    for _ in 0..6 {
        if matches!(
            s.action_space().kind,
            managym::agent::action::ActionSpaceKind::LookAndSelect
        ) {
            break;
        }
        s.pass_priority();
    }
    assert_eq!(library(&s, 1).len(), library_before - 1);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
    // CR 608.2g: one spell from among the cards exiled this way is cast free;
    // the exiled land stays exiled.
    crate::support::play::choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_ne!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Exile));
}

/// Crabomination ruling: a spell cast without paying its mana cost cannot use
/// an alternative cost, so an exiled Overlord is never offered impending and
/// enters as a creature with no time counters.
#[test]
fn crabomination_free_cast_offers_no_alternative_cost() {
    use crate::support::{
        inspect::{counters_of, permanent_of},
        play::select_card,
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Crabomination", "Overlord of the Balemurk"]);
    let overlord = force_new_card_in_hand(&mut s, 1, "Overlord of the Balemurk");
    let crab = force_new_card_in_hand(&mut s, 0, "Crabomination");
    cast_card(&mut s, crab);
    crate::support::play::pay_rest(&mut s);
    for _ in 0..12 {
        if s.choose_target(Target::Player(PlayerId(1))) {
            break;
        }
        s.pass_priority();
    }
    for _ in 0..6 {
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::LookAndSelect {
            break;
        }
        s.pass_priority();
    }
    select_card(&mut s, overlord);
    assert_ne!(
        s.action_space().kind,
        managym::agent::action::ActionSpaceKind::PayOrNot,
        "no impending offer"
    );
    settle(&mut s);
    let permanent = permanent_of(&s, overlord).expect("overlord entered");
    assert_eq!(counters_of(&s, permanent, CounterKind::Time), 0);
    assert!(s.game().characteristics(permanent).is_creature());
}

/// Crabomination ruling: an artifact's mana value counts {X} as 0, so
/// sacrificing Engineered Explosives gives emerge no reduction.
#[test]
fn crabomination_emerge_counts_x_as_zero_for_the_sacrificed_artifact() {
    let mut s = five_color_unfunded_setup(&["Crabomination", "Engineered Explosives", "Forest"]);
    s.force_permanent_on_battlefield(0, "Engineered Explosives");
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "3BB", card
    ));
    assert!(crate::support::play::castable_with_pool(
        &mut s, "4BB", card
    ));
}

/// Galvanic Discharge (CR 107.14, 122.1): you get {E}{E}{E}, then may pay
/// any amount of {E}; it deals that much damage. One offer per payable
/// amount, counting energy the player already had.
fn galvanic_discharge_at(s: &mut Scenario, target: PermanentId) {
    s.set_player_mana_pool(0, "R");
    let card = force_new_card_in_hand(s, 0, "Galvanic Discharge");
    cast_card(s, card);
    assert!(s.choose_target(Target::Permanent(target)));
    s.pass_priority();
    s.pass_priority();
}

fn energy_of(s: &Scenario, player: usize) -> i32 {
    use managym::state::permanent::CounterKind;
    s.game().state.players[player]
        .counters
        .get(CounterKind::Energy)
}

#[test]
fn galvanic_discharge_pays_any_amount_of_the_energy_it_just_gave() {
    for (pay, dies, left) in [(0, false, 3), (1, false, 2), (2, true, 1), (3, true, 0)] {
        let mut s = five_color_setup(&["Galvanic Discharge", "Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        galvanic_discharge_at(&mut s, ogre);
        assert_eq!(energy_of(&s, 0), 3, "energy is gained before the payment");
        let labels = offer_labels(&s);
        assert_eq!(labels.len(), 4);
        s.step_action(pay);
        settle(&mut s);
        assert_eq!(energy_of(&s, 0), left);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
            dies,
            "paid {pay}"
        );
    }
}

#[test]
fn galvanic_discharge_offers_every_counter_it_can_pay() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Galvanic Discharge", "Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 9);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    galvanic_discharge_at(&mut s, ogre);
    assert_eq!(energy_of(&s, 0), 12);
    assert_eq!(
        offer_labels(&s).len(),
        13,
        "zero through twelve, never capped"
    );
}

/// An illegal target means the spell does not resolve: no {E} is gained.
#[test]
fn galvanic_discharge_gains_no_energy_when_its_target_is_gone() {
    let mut s = five_color_setup(&["Galvanic Discharge", "Gray Ogre", "Lightning Bolt"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "RR");
    let spell = force_new_card_in_hand(&mut s, 0, "Galvanic Discharge");
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(ogre)));
    let bolt_card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt_card);
    assert!(s.choose_target(Target::Permanent(ogre)));
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
    assert_eq!(energy_of(&s, 0), 0);
}

/// Oracle: "Choose target creature or planeswalker" — players are never legal.
#[test]
fn galvanic_discharge_cannot_target_a_player() {
    let mut s = five_color_setup(&["Galvanic Discharge", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "R");
    let card = force_new_card_in_hand(&mut s, 0, "Galvanic Discharge");
    cast_card(&mut s, card);
    assert!(!s.choose_target(Target::Player(PlayerId(1))));
    assert!(!s.choose_target(Target::Player(PlayerId(0))));
}

/// An Artifact Land is a land card, so Six does not give it retrace.
#[test]
fn six_gives_no_retrace_to_an_artifact_land() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::{has_action, now},
    };
    use managym::agent::action::Action;
    let mut s = five_color_unfunded_setup(&["Six", "Power Depot", "Forest"]);
    s.force_permanent_on_battlefield(0, "Six");
    let depot = plant_in_graveyard(&mut s, 0, "Power Depot");
    s.force_card_in_hand(0, "Forest");
    s.game_mut().scenario_refresh_priority().unwrap();
    let depot = now(&s, depot);
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == depot)
            || matches!(a, Action::CastSpell { object, .. } if *object == depot)
    ));
}

/// Six gives nonland permanent cards in your graveyard retrace during your
/// turn: cast one by discarding a land card.
#[test]
fn six_grants_retrace_to_permanent_cards_only_during_your_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::{find_owned_card, has_action, now, zone_of},
        play::{cast_card, select_card, settle},
    };
    use managym::{agent::action::Action, state::zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Six", "Gray Ogre", "Forest"]);
    s.force_permanent_on_battlefield(0, "Six");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.force_card_in_hand(0, "Forest");
    let forest = find_owned_card(&s, 0, "Forest");
    s.set_player_mana_pool(0, "1RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = now(&s, ogre);
    cast_card(&mut s, ogre);
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));

    let mut s = five_color_unfunded_setup(&["Six", "Gray Ogre", "Forest"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.force_card_in_hand(0, "Forest");
    s.set_player_mana_pool(0, "1RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = now(&s, ogre);
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == ogre)
    ));
}

/// Six: "Whenever Six attacks, mill three cards. You may put a land card from
/// among them into your hand."
#[test]
fn six_attack_mills_three_and_may_take_a_land_among_them() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::zone_of,
        play::{attack_with, pass_until, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&["Six", "Gray Ogre", "Forest", "Lightning Bolt"]);
    let six = s.force_permanent_on_battlefield(0, "Six");
    clear_summoning_sickness(&mut s, six);
    let top = pin_top(&mut s, &["Gray Ogre", "Forest", "Lightning Bolt"]);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, six);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, top[2]), Some(ZoneType::Graveyard));
}

/// A retrace spell that is countered goes back to the graveyard and may be
/// cast again by discarding another land.
#[test]
fn six_retrace_spell_countered_returns_to_the_graveyard() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::{find_owned_card, now, top_spell, zone_of},
        play::{cast_card, castable, pay_rest, select_card, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_unfunded_setup(&["Six", "Gray Ogre", "Forest", "Counterspell"]);
    s.force_permanent_on_battlefield(0, "Six");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    s.force_card_in_hand(0, "Forest");
    let forest = find_owned_card(&s, 0, "Forest");
    s.set_player_mana_pool(0, "1RR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let ogre = now(&s, ogre);
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, ogre);
    select_card(&mut s, forest);
    let spell = top_spell(&s).object;
    s.pass_priority();
    s.set_player_mana_pool(1, "UU");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
    let ogre = now(&s, ogre);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    force_new_card_in_hand(&mut s, 0, "Forest");
    s.set_player_mana_pool(0, "1RR");
    assert!(castable(&mut s, ogre), "retrace can cast it again");
}

/// XMage `SixTest::test_Retrace_Flash_YourTurnOnly`: a Flash creature in the
/// graveyard is retraceable only during your own turn.
#[test]
fn six_gives_a_flash_creature_no_retrace_on_the_opponents_turn() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::now,
        play::castable,
    };
    let mut s = five_color_unfunded_setup(&["Six", "Ambush Wolf", "Forest"]);
    s.force_permanent_on_battlefield(0, "Six");
    let wolf = plant_in_graveyard(&mut s, 0, "Ambush Wolf");
    s.force_card_in_hand(0, "Forest");
    s.set_player_mana_pool(0, "2G");
    s.game_mut().scenario_refresh_priority().unwrap();
    let wolf = now(&s, wolf);
    assert!(castable(&mut s, wolf), "my turn: retrace applies");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.set_player_mana_pool(0, "2G");
    assert!(
        !castable(&mut s, wolf),
        "their turn: no retrace despite Flash"
    );
}

/// XMage `SixTest::test_Retrace_Adventure`: the creature face of an Adventure
/// card in the graveyard has retrace; its instant Adventure face does not.
#[test]
fn six_grants_retrace_to_the_creature_face_of_an_adventure_card_only() {
    use crate::support::{
        game::{five_color_unfunded_setup, plant_in_graveyard},
        inspect::{find_owned_card, now, zone_of},
        play::{cast_card, cast_profiles, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Six", "Bonecrusher Giant", "Forest"]);
    s.force_permanent_on_battlefield(0, "Six");
    let giant = plant_in_graveyard(&mut s, 0, "Bonecrusher Giant");
    s.force_card_in_hand(0, "Forest");
    s.set_player_mana_pool(0, "2R");
    s.game_mut().scenario_refresh_priority().unwrap();
    let giant = now(&s, giant);
    let profiles = cast_profiles(&mut s, giant);
    assert!(profiles.contains(&SpellProfile::Front), "{profiles:?}");
    assert!(!profiles.contains(&SpellProfile::Adventure), "{profiles:?}");
    let forest = find_owned_card(&s, 0, "Forest");
    cast_card(&mut s, giant);
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Bonecrusher Giant").len(),
        1
    );
}

#[test]
fn six_allows_retrace_on_both_permanent_faces_of_valki() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_profile, cast_profiles, select_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Six", "Valki, God of Lies", "Forest"]);
    s.force_permanent_on_battlefield(0, "Six");
    let valki = plant_in_graveyard(&mut s, 0, "Valki, God of Lies");
    let forest = move_to_hand(&mut s, "Forest");
    s.set_player_mana_pool(0, "5BR");
    let profiles = cast_profiles(&mut s, valki);
    assert!(profiles.contains(&SpellProfile::Front));
    assert!(profiles.contains(&SpellProfile::BackFace));
    cast_profile(&mut s, valki, SpellProfile::BackFace);
    select_card(&mut s, forest);
    settle(&mut s);
    assert_eq!(zone_of(&s, forest), Some(ZoneType::Graveyard));
    assert_eq!(
        s.battlefield_permanents_named(0, "Tibalt, Cosmic Impostor")
            .len(),
        1
    );
}

/// Malevolent Rumble reveals four cards, puts a permanent card among them into
/// your hand and the rest into the graveyard, then creates an Eldrazi Spawn.
#[test]
fn malevolent_rumble_takes_a_permanent_and_mills_the_rest_before_the_spawn() {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::zone_of,
        play::{cast, pass_until, pay_rest, select_card, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};
    let mut s = five_color_setup(&[
        "Malevolent Rumble",
        "Gray Ogre",
        "Lightning Bolt",
        "Giant Growth",
    ]);
    let top = pin_top(
        &mut s,
        &["Lightning Bolt", "Gray Ogre", "Giant Growth", "Forest"],
    );
    cast(&mut s, "Malevolent Rumble");
    pay_rest(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    select_card(&mut s, top[1]);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[1]), Some(ZoneType::Hand));
    for rest in [top[0], top[2], top[3]] {
        assert_eq!(zone_of(&s, rest), Some(ZoneType::Graveyard));
    }
    assert_eq!(
        s.battlefield_permanents_named(0, "Eldrazi Spawn Token")
            .len(),
        1
    );
}

/// Emerge reduces only the generic part: an artifact worth more than the
/// whole generic {5} leaves {B}{B} to pay, and the colored mana is never
/// reduced.
#[test]
fn crabomination_emerge_reduces_generic_only_whatever_the_artifact_is_worth() {
    let mut s = five_color_unfunded_setup(&["Crabomination", "Wurmcoil Engine", "Forest"]);
    s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    assert!(crate::support::play::castable_with_pool(&mut s, "BB", card));
    assert!(!crate::support::play::castable_with_pool(&mut s, "B", card));
}

/// An artifact of mana value 0 may still be sacrificed for emerge; it reduces
/// nothing.
#[test]
fn crabomination_emerge_accepts_a_mana_value_zero_artifact_and_reduces_nothing() {
    let mut s = five_color_unfunded_setup(&["Crabomination", "Mox Jasper", "Forest"]);
    s.force_permanent_on_battlefield(0, "Mox Jasper");
    let card = force_new_card_in_hand(&mut s, 0, "Crabomination");
    assert!(!crate::support::play::castable_with_pool(
        &mut s, "3BB", card
    ));
    s.set_player_mana_pool(0, "5BB");
    cast_card(&mut s, card);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::PayCost { .. })));
}

/// A bestow permanent that enters without being cast is an enchantment
/// creature, never an Aura.
#[test]
fn springheart_nantuko_put_onto_the_battlefield_is_a_creature() {
    let (mut s, _cub, _nantuko) = springheart_setup();
    let id = s.force_permanent_on_battlefield(0, "Springheart Nantuko");
    let view = s.game().characteristics(id);
    assert!(view.is_creature() && view.types.is_enchantment());
    assert!(!view.has_subtype("Aura"));
}

/// CR 614.12, 702.103b: a bestowed permanent entering attached is an Aura, so
/// "creatures enter tapped" does not apply; when its target is gone it enters
/// as a creature and does.
#[test]
fn springheart_nantuko_bestowed_enters_untapped_under_a_creature_entry_replacement() {
    for vanished in [false, true] {
        let (mut s, cub, nantuko) = springheart_setup();
        s.force_permanent_on_battlefield(1, "Authority of the Consuls");
        cast_profile(&mut s, nantuko, BESTOWED);
        assert!(s.choose_target(Target::Permanent(cub)));
        if vanished {
            let cub_card = card_of(&s, cub);
            move_card(&mut s, cub_card, ZoneType::Graveyard);
        }
        settle(&mut s);
        let nantuko = permanent_named(&s, "Springheart Nantuko");
        assert_eq!(crate::support::inspect::tapped(&s, nantuko), vanished);
    }
}

/// CR 614.12, 702.103b: a bestowed permanent entering attached is an Aura, so
/// "whenever a creature you control enters" (Impact Tremors) does not see it;
/// entering as a creature (target gone) does.
#[test]
fn springheart_nantuko_bestowed_attached_does_not_trigger_creature_entry() {
    for vanished in [false, true] {
        let mut s =
            five_color_unfunded_setup(&["Springheart Nantuko", "Bear Cub", "Impact Tremors"]);
        let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
        let nantuko = force_new_card_in_hand(&mut s, 0, "Springheart Nantuko");
        s.set_player_mana_pool(0, "1G");
        s.force_permanent_on_battlefield(0, "Impact Tremors");
        cast_profile(&mut s, nantuko, BESTOWED);
        assert!(s.choose_target(Target::Permanent(cub)));
        if vanished {
            let cub_card = card_of(&s, cub);
            move_card(&mut s, cub_card, ZoneType::Graveyard);
        }
        settle(&mut s);
        s.assert_life(1, if vanished { 19 } else { 20 });
    }
}

/// CR 702.103f: a host that gains protection from green (Giver of Runes)
/// makes the green bestow Aura illegally attached; it becomes a creature
/// again instead of going to the graveyard (CR 704.5m does not apply).
#[test]
fn springheart_nantuko_host_gaining_protection_from_green_unattaches_it() {
    use crate::support::{
        game::clear_summoning_sickness,
        play::{activate_first, choose_entry_value},
    };
    let mut s = five_color_unfunded_setup(&["Springheart Nantuko", "Bear Cub", "Giver of Runes"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let giver = s.force_permanent_on_battlefield(0, "Giver of Runes");
    clear_summoning_sickness(&mut s, giver);
    let nantuko = force_new_card_in_hand(&mut s, 0, "Springheart Nantuko");
    s.set_player_mana_pool(0, "1G");
    cast_profile(&mut s, nantuko, BESTOWED);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    activate_first(&mut s, giver);
    assert!(s.choose_target(Target::Permanent(cub)));
    s.pass_priority();
    s.pass_priority();
    choose_entry_value(&mut s, "Green");
    settle(&mut s);
    let nantuko = permanent_named(&s, "Springheart Nantuko");
    let view = s.game().characteristics(nantuko);
    assert!(view.is_creature() && !view.has_subtype("Aura"));
}

/// An Aura isn't tapped when its host taps, and the bestow permanent stays
/// untapped when it becomes a creature.
#[test]
fn springheart_nantuko_stays_untapped_when_its_host_taps_and_leaves() {
    let (mut s, cub, nantuko) = springheart_setup();
    cast_profile(&mut s, nantuko, BESTOWED);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    s.game_mut().state.permanents[cub].as_mut().unwrap().tapped = true;
    let aura = permanent_named(&s, "Springheart Nantuko");
    assert!(!crate::support::inspect::tapped(&s, aura));
    let cub_card = card_of(&s, cub);
    move_card(&mut s, cub_card, ZoneType::Graveyard);
    settle(&mut s);
    let nantuko = permanent_named(&s, "Springheart Nantuko");
    assert!(s.game().characteristics(nantuko).is_creature());
    assert!(!crate::support::inspect::tapped(&s, nantuko));
}

/// Nadu, Winged Wisdom (CR 603.2, 603.4, 400.7): each creature's granted
/// trigger fires at most twice a turn.
mod nadu_winged_wisdom {
    use crate::support::{
        game::{five_color_setup_counts, pin_library_top, Scenario},
        inspect::permanent_named,
        play::{cast_card, flicker_permanent, settle},
    };
    use managym::state::game_object::{PermanentId, Target};

    fn forests(s: &Scenario) -> usize {
        s.battlefield_permanents_named(0, "Forest").len()
    }

    /// Cast a Giant Growth on `target`, leaving the spell and Nadu's
    /// trigger on the stack.
    fn target_with_growth(s: &mut Scenario, target: PermanentId) {
        let card = crate::support::game::force_new_card_in_hand(s, 0, "Giant Growth");
        cast_card(s, card);
        assert!(s.choose_target(Target::Permanent(target)));
    }

    fn board() -> (Scenario, PermanentId, PermanentId) {
        let mut s = five_color_setup_counts(&[
            ("Nadu, Winged Wisdom", 4),
            ("Giant Growth", 8),
            ("Unsummon", 4),
            ("Gray Ogre", 4),
        ]);
        let nadu = s.force_permanent_on_battlefield(0, "Nadu, Winged Wisdom");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        (s, nadu, ogre)
    }

    #[test]
    fn repeated_equip_counts_each_creature_separately() {
        use crate::support::play::{activate, spend_colorless};
        let mut s = five_color_setup_counts(&[
            ("Nadu, Winged Wisdom", 4),
            ("Gray Ogre", 8),
            ("Bonesplitter", 4),
        ]);
        let gear = s.force_permanent_on_battlefield(0, "Bonesplitter");
        let nadu = s.force_permanent_on_battlefield(0, "Nadu, Winged Wisdom");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        pin_library_top(
            &mut s,
            0,
            &["Gray Ogre", "Forest", "Gray Ogre", "Forest", "Forest"],
        );
        let before = forests(&s);
        for (count, target) in [(1, nadu), (2, ogre)] {
            for _ in 0..3 {
                activate(&mut s, gear, 0);
                assert!(s.choose_target(Target::Permanent(target)));
                spend_colorless(&mut s);
                settle(&mut s);
            }
            assert_eq!(forests(&s), before + count);
            assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Hand), count);
        }
    }

    #[test]
    fn one_spell_targeting_two_creatures_triggers_both() {
        use crate::support::{game::move_to_hand, play::cast_profile};
        let mut s = five_color_setup_counts(&[
            ("Nadu, Winged Wisdom", 4),
            ("Gray Ogre", 8),
            ("Fire // Ice", 4),
        ]);
        let nadu = s.force_permanent_on_battlefield(0, "Nadu, Winged Wisdom");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let fire = move_to_hand(&mut s, "Fire // Ice");
        pin_library_top(&mut s, 0, &["Gray Ogre", "Gray Ogre"]);
        cast_profile(&mut s, fire, super::SpellProfile::SplitLeft);
        assert!(s.choose_target(Target::Permanent(nadu)));
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Hand), 2);
    }

    #[test]
    fn a_creature_triggers_twice_each_turn_and_a_land_enters() {
        let (mut s, nadu, _) = board();
        pin_library_top(&mut s, 0, &["Forest", "Forest", "Forest"]);
        let before = forests(&s);
        for _ in 0..3 {
            target_with_growth(&mut s, nadu);
            settle(&mut s);
        }
        assert_eq!(forests(&s), before + 2, "the third targeting is capped");
    }

    #[test]
    fn a_nonland_card_goes_to_hand() {
        let (mut s, nadu, _) = board();
        pin_library_top(&mut s, 0, &["Gray Ogre"]);
        target_with_growth(&mut s, nadu);
        settle(&mut s);
        assert_eq!(
            s.zone_size(0, managym::state::zone::ZoneType::Hand),
            1,
            "the Ogre, not a land drop"
        );
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    #[test]
    fn each_creature_has_its_own_quota() {
        let (mut s, nadu, ogre) = board();
        pin_library_top(
            &mut s,
            0,
            &["Forest", "Forest", "Forest", "Forest", "Forest"],
        );
        let before = forests(&s);
        for target in [nadu, nadu, nadu, ogre, ogre, ogre] {
            target_with_growth(&mut s, target);
            settle(&mut s);
        }
        assert_eq!(forests(&s), before + 4);
    }

    #[test]
    fn triggers_already_on_the_stack_still_resolve_past_the_cap() {
        let (mut s, nadu, _) = board();
        pin_library_top(&mut s, 0, &["Forest", "Forest", "Forest"]);
        let before = forests(&s);
        for _ in 0..3 {
            target_with_growth(&mut s, nadu);
        }
        assert_eq!(
            s.game().state.stack_objects.len(),
            5,
            "3 spells, 2 triggers"
        );
        settle(&mut s);
        assert_eq!(forests(&s), before + 2);
    }

    /// Ruling 2024-06-07: a Nadu that leaves and returns grants a new
    /// ability, so each creature's quota starts over.
    #[test]
    fn a_returning_nadu_grants_a_fresh_ability() {
        let (mut s, nadu, ogre) = board();
        pin_library_top(
            &mut s,
            0,
            &["Forest", "Forest", "Forest", "Forest", "Forest"],
        );
        let before = forests(&s);
        for _ in 0..3 {
            target_with_growth(&mut s, ogre);
            settle(&mut s);
        }
        assert_eq!(forests(&s), before + 2);
        flicker_permanent(&mut s, nadu); // Nadu's own quota: 1 trigger
        settle(&mut s);
        assert_eq!(forests(&s), before + 3);
        let ogre = permanent_named(&s, "Gray Ogre");
        for _ in 0..3 {
            target_with_growth(&mut s, ogre);
            settle(&mut s);
        }
        assert_eq!(
            forests(&s),
            before + 5,
            "the new Nadu's ability triggers twice more"
        );
    }

    /// Ruling 2024-06-07: with multiple Nadus each permanent has that many
    /// independent instances of the ability; Sakashima's copy escapes the legend rule.
    #[test]
    fn two_nadus_grant_independent_quotas() {
        use crate::support::{game::move_to_hand, play::spend_colorless};
        use managym::agent::action::ActionSpaceKind;
        let mut s = five_color_setup_counts(&[
            ("Nadu, Winged Wisdom", 4),
            ("Giant Growth", 8),
            ("Gray Ogre", 4),
            ("Sakashima of a Thousand Faces", 4),
        ]);
        let nadu = s.force_permanent_on_battlefield(0, "Nadu, Winged Wisdom");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
        cast_card(&mut s, sakashima);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(nadu)));
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Nadu, Winged Wisdom")
                .len(),
            2
        );
        pin_library_top(&mut s, 0, &["Forest"; 12]);
        let before = forests(&s);
        for _ in 0..3 {
            target_with_growth(&mut s, ogre);
            settle(&mut s);
        }
        assert_eq!(
            forests(&s),
            before + 4,
            "two instances, two triggers each; the third targeting is capped"
        );
    }

    /// Ruling 2024-06-07: a creature that gains the ability after becoming
    /// the target does not trigger it.
    #[test]
    fn nadu_entering_after_the_target_was_chosen_does_not_trigger() {
        let mut s = five_color_setup_counts(&[
            ("Nadu, Winged Wisdom", 4),
            ("Giant Growth", 8),
            ("Gray Ogre", 4),
        ]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        pin_library_top(&mut s, 0, &["Forest"]);
        let before = forests(&s);
        target_with_growth(&mut s, ogre);
        crate::support::game::put_onto_battlefield(&mut s, 0, "Nadu, Winged Wisdom");
        settle(&mut s);
        assert_eq!(forests(&s), before);
    }

    /// Ruling 2024-06-07: triggers already on the stack resolve as normal
    /// after Nadu leaves.
    #[test]
    fn triggers_resolve_after_nadu_leaves() {
        let (mut s, nadu, ogre) = board();
        pin_library_top(&mut s, 0, &["Forest"]);
        let before = forests(&s);
        target_with_growth(&mut s, ogre);
        let object = crate::support::inspect::card_of(&s, nadu);
        crate::support::game::move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(forests(&s), before + 1);
    }

    /// CR 400.7: a flickered creature is a new object with a new quota.
    #[test]
    fn a_creature_that_changed_zones_has_a_fresh_quota() {
        let (mut s, _, ogre) = board();
        pin_library_top(&mut s, 0, &["Forest", "Forest", "Forest", "Forest"]);
        let before = forests(&s);
        target_with_growth(&mut s, ogre);
        settle(&mut s);
        target_with_growth(&mut s, ogre);
        settle(&mut s);
        flicker_permanent(&mut s, ogre); // capped: no trigger
        settle(&mut s);
        assert_eq!(forests(&s), before + 2);
        let ogre = permanent_named(&s, "Gray Ogre");
        target_with_growth(&mut s, ogre);
        settle(&mut s);
        assert_eq!(forests(&s), before + 3);
    }
}

const FILLER_LANDS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// `count` lands for player 0 that entered in an earlier turn as far as the
/// "token that entered this turn" check is concerned: lands are never tokens.
fn ocelot_lands(s: &mut Scenario, count: usize) {
    for index in 0..count {
        s.force_permanent_on_battlefield(0, FILLER_LANDS[index % FILLER_LANDS.len()]);
    }
}

fn citys_blessing(s: &Scenario, player: usize) -> bool {
    s.game().state.players[player].citys_blessing
}

fn gained_life_this_turn(s: &mut Scenario) {
    s.game_mut().state.turn.history[0].life_gained = 3;
}

fn cat_tokens(s: &Scenario) -> usize {
    s.battlefield_permanents_named(0, "Cat Token").len()
}

/// CR 702.131a, 702.131b: the tenth permanent its controller controls (the
/// ascend permanent included) grants the blessing at once, and it lasts.
#[test]
fn ocelot_pride_gives_the_citys_blessing_as_the_tenth_permanent_and_it_lasts() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 8);
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(!citys_blessing(&s, 0), "nine permanents are not enough");
    s.game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    settle(&mut s);
    assert!(citys_blessing(&s, 0), "the tenth permanent grants it");
    assert!(!citys_blessing(&s, 1));
    assert!(
        s.game().state.stack_objects.is_empty(),
        "ascend is a static ability and never uses the stack"
    );
    for viewer in [0, 1] {
        let view = Observation::for_player(s.game(), PlayerId(viewer));
        assert!(view.agent.citys_blessing == (viewer == 0));
        assert!(view.opponent.citys_blessing == (viewer == 1));
    }

    // Losing permanents, even Ocelot Pride itself, does not lose it.
    let pride = permanent_named(&s, "Ocelot Pride");
    let object = s.game().permanent_object(pride).unwrap();
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Ocelot Pride").is_empty());
    assert!(citys_blessing(&s, 0));
}

/// The second Treasure is both the third story permanent and the tenth
/// permanent. Each designation still requires its own live ability.
#[test]
fn ascend_and_storied_check_the_same_entry_after_restore() {
    use crate::support::game::until_end_of_turn;

    for (story, blessing) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut s = five_color_setup(&["Ocelot Pride", "Thorin Oakenshield"]);
        ocelot_lands(&mut s, 6);
        let cat = s.force_permanent_on_battlefield(0, "Ocelot Pride");
        let thorin = s.force_permanent_on_battlefield(0, "Thorin Oakenshield");
        for (id, active) in [(cat, blessing), (thorin, story)] {
            if !active {
                until_end_of_turn(&mut s, id, Modification::LoseAllAbilities);
            }
        }
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        settle(&mut s);
        assert!(!s.game().state.players[0].enduring_story);
        assert!(!citys_blessing(&s, 0));
        s.assert_exact_restore(|s| {
            s.game_mut()
                .create_token("token.treasure", PlayerId(0))
                .unwrap();
            settle(s);
            assert_eq!(s.game().state.players[0].enduring_story, story);
            assert_eq!(citys_blessing(s, 0), blessing);
        });
    }
}

/// Ten permanents without an ascend permanent never grant the blessing, and
/// entering with fewer than ten does not either; the check is the ascend
/// permanent's own static ability.
#[test]
fn ascend_needs_an_ascend_permanent_and_ten_permanents() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 12);
    settle(&mut s);
    assert!(!citys_blessing(&s, 0), "ten permanents alone grant nothing");
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(
        citys_blessing(&s, 0),
        "an ascend permanent notices ten at once"
    );

    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 7);
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(!citys_blessing(&s, 0));
}

/// Spells on the stack are not permanents, so they do not count toward ten.
#[test]
fn spells_on_the_stack_do_not_count_toward_the_citys_blessing() {
    let mut s = five_color_setup(&["Ocelot Pride", "Lightning Bolt"]);
    ocelot_lands(&mut s, 8);
    enter_and_settle(&mut s, "Ocelot Pride");
    let card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, card);
    target_opponent(&mut s);
    top_spell(&s);
    assert!(!citys_blessing(&s, 0), "nine permanents and a spell");
}

/// "Gained life this turn" is the intervening condition: without it the end
/// step does nothing, even with the blessing.
#[test]
fn ocelot_pride_needs_life_gained_this_turn() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(citys_blessing(&s, 0));
    s.advance_to_active_step(0, StepKind::End);
    assert!(s.game().state.stack_objects.is_empty());
    settle(&mut s);
    assert_eq!(cat_tokens(&s), 0);
}

/// Ruling: the Cat token can be the tenth permanent, and the blessing it
/// grants mid-resolution applies to the copy step of the same resolution.
#[test]
fn ocelot_pride_cat_as_the_tenth_permanent_is_copied_in_the_same_resolution() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 7);
    enter_and_settle(&mut s, "Ocelot Pride");
    // Eight permanents: the Cat is the ninth, so no blessing, no copy.
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 1);
    assert!(!citys_blessing(&s, 0));

    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 8);
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(!citys_blessing(&s, 0));
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert!(citys_blessing(&s, 0), "the Cat was the tenth permanent");
    assert_eq!(cat_tokens(&s), 2, "the Cat and its copy");
}

#[test]
fn ocelot_pride_copies_only_new_tokens_with_the_blessing() {
    for blessed in [false, true] {
        let mut s = five_color_setup(&["Ocelot Pride"]);
        if blessed {
            ocelot_lands(&mut s, 9);
        }
        enter_and_settle(&mut s, "Ocelot Pride");
        s.game_mut()
            .create_token("token.treasure", PlayerId(0))
            .unwrap();
        settle(&mut s);
        let copies = if blessed { 2 } else { 1 };
        for turn in 1..=2 {
            gained_life_this_turn(&mut s);
            s.advance_to_active_step(0, StepKind::End);
            resolve_top(&mut s);
            assert_eq!(cat_tokens(&s), turn * copies);
            assert_eq!(
                s.battlefield_permanents_named(0, "Treasure Token").len(),
                copies
            );
            if turn == 1 {
                s.advance_to_active_step(1, StepKind::Main);
                s.advance_to_active_step(0, StepKind::Main);
            }
        }
    }
}

/// Every token that entered this turn is copied once, simultaneously: the new
/// Cat, an earlier Treasure, and nothing the copies themselves make.
#[test]
fn ocelot_pride_copies_each_token_that_entered_this_turn_once() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    s.game_mut()
        .create_token("token.treasure", PlayerId(1))
        .unwrap();
    settle(&mut s);
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
    assert_eq!(
        s.battlefield_permanents_named(1, "Treasure Token").len(),
        1,
        "only tokens you control"
    );
}

/// Cranial Insertion 4324 Q9 (CR 603.2d, 707.2): Delney doubles Ocelot Pride's
/// end-step trigger; the second instance also copies the first instance's Cat
/// and its copy, so the end step makes six Cats in all.
#[test]
fn ocelot_pride_under_delney_makes_six_cats_with_the_citys_blessing() {
    let mut s = five_color_setup(&["Ocelot Pride", "Delney, Streetwise Lookout"]);
    ocelot_lands(&mut s, 7);
    s.force_permanent_on_battlefield(0, "Delney, Streetwise Lookout");
    enter_and_settle(&mut s, "Ocelot Pride");
    s.game_mut().state.players[0].citys_blessing = true;
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    if s.action_space().kind == ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }
    assert_eq!(s.game().state.stack_objects.len(), 2, "one per instance");
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 2, "the Cat and its copy");
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 6, "a new Cat, then copies of all three");
}

/// Tokens that entered in an earlier turn are not copied.
#[test]
fn ocelot_pride_ignores_tokens_from_earlier_turns() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    s.game_mut()
        .create_token("token.treasure", PlayerId(0))
        .unwrap();
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 2);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Ocelot Pride need not have been out when the life was gained: lifegain
/// earlier in the turn still triggers it at the end step.
#[test]
fn ocelot_pride_counts_life_gained_before_it_entered() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    gained_life_this_turn(&mut s);
    enter_and_settle(&mut s, "Ocelot Pride");
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert_eq!(cat_tokens(&s), 1);
}

/// The tenth permanent grants the blessing before it can leave to the
/// state-based action that kills a 0/0 token.
#[test]
fn citys_blessing_arrives_before_the_tenth_permanent_dies_to_state_based_actions() {
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 8);
    enter_and_settle(&mut s, "Ocelot Pride");
    assert!(!citys_blessing(&s, 0));
    s.game_mut()
        .create_token("token.fractal", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    assert!(
        s.battlefield_permanents_named(0, "Fractal Token")
            .is_empty(),
        "the 0/0 token died"
    );
    assert!(citys_blessing(&s, 0));
}

/// A token copy copies the original's copiable values only: not its counters
/// or tapped state.
#[test]
fn ocelot_pride_copies_do_not_copy_counters_or_tapped_state() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    let cat = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    {
        let row = s.game_mut().state.permanents[cat].as_mut().unwrap();
        row.tapped = true;
        row.counters.change(CounterKind::PlusOnePlusOne, 2);
    }
    settle(&mut s);
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    let cats = s.battlefield_permanents_named(0, "Cat Token");
    assert_eq!(cats.len(), 4, "two Cats and a copy of each");
    let pt = |id| s.game().characteristics(id).pt();
    assert_eq!(cats.iter().filter(|&&id| pt(id) == (3, 3)).count(), 1);
    assert_eq!(cats.iter().filter(|&&id| pt(id) == (1, 1)).count(), 3);
    assert_eq!(
        cats.iter()
            .filter(|&&id| s.game().state.permanents[id].as_ref().unwrap().tapped)
            .count(),
        1
    );
}

/// A copy of a token that is itself a copy uses the original token's
/// copiable values: here Darkstar Augur's name and abilities with the 1/1
/// exception its offspring token was made with (CR 707.9b).
#[test]
fn ocelot_pride_copy_of_a_token_copy_keeps_the_copied_values() {
    use crate::support::{game::five_color_unfunded_setup, play::choose};
    use managym::state::player::ManaPayment;
    let mut s = five_color_unfunded_setup(&["Ocelot Pride", "Darkstar Augur"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    let augur = force_new_card_in_hand(&mut s, 0, "Darkstar Augur");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2BB");
    cast_card(&mut s, augur);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Darkstar Augur").len(), 2);
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    let augurs = s.battlefield_permanents_named(0, "Darkstar Augur");
    assert_eq!(
        augurs.len(),
        3,
        "the token's copy is another Darkstar Augur"
    );
    let small = augurs
        .iter()
        .filter(|&&id| s.game().characteristics(id).pt() == (1, 1))
        .count();
    assert_eq!(small, 2, "the token and its copy are 1/1");
}

/// Abilities of the created tokens trigger as the copies enter.
#[test]
fn ocelot_pride_token_copies_trigger_their_enters_abilities() {
    use crate::support::play::pass_until;
    let mut s = five_color_setup(&["Ocelot Pride"]);
    ocelot_lands(&mut s, 9);
    enter_and_settle(&mut s, "Ocelot Pride");
    s.game_mut()
        .create_token("token.reliquary_dragon", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
    gained_life_this_turn(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    s.pass_priority();
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 14);
    assert_eq!(
        s.battlefield_permanents_named(0, "Reliquary Dragon").len(),
        2
    );
}

const PHELIA: &str = "Phelia, Exuberant Shepherd";

fn phelia_targets_ogre(victim_side: usize) -> (Scenario, PermanentId, ObjectId) {
    let mut s = five_color_setup(&[
        PHELIA,
        "Gray Ogre",
        "Bear Cub",
        "Stifle",
        "Ephemerate",
        "Infernal Grasp",
    ]);
    let phelia = s.force_permanent_on_battlefield(0, PHELIA);
    clear_summoning_sickness(&mut s, phelia);
    let victim = s.force_permanent_on_battlefield(victim_side, "Gray Ogre");
    let card = card_of(&s, victim);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[phelia]);
    assert!(s.choose_target(Target::Permanent(victim)));
    (s, phelia, card)
}

fn phelia_flickers(victim_side: usize) -> (Scenario, PermanentId, ObjectId) {
    let (mut s, phelia, card) = phelia_targets_ogre(victim_side);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    (s, phelia, card)
}

#[test]
fn phelia_returns_your_permanent_and_grows() {
    let (s, phelia, card) = phelia_flickers(0);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(s.game().characteristics(phelia).pt(), (3, 3));
}

#[test]
fn phelia_returns_an_opponents_permanent_without_growing() {
    let (s, phelia, card) = phelia_flickers(1);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert_eq!(s.game().characteristics(phelia).pt(), (2, 2));
}

/// Ruling 2024-06-07 and CR 400.7. The return survives the source, but
/// the counter cannot follow Phelia through exile.
#[test]
fn phelia_leaving_still_returns_the_exiled_card_at_the_end_step() {
    for (spell, mana) in [("Ephemerate", "W"), ("Infernal Grasp", "BB")] {
        for respond in [true, false] {
            let (mut s, phelia, card) = phelia_targets_ogre(0);
            let original = s.game().permanent_object(phelia).unwrap();
            if !respond {
                settle(&mut s);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            }
            s.set_player_mana_pool(0, mana);
            cast(&mut s, spell);
            assert!(s.choose_target(Target::Permanent(phelia)));
            resolve_top(&mut s);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
            s.advance_to_active_step(0, StepKind::End);
            settle(&mut s);
            assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
            if spell == "Ephemerate" {
                let new = permanent_named(&s, PHELIA);
                assert_ne!(s.game().permanent_object(new), Some(original));
                assert_eq!(s.game().characteristics(new).pt(), (2, 2));
            } else {
                assert!(s.battlefield_permanents_named(0, PHELIA).is_empty());
            }
        }
    }
}

#[test]
fn stifling_phelias_first_return_leaves_only_that_card_exiled() {
    let (mut s, phelia, ogre) = phelia_targets_ogre(0);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::End);
    let ability = Target::StackAbility(s.game().state.stack_objects.last().unwrap().id());
    s.set_player_mana_pool(0, "U");
    cast(&mut s, "Stifle");
    assert!(s.choose_target(ability));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let card = card_of(&s, cub);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[phelia]);
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    s.advance_to_active_step(0, StepKind::End);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(s.game().characteristics(phelia).pt(), (3, 3));
}

const TAMIYO_STUDENT: &str = "Tamiyo, Inquisitive Student";
const TAMIYO_SCHOLAR: &str = "Tamiyo, Seasoned Scholar";

#[test]
fn tamiyo_investigates_on_attack() {
    let mut s = five_color_setup(&[TAMIYO_STUDENT]);
    let student = s.force_permanent_on_battlefield(0, TAMIYO_STUDENT);
    clear_summoning_sickness(&mut s, student);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[student]);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    assert_eq!(permanent_named(&s, TAMIYO_STUDENT), student);
}

/// Drawing a third card in a turn exiles Tamiyo and returns her as a
/// planeswalker with her printed loyalty (CR 712.14).
#[test]
fn tamiyo_inquisitive_student_transforms_on_the_third_draw_of_a_turn() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest"]);
    s.force_permanent_on_battlefield(0, TAMIYO_STUDENT);
    s.game_mut().draw_cards(PlayerId(0), 2);
    assert!(s.battlefield_permanents_named(0, TAMIYO_STUDENT).len() == 1);
    s.game_mut().draw_cards(PlayerId(0), 1);
    settle(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, TAMIYO_STUDENT).is_empty());
    let walker = permanent_named(&s, TAMIYO_SCHOLAR);
    assert_eq!(
        s.game().state.permanents[walker]
            .as_ref()
            .unwrap()
            .counters
            .get(CounterKind::Loyalty),
        2
    );
}

/// −7 draws half the library rounded up and gives no maximum hand size.
#[test]
fn tamiyo_seasoned_scholar_minus_seven_draws_half_the_library_and_lifts_the_hand_limit() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest"]);
    let walker = scholar_at_seven(&mut s);
    crate::support::game::set_counters(&mut s, walker, CounterKind::Loyalty, 8);
    let library_before = s.zone_size(0, ZoneType::Library);
    let hand_before = s.zone_size(0, ZoneType::Hand);
    activate(&mut s, walker, 2);
    resolve_top(&mut s);
    settle(&mut s);
    let drawn = (library_before + 1) / 2;
    s.assert_zone_size(0, ZoneType::Hand, hand_before + drawn);
    s.assert_zone_size(0, ZoneType::Library, library_before - drawn);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 1);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.assert_zone_size(0, ZoneType::Hand, hand_before + drawn);
}

/// Tamiyo, Seasoned Scholar on the battlefield with 7 loyalty during player 0's
/// precombat main phase.
fn scholar_at_seven(s: &mut Scenario) -> PermanentId {
    use managym::state::permanent::CounterKind;
    s.force_permanent_on_battlefield(0, TAMIYO_STUDENT);
    s.game_mut().draw_cards(PlayerId(0), 3);
    settle(s);
    resolve_top(s);
    settle(s);
    let walker = permanent_named(s, TAMIYO_SCHOLAR);
    crate::support::game::set_counters(s, walker, CounterKind::Loyalty, 7);
    crate::support::play::next_precombat_main_of(s, 0);
    walker
}

/// Ruling [2024-06-07]: the returned planeswalker may use a loyalty ability
/// the turn she enters, but only at sorcery timing.
#[test]
fn tamiyo_seasoned_scholar_activates_the_turn_she_enters_only_at_sorcery_timing() {
    use crate::support::inspect::can_activate;
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest"]);
    s.force_permanent_on_battlefield(0, TAMIYO_STUDENT);
    s.game_mut().draw_cards(PlayerId(0), 3);
    settle(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    let walker = permanent_named(&s, TAMIYO_SCHOLAR);
    crate::support::play::next_precombat_main_of(&mut s, 0);
    assert!(can_activate(&s, walker), "main phase, empty stack");
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_activate(&s, walker), "not during combat");
}

/// Ruling [2024-06-07]: a transform effect on the front-face creature makes a
/// planeswalker with no loyalty counters, which goes to the graveyard.
#[test]
fn tamiyo_inquisitive_student_transformed_by_a_spell_dies_without_loyalty() {
    use managym::state::ability::{Effect, ObjectSelector, TargetSpec};
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Unsummon"]);
    let student = s.force_permanent_on_battlefield(0, TAMIYO_STUDENT);
    let card = card_of(&s, student);
    let spell = crate::support::game::move_to_hand(&mut s, "Unsummon");
    s.game_mut().state[spell].spell_effects = vec![Effect::Transform {
        what: ObjectSelector::target(TargetSpec::creature()),
        may: false,
    }]
    .into();
    cast_card(&mut s, spell);
    assert!(s.choose_target(Target::Permanent(student)));
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, TAMIYO_SCHOLAR).is_empty());
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
}

/// Ruling [2024-06-07]: the emblem's "no maximum hand size" and Necrodominance's
/// "maximum hand size is five" apply in timestamp order.
#[test]
fn tamiyo_seasoned_scholar_emblem_and_necrodominance_apply_in_timestamp_order() {
    for emblem_first in [true, false] {
        let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest", "Necrodominance"]);
        let walker = scholar_at_seven(&mut s);
        if emblem_first {
            activate(&mut s, walker, 2);
            resolve_top(&mut s);
            settle(&mut s);
            s.force_permanent_on_battlefield(0, "Necrodominance");
        } else {
            s.force_permanent_on_battlefield(0, "Necrodominance");
            activate(&mut s, walker, 2);
            resolve_top(&mut s);
            settle(&mut s);
        }
        let expected = if emblem_first { Some(5) } else { None };
        assert_eq!(
            s.game().maximum_hand_size(PlayerId(0)),
            expected,
            "emblem_first={emblem_first}"
        );
    }
}

/// Ruling [2024-06-07]: the back face's color indicator makes Tamiyo green and blue.
#[test]
fn tamiyo_seasoned_scholar_is_green_and_blue() {
    use managym::state::mana::Color;
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest"]);
    let walker = scholar_at_seven(&mut s);
    let colors = s.game().characteristics(walker).colors.clone();
    assert_eq!(colors, [Color::Blue, Color::Green].into_iter().collect());
}

/// +2: a creature attacking its controller's opponent gets -1/-0; the trigger
/// is not limited to the turn it was activated.
#[test]
fn tamiyo_seasoned_scholar_plus_two_shrinks_creatures_attacking_you() {
    use crate::support::{game::clear_summoning_sickness, inspect::counters_of, play::choose};
    use managym::{flow::combat::AttackTarget, state::permanent::CounterKind};
    let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest", "Gray Ogre"]);
    let walker = scholar_at_seven(&mut s);
    let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, own);
    let at_player = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let at_walker = s.force_permanent_on_battlefield(1, "Gray Ogre");
    clear_summoning_sickness(&mut s, at_player);
    clear_summoning_sickness(&mut s, at_walker);
    activate(&mut s, walker, 0);
    resolve_top(&mut s);
    settle(&mut s);
    let loyalty = counters_of(&s, walker, CounterKind::Loyalty);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[own]);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 18);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    let tamiyo = s.game().permanent_object(walker).unwrap();
    while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
        choose(&mut s, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack, .. }
                if (*permanent == at_player && *attack == Some(AttackTarget::Player(PlayerId(0))))
                    || (*permanent == at_walker && *attack == Some(AttackTarget::Permanent(tamiyo))))
        });
    }
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    s.assert_life(0, 19);
    assert_eq!(
        counters_of(&s, walker, CounterKind::Loyalty),
        loyalty - 1,
        "a creature attacking the planeswalker is shrunk too"
    );
}

/// -3: a green card returned this way adds one mana of any color, not five.
#[test]
fn tamiyo_seasoned_scholar_minus_three_adds_one_mana_for_a_green_card_only() {
    use crate::support::game::plant_in_graveyard;
    for (card, mana) in [("Giant Growth", 1), ("Lightning Bolt", 0)] {
        let mut s = five_color_setup(&[TAMIYO_STUDENT, "Forest", card]);
        let walker = scholar_at_seven(&mut s);
        let spell = plant_in_graveyard(&mut s, 0, card);
        activate(&mut s, walker, 1);
        assert!(s.choose_target(Target::GraveyardCard(spell)));
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Hand), "{card}");
        assert_eq!(s.game().state.players[0].mana_pool.total(), mana, "{card}");
    }
}

mod nethergoyf {
    use super::*;
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{permanent_of, zone_of},
        play::{castable, choose, pay_rest, select_card},
    };

    const NAME: &str = "Nethergoyf";

    fn setup(graveyard: &[&str]) -> (Scenario, ObjectId, Vec<ObjectId>) {
        let mut names = vec![NAME];
        names.extend(graveyard);
        let mut s = five_color_setup(&names);
        let goyf = plant_in_graveyard(&mut s, 0, NAME);
        let cards = graveyard
            .iter()
            .map(|name| plant_in_graveyard(&mut s, 0, name))
            .collect();
        (s, goyf, cards)
    }

    fn finish_offered(s: &Scenario) -> bool {
        s.action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }))
    }

    /// Its power counts card types among cards in your graveyard, not cards,
    /// and the toughness is one more (Rulings #1, #2, #3).
    #[test]
    fn counts_distinct_card_types_among_graveyard_cards() {
        let mut s =
            five_color_setup(&[NAME, "Hill Giant", "Hill Giant", "Sol Ring", "Dryad Arbor"]);
        let goyf = s.force_permanent_on_battlefield(0, NAME);
        assert_eq!(s.game().characteristics(goyf).pt(), (0, 1));
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        plant_in_graveyard(&mut s, 0, "Hill Giant");
        assert_eq!(s.game().characteristics(goyf).pt(), (1, 2));
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
        // A land creature adds only its land type.
        plant_in_graveyard(&mut s, 0, "Dryad Arbor");
        assert_eq!(s.game().characteristics(goyf).pt(), (3, 4));
    }

    /// Ruling: the characteristic-defining ability works in all zones, not
    /// just the battlefield.
    #[test]
    fn its_size_is_defined_in_every_zone() {
        let (mut s, goyf, _) = setup(&["Lightning Bolt"]);
        // In the graveyard it counts itself (creature) and the Bolt (instant).
        assert_eq!(s.game().object_pt(goyf).0, 2);
        let hand = crate::support::game::move_card(&mut s, goyf, ZoneType::Hand);
        assert_eq!(s.game().object_pt(hand).0, 1, "only the Bolt remains");
        let exile = crate::support::game::move_card(&mut s, hand, ZoneType::Exile);
        assert_eq!(s.game().object_pt(exile).0, 1);
    }

    /// Ruling: it counts card types, not cards: artifact creature cards add
    /// two types however many there are.
    #[test]
    fn counts_types_not_cards_for_artifact_creatures() {
        let mut s = five_color_setup(&[NAME, "Golos, Tireless Pilgrim", "Sol Ring"]);
        let goyf = s.force_permanent_on_battlefield(0, NAME);
        plant_in_graveyard(&mut s, 0, "Golos, Tireless Pilgrim");
        assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
        plant_in_graveyard(&mut s, 0, "Golos, Tireless Pilgrim");
        plant_in_graveyard(&mut s, 0, "Sol Ring");
        assert_eq!(s.game().characteristics(goyf).pt(), (2, 3));
    }

    /// Escape needs four card types among other cards: three types plus the
    /// Nethergoyf itself is not enough.
    #[test]
    fn escape_needs_four_types_among_other_cards() {
        let (mut s, goyf, _) = setup(&["Lightning Bolt", "Sol Ring", "Forest"]);
        assert!(!castable(&mut s, goyf));
        let (mut s, goyf, _) = setup(&["Lightning Bolt", "Sol Ring", "Forest", "Hill Giant"]);
        assert!(castable(&mut s, goyf));
    }

    /// Cards are exiled one at a time; the payer may finish once four types
    /// are chosen, or keep exiling more than needed.
    #[test]
    fn escape_exiles_any_number_once_four_types_are_chosen() {
        let (mut s, goyf, cards) = setup(&[
            "Lightning Bolt",
            "Sol Ring",
            "Forest",
            "Hill Giant",
            "Hill Giant",
        ]);
        cast_card(&mut s, goyf);
        spend_colorless(&mut s);
        for &card in &cards[..3] {
            select_card(&mut s, card);
            assert!(!finish_offered(&s));
        }
        select_card(&mut s, cards[3]);
        assert!(finish_offered(&s));
        select_card(&mut s, cards[4]);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        pay_rest(&mut s);
        for card in cards {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
        settle(&mut s);
        assert!(permanent_of(&s, goyf).is_some());
    }

    #[test]
    fn escape_can_leave_or_exile_redundant_artifact_creatures() {
        for (total, paid, pt) in [(1, 1, (0, 1)), (5, 4, (2, 3)), (5, 5, (0, 1))] {
            let mut s = crate::support::game::five_color_setup_counts(&[
                (NAME, 4),
                ("Juggernaut", 8),
                ("Bitterblossom", 4),
            ]);
            let goyf = plant_in_graveyard(&mut s, 0, NAME);
            let mut cards: Vec<_> = (0..total)
                .map(|_| plant_in_graveyard(&mut s, 0, "Juggernaut"))
                .collect();
            cards.push(plant_in_graveyard(&mut s, 0, "Bitterblossom"));
            cast_card(&mut s, goyf);
            spend_colorless(&mut s);
            select_card(&mut s, cards[total]);
            assert!(!finish_offered(&s));
            for &card in &cards[..paid] {
                select_card(&mut s, card);
                assert!(finish_offered(&s));
            }
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
            pay_rest(&mut s);
            settle(&mut s);
            for (i, card) in cards.into_iter().enumerate() {
                let zone = if i < paid || i == total {
                    ZoneType::Exile
                } else {
                    ZoneType::Graveyard
                };
                assert_eq!(zone_of(&s, card), Some(zone));
            }
            assert_eq!(
                s.game()
                    .characteristics(permanent_of(&s, goyf).unwrap())
                    .pt(),
                pt
            );
        }
    }

    /// A dual-typed card contributes each of its types.
    #[test]
    fn escape_counts_every_type_of_a_multitype_card() {
        let (mut s, goyf, cards) = setup(&["Dryad Arbor", "Sol Ring", "Pacifism"]);
        cast_card(&mut s, goyf);
        spend_colorless(&mut s);
        for &card in &cards[..2] {
            select_card(&mut s, card);
            assert!(!finish_offered(&s));
        }
        select_card(&mut s, cards[2]);
        assert!(finish_offered(&s));
    }
}

/// CR 701.43a: an exerted Arena of Glory misses its controller's next untap
/// step only. It can be exerted again after untapping (CR 701.43b).
#[test]
fn arena_of_glory_exert_skips_exactly_the_next_untap_step() {
    let mut s = five_color_setup(&["Arena of Glory"]);
    let arena = exert_arena(&mut s);
    assert!(tapped(&s, arena));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, arena), "exerted: it skipped this untap step");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, arena), "the restriction is gone");

    s.set_player_mana_pool(0, "R");
    activate(&mut s, arena, 0);
    choose_mode(&mut s, 0);
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, arena), "the second exert skips the next untap");
}

/// Tapping alone (no exert) adds one {R} and untaps normally.
#[test]
fn arena_of_glory_plain_tap_adds_one_red_and_untaps() {
    let mut s = five_color_setup(&["Arena of Glory"]);
    s.allow_priority_floats();
    let arena = s.force_permanent_on_battlefield(0, "Arena of Glory");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == arena),
    );
    assert!(tapped(&s, arena));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, arena));
}

/// CR 701.43b: a permanent that is still exerted can be exerted again the same
/// turn once something untaps it (Deserted Temple); the new exert skips the
/// controller's next untap step.
#[test]
fn arena_of_glory_re_exerts_after_deserted_temple_untaps_it_the_same_turn() {
    let mut s = five_color_setup(&["Arena of Glory", "Deserted Temple"]);
    let arena = exert_arena(&mut s);
    assert!(tapped(&s, arena));
    let temple = s.force_permanent_on_battlefield(0, "Deserted Temple");
    s.set_player_mana_pool(0, "C");
    activate(&mut s, temple, 0);
    assert!(s.choose_target(Target::Permanent(arena)));
    settle(&mut s);
    assert!(
        !tapped(&s, arena),
        "Deserted Temple untapped the exerted Arena"
    );
    s.set_player_mana_pool(0, "R");
    activate(&mut s, arena, 0);
    choose_mode(&mut s, 0);
    assert!(tapped(&s, arena));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, arena), "the second exert skips the next untap");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, arena), "and only the next one");
}

/// XMage `ArenaOfGloryTest.test_TwoCreatureHaste`: the exerted {R}{R} split
/// across two one-drops gives both haste until end of turn (CR 106.6).
#[test]
fn arena_of_glory_split_mana_grants_two_creatures_haste() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Dwarven Mauler"]);
    let arena = exert_arena(&mut s);
    for _ in 0..2 {
        let mauler = force_new_card_in_hand(&mut s, 0, "Dwarven Mauler");
        cast_card(&mut s, mauler);
        pay_rest(&mut s);
        settle(&mut s);
    }
    let maulers = s.battlefield_permanents_named(0, "Dwarven Mauler");
    assert_eq!(maulers.len(), 2);
    for &mauler in &maulers {
        assert!(s
            .game()
            .characteristics(mauler)
            .keywords
            .has(Keyword::Haste));
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(tapped(&s, arena));
    for mauler in maulers {
        assert!(!s
            .game()
            .characteristics(mauler)
            .keywords
            .has(Keyword::Haste));
    }
}

/// Arena's ordinary red mana grants no haste and does not skip an untap.
#[test]
fn arena_of_glory_mana_not_spent_on_a_creature_gives_no_haste() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Dwarven Mauler"]);
    s.allow_priority_floats();
    let arena = s.force_permanent_on_battlefield(0, "Arena of Glory");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent,.. } if *permanent == arena),
    );
    let mauler = force_new_card_in_hand(&mut s, 0, "Dwarven Mauler");
    cast_card(&mut s, mauler);
    pay_rest(&mut s);
    settle(&mut s);
    let mauler = permanent_named(&s, "Dwarven Mauler");
    assert!(!s
        .game()
        .characteristics(mauler)
        .keywords
        .has(Keyword::Haste));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, arena));
}

/// Delirium gates Shifting Woodland: with three card types in the graveyard it
/// cannot be activated; with four it becomes a copy of a permanent card there
/// until end of turn (CR 707.2) and reverts afterwards.
#[test]
fn shifting_woodland_needs_delirium_then_copies_a_graveyard_permanent() {
    use crate::support::{game::plant_in_graveyard, play::offers_ability};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Gray Ogre",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    s.allow_priority_floats();
    let woodland = s.force_permanent_on_battlefield(0, "Shifting Woodland");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 0, "Sol Ring");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    assert!(!offers_ability(&mut s, woodland, 0), "three types");
    plant_in_graveyard(&mut s, 0, "Mountain");
    assert!(offers_ability(&mut s, woodland, 0), "four types");
    s.set_player_mana_pool(0, "CCGG");
    activate(&mut s, woodland, 0);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    let view = s.game().characteristics(woodland);
    assert!(view.is_creature() && !view.is_land());
    assert_eq!(view.pt(), (2, 2));
    drop(view);
    s.advance_to_active_step(1, StepKind::Upkeep);
    let view = s.game().characteristics(woodland);
    assert!(view.is_land() && !view.is_creature());
}

/// Ruling 2024-06-07: Arena of Glory and Shifting Woodland enter untapped only
/// when their controller already controls a Mountain or Forest respectively.
#[test]
fn arena_of_glory_and_shifting_woodland_enter_untapped_only_with_their_basic() {
    use crate::support::inspect::permanent_of;

    for (land, basic) in [
        ("Arena of Glory", "Mountain"),
        ("Shifting Woodland", "Forest"),
    ] {
        let mut s = five_color_unfunded_setup(&[land, basic]);
        let card = enter_and_settle(&mut s, land);
        let entered = permanent_of(&s, card).unwrap();
        assert!(tapped(&s, entered), "{land} enters tapped without {basic}");

        let mut s = five_color_unfunded_setup(&[land, basic]);
        s.force_permanent_on_battlefield(0, basic);
        let card = enter_and_settle(&mut s, land);
        let entered = permanent_of(&s, card).unwrap();
        assert!(
            !tapped(&s, entered),
            "{land} enters untapped with a {basic}"
        );
    }
}

mod psychic_frog {
    use crate::support::{
        game::{
            clear_summoning_sickness, five_color_unfunded_setup, force_new_card_in_hand,
            plant_in_graveyard, Scenario,
        },
        inspect::{can_activate, counters_of, hand, keywords},
        play::{activate, attack_with, resolve_top, select_cost_cards, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{card::Keyword, permanent::CounterKind};

    fn frog() -> (Scenario, managym::state::game_object::PermanentId) {
        let mut s = five_color_unfunded_setup(&["Psychic Frog", "Gray Ogre"]);
        let frog = s.force_permanent_on_battlefield(0, "Psychic Frog");
        clear_summoning_sickness(&mut s, frog);
        (s, frog)
    }

    /// Discarding a card costs no mana and puts a +1/+1 counter on the Frog;
    /// with an empty hand the ability cannot be activated.
    #[test]
    fn discard_adds_a_counter_and_needs_a_card_in_hand() {
        let (mut s, frog) = frog();
        crate::support::game::clear_hand(&mut s, 0);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, frog));
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, frog, 0);
        select_cost_cards(&mut s);
        assert_eq!(s.game().state.stack_objects.len(), 1);
        resolve_top(&mut s);
        assert_eq!(counters_of(&s, frog, CounterKind::PlusOnePlusOne), 1);
        assert!(hand(&s, 0).is_empty());
    }

    /// Three graveyard cards are exiled as a cost to gain flying; two are not
    /// enough.
    #[test]
    fn exiling_three_graveyard_cards_grants_flying() {
        let (mut s, frog) = frog();
        crate::support::game::clear_hand(&mut s, 0);
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_activate(&s, frog), "two cards are not enough");
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        s.game_mut().scenario_refresh_priority().unwrap();
        activate(&mut s, frog, 1);
        select_cost_cards(&mut s);
        resolve_top(&mut s);
        assert!(keywords(&s, frog).has(Keyword::Flying));
        assert_eq!(s.zone_size(0, managym::state::zone::ZoneType::Graveyard), 0);
    }

    /// Combat damage to a player draws exactly one card.
    #[test]
    fn combat_damage_to_a_player_draws_a_card() {
        let (mut s, frog) = frog();
        crate::support::game::clear_hand(&mut s, 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, frog);
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        s.assert_life(1, 19);
        assert_eq!(hand(&s, 0).len(), 1);
    }

    /// "Whenever this creature deals combat damage to a player or planeswalker":
    /// a planeswalker draws too (the 1/2 Frog removes one loyalty).
    #[test]
    fn combat_damage_to_a_planeswalker_draws_a_card() {
        use crate::support::{game::set_counters, play::pass_until};
        use managym::{
            agent::action::{Action, ActionSpaceKind},
            flow::combat::AttackTarget,
        };
        let mut s = five_color_unfunded_setup(&["Psychic Frog", "Jace, the Mind Sculptor"]);
        let frog = s.force_permanent_on_battlefield(0, "Psychic Frog");
        clear_summoning_sickness(&mut s, frog);
        let jace = s.force_permanent_on_battlefield(1, "Jace, the Mind Sculptor");
        set_counters(&mut s, jace, CounterKind::Loyalty, 5);
        crate::support::game::clear_hand(&mut s, 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(_)), .. }
                if *permanent == frog)
        });
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        assert_eq!(counters_of(&s, jace, CounterKind::Loyalty), 4);
        assert_eq!(hand(&s, 0).len(), 1);
        s.assert_life(1, 20);
    }

    /// Damage dealt to a blocking creature is not damage to a player or
    /// planeswalker, so nothing is drawn.
    #[test]
    fn combat_damage_to_a_blocker_draws_nothing() {
        let (mut s, frog) = frog();
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        crate::support::game::clear_hand(&mut s, 0);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, frog);
        s.advance_to_active_step(0, StepKind::DeclareBlockers);
        s.declare_block();
        s.advance_to_active_step(0, StepKind::PostcombatMain);
        settle(&mut s);
        s.assert_life(1, 20);
        assert!(hand(&s, 0).is_empty());
    }
}

/// Fill player 0's pool with Arena of Glory's exerted {R}{R}.
fn exert_arena(s: &mut Scenario) -> PermanentId {
    s.allow_priority_floats();
    let arena = s.force_permanent_on_battlefield(0, "Arena of Glory");
    s.set_player_mana_pool(0, "R");
    activate(s, arena, 0);
    choose_mode(s, 0);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 2);
    arena
}

/// Ruling 2024-06-07: the exert mana can pay for any spell, not just creatures.
#[test]
fn arena_of_glory_exert_mana_pays_for_a_noncreature_spell() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Lightning Bolt"]);
    exert_arena(&mut s);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    pay_rest(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Ruling 2024-06-07: tokens made by a noncreature spell paid with exert mana
/// don't gain haste.
#[test]
fn arena_of_glory_exert_mana_on_a_token_spell_grants_no_haste() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Dragon Fodder"]);
    exert_arena(&mut s);
    let fodder = force_new_card_in_hand(&mut s, 0, "Dragon Fodder");
    cast_card(&mut s, fodder);
    pay_rest(&mut s);
    settle(&mut s);
    let goblins = s.battlefield_permanents_named(0, "Goblin Token");
    assert_eq!(goblins.len(), 2);
    for goblin in goblins {
        assert!(!s
            .game()
            .characteristics(goblin)
            .keywords
            .has(Keyword::Haste));
    }
}

/// Ruling 2024-06-07: a noncreature spell that becomes a creature later (a
/// crewed Vehicle) gains no haste from exert mana spent on it.
#[test]
fn arena_of_glory_exert_mana_on_a_vehicle_grants_no_haste_when_crewed() {
    let mut s =
        five_color_unfunded_setup(&["Arena of Glory", "Smuggler's Copter", "Dwarven Mauler"]);
    exert_arena(&mut s);
    let mauler = s.force_permanent_on_battlefield(0, "Dwarven Mauler");
    let copter = force_new_card_in_hand(&mut s, 0, "Smuggler's Copter");
    cast_card(&mut s, copter);
    pay_rest(&mut s);
    settle(&mut s);
    let copter = permanent_named(&s, "Smuggler's Copter");
    activate(&mut s, copter, 0);
    let mauler_card = card_of(&s, mauler);
    crate::support::play::select_card(&mut s, mauler_card);
    settle(&mut s);
    let view = s.game().characteristics(copter);
    assert!(view.is_creature());
    assert!(!view.keywords.has(Keyword::Haste));
}

/// Ruling 2024-06-07: exert mana spent on any part of a creature spell's cost,
/// an alternative cost (Dash) included, makes the spell gain haste.
#[test]
fn arena_of_glory_exert_mana_spent_on_a_dash_cost_carries_the_haste_effect() {
    use managym::state::mana::SpendEffect;
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Ragavan, Nimble Pilferer"]);
    exert_arena(&mut s);
    let ragavan = force_new_card_in_hand(&mut s, 0, "Ragavan, Nimble Pilferer");
    cast_card(&mut s, ragavan);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    pay_rest(&mut s);
    assert!(top_spell(&s).spent.mana().iter().any(|unit| matches!(
        unit.effect,
        Some(SpendEffect::SpellGainsKeyword {
            keyword: Keyword::Haste,
            ..
        })
    )));
}

/// Ruling 2024-06-07: an exerted Arena untapped by another effect before its
/// controller's untap step simply untaps normally; the exert expires unused.
#[test]
fn arena_of_glory_exert_expires_when_it_is_already_untapped() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Deserted Temple"]);
    let arena = exert_arena(&mut s);
    let temple = s.force_permanent_on_battlefield(0, "Deserted Temple");
    s.set_player_mana_pool(0, "C");
    activate(&mut s, temple, 0);
    assert!(s.choose_target(Target::Permanent(arena)));
    crate::support::play::spend_colorless(&mut s);
    settle(&mut s);
    assert!(!tapped(&s, arena), "Deserted Temple untapped it");
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&s, arena));
    s.game_mut().state.permanents[arena]
        .as_mut()
        .unwrap()
        .tapped = true;
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    assert!(
        !tapped(&s, arena),
        "the expired exert no longer holds it down"
    );
}

/// Ruling 2024-06-07: only the exerting controller's untap step is skipped, so
/// an Arena exerted by a thief untaps in its owner's untap step once regained.
#[test]
fn arena_of_glory_regained_after_exert_untaps_in_its_owners_untap_step() {
    let mut s = five_color_unfunded_setup(&["Arena of Glory", "Harmless Offering"]);
    s.allow_priority_floats();
    let arena = s.force_permanent_on_battlefield(1, "Arena of Glory");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2R");
    let gift = force_new_card_in_hand(&mut s, 1, "Harmless Offering");
    cast_card(&mut s, gift);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert!(s.choose_target(Target::Permanent(arena)));
    pay_rest(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    let arena = s.battlefield_permanents_named(0, "Arena of Glory")[0];
    s.set_player_mana_pool(0, "R");
    activate(&mut s, arena, 0);
    choose_mode(&mut s, 0);
    s.set_player_mana_pool(0, "2R");
    let back = force_new_card_in_hand(&mut s, 0, "Harmless Offering");
    cast_card(&mut s, back);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert!(s.choose_target(Target::Permanent(arena)));
    pay_rest(&mut s);
    settle(&mut s);
    let arena = s.battlefield_permanents_named(1, "Arena of Glory")[0];
    assert!(tapped(&s, arena));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(
        !tapped(&s, arena),
        "the exerter's skip did not bind its owner"
    );
}

/// Shifting Woodland with delirium (four card types) copying `target` from
/// player 0's graveyard; returns the Woodland and the planted target.
fn woodland_copies(
    s: &mut Scenario,
    target: &str,
) -> (PermanentId, managym::state::game_object::ObjectId) {
    use crate::support::game::plant_in_graveyard;
    s.allow_priority_floats();
    let woodland = s.force_permanent_on_battlefield(0, "Shifting Woodland");
    let planted = plant_in_graveyard(s, 0, target);
    for filler in ["Sol Ring", "Lightning Bolt", "Mountain"] {
        plant_in_graveyard(s, 0, filler);
    }
    (woodland, planted)
}

fn activate_woodland(s: &mut Scenario, woodland: PermanentId, target: ObjectId) {
    s.set_player_mana_pool(0, "CCGG");
    activate(s, woodland, 0);
    assert!(s.choose_target(Target::GraveyardCard(target)));
    settle(s);
}

/// Ruling 2024-06-07: becoming a copy isn't entering, so the copied
/// creature's enters trigger doesn't fire (CR 707.2, 603.6a).
#[test]
fn shifting_woodland_copy_does_not_trigger_enters_abilities() {
    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Solemn Simulacrum",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    let (woodland, simulacrum) = woodland_copies(&mut s, "Solemn Simulacrum");
    let lands = hand(&s, 0).len();
    activate_woodland(&mut s, woodland, simulacrum);
    assert_eq!(s.game().characteristics(woodland).pt(), (2, 2));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(hand(&s, 0).len(), lands, "no land was searched for");
}

/// Ruling 2024-06-07: counters and earlier effects on Shifting Woodland stay
/// after it becomes a copy.
#[test]
fn shifting_woodland_copy_keeps_counters_and_earlier_effects() {
    use crate::support::inspect::pt_modifications;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Gray Ogre",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    let (woodland, ogre) = woodland_copies(&mut s, "Gray Ogre");
    crate::support::game::set_counters(&mut s, woodland, CounterKind::PlusOnePlusOne, 2);
    activate_woodland(&mut s, woodland, ogre);
    assert_eq!(s.game().characteristics(woodland).pt(), (4, 4));
    assert_eq!(pt_modifications(&s, woodland), (0, 0));
}

/// Ruling 2024-06-07: an {X} in the copied card's mana cost is 0, so copying
/// Walking Ballista gives a 0/0 that is put into the graveyard unless it
/// has counters.
#[test]
fn shifting_woodland_copy_of_an_x_cost_card_counts_x_as_zero() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Walking Ballista",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    let (woodland, ballista) = woodland_copies(&mut s, "Walking Ballista");
    crate::support::game::set_counters(&mut s, woodland, CounterKind::PlusOnePlusOne, 1);
    activate_woodland(&mut s, woodland, ballista);
    assert_eq!(
        s.game().characteristics(woodland).pt(),
        (1, 1),
        "a 0/0 Ballista plus the existing counter"
    );
}

/// Ruling 2024-06-07: Shifting Woodland copies the printed card in the
/// graveyard, not the counters or effects the creature had when it died.
#[test]
fn shifting_woodland_copies_the_printed_card_not_the_dead_creature() {
    use crate::support::play::cast_card;
    use managym::state::permanent::CounterKind;
    let mut s = five_color_unfunded_setup(&[
        "Shifting Woodland",
        "Gray Ogre",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    s.allow_priority_floats();
    let woodland = s.force_permanent_on_battlefield(0, "Shifting Woodland");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    crate::support::game::set_counters(&mut s, ogre, CounterKind::PlusOnePlusOne, 1);
    let ogre_card = card_of(&s, ogre);
    for filler in ["Sol Ring", "Mountain"] {
        crate::support::game::plant_in_graveyard(&mut s, 0, filler);
    }
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(ogre)));
    pay_rest(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    let ogre_card = crate::support::inspect::now(&s, ogre_card);
    activate_woodland(&mut s, woodland, ogre_card);
    assert_eq!(
        s.game().characteristics(woodland).pt(),
        (2, 2),
        "no counter came with the card"
    );
}

/// CR 602.5b: once Shifting Woodland's ability is on the stack, losing
/// delirium in response doesn't stop it from resolving.
#[test]
fn shifting_woodland_still_resolves_after_delirium_is_lost_in_response() {
    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Gray Ogre",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    s.allow_priority_floats();
    let woodland = s.force_permanent_on_battlefield(0, "Shifting Woodland");
    let ogre = crate::support::game::plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let fillers: Vec<_> = ["Sol Ring", "Lightning Bolt", "Mountain"]
        .into_iter()
        .map(|c| crate::support::game::plant_in_graveyard(&mut s, 0, c))
        .collect();
    s.set_player_mana_pool(0, "CCGG");
    activate(&mut s, woodland, 0);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    for id in fillers {
        move_card(&mut s, id, ZoneType::Exile);
    }
    settle(&mut s);
    assert_eq!(s.game().characteristics(woodland).pt(), (2, 2));
}

/// XMage `ShiftingWoodlandTest.test_Copy_StopOnLTB_DeathTrigger`: the copied
/// creature's dies trigger fires from last-known information, and the card
/// that reaches the graveyard is Shifting Woodland (CR 400.7, 603.10a).
#[test]
fn shifting_woodland_copy_dies_trigger_fires_and_it_is_woodland_in_the_graveyard() {
    use crate::support::inspect::find_owned_card_off_battlefield;
    let mut s = five_color_unfunded_setup(&[
        "Shifting Woodland",
        "Solemn Simulacrum",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    let (woodland, simulacrum) = woodland_copies(&mut s, "Solemn Simulacrum");
    activate_woodland(&mut s, woodland, simulacrum);
    assert_eq!(s.game().characteristics(woodland).pt(), (2, 2));
    let woodland_card = card_of(&s, woodland);
    let cards = hand(&s, 0).len();
    s.set_player_mana_pool(0, "R");
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Permanent(woodland)));
    pay_rest(&mut s);
    settle(&mut s);
    let woodland_card = crate::support::inspect::now(&s, woodland_card);
    assert_eq!(zone_of(&s, woodland_card), Some(ZoneType::Graveyard));
    assert_eq!(
        find_owned_card_off_battlefield(&s, 0, "Shifting Woodland"),
        woodland_card,
        "the card in the graveyard is Shifting Woodland, not the copied card"
    );
    assert_eq!(
        hand(&s, 0).len(),
        cards + 1,
        "the copied Solemn Simulacrum's dies trigger drew a card"
    );
}

/// XMage `ShiftingWoodlandTest.test_Copy_MDFC` (CR 712.8a): copying a modal
/// double-faced card in the graveyard copies only its front face.
#[test]
fn shifting_woodland_copies_only_the_front_face_of_a_modal_double_faced_card() {
    let mut s = five_color_setup(&[
        "Shifting Woodland",
        "Jennifer Walters",
        "Sol Ring",
        "Lightning Bolt",
        "Mountain",
    ]);
    let (woodland, jennifer) = woodland_copies(&mut s, "Jennifer Walters");
    activate_woodland(&mut s, woodland, jennifer);
    assert_eq!(
        s.game().characteristics(woodland).pt(),
        (2, 3),
        "front face power and toughness, not the 6/6 back face"
    );
}

/// Phase `outer_payment_sub_cost_never_decides_its_rows_alone`: with Arena of
/// Glory and a Mountain both able to pay {R}, automatic payment taps without
/// exerting (so no land misses its untap step), while manual payment offers
/// Arena's exert ability for the player to choose (CR 701.43a).
#[test]
fn automatic_payment_never_exerts_arena_of_glory_when_a_plain_tap_suffices() {
    use managym::state::player::ManaPayment;
    let setup = |mode: ManaPayment| {
        let mut s = five_color_unfunded_setup(&["Arena of Glory", "Mountain", "Lightning Bolt"]);
        s.game_mut().mana_payment = [mode; 2];
        let arena = s.force_permanent_on_battlefield(0, "Arena of Glory");
        let mountain = s.force_permanent_on_battlefield(0, "Mountain");
        let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
        cast_card(&mut s, bolt);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        (s, arena, mountain)
    };

    let (mut auto, arena, mountain) = setup(ManaPayment::Auto);
    pay_rest(&mut auto);
    settle(&mut auto);
    assert!(tapped(&auto, arena) || tapped(&auto, mountain));
    auto.advance_to_active_step(1, StepKind::Upkeep);
    auto.advance_to_active_step(0, StepKind::Main);
    assert!(!tapped(&auto, arena), "Arena was not exerted");
    assert!(!tapped(&auto, mountain));

    let (manual, arena, _) = setup(ManaPayment::Manual);
    assert!(
        crate::support::inspect::has_action(&manual, |a| matches!(
            a,
            Action::ActivateAbility { permanent, .. } if *permanent == arena
        )),
        "manual payment offers Arena's exert ability"
    );
}

/// MH3 Landscapes: `{T}, Sacrifice` fetches a tapped basic of one of three
/// types (never a nonbasic typed land) and `Cycling` costs exactly its three
/// colors.
#[test]
fn landscapes_fetch_typed_basics_and_cycle_for_three_colors() {
    use crate::support::{
        inspect::{has_action, library_card, offered_cards},
        play::{activate_card, pass_until, select_card},
    };
    let table = [
        (
            "Bountiful Landscape",
            ["Forest", "Island", "Mountain"],
            "GUR",
        ),
        ("Deceptive Landscape", ["Plains", "Swamp", "Forest"], "WBG"),
        ("Foreboding Landscape", ["Swamp", "Forest", "Island"], "BGU"),
        (
            "Sheltering Landscape",
            ["Mountain", "Forest", "Plains"],
            "RGW",
        ),
        ("Tranquil Landscape", ["Forest", "Plains", "Island"], "GWU"),
        ("Twisted Landscape", ["Swamp", "Mountain", "Forest"], "BRG"),
    ];
    for (name, types, cost) in table {
        let mut s = five_color_unfunded_setup(&[name, "Breeding Pool"]);
        let land = s.force_permanent_on_battlefield(0, name);
        let land_card = card_of(&s, land);
        activate(&mut s, land, 0);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(zone_of(&s, land_card), Some(ZoneType::Graveyard));
        let offered = offered_cards(&s);
        for basic in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
            assert_eq!(
                offered.contains(&library_card(&s, 0, basic)),
                types.contains(&basic),
                "{name}: {basic}"
            );
        }
        assert!(
            !offered.contains(&library_card(&s, 0, "Breeding Pool")),
            "{name}"
        );
        let pick = library_card(&s, 0, types[0]);
        select_card(&mut s, pick);
        settle(&mut s);
        let [entered] = s.battlefield_permanents_named(0, types[0])[..] else {
            panic!("{name}: one {} entered", types[0])
        };
        assert!(tapped(&s, entered));

        // Cycling needs all three colors and works from hand at instant speed.
        let mut s = five_color_unfunded_setup(&[name]);
        let card = force_new_card_in_hand(&mut s, 0, name);
        s.set_player_mana_pool(0, &cost[..2]);
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!has_action(
            &s,
            |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card)
        ));
        s.set_player_mana_pool(0, cost);
        let hand_size = s.zone_size(0, ZoneType::Hand);
        activate_card(&mut s, card, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        s.assert_zone_size(0, ZoneType::Hand, hand_size);
    }
}

#[test]
fn landscapes_tap_for_colorless_to_pay_a_real_spell() {
    use managym::state::player::ManaPayment;
    let mut s = five_color_unfunded_setup(&["Bountiful Landscape", "Prophetic Prism"]);
    let lands = [
        s.force_permanent_on_battlefield(0, "Bountiful Landscape"),
        s.force_permanent_on_battlefield(0, "Bountiful Landscape"),
    ];
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let prism = force_new_card_in_hand(&mut s, 0, "Prophetic Prism");
    cast_card(&mut s, prism);
    assert_eq!(top_spell(&s).spent.total(), 2);
    assert_eq!(top_spell(&s).spent.colors(), 0);
    assert!(lands.iter().all(|land| tapped(&s, *land)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

/// CR 701.23b / 701.24a: the sacrifice cost is payable with no matching basic
/// in the library; the search finds nothing, puts nothing onto the battlefield,
/// and still shuffles. Declining with matches present does the same.
#[test]
fn landscape_search_without_a_find_still_shuffles() {
    use crate::support::play::pass_until;

    // five_color_setup would supply all five basics even in the no-match case.
    for basic in ["Plains", "Forest"] {
        let deck = [("Bountiful Landscape".into(), 4), (basic.into(), 56)];
        let mut s = Scenario::new(deck.into(), [("Island".into(), 60)].into(), 161);
        s.advance_to_active_step(0, StepKind::Main);
        let land = s.force_permanent_on_battlefield(0, "Bountiful Landscape");
        let land_card = card_of(&s, land);
        let before = library(&s, 0);
        activate(&mut s, land, 0);
        if basic == "Forest" {
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, land_card), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, basic).is_empty());
        let after = library(&s, 0);
        assert_eq!(after.len(), before.len());
        assert_ne!(after, before, "{basic}: the library is shuffled");
    }
}

/// Cycling costs exactly its three colors (`{3}` of generic mana does not
/// pay it) and works at instant speed on the opponent's turn.
#[test]
fn landscape_cycling_rejects_generic_mana_and_works_on_the_opponents_turn() {
    use crate::support::{inspect::has_action, play::activate_card};

    let mut s = five_color_unfunded_setup(&["Bountiful Landscape"]);
    let card = force_new_card_in_hand(&mut s, 0, "Bountiful Landscape");
    s.set_player_mana_pool(0, "3");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!has_action(
        &s,
        |a| matches!(a, Action::ActivateCardAbility { object, .. } if *object == card)
    ));

    let mut s = five_color_unfunded_setup(&["Bountiful Landscape"]);
    let card = force_new_card_in_hand(&mut s, 0, "Bountiful Landscape");
    s.set_player_mana_pool(0, "GUR");
    while s.active_player() != 1 {
        s.pass_priority();
    }
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    s.set_player_mana_pool(0, "GUR");
    s.game_mut().scenario_refresh_priority().unwrap();
    let hand = s.zone_size(0, ZoneType::Hand);
    activate_card(&mut s, card, 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    s.assert_zone_size(0, ZoneType::Hand, hand);
}

/// Wight of the Reliquary gets +1/+1 for each creature card in its controller's
/// graveyard (other card types don't count), and its tap-and-sacrifice ability
/// fetches a land onto the battlefield tapped; sacrificing grows it further.
#[test]
fn wight_of_the_reliquary_counts_graveyard_creatures_and_fetches_a_tapped_land() {
    use crate::support::{
        game::{clear_summoning_sickness, plant_in_graveyard},
        inspect::{offered_cards, permanent_of},
        play::{activate, resolve_top, select_card},
    };
    let mut s = five_color_setup(&[
        "Wight of the Reliquary",
        "Gray Ogre",
        "Hill Giant",
        "Lightning Bolt",
    ]);
    let wight = s.force_permanent_on_battlefield(0, "Wight of the Reliquary");
    clear_summoning_sickness(&mut s, wight);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    plant_in_graveyard(&mut s, 0, "Lightning Bolt");
    let pt = |s: &Scenario| {
        let view = s.game().characteristics(wight);
        (view.power, view.toughness)
    };
    assert_eq!(pt(&s), (3, 3), "one creature card in the graveyard");
    activate(&mut s, wight, 0);
    if s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }))
    {
        select_card(&mut s, ogre_card);
    }
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
    assert!(tapped(&s, wight));
    resolve_top(&mut s);
    let land = *offered_cards(&s).first().expect("a land is offered");
    select_card(&mut s, land);
    settle(&mut s);
    let fetched = permanent_of(&s, land).expect("the land entered the battlefield");
    assert!(tapped(&s, fetched));
    assert_eq!(
        pt(&s),
        (4, 4),
        "the sacrificed creature joined the graveyard"
    );
}

fn place_mycospawn_triggers(s: &mut Scenario, target: Option<PermanentId>) {
    use crate::support::play::pass_until;
    pay_rest(s);
    if let Some(land) = target {
        pass_until(s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(land)));
    }
    pass_until(s, ActionSpaceKind::Priority);
    assert_eq!(
        s.game().state.stack_objects.len(),
        2 + usize::from(target.is_some())
    );
}

fn resolve_mycospawn_search(s: &mut Scenario) {
    use crate::support::{
        inspect::offered_cards,
        play::{pass_until, select_card},
    };
    pass_until(s, ActionSpaceKind::LookAndSelect);
    let land = *offered_cards(s).first().expect("a land to fetch");
    select_card(s, land);
    settle(s);
    assert_eq!(zone_of(s, land), Some(ZoneType::Battlefield));
    let lands: usize = ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .map(|name| s.battlefield_permanents_named(0, name).len())
        .sum();
    assert_eq!(lands, 1);
}

/// Sowing Mycospawn searches for a land when cast; kicked, a second cast
/// trigger exiles target land. Devoid makes it colorless.
#[test]
fn sowing_mycospawn_searches_when_cast_and_exiles_a_land_only_when_kicked() {
    use crate::support::{game::move_to_hand, inspect::permanent_of};
    for kicked in [false, true] {
        let mut s = five_color_setup(&["Sowing Mycospawn"]);
        let card = move_to_hand(&mut s, "Sowing Mycospawn");
        let victim = s.force_permanent_on_battlefield(1, "Forest");
        let victim_card = card_of(&s, victim);
        cast_card(&mut s, card);
        choose(&mut s, |a| match a {
            Action::PayCost { .. } => kicked,
            Action::Decline { .. } => !kicked,
            _ => false,
        });
        place_mycospawn_triggers(&mut s, kicked.then_some(victim));
        resolve_mycospawn_search(&mut s);
        let spawn = permanent_of(&s, card).expect("Mycospawn resolved");
        assert!(s.game().characteristics(spawn).colors.is_empty(), "devoid");
        let expected = if kicked {
            ZoneType::Exile
        } else {
            ZoneType::Battlefield
        };
        assert_eq!(zone_of(&s, victim_card), Some(expected));
    }
}

fn counter_mycospawn(s: &mut Scenario, spell: ObjectId) {
    s.force_card_in_hand(1, "Counterspell");
    s.game_mut().scenario_refresh_priority().unwrap();
    s.pass_priority();
    crate::support::play::cast_only(s);
    assert!(s.choose_target(Target::StackSpell(spell)));
    pay_rest(s);
    resolve_mycospawn_search(s);
    assert_eq!(zone_of(s, spell), Some(ZoneType::Graveyard));
}

/// Rulings 2024-06-07: a cast trigger still resolves when its spell is
/// countered first (CR 603.3, 608.2b).
#[test]
fn sowing_mycospawn_search_resolves_even_if_the_spell_is_countered() {
    let mut s = five_color_unfunded_setup(&["Sowing Mycospawn", "Counterspell"]);
    s.set_player_mana_pool(0, "3G");
    s.set_player_mana_pool(1, "UU");
    let spell = cast(&mut s, "Sowing Mycospawn");
    place_mycospawn_triggers(&mut s, None);
    counter_mycospawn(&mut s, spell);
}

/// Rulings 2024-06-07: countering a kicked Sowing Mycospawn still resolves
/// both cast triggers, the land search and the opponent's land exile.
#[test]
fn sowing_mycospawn_kicked_triggers_resolve_even_if_the_spell_is_countered() {
    let mut s = five_color_unfunded_setup(&["Sowing Mycospawn", "Counterspell"]);
    s.set_player_mana_pool(0, "GGGGCC");
    s.set_player_mana_pool(1, "UU");
    let victim = s.force_permanent_on_battlefield(1, "Forest");
    let victim_card = card_of(&s, victim);
    let spell = cast(&mut s, "Sowing Mycospawn");
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    place_mycospawn_triggers(&mut s, Some(victim));
    counter_mycospawn(&mut s, spell);
    assert_eq!(zone_of(&s, victim_card), Some(ZoneType::Exile));
}

/// Sowing Mycospawn's kicker is {1}{C}: colored mana cannot pay the {C}
/// (CR 107.4c), so only a pool with colorless mana yields a kicked spell.
#[test]
fn sowing_mycospawn_kicker_needs_colorless_mana() {
    for (mana, kicked) in [("GGGGGG", false), ("GGGGCC", true)] {
        let mut s = five_color_unfunded_setup(&["Sowing Mycospawn"]);
        s.set_player_mana_pool(0, mana);
        let victim = s.force_permanent_on_battlefield(1, "Forest");
        cast(&mut s, "Sowing Mycospawn");
        let offered = s
            .action_space()
            .actions
            .iter()
            .any(|a| matches!(a, Action::PayCost { .. }));
        assert_eq!(offered, kicked, "{mana}: kicker offer");
        if offered {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        place_mycospawn_triggers(&mut s, kicked.then_some(victim));
        resolve_mycospawn_search(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Forest").len(),
            usize::from(!kicked),
            "{mana}"
        );
    }
}

/// CR 603.1, 608.2b: Witch Enchanter destroys target artifact or enchantment
/// an opponent controls, and cannot target its controller's own.
#[test]
fn witch_enchanter_destroys_only_an_opponents_artifact_or_enchantment() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Witch Enchanter", "Mox Diamond", "Burgeoning"]);
    let mine = s.force_permanent_on_battlefield(0, "Mox Diamond");
    let theirs = s.force_permanent_on_battlefield(1, "Mox Diamond");
    let ench = s.force_permanent_on_battlefield(1, "Burgeoning");
    let (theirs_card, ench_card) = (card_of(&s, theirs), card_of(&s, ench));
    enter_until_target(&mut s, "Witch Enchanter");
    assert!(
        !s.choose_target(Target::Permanent(mine)),
        "own artifact is illegal"
    );
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ench_card), Some(ZoneType::Battlefield));
    assert!(s.game().state.permanents[mine].is_some());
}

/// CR 712.12, 614.12: Witch-Blessed Meadow's land face enters untapped for 3
/// life, tapped otherwise, and is forced tapped when 3 life cannot be paid.
#[test]
fn witch_blessed_meadow_pays_three_life_or_enters_tapped() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent_of, tapped},
        play::choose,
    };
    use managym::agent::action::Action;

    for paid in [false, true] {
        let mut s = five_color_setup(&["Witch Enchanter"]);
        let card = move_to_hand(&mut s, "Witch Enchanter");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
        );
        choose(&mut s, |a| {
            if paid {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        let meadow = permanent_of(&s, card).unwrap();
        assert_eq!(
            s.game().characteristics(meadow).name,
            "Witch-Blessed Meadow"
        );
        assert_eq!(tapped(&s, meadow), !paid);
        s.assert_life(0, if paid { 17 } else { 20 });
    }
}

/// CR 614.12, 119.4: with less than 3 life the land face cannot pay and
/// enters tapped; only the decline is offered.
#[test]
fn witch_blessed_meadow_at_two_life_enters_tapped_offering_only_decline() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent_of, tapped},
        play::choose,
    };
    use managym::agent::action::Action;

    let mut s = five_color_setup(&["Witch Enchanter"]);
    s.game_mut().state.players[0].life = 2;
    let card = move_to_hand(&mut s, "Witch Enchanter");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, .. } if *object == card),
    );
    assert!(
        s.action_space()
            .actions
            .iter()
            .all(|a| !matches!(a, Action::PayCost { .. })),
        "3 life cannot be paid at 2 life"
    );
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    let meadow = permanent_of(&s, card).expect("entered tapped");
    assert!(tapped(&s, meadow));
    s.assert_life(0, 2);
}

/// CR 603.3d: Witch Enchanter with no opposing artifact or enchantment enters
/// cleanly; its trigger is not put on the stack.
#[test]
fn witch_enchanter_enters_cleanly_with_no_legal_target() {
    use crate::support::{
        game::force_new_card_in_hand,
        inspect::permanent_of,
        play::{cast_card, settle},
    };

    let mut s = five_color_setup(&["Witch Enchanter"]);
    let card = force_new_card_in_hand(&mut s, 0, "Witch Enchanter");
    cast_card(&mut s, card);
    settle(&mut s);
    assert!(permanent_of(&s, card).is_some());
}

const PHOENIX: &str = "Detective's Phoenix";

fn phoenix_setup() -> Scenario {
    five_color_unfunded_setup(&[
        PHOENIX,
        "Bear Cub",
        "Hill Giant",
        "Pedal to the Metal",
        "Yawgmoth's Will",
    ])
}

fn assert_phoenix_creature(s: &Scenario) {
    let view = s.game().characteristics(permanent_named(s, PHOENIX));
    assert!(view.is_creature() && view.types.is_enchantment());
    assert!(view.has_subtype("Phoenix") && !view.has_subtype("Aura"));
    assert_eq!((view.power, view.toughness), (2, 2));
    assert!(view.keywords.has(Keyword::Flying) && view.keywords.has(Keyword::Haste));
}

#[test]
fn detectives_phoenix_creature() {
    let mut s = phoenix_setup();
    let card = force_new_card_in_hand(&mut s, 0, PHOENIX);
    s.set_player_mana_pool(0, "2R");
    cast_profile(&mut s, card, SpellProfile::Front);
    assert!(s.game().state[top_spell(&s).object].types.is_creature());
    settle(&mut s);
    assert_phoenix_creature(&s);

    let mut s = phoenix_setup();
    enter_and_settle(&mut s, PHOENIX);
    assert_phoenix_creature(&s);
}

#[test]
fn detectives_phoenix_excludes_itself() {
    use crate::support::{game::plant_in_graveyard, play::cast_profiles};
    let mut s = phoenix_setup();
    s.force_permanent_on_battlefield(0, "Bear Cub");
    let card = plant_in_graveyard(&mut s, 0, PHOENIX);
    s.set_player_mana_pool(0, "2R");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    plant_in_graveyard(&mut s, 0, "Pedal to the Metal");
    // CR 601.2a, 202.3e. The spell is gone and X is zero, leaving only five.
    assert!(cast_profiles(&mut s, card).is_empty());
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    assert_eq!(cast_profiles(&mut s, card), [BESTOWED]);

    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Yawgmoth's Will");
    settle(&mut s);
    s.set_player_mana_pool(0, "2R");
    let profiles = cast_profiles(&mut s, card);
    assert_eq!(profiles.len(), 2);
    assert!(profiles.contains(&SpellProfile::Front) && profiles.contains(&BESTOWED));
}

fn phoenix_payment(
    graveyard: bool,
    mode: managym::state::player::ManaPayment,
) -> (Scenario, PermanentId, [ObjectId; 4]) {
    use crate::support::{game::plant_in_graveyard, play::cast_profiles};
    let mut s = phoenix_setup();
    s.game_mut().mana_payment = [mode; 2];
    let hosts = [0, 1].map(|seat| s.force_permanent_on_battlefield(seat, "Bear Cub"));
    let host = hosts[usize::from(graveyard)];
    let card = if graveyard {
        plant_in_graveyard(&mut s, 0, PHOENIX)
    } else {
        force_new_card_in_hand(&mut s, 0, PHOENIX)
    };
    let evidence = ["Hill Giant", "Bear Cub", "Mountain", "Pedal to the Metal"]
        .map(|name| plant_in_graveyard(&mut s, 0, name));
    s.set_player_mana_pool(0, "R");
    assert_eq!(cast_profiles(&mut s, card), [BESTOWED]);
    assert!(offer_labels(&s)
        .iter()
        .any(|label| label.contains("{R}") && label.contains("collect evidence 6")));
    cast_profile(&mut s, card, BESTOWED);
    let spell = &s.game().state[top_spell(&s).object];
    assert_eq!(spell.mana_value_with_x(0), 3);
    assert!(!spell.types.is_creature() && spell.subtypes.iter().any(|t| t == "Aura"));
    assert!(s.choose_target(Target::Permanent(host)));
    (s, host, evidence)
}

fn finish_evidence(a: &Action) -> bool {
    matches!(a, Action::PayCost { .. })
}

#[test]
fn detectives_phoenix_bestow() {
    use crate::support::play::select_card;
    use managym::state::player::ManaPayment;
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        for graveyard in [false, true] {
            let (mut s, host, [giant, cub, land, x]) = phoenix_payment(graveyard, mode);
            select_card(&mut s, giant);
            select_card(&mut s, cub);
            choose(&mut s, finish_evidence);
            for paid in [giant, cub] {
                assert_eq!(zone_of(&s, paid), Some(ZoneType::Exile));
            }
            for left in [land, x] {
                assert_eq!(zone_of(&s, left), Some(ZoneType::Graveyard));
            }
            settle(&mut s);
            let view = s.game().characteristics(host);
            assert_eq!((view.power, view.toughness), (4, 4));
            assert!(view.keywords.has(Keyword::Flying) && view.keywords.has(Keyword::Haste));
            let aura = permanent_named(&s, PHOENIX);
            let view = s.game().characteristics(aura);
            assert!(!view.is_creature() && view.has_subtype("Aura"));
            s.game_mut().state.permanents[host].as_mut().unwrap().tapped = true;
            assert!(!tapped(&s, aura));
            let object = card_of(&s, host);
            move_card(&mut s, object, ZoneType::Graveyard);
            settle(&mut s);
            assert_phoenix_creature(&s);
            assert!(!tapped(&s, aura));
        }
    }
}

#[test]
fn detectives_phoenix_vanished_target() {
    use crate::support::play::select_card;
    let (mut s, host, [giant, cub, ..]) =
        phoenix_payment(false, managym::state::player::ManaPayment::Auto);
    select_card(&mut s, giant);
    select_card(&mut s, cub);
    choose(&mut s, finish_evidence);
    let object = card_of(&s, host);
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert_phoenix_creature(&s);
}

#[test]
fn detectives_phoenix_evidence_payment() {
    use crate::support::play::{command, select_card};
    use managym::{search_state::witness, state::player::ManaPayment};
    let (mut s, _, [giant, cub, land, x]) = phoenix_payment(true, ManaPayment::Auto);
    let mut replay = s.clone();
    replay.restore(&s.snapshot());
    let mut commands = Vec::new();
    let mut selected = Vec::new();
    for card in [land, giant, cub, x] {
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        let waiting = Observation::for_player(s.game(), PlayerId(1));
        assert!(waiting.action_space.actions.is_empty());
        let context = s.game().decision_context(PlayerId(1)).unwrap();
        assert!(context.instruction.starts_with("Waiting") && context.paid.is_empty());
        // Only the public spell, without the caster's announcement frame.
        assert_eq!(waiting.continuation.len(), 1);
        assert_eq!(waiting.continuation[0].kind, 1);
        let actions = &s.action_space().actions;
        assert_eq!(actions.iter().any(finish_evidence), card == x);
        assert_eq!(
            actions
                .iter()
                .filter(|a| matches!(a, Action::SelectCard { .. }))
                .count(),
            4 - selected.len()
        );
        for &object in &selected {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Graveyard));
            assert!(!actions.contains(&Action::SelectCard {
                player: PlayerId(0),
                object
            }));
        }
        let (mut fork, cmd) = command(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == card),
        );
        commands.push(cmd);
        selected.push(card);
        if card == giant {
            select_card(&mut fork, cub);
            choose(&mut fork, finish_evidence);
            assert_eq!(zone_of(&fork, x), Some(ZoneType::Graveyard));
            assert_eq!(zone_of(&fork, giant), Some(ZoneType::Exile));
        }
    }
    commands.push(command(&mut s, finish_evidence).1);
    for card in selected {
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    }
    for cmd in commands {
        replay.game_mut().execute_semantic_command(&cmd).unwrap();
    }
    assert_eq!(witness(s.game()), witness(replay.game()));
}

#[test]
fn detectives_phoenix_free_cast_cannot_also_pay_bestow() {
    use crate::support::{game::plant_in_graveyard, play::cast_profiles};
    use managym::{
        flow::cast_permission::PlayGrant,
        state::permission::{PlayCost, PlayDuration, PlayTerms},
    };
    let mut s = phoenix_setup();
    s.force_permanent_on_battlefield(0, "Bear Cub");
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    plant_in_graveyard(&mut s, 0, "Bear Cub");
    s.set_player_mana_pool(0, "R");
    let card = force_new_card_in_hand(&mut s, 0, PHOENIX);
    assert_eq!(cast_profiles(&mut s, card), [BESTOWED]);
    let exiled = move_card(&mut s, card, ZoneType::Exile);
    s.game_mut().state.cast_permissions.grant(PlayGrant::new(
        exiled,
        PlayerId(0),
        PlayDuration::ThisTurn,
        PlayTerms {
            cost: PlayCost::WithoutPayingManaCost,
            ..Default::default()
        },
    ));
    assert_eq!(cast_profiles(&mut s, exiled), [SpellProfile::Front]);
}

#[test]
fn detectives_phoenix_evidence_supplied_by_mana_abilities() {
    use crate::support::{
        game::plant_in_graveyard,
        play::{cast_profiles, select_card},
    };
    use managym::state::player::ManaPayment;

    // Negative control: sacrificing Bear Cub (MV 2) and Chromatic Star (MV 1)
    // still leaves only 3 mana value; Phoenix in the graveyard cannot count itself.
    let mut short = five_color_unfunded_setup(&[
        PHOENIX,
        "Phyrexian Tower",
        "Chromatic Star",
        "Bear Cub",
        "Wurmcoil Engine",
    ]);
    let short_phoenix = plant_in_graveyard(&mut short, 0, PHOENIX);
    short.force_permanent_on_battlefield(0, "Phyrexian Tower");
    short.force_permanent_on_battlefield(0, "Chromatic Star");
    short.force_permanent_on_battlefield(0, "Bear Cub");
    short.force_permanent_on_battlefield(1, "Bear Cub");
    assert!(cast_profiles(&mut short, short_phoenix).is_empty());

    // Positive witness (CR 601.2g–h): Phyrexian Tower sacrifices Wurmcoil Engine
    // (MV 6) for {B}{B} and funds Chromatic Star for {R}; Wurmcoil Engine is
    // then legal evidence for Phoenix's bestow from an otherwise empty graveyard.
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s = five_color_unfunded_setup(&[
            PHOENIX,
            "Phyrexian Tower",
            "Chromatic Star",
            "Bear Cub",
            "Wurmcoil Engine",
        ]);
        s.game_mut().mana_payment = [mode; 2];
        let phoenix = plant_in_graveyard(&mut s, 0, PHOENIX);
        let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
        let star = s.force_permanent_on_battlefield(0, "Chromatic Star");
        let wurm = s.force_permanent_on_battlefield(0, "Wurmcoil Engine");
        let wurm_bf = card_of(&s, wurm);
        let host = s.force_permanent_on_battlefield(1, "Bear Cub");

        assert_eq!(cast_profiles(&mut s, phoenix), [BESTOWED]);
        cast_profile(&mut s, phoenix, BESTOWED);
        if mode == ManaPayment::Manual {
            // Expose every manual mana step explicitly rather than auto-stepping singletons.
            s.game_mut().skip_trivial = false;
        }
        assert!(s.choose_target(Target::Permanent(host)));

        if mode == ManaPayment::Manual {
            // Tapping Tower for {C} cannot reach 6 evidence; only sacrificing Wurmcoil works.
            assert!(!s.action_space().actions.iter().any(|a| {
                matches!(a, Action::TapForMana { permanent, .. } if *permanent == tower)
            }));
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == tower),
            );
            select_card(&mut s, wurm_bf);
            while s.action_space().actions.iter().all(
                |a| !matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == star),
            ) {
                assert_eq!(s.action_space().actions.len(), 1);
                choose(&mut s, |a| {
                    matches!(a, Action::ChooseMode { .. } | Action::PayCost { .. })
                });
            }
            choose(
                &mut s,
                |a| matches!(a, Action::ActivateAbility { permanent, ability_index: 0, .. } if *permanent == star),
            );
            // Spend {B} for Chromatic Star's {1} upfront fee, pick the unique {R}
            // mode that keeps Phoenix payable, and spend {R} on Phoenix's bestow cost.
            while s
                .action_space()
                .actions
                .iter()
                .all(|a| !matches!(a, Action::SelectCard { .. }))
            {
                assert_eq!(s.action_space().actions.len(), 1);
                choose(&mut s, |a| {
                    matches!(a, Action::ChooseMode { .. } | Action::PayCost { .. })
                });
            }
            s.game_mut().skip_trivial = true;
        }

        // Now collecting evidence: Wurmcoil Engine (MV 6) and Chromatic Star (MV 1)
        // have moved to the graveyard as new objects (CR 400.7); finishing before
        // selecting is not offered, and Phoenix on the stack is excluded.
        let graveyard_object = |s: &Scenario, name: &str| {
            s.game()
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .iter()
                .copied()
                .find(|&id| s.game().state[id].name == name)
                .unwrap_or_else(|| panic!("{name} not in graveyard"))
        };
        let wurm_gy = graveyard_object(&s, "Wurmcoil Engine");
        let star_gy = graveyard_object(&s, "Chromatic Star");
        assert!(!s.action_space().actions.iter().any(finish_evidence));
        assert!(s.action_space().actions.contains(&Action::SelectCard {
            player: PlayerId(0),
            object: wurm_gy,
        }));
        assert!(s.action_space().actions.contains(&Action::SelectCard {
            player: PlayerId(0),
            object: star_gy,
        }));
        select_card(&mut s, wurm_gy);
        // Already reserved: Wurmcoil Engine cannot be picked a second time.
        assert!(!s.action_space().actions.contains(&Action::SelectCard {
            player: PlayerId(0),
            object: wurm_gy,
        }));
        choose(&mut s, finish_evidence);

        assert_eq!(zone_of(&s, wurm_gy), Some(ZoneType::Exile));
        assert_eq!(zone_of(&s, star_gy), Some(ZoneType::Graveyard));
        settle(&mut s);

        let aura = permanent_named(&s, PHOENIX);
        let aura_view = s.game().characteristics(aura);
        assert!(!aura_view.is_creature() && aura_view.has_subtype("Aura"));
        let host_view = s.game().characteristics(host);
        assert_eq!((host_view.power, host_view.toughness), (4, 4));
        assert!(host_view.keywords.has(Keyword::Flying) && host_view.keywords.has(Keyword::Haste));
        assert_eq!(
            s.battlefield_permanents_named(0, "Phyrexian Wurm Token")
                .len(),
            2
        );
    }
}

const SORIN_HOUSE_MARKOV: &str = "Sorin of House Markov";

/// Gains `eaten` Foods' worth of life (3 each) on the active player's turn,
/// then moves to the postcombat main phase so Sorin's trigger can check.
fn sorin_after_gaining(s: &mut Scenario, foods: usize) {
    for _ in 0..foods {
        let food = s
            .game_mut()
            .create_token("token.food", PlayerId(0))
            .unwrap();
        s.game_mut().scenario_refresh_priority().unwrap();
        activate_first(s, food);
        spend_colorless(s);
        settle(s);
    }
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(s);
}

fn is_planeswalker(s: &Scenario, card: ObjectId) -> bool {
    use managym::state::card::CardType;
    crate::support::inspect::current_object(s, card)
        .types
        .types
        .contains(&CardType::Planeswalker)
}

/// Sorin of House Markov transforms only after you gained 3 or more life
/// this turn (an intervening "if" at the postcombat main phase).
#[test]
fn sorin_of_house_markov_transforms_after_gaining_three_life() {
    for (foods, flips) in [(0, false), (1, true)] {
        let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
        let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
        let card = card_of(&s, front);
        sorin_after_gaining(&mut s, foods);
        assert_eq!(is_planeswalker(&s, card), flips, "foods={foods}");
    }
}

#[test]
fn sorin_stays_a_creature_after_two_life() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    s.game_mut().state.turn.history[0].life_gained = 2;
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert_eq!(permanent_named(&s, SORIN_HOUSE_MARKOV), front);
}

/// Neonate −1 deals damage equal to the life gained this turn; +2 makes a
/// Food. Extort drains an opponent for {W/B} whenever you cast a spell.
#[test]
fn sorin_ravenous_neonate_minus_one_deals_the_life_gained_this_turn() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    sorin_after_gaining(&mut s, 1);
    assert!(is_planeswalker(&s, card));
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    activate(&mut s, walker, 1);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 2);
}

#[test]
fn sorin_turns_two_foods_into_six_damage() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    sorin_after_gaining(&mut s, 1);
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    for _ in 0..2 {
        activate(&mut s, walker, 0);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
    }
    let foods = s.battlefield_permanents_named(0, "Food Token");
    assert_eq!(foods.len(), 2);
    s.set_player_mana_pool(0, "4");
    for food in foods {
        activate_first(&mut s, food);
        spend_colorless(&mut s);
        settle(&mut s);
    }
    activate(&mut s, walker, 1);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 14);
    assert_eq!(counters_of(&s, walker, CounterKind::Loyalty), 6);
}

/// Neonate −6 gains control, adds Vampire, and gives lifelink only with
/// another white permanent besides the creature and Sorin.
#[test]
fn sorin_ravenous_neonate_minus_six_steals_and_grants_lifelink_with_a_white_permanent() {
    for (white, lifelink) in [(false, 0), (true, 1)] {
        let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Gray Ogre", "Savannah Lions"]);
        let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
        let card = card_of(&s, front);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        if white {
            s.force_permanent_on_battlefield(0, "Savannah Lions");
        }
        sorin_after_gaining(&mut s, 1);
        let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
        crate::support::game::set_counters(&mut s, walker, CounterKind::Loyalty, 6);
        activate(&mut s, walker, 2);
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let owner = s.game().state.permanents[ogre].as_ref().unwrap().controller;
        assert_eq!(owner, PlayerId(0), "white={white}");
        assert!(s
            .game()
            .characteristics(ogre)
            .subtypes
            .contains(&"Vampire".into()));
        assert_eq!(
            counters_of(&s, ogre, CounterKind::Lifelink),
            lifelink,
            "white={white}"
        );
    }
}

/// Replay a recorded command from an exact in-memory scenario snapshot.
fn energy_choice(s: &mut Scenario, pick: impl Fn(&Action) -> bool) {
    let actor = Observation::for_player(s.game(), PlayerId(0));
    let waiting = Observation::for_player(s.game(), PlayerId(1));
    assert!(!actor.action_space.actions.is_empty());
    assert!(waiting.action_space.actions.is_empty());
    let context = s.game().decision_context(PlayerId(1)).unwrap();
    assert!(context.instruction.starts_with("Waiting") && context.paid.is_empty());
    let snapshot = s.snapshot();
    let (_, command) = crate::support::play::command(s, pick);
    let recorded = serde_json::to_string(&command).unwrap();
    let mut restored = snapshot.restore(Default::default()).unwrap();
    restored
        .execute_semantic_command(&serde_json::from_str(&recorded).unwrap())
        .unwrap();
    assert_eq!(
        s.snapshot().state_digest(),
        restored.state_digest().unwrap()
    );
}

fn raptor_entry(hit: &str, energy: i32) -> (Scenario, ObjectId, ObjectId) {
    let mut s = five_color_unfunded_setup(&[
        "Amped Raptor",
        hit,
        "Archmage of Runes",
        "Thalia, Guardian of Thraben",
        "Ephemerate",
    ]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, energy);
    s.set_player_mana_pool(0, "1R");
    let top = pin_top(&mut s, &["Forest", hit]);
    cast(&mut s, "Amped Raptor");
    resolve_top(&mut s);
    (s, top[0], top[1])
}

// MH3 release notes, CR 608.2h. The trigger uses the departed Raptor's cast history.
#[test]
fn amped_raptor_casts_after_leaving_and_keeps_the_land_exiled() {
    let (mut s, land, hit) = raptor_entry("Gray Ogre", 1);
    let raptor = card_of(&s, permanent_named(&s, "Amped Raptor"));
    move_card(&mut s, raptor, ZoneType::Graveyard);
    resolve_top(&mut s);
    assert_eq!(energy_of(&s, 0), 3);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Exile));
    energy_choice(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    assert_eq!(energy_of(&s, 0), 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
}

#[test]
fn amped_raptor_decline_or_insufficient_energy_leaves_both_cards_exiled() {
    for bank in [0, 1] {
        let (mut s, land, hit) = raptor_entry("Gray Ogre", bank);
        resolve_top(&mut s);
        if bank == 1 {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(energy_of(&s, 0), bank + 2);
        for card in [land, hit] {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        }
    }
}

#[test]
fn amped_raptor_uncast_entry_only_gains_energy() {
    let mut s = five_color_setup(&["Amped Raptor", "Gray Ogre"]);
    let hit = pin_top(&mut s, &["Gray Ogre"])[0];
    enter_and_settle(&mut s, "Amped Raptor");
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Library));
}

// CR 118.6a and 107.3b. A missing mana cost can be replaced, and X must be zero.
#[test]
fn amped_raptor_zero_energy_spells() {
    for name in ["Living End", "Walking Ballista"] {
        let (mut s, _, hit) = raptor_entry(name, 0);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(zone_of(&s, hit), Some(ZoneType::Stack));
        assert_eq!(energy_of(&s, 0), 2);
        settle(&mut s);
        assert_eq!(zone_of(&s, hit), Some(ZoneType::Graveyard));
    }
}

#[test]
fn amped_raptor_pays_one_for_bolt_and_two_for_stomp() {
    for (name, damage, remaining, zone) in [
        ("Lightning Bolt", 3, 1, ZoneType::Graveyard),
        ("Bonecrusher Giant", 2, 0, ZoneType::Exile),
    ] {
        let (mut s, land, hit) = raptor_entry(name, 0);
        resolve_top(&mut s);
        if name == "Bonecrusher Giant" {
            assert!(!has_action(&s, |a| matches!(
                a,
                Action::CastSpell {
                    profile: SpellProfile::Front,
                    ..
                }
            )));
            choose(&mut s, |a| {
                matches!(
                    a,
                    Action::CastSpell {
                        profile: SpellProfile::Adventure,
                        ..
                    }
                )
            });
        } else {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        }
        target_opponent(&mut s);
        settle(&mut s);
        s.assert_life(1, 20 - damage);
        assert_eq!(energy_of(&s, 0), remaining);
        assert_eq!(zone_of(&s, hit), Some(zone));
        assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
    }
}

#[test]
fn amped_raptor_charges_the_chosen_spell_face() {
    for (name, profile, price) in [
        ("Bonecrusher Giant", SpellProfile::Adventure, 2),
        ("Phyrexian Fleshgorger", SpellProfile::Prototype, 3),
        ("Peter Parker", SpellProfile::BackFace, 4),
        ("Life // Death", SpellProfile::SplitLeft, 1),
    ] {
        let (mut s, _, hit) = raptor_entry(name, price.max(2) - 2);
        resolve_top(&mut s);
        choose(
            &mut s,
            |a| matches!(a,Action::CastSpell{profile:p,..} if *p==profile),
        );
        if profile == SpellProfile::Adventure {
            target_opponent(&mut s);
        }
        assert_eq!(zone_of(&s, hit), Some(ZoneType::Stack), "{name}");
        assert_eq!(energy_of(&s, 0), 2.max(price) - price, "{name}");
    }
}

fn guide_attack(bank: i32) -> (Scenario, PermanentId, PermanentId) {
    let mut s = five_color_setup(&["Guide of Souls", "Gray Ogre", "Llanowar Elves"]);
    s.force_permanent_on_battlefield(0, "Guide of Souls");
    let a = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let b = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    for id in [a, b] {
        clear_summoning_sickness(&mut s, id);
    }
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, bank);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[a, b]);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    (s, a, b)
}

#[test]
fn guide_of_souls_only_rewards_another_creature_you_control() {
    let mut s = five_color_setup(&["Guide of Souls", "Gray Ogre"]);
    let life = s.life(0);
    enter_and_settle(&mut s, "Guide of Souls");
    move_from_library(&mut s, 1, "Gray Ogre", ZoneType::Battlefield);
    assert!(s.game().state.pending_triggers.is_empty());
    assert_eq!((s.life(0), energy_of(&s, 0)), (life, 0));
    enter_and_settle(&mut s, "Gray Ogre");
    assert_eq!((s.life(0), energy_of(&s, 0)), (life + 1, 1));
}

#[test]
fn guide_of_souls_payment_precedes_reflexive_target_and_angel_persists() {
    let (mut s, a, b) = guide_attack(4);
    resolve_top(&mut s);
    energy_choice(&mut s, |a| matches!(a, Action::PayCost { .. }));
    assert_eq!(energy_of(&s, 0), 1);
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 2);
    assert!(targets.contains(&Target::Permanent(b)));
    energy_choice(
        &mut s,
        |action| matches!(action,Action::ChooseTarget{target,..} if *target==Target::Permanent(a)),
    );
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(counters_of(&s, a, CounterKind::Flying), 0);
    settle(&mut s);
    let guide = card_of(&s, permanent_named(&s, "Guide of Souls"));
    move_card(&mut s, guide, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(counters_of(&s, a, CounterKind::PlusOnePlusOne), 2);
    assert_eq!(counters_of(&s, a, CounterKind::Flying), 1);
    assert!(keywords(&s, a).has(Keyword::Flying));
    let view = s.game().characteristics(a);
    assert!(view.has_subtype("Angel") && view.has_subtype("Ogre"));
    assert!(!s.game().characteristics(b).has_subtype("Angel"));
}

#[test]
fn guide_of_souls_unaffordable_or_declined_payment_skips_targeting() {
    for bank in [2, 3] {
        let (mut s, _, _) = guide_attack(bank);
        resolve_top(&mut s);
        if bank == 2 {
            assert!(s
                .action_space()
                .actions
                .iter()
                .all(|a| matches!(a, Action::Decline { .. })));
        }
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        assert_eq!(energy_of(&s, 0), bank);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
    }
}

#[test]
fn guide_of_souls_losing_attackers_does_not_refund_energy() {
    for before_payment in [true, false] {
        let (mut s, a, b) = guide_attack(3);
        let attacker = card_of(&s, a);
        if before_payment {
            let other = card_of(&s, b);
            move_card(&mut s, attacker, ZoneType::Graveyard);
            move_card(&mut s, other, ZoneType::Graveyard);
        }
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        if !before_payment {
            assert!(s.choose_target(Target::Permanent(a)));
            move_card(&mut s, attacker, ZoneType::Graveyard);
            settle(&mut s);
            assert_eq!(counters_of(&s, b, CounterKind::Flying), 0);
        }
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(energy_of(&s, 0), 0);
    }
}

// CR 118.9d. Thalia's tax and Deadly Dispute's sacrifice remain payable separately.
#[test]
fn amped_raptor_must_cover_additional_costs() {
    for payable in [false, true] {
        let (mut s, _, hit) = raptor_entry("Opt", 0);
        s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
        if payable {
            s.set_player_mana_pool(0, "R");
        }
        resolve_top(&mut s);
        if payable {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            assert_eq!(zone_of(&s, hit), Some(ZoneType::Stack));
            assert_eq!(energy_of(&s, 0), 1);
        } else {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert_eq!(zone_of(&s, hit), Some(ZoneType::Exile));
            assert_eq!(energy_of(&s, 0), 2);
        }

        let (mut s, _, hit) = raptor_entry("Deadly Dispute", 0);
        let raptor = card_of(&s, permanent_named(&s, "Amped Raptor"));
        if !payable {
            move_card(&mut s, raptor, ZoneType::Graveyard);
        }
        resolve_top(&mut s);
        if payable {
            choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
            pay_rest(&mut s);
            assert_eq!(zone_of(&s, raptor), Some(ZoneType::Graveyard));
            assert_eq!(energy_of(&s, 0), 0);
        } else {
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            assert_eq!(zone_of(&s, hit), Some(ZoneType::Exile));
            assert_eq!(energy_of(&s, 0), 2);
        }
    }
}

#[test]
fn amped_raptor_exhausts_a_land_only_library() {
    let (mut s, land, _) = raptor_entry("Gray Ogre", 0);
    for card in library(&s, 0) {
        if card != land {
            move_card(&mut s, card, ZoneType::Graveyard);
        }
    }
    resolve_top(&mut s);
    assert!(library(&s, 0).is_empty());
    assert_eq!(zone_of(&s, land), Some(ZoneType::Exile));
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
}

#[test]
fn amped_raptor_blink_keeps_the_original_cast_separate() {
    let (mut s, _, hit) = raptor_entry("Gray Ogre", 0);
    let raptor = permanent_named(&s, "Amped Raptor");
    s.set_player_mana_pool(0, "W");
    cast(&mut s, "Ephemerate");
    assert!(s.choose_target(Target::Permanent(raptor)));
    resolve_top(&mut s);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    resolve_top(&mut s);
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Library));
    resolve_top(&mut s);
    assert_eq!(energy_of(&s, 0), 4);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Exile));
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    assert_eq!(energy_of(&s, 0), 1);
}

#[test]
fn amped_raptor_kicker_is_extra_and_reduction_only_changes_mana() {
    let (mut s, _, _) = raptor_entry("Burst Lightning", 0);
    s.force_permanent_on_battlefield(0, "Archmage of Runes");
    s.set_player_mana_pool(0, "RRR");
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    target_opponent(&mut s);
    assert!(top_spell(&s).announced_costs.was_kicked());
    assert_eq!(top_spell(&s).spent.total(), 3);
    assert_eq!(energy_of(&s, 0), 1);
}

#[test]
fn amped_raptor_cannot_play_a_land_back_or_pay_a_second_alternative() {
    for name in ["Glasspool Mimic", "Fireblast"] {
        let (mut s, _, _) = raptor_entry(name, 4);
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        resolve_top(&mut s);
        assert_eq!(s.action_space().actions.len(), 2);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        if name == "Fireblast" {
            target_opponent(&mut s);
            assert_eq!(energy_of(&s, 0), 0);
        }
    }
}

// CR 707.10. Only the original spell was cast.
#[test]
fn amped_raptor_stack_copy_gains_energy_without_exiling() {
    let mut s = five_color_unfunded_setup(&["Amped Raptor", "Choreographed Sparks", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = managym::state::player::ManaPayment::Auto;
    let hit = pin_top(&mut s, &["Gray Ogre"])[0];
    s.set_player_mana_pool(0, "1R");
    let spell = cast(&mut s, "Amped Raptor");
    s.set_player_mana_pool(0, "RR");
    cast(&mut s, "Choreographed Sparks");
    choose_mode(&mut s, 1);
    if s.action_space().kind == ActionSpaceKind::Modal {
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    }
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::StackSpell(spell)));
    }
    resolve_top(&mut s); // Sparks
    resolve_top(&mut s); // copy
    resolve_top(&mut s); // copy's entry
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Library));
    settle(&mut s);
    assert_eq!(energy_of(&s, 0), 4);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Exile));
}

/// Extort doesn't target: it still drains an opponent who has protection from
/// everything (Sorin ruling 2024-06-07, The One Ring).
#[test]
fn sorin_of_house_markov_extort_drains_a_protected_opponent() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "The One Ring", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, SORIN_HOUSE_MARKOV);
    cast(&mut s, "The One Ring");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    s.set_player_mana_pool(1, "2RWWB");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (19, 21));
}

/// Sorin ruling 2024-06-07: the life gained this turn counts even when it was
/// gained before Sorin was cast, so a creature Sorin cast in the first main
/// phase still transforms at the postcombat main phase, and the walker side
/// can activate on the turn it entered.
#[test]
fn sorin_of_house_markov_cast_after_gaining_life_transforms_and_activates_that_turn() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
    let food = s
        .game_mut()
        .create_token("token.food", PlayerId(0))
        .unwrap();
    s.game_mut().scenario_refresh_priority().unwrap();
    activate_first(&mut s, food);
    spend_colorless(&mut s);
    settle(&mut s);
    s.set_player_mana_pool(0, "1B");
    cast(&mut s, SORIN_HOUSE_MARKOV);
    pay_rest(&mut s);
    settle(&mut s);
    let [sorin] = s.battlefield_permanents_named(0, SORIN_HOUSE_MARKOV)[..] else {
        panic!("Sorin entered");
    };
    let card = card_of(&s, sorin);
    assert!(!is_planeswalker(&s, card));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    settle(&mut s);
    assert!(is_planeswalker(&s, card));
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    activate(&mut s, walker, 1);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Sorin ruling 2024-06-07: −1 counts the life gained this turn without
/// subtracting life lost, so gaining 3 and losing 3 still deals 3.
#[test]
fn sorin_ravenous_neonate_minus_one_ignores_life_lost_this_turn() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Lightning Bolt"]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    sorin_after_gaining(&mut s, 1);
    let bolt_card = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    s.set_player_mana_pool(0, "R");
    cast_card(&mut s, bolt_card);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    s.pass_priority();
    s.pass_priority();
    settle(&mut s);
    s.assert_life(0, 20);
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    activate(&mut s, walker, 1);
    target_opponent(&mut s);
    settle(&mut s);
    s.assert_life(1, 17);
}

/// Sorin ruling 2024-06-07: the −6 control effect is indefinite; it survives
/// Sorin leaving the battlefield and the turn ending.
#[test]
fn sorin_ravenous_neonate_stolen_creature_outlasts_sorin_and_the_turn() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Gray Ogre"]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    sorin_after_gaining(&mut s, 1);
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    crate::support::game::set_counters(&mut s, walker, CounterKind::Loyalty, 6);
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    crate::support::play::move_and_settle(&mut s, card, ZoneType::Graveyard);
    s.advance_to_active_step(1, StepKind::Main);
    assert_eq!(
        s.game().state.permanents[ogre].as_ref().unwrap().controller,
        PlayerId(0)
    );
}

/// Sorin ruling 2024-06-07: extort gains life equal to the life actually lost,
/// so an opponent whose life total can't change (Teferi's Protection) neither
/// loses nor gives Sorin's controller any life.
#[test]
fn sorin_of_house_markov_extort_gains_nothing_from_a_locked_life_total() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Teferi's Protection", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, SORIN_HOUSE_MARKOV);
    cast(&mut s, "Teferi's Protection");
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let ogre = force_new_card_in_hand(&mut s, 1, "Gray Ogre");
    s.set_player_mana_pool(1, "2RWWB");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (20, 20));
}

/// Neonate +2 creates a Food token.
#[test]
fn sorin_ravenous_neonate_plus_two_creates_a_food() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    sorin_after_gaining(&mut s, 1);
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    activate(&mut s, walker, 0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Food Token").len(), 1);
}

/// The back face keeps extort: casting a spell and paying {W/B} drains.
#[test]
fn sorin_ravenous_neonate_keeps_extort() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Gray Ogre"]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    sorin_after_gaining(&mut s, 1);
    assert!(is_planeswalker(&s, card));
    let (mine, theirs) = (s.life(0), s.life(1));
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    s.set_player_mana_pool(0, "2RWWB");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, ogre);
    pay_rest(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    settle(&mut s);
    assert_eq!((s.life(0), s.life(1)), (mine + 1, theirs - 1));
}

/// Neonate -6 on a white creature grants no lifelink counter when no other
/// white permanent is controlled (neither Sorin nor the creature counts).
#[test]
fn sorin_ravenous_neonate_minus_six_on_a_white_creature_needs_another_white_permanent() {
    let mut s = five_color_setup(&[SORIN_HOUSE_MARKOV, "Savannah Lions"]);
    let front = s.force_permanent_on_battlefield(0, SORIN_HOUSE_MARKOV);
    let card = card_of(&s, front);
    let lions = s.force_permanent_on_battlefield(1, "Savannah Lions");
    sorin_after_gaining(&mut s, 1);
    let walker = crate::support::inspect::permanent_of(&s, card).unwrap();
    crate::support::game::set_counters(&mut s, walker, CounterKind::Loyalty, 6);
    activate(&mut s, walker, 2);
    assert!(s.choose_target(Target::Permanent(lions)));
    settle(&mut s);
    assert_eq!(
        s.game().state.permanents[lions]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(0)
    );
    assert_eq!(counters_of(&s, lions, CounterKind::Lifelink), 0);
}

use crate::support::{
    game::{clear_hand, shorten_library},
    inspect::{can_cast, can_play_land, has_action, now},
    play::{castable, select_card},
};
use managym::{
    flow::cast_permission::PlayGrant,
    state::{
        mana::ManaCost,
        permission::{PlayCost, PlayDuration, PlayTerms},
        player::ManaPayment,
    },
};

const THRASHER: &str = "Party Thrasher";

fn permitted_spell(s: &mut Scenario, name: &str, zone: ZoneType, cost: PlayCost) -> ObjectId {
    let object = move_from_library(s, 0, name, zone);
    s.game_mut().state.cast_permissions.grant(PlayGrant::new(
        object,
        PlayerId(0),
        PlayDuration::WhileInZone,
        PlayTerms {
            cost,
            ..Default::default()
        },
    ));
    object
}

#[test]
fn party_thrasher_only_convokes_your_noncreature_spells_from_exile() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s =
            five_color_unfunded_setup(&[THRASHER, "Mazemind Tome", "Gray Ogre", "Savannah Lions"]);
        s.game_mut().mana_payment[0] = mode;
        s.force_permanent_on_battlefield(1, THRASHER);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let tome = permitted_spell(&mut s, "Mazemind Tome", ZoneType::Exile, PlayCost::Normal);
        assert!(!castable(&mut s, tome));
        s.force_permanent_on_battlefield(0, THRASHER);
        let hand = force_new_card_in_hand(&mut s, 0, "Mazemind Tome");
        let grave = permitted_spell(
            &mut s,
            "Mazemind Tome",
            ZoneType::Graveyard,
            PlayCost::Normal,
        );
        let creature = permitted_spell(&mut s, "Gray Ogre", ZoneType::Exile, PlayCost::Normal);
        assert!(castable(&mut s, tome));
        for other in [hand, grave, creature] {
            assert!(!can_cast(&s, other));
        }
        cast_card(&mut s, tome);
        assert!(s.choose_waterbend_tap(ogre));
        assert!(s.choose_waterbend_tap(lions));
        assert_eq!(top_spell(&s).spent.total(), 0);
    }
}

#[test]
fn party_thrasher_convokes_after_choosing_x() {
    let mut s = five_color_unfunded_setup(&[THRASHER, "Subterranean Tremors", "Savannah Lions"]);
    let red = s.force_permanent_on_battlefield(0, THRASHER);
    let white = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let spell = permitted_spell(
        &mut s,
        "Subterranean Tremors",
        ZoneType::Exile,
        PlayCost::Normal,
    );
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, spell);
    choose_mode(&mut s, 3);
    assert!(s.choose_waterbend_tap(white));
    assert!(s.choose_waterbend_tap(red));
    pay_rest(&mut s);
    assert_eq!(top_spell(&s).x, 3);
    assert_eq!(top_spell(&s).spent.total(), 2);
}

#[test]
fn party_thrasher_convokes_the_modified_alternative_cost_once() {
    let mut s = five_color_unfunded_setup(&[
        THRASHER,
        "Mazemind Tome",
        "Thalia, Guardian of Thraben",
        "Bilbo, Thief in the Night",
    ]);
    let first = s.force_permanent_on_battlefield(0, THRASHER);
    let second = s.force_permanent_on_battlefield(0, THRASHER);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    let tome = permitted_spell(
        &mut s,
        "Mazemind Tome",
        ZoneType::Exile,
        PlayCost::Mana(ManaCost::parse("3")),
    );
    // Two Thrashers and one mana cannot cover the taxed cost of four.
    s.set_player_mana_pool(0, "1");
    assert!(!castable(&mut s, tome));
    s.force_permanent_on_battlefield(0, "Bilbo, Thief in the Night");
    cast_card(&mut s, tome);
    assert!(s.choose_waterbend_tap(first));
    assert!(s.choose_waterbend_tap(second));
    pay_rest(&mut s);
    let spell = top_spell(&s);
    assert_eq!(spell.spent.total(), 1);
    assert_eq!(s.game().state[spell.object].mana_value_with_x(spell.x), 2);
}

#[test]
fn party_thrasher_tower_sacrifice_requires_an_independent_grant() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        for independent in [false, true] {
            let mut s = five_color_unfunded_setup(&[
                THRASHER,
                "Phyrexian Tower",
                "Mazemind Tome",
                "Savannah Lions",
            ]);
            s.game_mut().mana_payment[0] = mode;
            let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
            let first = s.force_permanent_on_battlefield(0, THRASHER);
            let sacrifice = card_of(&s, first);
            let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
            let victim = if independent {
                sacrifice
            } else {
                card_of(&s, lions)
            };
            if independent {
                s.force_permanent_on_battlefield(0, THRASHER);
            }
            let spell = permitted_spell(
                &mut s,
                "Mazemind Tome",
                ZoneType::Exile,
                PlayCost::Mana(ManaCost::parse("1BB")),
            );
            cast_card(&mut s, spell);
            activate(&mut s, tower, 0);
            assert_eq!(
                has_action(
                    &s,
                    |a| matches!(a, Action::SelectCard{object,..} if *object == sacrifice)
                ),
                independent
            );
            if s.action_space().kind == ActionSpaceKind::LookAndSelect {
                select_card(&mut s, victim);
            }
            if mode == ManaPayment::Manual {
                choose_mode(&mut s, 0);
            }
            assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
            assert!(s.choose_waterbend_tap(if independent { lions } else { first }));
            pay_rest(&mut s);
            assert_eq!(top_spell(&s).spent.total(), 2);
        }
    }
}

fn thrasher_before_main() -> Scenario {
    let mut s = five_color_unfunded_setup(&[THRASHER, "Mazemind Tome"]);
    s.allow_priority_floats();
    s.force_permanent_on_battlefield(0, THRASHER);
    s.advance_to_active_step(0, StepKind::Draw);
    clear_hand(&mut s, 0);
    s
}

#[test]
fn party_thrasher_exiles_only_after_discarding() {
    for size in [None, Some(0), Some(1), Some(2)] {
        let mut s = thrasher_before_main();
        let discard = size.map(|_| force_new_card_in_hand(&mut s, 0, "Island"));
        shorten_library(&mut s, 0, size.unwrap_or(2));
        let before = library(&s, 0);
        s.advance_to_active_step(0, StepKind::Main);
        resolve_top(&mut s);
        match (size, discard) {
            (Some(2), _) => choose(&mut s, |a| matches!(a, Action::Decline { .. })),
            (_, Some(card)) => {
                select_card(&mut s, card);
                assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
                assert!(library(&s, 0).is_empty());
                for object in before {
                    assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
                }
                continue;
            }
            _ => {}
        }
        assert_eq!(library(&s, 0), before);
    }
}

#[test]
fn party_thrasher_plays_only_the_chosen_card_this_turn_under_normal_rules() {
    for pick in 0..=2 {
        let mut s = thrasher_before_main();
        let discard = force_new_card_in_hand(&mut s, 0, "Island");
        let cards = pin_top(&mut s, &["Mountain", "Mazemind Tome"]);
        s.advance_to_active_step(0, StepKind::Main);
        resolve_top(&mut s);
        select_card(&mut s, discard);
        let land = now(&s, cards[0]);
        let spell = now(&s, cards[1]);
        for object in [land, spell] {
            assert_eq!(zone_of(&s, object), Some(ZoneType::Exile));
            assert!(has_action(
                &s,
                |a| matches!(a, Action::SelectCard{object:id,..} if *id == object)
            ));
        }
        select_card(&mut s, if pick == 0 { land } else { spell });
        assert_eq!(can_play_land(&s, land), pick == 0);
        assert!(!can_cast(&s, spell));
        s.set_player_mana_pool(0, "2");
        assert_eq!(castable(&mut s, spell), pick != 0);
        match pick {
            0 => {
                choose(
                    &mut s,
                    |a| matches!(a, Action::PlayLand { object,.. } if *object == land),
                );
                assert_eq!(zone_of(&s, land), Some(ZoneType::Battlefield));
            }
            1 => {
                cast_card(&mut s, spell);
                pay_rest(&mut s);
                assert_eq!(top_spell(&s).spent.total(), 2);
            }
            _ => {
                s.advance_to_active_step(0, StepKind::End);
                s.set_player_mana_pool(0, "2");
                assert!(!castable(&mut s, spell));
                s.advance_to_active_step(0, StepKind::Main);
                resolve_top(&mut s);
                choose(&mut s, |a| matches!(a, Action::Decline { .. }));
                s.set_player_mana_pool(0, "2");
                assert!(!castable(&mut s, spell));
            }
        }
    }
}

#[test]
fn party_thrasher_cannot_reuse_mana_creatures_or_sacrifice_after_convoking() {
    for mode in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_unfunded_setup(&[
            THRASHER,
            "Mazemind Tome",
            "Bolg's Company",
            "Raging Goblin",
            "Phyrexian Tower",
            "Savannah Lions",
        ]);
        s.game_mut().mana_payment[0] = mode;
        let thrasher = s.force_permanent_on_battlefield(0, THRASHER);
        let company = s.force_permanent_on_battlefield(0, "Bolg's Company");
        clear_summoning_sickness(&mut s, company);
        let goblin = s.force_permanent_on_battlefield(0, "Raging Goblin");
        let victim = card_of(&s, goblin);
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let tower = s.force_permanent_on_battlefield(0, "Phyrexian Tower");
        let tome = permitted_spell(
            &mut s,
            "Mazemind Tome",
            ZoneType::Exile,
            // Company pays BR. After the Lions pay one generic, only the
            // Thrasher can cover the remaining red, even in Auto.
            PlayCost::Mana(ManaCost::parse("2RR")),
        );
        cast_card(&mut s, tome);
        activate(&mut s, company, 0);
        if s.action_space().kind == ActionSpaceKind::LookAndSelect {
            select_card(&mut s, victim);
        }
        if s.action_space().kind == ActionSpaceKind::Modal {
            choose_mode(&mut s, 0);
        }
        assert!(tapped(&s, company));
        assert_eq!(zone_of(&s, victim), Some(ZoneType::Graveyard));
        assert!(!has_action(
            &s,
            |a| matches!(a, Action::WaterbendTap { permanent,.. } if [company, goblin].contains(permanent))
        ));
        let sacrifice = |a: &Action| matches!(a, Action::ActivateAbility { permanent,.. } if *permanent == tower);
        assert!(has_action(&s, sacrifice));
        assert!(s.choose_waterbend_tap(lions));
        assert!(!has_action(&s, sacrifice));
        assert!(s.choose_waterbend_tap(thrasher));
        pay_rest(&mut s);
        assert_eq!(top_spell(&s).spent.total(), 2);
    }
}

#[allow(unused_imports)]
mod brainsurge_ghostfire_tests {
    use crate::support::{
        game::{
            five_color_setup, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
        },
        inspect::{counters_of, offered_targets, permanent_named, zone_of},
        play::{cast_card, resolve_everything},
    };
    use managym::state::{game_object::Target, permanent::CounterKind, zone::ZoneType};

    use crate::support::play::castable_with_pool;

    #[test]
    fn brainsurge_may_put_back_a_card_that_was_already_in_hand() {
        let mut s = five_color_setup(&["Brainsurge", "Gray Ogre"]);
        crate::support::game::clear_hand(&mut s, 0);
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        let card = force_new_card_in_hand(&mut s, 0, "Brainsurge");
        s.set_player_mana_pool(0, "2U");
        cast_card(&mut s, card);
        crate::support::play::resolve_top(&mut s);
        crate::support::play::select_card(&mut s, ogre);
        crate::support::play::choose(&mut s, |a| {
            matches!(a, managym::agent::action::Action::SelectCard { .. })
        });
        resolve_everything(&mut s);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Library));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 3);
    }

    #[test]
    fn brainsurge_draws_four_then_puts_two_back() {
        let mut s = five_color_setup(&["Brainsurge"]);
        let card = force_new_card_in_hand(&mut s, 0, "Brainsurge");
        let hand = s.zone_size(0, ZoneType::Hand);
        let library = s.zone_size(0, ZoneType::Library);
        s.set_player_mana_pool(0, "2U");
        cast_card(&mut s, card);
        resolve_everything(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand - 1 + 2);
        assert_eq!(s.zone_size(0, ZoneType::Library), library - 2);
    }

    #[test]
    fn ghostfire_slice_deals_four_and_is_cheaper_against_a_multicolored_permanent() {
        let mut s = five_color_unfunded_setup(&["Ghostfire Slice", "Siege Rhino"]);
        let card = force_new_card_in_hand(&mut s, 0, "Ghostfire Slice");
        // Devoid (CR 702.114a): colorless despite the {R} in its cost.
        assert!(s.game().state[card].colors().is_empty());
        assert!(!castable_with_pool(&mut s, "R", card));
        s.force_permanent_on_battlefield(1, "Siege Rhino");
        assert!(castable_with_pool(&mut s, "R", card));
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        resolve_everything(&mut s);
        assert_eq!(s.life(1), 16);
    }
}

const NIGHTMARE: &str = "Chthonian Nightmare";

fn nightmare_available(s: &mut Scenario, source: PermanentId) -> bool {
    s.game_mut().scenario_refresh_priority().unwrap();
    s.action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == source))
}

#[test]
fn chthonian_nightmare_requires_a_payable_target_and_sorcery_timing() {
    use crate::support::game::plant_in_graveyard;
    let mut s = five_color_setup(&[NIGHTMARE, "Bear Cub", "Hill Giant", "Lightning Bolt"]);
    s.force_permanent_on_battlefield(0, "Bear Cub");
    enter_and_settle(&mut s, NIGHTMARE);
    let source = permanent_named(&s, NIGHTMARE);
    assert_eq!(energy_of(&s, 0), 3);
    assert!(!nightmare_available(&mut s, source));
    plant_in_graveyard(&mut s, 1, "Bear Cub");
    assert!(!nightmare_available(&mut s, source));
    plant_in_graveyard(&mut s, 0, "Hill Giant");
    assert!(!nightmare_available(&mut s, source));
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 1);
    assert!(nightmare_available(&mut s, source));
    cast(&mut s, "Lightning Bolt");
    target_opponent(&mut s);
    assert!(!nightmare_available(&mut s, source));
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::BeginningOfCombat);
    assert!(!nightmare_available(&mut s, source));
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(nightmare_available(&mut s, source));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!nightmare_available(&mut s, source));
}

#[test]
fn chthonian_nightmare_targets_before_payment_and_replays_both_departures() {
    use crate::support::{
        game::plant_in_graveyard,
        inspect::{now, top_activation},
    };
    use managym::state::payment::How;
    let player = PlayerId(0);
    for mode in [ManaPayment::Auto, ManaPayment::Manual] {
        let mut s = five_color_unfunded_setup(&[
            NIGHTMARE,
            "Gray Ogre",
            "Vampire Nighthawk",
            "Savannah Lions",
            "Bear Cub",
        ]);
        s.game_mut().mana_payment[0] = mode;
        let source = s.force_permanent_on_battlefield(1, NIGHTMARE);
        crate::support::game::until_end_of_turn(&mut s, source, Modification::Control);
        let returned = card_of(&s, source);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let sacrifice = card_of(&s, ogre);
        s.force_permanent_on_battlefield(0, "Bear Cub");
        s.game_mut().state.players[0]
            .counters
            .change(CounterKind::Energy, 4);
        plant_in_graveyard(&mut s, 1, "Bear Cub");
        plant_in_graveyard(&mut s, 1, "Gray Ogre");
        plant_in_graveyard(&mut s, 0, "Savannah Lions");
        let targets =
            ["Gray Ogre", "Vampire Nighthawk"].map(|name| plant_in_graveyard(&mut s, 0, name));
        assert!(nightmare_available(&mut s, source));
        let before = s.snapshot();
        activate(&mut s, source, 0);
        assert_eq!(
            s.action_space().actions,
            [1, 3].map(|mode| Action::ChooseMode { player, mode })
        );
        energy_choice(&mut s, |a| matches!(a, Action::ChooseMode { mode: 3, .. }));
        let offered = offered_targets(&s);
        assert_eq!(offered.len(), 2);
        assert!(targets
            .map(Target::GraveyardCard)
            .iter()
            .all(|t| offered.contains(t)));
        energy_choice(
            &mut s,
            |a| matches!(a, Action::ChooseTarget { target, .. } if *target == Target::GraveyardCard(targets[0])),
        );
        let intact = |s: &Scenario| {
            assert_eq!(energy_of(s, 0), 4);
            for object in [sacrifice, returned] {
                assert_eq!(zone_of(s, object), Some(ZoneType::Battlefield));
            }
        };
        intact(&s);
        let mut cancelled = s.clone();
        cancelled.restore(&before);
        intact(&cancelled);
        assert!(nightmare_available(&mut cancelled, source));
        energy_choice(
            &mut s,
            |a| matches!(a, Action::SelectCard { object, .. } if *object == sacrifice),
        );
        assert_eq!(energy_of(&s, 0), 1);
        assert_eq!(zone_of(&s, sacrifice), Some(ZoneType::Graveyard));
        assert!(hand(&s, 1).contains(&now(&s, returned)));
        let paid = top_activation(&s).paid.contributions();
        assert_eq!(paid.len(), 2);
        for (object, how) in [(sacrifice, How::Sacrificed), (returned, How::Returned)] {
            assert!(paid.iter().any(|c| c.object == object && c.how == how));
        }
        settle(&mut s);
        assert_eq!(
            card_of(&s, permanent_named(&s, "Gray Ogre")),
            now(&s, targets[0])
        );
    }
}

#[test]
fn chthonian_nightmare_zero_includes_printed_x_and_reserves_animated_source() {
    use crate::support::game::{animate, plant_in_graveyard};
    use crate::support::play::select_card;
    for index in 0..2 {
        let mut s = five_color_unfunded_setup(&[
            NIGHTMARE,
            "Anthem of Champions",
            "Walking Ballista",
            "Dryad Arbor",
            "Gray Ogre",
            "Bear Cub",
        ]);
        s.force_permanent_on_battlefield(0, "Anthem of Champions");
        enter_and_settle(&mut s, NIGHTMARE);
        let source = permanent_named(&s, NIGHTMARE);
        let returned = card_of(&s, source);
        animate(&mut s, source);
        let targets =
            ["Walking Ballista", "Dryad Arbor"].map(|name| plant_in_graveyard(&mut s, 0, name));
        let chosen = targets[index];
        plant_in_graveyard(&mut s, 0, "Gray Ogre");
        assert!(!nightmare_available(&mut s, source));
        let other = s.force_permanent_on_battlefield(0, "Bear Cub");
        let sacrifice = card_of(&s, other);
        activate(&mut s, source, 0);
        choose_mode(&mut s, 0);
        assert!(s.choose_target(Target::GraveyardCard(chosen)));
        assert_eq!(
            s.action_space().actions,
            [Action::SelectCard {
                player: PlayerId(0),
                object: sacrifice
            }]
        );
        select_card(&mut s, sacrifice);
        assert_eq!(energy_of(&s, 0), 3);
        assert_eq!(zone_of(&s, returned), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, sacrifice), Some(ZoneType::Graveyard));
        settle(&mut s);
        assert_eq!(zone_of(&s, chosen), Some(ZoneType::Battlefield));
    }
}

/// Glyph Elemental bestowed: the Aura pumps its host by its own +1/+1
/// counters, landfall grows it, and it is a creature again once the host dies.
#[test]
fn glyph_elemental_bestowed_pumps_by_its_counters_and_returns_as_a_creature() {
    use crate::support::play::enter_and_settle as enter_battlefield;

    let mut s = five_color_unfunded_setup(&["Glyph Elemental", "Bear Cub", "Forest", "Forest"]);
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let glyph = force_new_card_in_hand(&mut s, 0, "Glyph Elemental");
    s.set_player_mana_pool(0, "1W");
    cast_profile(&mut s, glyph, SpellProfile::Swapped(TextSwap::Bestow));
    assert!(s.choose_target(Target::Permanent(cub)));
    settle(&mut s);
    let aura = permanent_named(&s, "Glyph Elemental");
    assert!(!s.game().characteristics(aura).is_creature());
    let host = s.game().characteristics(cub);
    assert_eq!((host.power, host.toughness), (2, 2));
    enter_battlefield(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(counters_of(&s, aura, CounterKind::PlusOnePlusOne), 1);
    let host = s.game().characteristics(cub);
    assert_eq!((host.power, host.toughness), (3, 3));
    let cub_card = card_of(&s, cub);
    move_card(&mut s, cub_card, ZoneType::Graveyard);
    settle(&mut s);
    let view = s.game().characteristics(aura);
    assert!(view.is_creature());
    assert_eq!((view.power, view.toughness), (3, 3));
}

/// Cast normally, Glyph Elemental is a 2/2 creature that grows on landfall.
#[test]
fn glyph_elemental_cast_normally_grows_on_landfall() {
    use crate::support::play::enter_and_settle as enter_battlefield;

    let mut s = five_color_setup(&["Glyph Elemental", "Forest"]);
    let glyph = s.force_permanent_on_battlefield(0, "Glyph Elemental");
    enter_battlefield(&mut s, "Forest");
    settle(&mut s);
    assert_eq!(counters_of(&s, glyph, CounterKind::PlusOnePlusOne), 1);
    let view = s.game().characteristics(glyph);
    assert!(view.is_creature());
    assert_eq!((view.power, view.toughness), (3, 3));
}

/// Static Prison exiles an opponent's nonland permanent until it leaves and
/// gives two energy; each first main phase costs one energy or the Prison.
#[test]
fn static_prison_exiles_then_costs_energy_each_turn() {
    use crate::support::play::enter_until_target;

    let mut s = five_color_setup(&["Static Prison", "Gray Ogre", "Forest"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    enter_until_target(&mut s, "Static Prison");
    assert!(
        !s.choose_target(Target::Permanent(forest)),
        "lands are not targets"
    );
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
    assert_eq!(energy_of(&s, 0), 2);

    // Two main phases of upkeep: pay {E} each time, then none is left.
    for left in [1, 0] {
        s.advance_to_active_step(1, StepKind::Upkeep);
        s.advance_to_active_step(0, StepKind::Main);
        resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        settle(&mut s);
        assert_eq!(energy_of(&s, 0), left);
        assert_eq!(s.battlefield_permanents_named(0, "Static Prison").len(), 1);
    }
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Main);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Static Prison")
        .is_empty());
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
}

/// Oracle ruling (2024-06-07): if Static Prison leaves before its enters
/// trigger resolves, the target is not exiled.
#[test]
fn static_prison_leaving_before_its_trigger_resolves_exiles_nothing() {
    use crate::support::{game::move_card, play::enter_until_target};

    let mut s = five_color_setup(&["Static Prison", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = card_of(&s, ogre);
    let prison = enter_until_target(&mut s, "Static Prison");
    assert!(s.choose_target(Target::Permanent(ogre)));
    let prison = crate::support::inspect::now(&s, prison);
    move_card(&mut s, prison, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Battlefield));
    assert_eq!(energy_of(&s, 0), 2, "the controller still gains two energy");
}

/// Thraben Charm: damage equal to twice the creatures you control, destroy an
/// enchantment, or exile any number of target players' graveyards.
mod thraben_charm {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand, plant_in_graveyard},
        inspect::zone_of,
        play::{cast_card, choose_mode, pay_rest, resolve_top},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    /// Mode 3 with no target exiles nothing; with both players targeted it
    /// exiles both graveyards (CR 115.1, 608.2c).
    #[test]
    fn exiles_each_targeted_players_graveyard() {
        for (mine, theirs) in [(false, false), (true, false), (true, true)] {
            let mut s = five_color_setup(&["Thraben Charm", "Gray Ogre", "Savannah Lions"]);
            let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
            let lions = plant_in_graveyard(&mut s, 1, "Savannah Lions");
            let charm = force_new_card_in_hand(&mut s, 0, "Thraben Charm");
            cast_card(&mut s, charm);
            choose_mode(&mut s, 2);
            if mine {
                assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(0))));
            }
            if theirs {
                assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
            }
            // Any number of targets: declining ends the choice.
            if s.action_space().kind == managym::agent::action::ActionSpaceKind::ChooseTarget {
                crate::support::play::choose(&mut s, |action| {
                    matches!(action, managym::agent::action::Action::Decline { .. })
                });
            }
            pay_rest(&mut s);
            resolve_top(&mut s);
            let exiled = |object| zone_of(&s, object) == Some(ZoneType::Exile);
            assert_eq!(exiled(ogre), mine, "mine");
            assert_eq!(exiled(lions), theirs, "theirs");
        }
    }

    /// Mode 1 deals twice the creatures you control: none deals 0, one deals
    /// 2 (kills a 2/2).
    #[test]
    fn damage_is_twice_the_creatures_you_control() {
        use crate::support::inspect::card_of;
        for mine in [0, 1] {
            let mut s = five_color_setup(&["Thraben Charm", "Gray Ogre"]);
            for _ in 0..mine {
                s.force_permanent_on_battlefield(0, "Gray Ogre");
            }
            let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
            let theirs_card = card_of(&s, theirs);
            let charm = force_new_card_in_hand(&mut s, 0, "Thraben Charm");
            cast_card(&mut s, charm);
            choose_mode(&mut s, 0);
            assert!(s.choose_target(Target::Permanent(theirs)));
            pay_rest(&mut s);
            resolve_top(&mut s);
            let expected = if mine == 0 {
                ZoneType::Battlefield
            } else {
                ZoneType::Graveyard
            };
            assert_eq!(zone_of(&s, theirs_card), Some(expected), "mine={mine}");
        }
    }

    /// Mode 2 destroys the targeted enchantment.
    #[test]
    fn destroys_target_enchantment() {
        use crate::support::inspect::card_of;
        let mut s = five_color_setup(&["Thraben Charm", "Pacifism"]);
        let aura = s.force_permanent_on_battlefield(1, "Pacifism");
        let aura_card = card_of(&s, aura);
        let charm = force_new_card_in_hand(&mut s, 0, "Thraben Charm");
        cast_card(&mut s, charm);
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(aura)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(zone_of(&s, aura_card), Some(ZoneType::Graveyard));
    }
}

/// Bridgeworks Battle: +2/+2 then fight; with no opposing target it only pumps,
/// and the back face enters tapped unless 3 life is paid.
#[test]
fn bridgeworks_battle_pumps_and_fights_an_opposing_creature() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Bridgeworks Battle", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs_card = card_of(&s, theirs);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Bridgeworks Battle");
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.choose_target(Target::Permanent(theirs)));
    settle(&mut s);
    assert_eq!(s.game().characteristics(mine).pt(), (4, 4));
    assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Graveyard));
}

/// Ruling 2024-06-07: Bridgeworks Battle can be cast with only the creature you
/// control as a target; it is pumped and nothing fights.
#[test]
fn bridgeworks_battle_casts_with_only_the_controlled_target() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::{
        agent::action::ActionType,
        state::{game_object::Target, zone::ZoneType},
    };

    let mut s = five_color_setup(&["Bridgeworks Battle", "Gray Ogre"]);
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let theirs_card = card_of(&s, theirs);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Bridgeworks Battle");
    assert!(s.choose_target(Target::Permanent(mine)));
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(s.game().characteristics(mine).pt(), (4, 4));
    assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Battlefield));
}

/// Rulings 2024-06-07: if the creature you control is an illegal target on
/// resolution nothing is pumped and nothing fights; if only the other creature
/// is illegal the pump still applies and no damage is dealt.
#[test]
fn bridgeworks_battle_with_an_illegal_target_pumps_or_fights_only_what_remains() {
    use crate::support::{
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    for controlled_leaves in [true, false] {
        let mut s = five_color_setup(&["Bridgeworks Battle", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let (mine_card, theirs_card) = (card_of(&s, mine), card_of(&s, theirs));
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, "Bridgeworks Battle");
        assert!(s.choose_target(Target::Permanent(mine)));
        assert!(s.choose_target(Target::Permanent(theirs)));
        let leaver = if controlled_leaves {
            mine_card
        } else {
            theirs_card
        };
        move_card(&mut s, leaver, ZoneType::Graveyard);
        settle(&mut s);
        if controlled_leaves {
            assert_eq!(zone_of(&s, theirs_card), Some(ZoneType::Battlefield));
            assert_eq!(s.game().characteristics(theirs).pt(), (2, 2));
        } else {
            assert_eq!(zone_of(&s, mine_card), Some(ZoneType::Battlefield));
            assert_eq!(s.game().characteristics(mine).pt(), (4, 4));
            let taken = s.game().state.permanents[mine].as_ref().unwrap().history;
            assert!(!taken.taken_this_turn(), "no damage was dealt to it");
        }
    }
}

/// CR 614.12 (ruling 2024-06-07): the Vault checks the battlefield before a
/// Swamp entering with it, so it enters tapped.
#[test]
fn spymasters_vault_entering_with_its_first_swamp_enters_tapped() {
    use crate::support::{cards::resolve_genesis_wave_into, game::force_lands};
    for existing in [0, 1] {
        let mut s = five_color_setup(&["Spymaster's Vault", "Genesis Wave"]);
        force_lands(&mut s, 0, "Swamp", existing);
        s.set_player_mana_pool(0, "2GGG");
        resolve_genesis_wave_into(&mut s, &["Spymaster's Vault", "Swamp"], 2);
        let vault = s.battlefield_permanents_named(0, "Spymaster's Vault")[0];
        assert_eq!(tapped(&s, vault), existing == 0, "{existing} Swamps before");
    }
}

/// Spymaster's Vault connives X for the creatures that died this turn.
#[test]
fn spymasters_vault_connives_for_each_creature_that_died_this_turn() {
    let mut s = five_color_unfunded_setup(&["Spymaster's Vault", "Gray Ogre", "Elixir", "Swamp"]);
    let vault = s.force_permanent_on_battlefield(0, "Spymaster's Vault");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, vault);
    s.set_player_mana_pool(0, "B");
    pin_top(&mut s, &["Elixir", "Swamp"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, vault, 0);
    settle(&mut s);
    assert_eq!(
        counters_of(&s, ogre, CounterKind::PlusOnePlusOne),
        0,
        "no creature died: X is 0"
    );
}

/// Ruling 2024-06-07 (CR 701.50): with X > 0 the Vault's connive draws, then
/// discards, then adds counters in one resolution; the nonland discard grants a
/// counter and no player gets priority in between.
#[test]
fn spymasters_vault_connive_draws_discards_and_counts_atomically() {
    let mut s =
        five_color_unfunded_setup(&["Spymaster's Vault", "Gray Ogre", "Hill Giant", "Elixir"]);
    let vault = s.force_permanent_on_battlefield(0, "Spymaster's Vault");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
    clear_summoning_sickness(&mut s, vault);
    let giant_object = s.game().state.permanents[giant].as_ref().unwrap().object;
    move_card(&mut s, giant_object, ZoneType::Graveyard);
    s.set_player_mana_pool(0, "B");
    pin_top(&mut s, &["Elixir"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, vault, 0);
    assert!(s.choose_target(managym::state::game_object::Target::Permanent(ogre)));
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::Discard);
    assert_eq!(hand(&s, 0).len(), 1, "drew before discarding");
    s.step_action(0);
    assert_eq!(counters_of(&s, ogre, CounterKind::PlusOnePlusOne), 1);
    assert!(s.game().state.stack_objects.is_empty());
    assert!(hand(&s, 0).is_empty());
}

/// CR 608.2b: with its only target gone, Spymaster's Vault's connive does not
/// resolve at all: nothing is drawn or discarded.
#[test]
fn spymasters_vault_fizzles_when_its_creature_leaves() {
    let mut s = five_color_unfunded_setup(&["Spymaster's Vault", "Gray Ogre", "Elixir", "Swamp"]);
    let vault = s.force_permanent_on_battlefield(0, "Spymaster's Vault");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, vault);
    s.set_player_mana_pool(0, "B");
    let top = pin_top(&mut s, &["Elixir", "Swamp"]);
    s.game_mut().scenario_refresh_priority().unwrap();
    activate(&mut s, vault, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    let object = s.game().state.permanents[ogre].as_ref().unwrap().object;
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert!(hand(&s, 0).is_empty(), "no card drawn");
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    assert!(tapped(&s, vault), "the cost stays paid");
}

/// A type-setting effect removes Yavimaya's ability regardless of timestamp.
#[test]
fn magus_and_harbinger_turn_off_yavimaya_in_either_order() {
    let land = "Yavimaya, Cradle of Growth";
    for (creature, basic, replacement) in [
        ("Magus of the Moon", "Island", "Mountain"),
        ("Harbinger of the Seas", "Mountain", "Island"),
    ] {
        for order in [[creature, land], [land, creature]] {
            let mut s = five_color_setup(&[land, creature, basic]);
            let theirs = s.force_permanent_on_battlefield(1, basic);
            for name in order {
                s.force_permanent_on_battlefield(0, name);
            }
            let yavimaya = permanent_named(&s, land);
            assert_eq!(
                s.game().characteristics(theirs).subtypes.as_slice(),
                [basic],
                "{order:?}"
            );
            assert_eq!(
                s.game().characteristics(yavimaya).subtypes.as_slice(),
                [replacement],
                "{order:?}"
            );
        }
    }
}

/// Birthing Ritual looks at seven cards, then sacrifices a creature to put a
/// creature card with mana value at most 1 plus the sacrificed creature's from
/// among them onto the battlefield; the rest go to the bottom. The limit reads
/// the sacrificed creature's mana value (CR 608.2h) from inside the selection.
#[test]
fn birthing_ritual_puts_a_creature_up_to_one_more_than_the_sacrificed_value() {
    use crate::support::play::select_card;
    let mut s =
        five_color_unfunded_setup(&["Birthing Ritual", "Savannah Lions", "Bear Cub", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lions = card_of(&s, lions);
    let top = pin_top(&mut s, &["Gray Ogre", "Bear Cub"]);
    let (ogre, cub) = (top[0], top[1]);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, lions);
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard {object, ..} if *object == ogre)));
    select_card(&mut s, cub);
    settle(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, cub), Some(ZoneType::Battlefield));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Library));

    // Sacrifice the first find on the next turn for a cheaper creature.
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    let next = pin_top(&mut s, &["Savannah Lions"])[0];
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, cub);
    select_card(&mut s, next);
    settle(&mut s);
    assert_eq!(zone_of(&s, cub), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, next), Some(ZoneType::Battlefield));
}

/// While Birthing Ritual waits on the optional sacrifice, the seven looked-at
/// cards stay hidden from the opponent (CR 401.5), and the owner's observation
/// round-trips through its serialized form.
#[test]
fn birthing_ritual_suspended_on_the_sacrifice_hides_the_looked_at_cards() {
    let mut s =
        five_color_unfunded_setup(&["Birthing Ritual", "Savannah Lions", "Bear Cub", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    s.force_permanent_on_battlefield(0, "Savannah Lions");
    let top = pin_top(&mut s, &["Gray Ogre", "Bear Cub"]);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    assert!(s.game().state.suspended_decision.is_some());
    let ids: Vec<i32> = top
        .iter()
        .map(|card| s.game().state[*card].id.0 as i32)
        .collect();
    let opponent = Observation::for_player(s.game(), PlayerId(1));
    assert!(opponent
        .opponent_cards
        .iter()
        .all(|card| !ids.contains(&card.id)));
    assert!(opponent
        .agent_cards
        .iter()
        .all(|card| !ids.contains(&card.id)));
    let owner = Observation::for_player(s.game(), PlayerId(0));
    let restored: Observation = serde_json::from_str(&owner.to_json()).unwrap();
    assert_eq!(restored.to_json(), owner.to_json());
}

/// Declining the optional sacrifice ("you may sacrifice a creature. If you
/// do ...", CR 608.2c) offers no creature even one of mana value 0, and the
/// whole seven go to the bottom; a sacrifice whose limit excludes everything
/// or a declined put also bottoms all of them (XMage `BirthingRitualTest`).
#[test]
fn birthing_ritual_declining_the_sacrifice_or_the_put_bottoms_all_seven() {
    use crate::support::play::select_card;
    let decline = |s: &mut Scenario| {
        let i = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, managym::agent::action::Action::Decline { .. }))
            .expect("decline offered");
        s.step_action(i);
    };
    let names = [
        "Birthing Ritual",
        "Savannah Lions",
        "Walking Ballista",
        "Bear Cub",
        "Gray Ogre",
    ];

    // Declined sacrifice: the 0-value creature is not put onto the battlefield.
    let mut s = five_color_unfunded_setup(&names);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lions = card_of(&s, lions);
    let top = pin_top(&mut s, &["Walking Ballista", "Bear Cub"]);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    decline(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Battlefield));
    for card in &top {
        assert_eq!(zone_of(&s, *card), Some(ZoneType::Library));
    }

    // Declined put after a sacrifice: all seven still go to the bottom.
    let mut s = five_color_unfunded_setup(&names);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lions = card_of(&s, lions);
    let top = pin_top(&mut s, &["Bear Cub", "Gray Ogre"]);
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, lions);
    decline(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, lions), Some(ZoneType::Graveyard));
    for card in &top {
        assert_eq!(zone_of(&s, *card), Some(ZoneType::Library));
    }

    // A creature over the limit (Gray Ogre, value 3 > 1 + 1) is not offered.
    let mut s = five_color_unfunded_setup(&names);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lions = card_of(&s, lions);
    let ogre = pin_top(&mut s, &["Gray Ogre"])[0];
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, lions);
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Library));
}

/// Birthing Ritual's trigger needs a creature as the end step begins, and its
/// resolution does nothing if that creature is gone; X in a revealed card's
/// cost is 0 for the mana value limit.
#[test]
fn birthing_ritual_needs_a_creature_to_trigger_and_to_resolve_and_counts_x_as_zero() {
    use crate::support::play::select_card;

    // No creature at the beginning of the end step: nothing triggers.
    let mut s = five_color_unfunded_setup(&["Birthing Ritual", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    s.advance_to_active_step(0, StepKind::End);
    assert!(crate::support::inspect::stack_text(&s).is_empty());

    // The creature leaves with the trigger on the stack: it resolves to nothing.
    let mut s = five_color_unfunded_setup(&["Birthing Ritual", "Savannah Lions", "Bear Cub"]);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let lions = card_of(&s, lions);
    let cub = pin_top(&mut s, &["Bear Cub"])[0];
    s.advance_to_active_step(0, StepKind::End);
    move_card(&mut s, lions, ZoneType::Graveyard);
    resolve_top(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, cub), Some(ZoneType::Library));

    // A revealed X creature has mana value 0, within the limit of 1.
    let mut s =
        five_color_unfunded_setup(&["Birthing Ritual", "Walking Ballista", "Savannah Lions"]);
    s.force_permanent_on_battlefield(0, "Birthing Ritual");
    let sacrificed = s.force_permanent_on_battlefield(0, "Savannah Lions");
    let sacrificed = card_of(&s, sacrificed);
    let ballista = pin_top(&mut s, &["Walking Ballista"])[0];
    s.advance_to_active_step(0, StepKind::End);
    resolve_top(&mut s);
    select_card(&mut s, sacrificed);
    select_card(&mut s, ballista);
    settle(&mut s);
    assert_ne!(
        zone_of(&s, ballista),
        Some(ZoneType::Library),
        "entered, then died as a 0/0"
    );
}

mod eladamri_korvecdal {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, pin_top},
        inspect::{now, zone_of},
        play::{activate, cast_card, castable, settle},
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    const ELADAMRI: &str = "Eladamri, Korvecdal";

    #[test]
    fn casts_creature_spells_but_not_lands_from_the_top_of_the_library() {
        let mut s = five_color_setup(&[ELADAMRI, "Gray Ogre", "Forest"]);
        s.force_permanent_on_battlefield(0, ELADAMRI);
        let top = pin_top(&mut s, &["Forest", "Gray Ogre"]);
        s.set_player_mana_pool(0, "2R");
        assert!(!castable(&mut s, top[0]), "a land is not a creature spell");
        let ogre = pin_top(&mut s, &["Gray Ogre", "Forest"])[0];
        s.set_player_mana_pool(0, "2R");
        assert!(castable(&mut s, ogre));
        cast_card(&mut s, ogre);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
    }

    /// CR 702.103d: bestow would make the spell a noncreature Aura.
    #[test]
    fn eladamri_allows_only_the_creature_profile_of_a_bestow_card() {
        use crate::support::play::cast_profiles;
        use managym::state::card::SpellProfile;

        let mut s = five_color_setup(&[ELADAMRI, "Springheart Nantuko"]);
        s.force_permanent_on_battlefield(0, ELADAMRI);
        let nantuko = pin_top(&mut s, &["Springheart Nantuko"])[0];
        s.set_player_mana_pool(0, "1G");
        assert_eq!(cast_profiles(&mut s, nantuko), [SpellProfile::Front]);
    }

    /// CR 305.9: a land creature is played, never cast, so Eladamri's
    /// "cast creature spells" permission does not reach it.
    #[test]
    fn a_land_creature_on_top_cannot_be_played_with_eladamri() {
        let mut s = five_color_setup(&[ELADAMRI, "Dryad Arbor"]);
        s.force_permanent_on_battlefield(0, ELADAMRI);
        let top = pin_top(&mut s, &["Dryad Arbor"]);
        s.set_player_mana_pool(0, "G");
        assert!(!castable(&mut s, top[0]));
        assert!(!crate::support::inspect::can_play_land(&s, top[0]));
        assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Library));
    }

    fn reveal(card: &str, from: ZoneType) -> Option<ZoneType> {
        use crate::support::{
            game::move_card,
            play::{choose_mode, resolve_top, select_card},
        };
        let mut s = five_color_setup(&[ELADAMRI, "Gray Ogre", "Runeclaw Bear", card]);
        let eladamri = s.force_permanent_on_battlefield(0, ELADAMRI);
        clear_summoning_sickness(&mut s, eladamri);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        let revealed = pin_top(&mut s, &[card])[0];
        if from == ZoneType::Hand {
            move_card(&mut s, revealed, from);
        }
        s.set_player_mana_pool(0, "G");
        activate(&mut s, eladamri, 0);
        while s.action_space().kind == ActionSpaceKind::LookAndSelect {
            s.step_action(0);
        }
        resolve_top(&mut s);
        // CR 608.2d: only the library option survives with an empty hand.
        let choices = if from == ZoneType::Hand { 2 } else { 1 };
        assert_eq!(s.action_space().actions.len(), choices);
        choose_mode(&mut s, 0);
        if from == ZoneType::Hand {
            select_card(&mut s, revealed);
        }
        settle(&mut s);
        assert_eq!(s.untapped_permanents_named(0, ELADAMRI), 0);
        for helper in ["Gray Ogre", "Runeclaw Bear"] {
            assert_eq!(s.untapped_permanents_named(0, helper), 0);
        }
        zone_of(&s, now(&s, revealed))
    }

    #[test]
    fn an_empty_hand_leaves_only_the_library_reveal() {
        assert_eq!(
            reveal("Hill Giant", ZoneType::Library),
            Some(ZoneType::Battlefield)
        );
    }

    #[test]
    fn revealing_a_noncreature_from_the_top_leaves_it_there() {
        assert_eq!(reveal("Forest", ZoneType::Library), Some(ZoneType::Library));
    }

    #[test]
    fn revealing_a_creature_from_hand_puts_it_onto_the_battlefield() {
        assert_eq!(
            reveal("Hill Giant", ZoneType::Hand),
            Some(ZoneType::Battlefield)
        );
    }

    #[test]
    fn revealing_a_noncreature_from_hand_leaves_it_there() {
        assert_eq!(reveal("Forest", ZoneType::Hand), Some(ZoneType::Hand));
    }

    /// "Activate only during your turn": the ability is not offered on the
    /// opponent's turn.
    #[test]
    fn can_only_be_activated_during_your_turn() {
        use crate::support::play::offers_ability;
        let mut s = five_color_setup(&[ELADAMRI, "Gray Ogre", "Runeclaw Bear"]);
        let eladamri = s.force_permanent_on_battlefield(0, ELADAMRI);
        clear_summoning_sickness(&mut s, eladamri);
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Runeclaw Bear");
        s.set_player_mana_pool(0, "G");
        assert!(offers_ability(&mut s, eladamri, 0), "offered on your turn");
        crate::support::play::next_precombat_main_of(&mut s, 1);
        s.set_player_mana_pool(0, "G");
        assert!(!offers_ability(&mut s, eladamri, 0), "not on their turn");
    }
}

mod accursed_marauder {
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{library_card, offered_cards, zone_of},
        play::{pass_until, select_card, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::{game_object::PlayerId, zone::ZoneType},
    };

    /// Each player sacrifices a nontoken creature of their own choice,
    /// the active player choosing first; both leave together.
    #[test]
    fn each_player_chooses_and_sacrifices_a_nontoken_creature() {
        let mut s = five_color_setup(&["Accursed Marauder", "Hill Giant", "Gray Ogre"]);
        let mine = s.force_permanent_on_battlefield(0, "Hill Giant");
        let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let mine = crate::support::inspect::card_of(&s, mine);
        let theirs = crate::support::inspect::card_of(&s, theirs);
        let marauder = library_card(&s, 0, "Accursed Marauder");
        move_card(&mut s, marauder, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        let offered = offered_cards(&s);
        assert!(offered.contains(&mine));
        assert!(!offered.contains(&theirs), "only your own creatures");
        assert_eq!(offered.len(), 2, "Hill Giant or the Marauder itself");
        select_card(&mut s, mine);
        // The opponent's lone nontoken creature is a trivial choice.
        settle(&mut s);
        assert_eq!(zone_of(&s, mine), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
        assert_eq!(
            s.battlefield_permanents_named(0, "Accursed Marauder").len(),
            1
        );
    }

    /// Alone on the battlefield with no other nontoken creature, the
    /// Marauder must sacrifice itself.
    #[test]
    fn the_marauder_sacrifices_itself_when_it_is_the_only_choice() {
        let mut s = five_color_setup(&["Accursed Marauder"]);
        let marauder = library_card(&s, 0, "Accursed Marauder");
        move_card(&mut s, marauder, ZoneType::Battlefield);
        s.game_mut().scenario_refresh_priority().unwrap();
        s.pass_priority();
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Accursed Marauder")
            .is_empty());
    }
}

/// Tokens are not nontoken creatures: a Goat token is never offered or
/// sacrificed, so only the nontoken creatures are choices.
#[test]
fn accursed_marauder_leaves_tokens_alone() {
    use crate::support::game::{five_color_setup, move_card};
    use crate::support::inspect::{card_of, library_card, offered_cards, permanent_named, zone_of};
    use crate::support::play::{
        cast, pass_until, pay_rest, resolve_everything, select_card, settle,
    };
    use managym::{agent::action::ActionSpaceKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Accursed Marauder", "Woe Strider"]);
    cast(&mut s, "Woe Strider");
    pay_rest(&mut s);
    resolve_everything(&mut s);
    let strider = card_of(&s, permanent_named(&s, "Woe Strider"));
    let marauder = library_card(&s, 0, "Accursed Marauder");
    move_card(&mut s, marauder, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    let offered = offered_cards(&s);
    assert_eq!(offered.len(), 2, "Strider or the Marauder, never the Goat");
    assert!(offered.contains(&strider));
    select_card(&mut s, strider);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Goat Token").len(), 1);
    assert_eq!(zone_of(&s, strider), Some(ZoneType::Graveyard));
}

/// Cranial Ram's Germ is +X/+1 where X counts artifacts you control, the Ram
/// included; a Doubling Season pair of Germs attaches it to only one.
#[test]
fn cranial_ram_germ_counts_artifacts_and_attaches_once() {
    use crate::support::inspect::observed;
    let mut s = five_color_setup(&["Cranial Ram", "Sol Ring"]);
    enter_and_settle(&mut s, "Cranial Ram");
    let [germ] = s.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ");
    };
    let row = observed(&s, germ);
    assert_eq!((row.power, row.toughness), (1, 1));
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let row = observed(&s, germ);
    assert_eq!((row.power, row.toughness), (2, 1));

    let mut s2 = five_color_setup(&["Cranial Ram", "Doubling Season"]);
    s2.force_permanent_on_battlefield(0, "Doubling Season");
    enter_and_settle(&mut s2, "Cranial Ram");
    let [germ] = s2.battlefield_permanents_named(0, "Phyrexian Germ Token")[..] else {
        panic!("one Germ survives; the unattached 0/0 dies");
    };
    assert_eq!(observed(&s2, germ).toughness, 1);
}

fn pyrosurfer_attack(lands: usize) -> (Scenario, PermanentId, PermanentId) {
    let mut s = crate::support::game::combat_priority_setup(&[
        "Reckless Pyrosurfer",
        "Gray Ogre",
        "Forest",
        "Forest",
    ]);
    let surfer = s.force_permanent_on_battlefield(0, "Reckless Pyrosurfer");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    clear_summoning_sickness(&mut s, ogre);
    for _ in 0..lands {
        enter_and_settle(&mut s, "Forest");
    }
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with_group(&mut s, &[surfer, ogre]);
    settle(&mut s);
    (s, surfer, ogre)
}

/// CR 702.91a-b: each landfall grants one battle cry, and each instance
/// triggers separately; the source is not "other".
#[test]
fn reckless_pyrosurfer_stacks_one_battle_cry_per_landfall() {
    for lands in 0..=2 {
        let (s, surfer, ogre) = pyrosurfer_attack(lands);
        assert_eq!(s.game().characteristics(ogre).power, 2 + lands as i32);
        assert_eq!(s.game().characteristics(surfer).power, 2);
    }
}

/// XMage BattleCryTest: the boost and the granted ability end with the turn.
#[test]
fn reckless_pyrosurfer_battle_cry_and_boost_end_with_the_turn() {
    let (mut s, surfer, ogre) = pyrosurfer_attack(1);
    assert_eq!(s.game().characteristics(ogre).power, 3);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(s.game().characteristics(ogre).power, 2);
    assert_eq!(s.game().characteristics(surfer).power, 2);
}

/// Glaring Fleshraker makes a Spawn for colorless spells; the colorless Spawn then pings.
mod glaring_fleshraker {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        play::{cast_card, resolve_everything, spend_colorless},
    };

    #[test]
    fn a_colorless_spell_makes_a_spawn_that_pings_the_opponent() {
        let mut s = five_color_setup(&["Glaring Fleshraker", "Sol Ring"]);
        s.force_permanent_on_battlefield(0, "Glaring Fleshraker");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        cast_card(&mut s, ring);
        let _ = spend_colorless;
        resolve_everything(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Eldrazi Spawn Token")
                .len(),
            1
        );
        assert_eq!(s.life(1), 19);
    }

    #[test]
    fn a_colored_spell_makes_no_spawn() {
        let mut s = five_color_setup(&["Glaring Fleshraker", "Llanowar Elves"]);
        s.force_permanent_on_battlefield(0, "Glaring Fleshraker");
        let elves = force_new_card_in_hand(&mut s, 0, "Llanowar Elves");
        cast_card(&mut s, elves);
        resolve_everything(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Eldrazi Spawn Token")
            .is_empty());
        assert_eq!(s.life(1), 20);
    }

    /// Ruling 2024-06-07: the cast trigger resolves before the spell, even
    /// if the spell is countered.
    #[test]
    fn the_trigger_resolves_even_when_the_spell_is_countered() {
        use crate::support::{
            inspect::{stack_spell_card, zone_of},
            play::{pay_rest, settle},
        };
        use managym::state::{game_object::Target, zone::ZoneType};
        let mut s = five_color_setup(&["Glaring Fleshraker", "Sol Ring", "Counterspell"]);
        s.force_permanent_on_battlefield(0, "Glaring Fleshraker");
        let ring = force_new_card_in_hand(&mut s, 0, "Sol Ring");
        let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
        cast_card(&mut s, ring);
        pay_rest(&mut s);
        s.pass_priority();
        cast_card(&mut s, counter);
        assert!(s.choose_target(Target::StackSpell(stack_spell_card(&s, "Sol Ring"))));
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, ring), Some(ZoneType::Graveyard));
        assert_eq!(
            s.battlefield_permanents_named(0, "Eldrazi Spawn Token")
                .len(),
            1
        );
    }
}

mod ripples_of_undeath {
    use crate::support::{
        game::{five_color_setup, pin_top},
        inspect::{hand, zone_of},
        play::{pay_or_decline, pay_rest, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::zone::ZoneType;

    const RIPPLES: &str = "Ripples of Undeath";

    /// The next turn's draw takes the first pinned card, so the trigger then
    /// mills the next three. Stop with the trigger pending.
    fn reach_ripples_trigger(s: &mut crate::support::game::Scenario) {
        s.advance_until(
            |s| {
                s.game().state.turn.turn_number > 1
                    && s.active_player() == 0
                    && s.current_step() == StepKind::Main
                    && (s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority
                        || !s.game().state.stack_objects.is_empty())
            },
            "ripples trigger".to_string(),
        );
    }

    /// Mill three; paying {1} and 3 life puts one of those cards in hand.
    #[test]
    fn pays_one_and_three_life_to_take_a_milled_card() {
        let mut s = five_color_setup(&[RIPPLES, "Gray Ogre", "Craw Wurm", "Llanowar Elves"]);
        s.force_permanent_on_battlefield(0, RIPPLES);
        let all = pin_top(
            &mut s,
            &["Island", "Gray Ogre", "Craw Wurm", "Llanowar Elves"],
        );
        let top = all[1..].to_vec();
        reach_ripples_trigger(&mut s);
        let hand_before = hand(&s, 0).len();
        s.set_player_mana_pool(0, "1");
        s.pass_priority();
        s.pass_priority();
        pay_or_decline(&mut s, true);
        pay_rest(&mut s);
        settle(&mut s);
        assert_eq!(s.life(0), 17);
        assert_eq!(hand(&s, 0).len(), hand_before + 1);
        let in_gy = top
            .iter()
            .filter(|&&c| zone_of(&s, c) == Some(ZoneType::Graveyard))
            .count();
        assert_eq!(in_gy, 2);
    }

    /// Declining the payment keeps the three cards milled and life intact.
    #[test]
    fn declining_keeps_the_milled_cards_in_the_graveyard() {
        let mut s = five_color_setup(&[RIPPLES, "Gray Ogre", "Craw Wurm", "Llanowar Elves"]);
        s.force_permanent_on_battlefield(0, RIPPLES);
        let all = pin_top(
            &mut s,
            &["Island", "Gray Ogre", "Craw Wurm", "Llanowar Elves"],
        );
        let top = all[1..].to_vec();
        reach_ripples_trigger(&mut s);
        s.pass_priority();
        s.pass_priority();
        pay_or_decline(&mut s, false);
        settle(&mut s);
        assert_eq!(s.life(0), 20);
        for c in top {
            assert_eq!(zone_of(&s, c), Some(ZoneType::Graveyard));
        }
    }
}

/// Etherium Pteramander's Adapt costs {1} less per other artifact, and Adapt
/// does nothing once it has +1/+1 counters (CR 701.46a).
#[test]
fn etherium_pteramander_adapts_once_with_artifact_discount() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{counters_of, permanent_named},
        play::{activate, settle},
    };
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Etherium Pteramander", "Ichor Wellspring", "Monoskelion"]);
    let p = s.force_permanent_on_battlefield(0, "Etherium Pteramander");
    clear_summoning_sickness(&mut s, p);
    s.force_permanent_on_battlefield(0, "Ichor Wellspring");
    s.force_permanent_on_battlefield(0, "Monoskelion");
    s.set_player_mana_pool(0, "4B");
    activate(&mut s, p, 0);
    settle(&mut s);
    let p = permanent_named(&s, "Etherium Pteramander");
    assert_eq!(counters_of(&s, p, CounterKind::PlusOnePlusOne), 4);
    s.set_player_mana_pool(0, "4B");
    activate(&mut s, p, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, p, CounterKind::PlusOnePlusOne), 4);
}

#[test]
fn ajani_can_decline_transformation_when_only_the_other_cat_dies() {
    let mut s = five_color_setup(&["Ajani, Nacatl Pariah", "Savannah Lions", "Lightning Bolt"]);
    let ajani = s.force_permanent_on_battlefield(0, "Ajani, Nacatl Pariah");
    let cat = s.force_permanent_on_battlefield(0, "Savannah Lions");
    crate::support::play::bolt(&mut s, cat);
    resolve_top(&mut s);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(permanent_named(&s, "Ajani, Nacatl Pariah"), ajani);
}

/// Planar Genesis: look at four; a land to the battlefield tapped, otherwise one to hand.
mod planar_genesis {
    use crate::support::{
        game::{clear_hand, five_color_setup, force_new_card_in_hand, pin_library_top},
        inspect::hand,
        play::{cast_card, pay_rest, select_cost_cards, settle},
    };

    #[test]
    fn puts_a_land_onto_the_battlefield_tapped() {
        let mut s = five_color_setup(&["Planar Genesis", "Bear Cub", "Forest"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &["Bear Cub", "Forest", "Bear Cub", "Bear Cub"]);
        let before = s.battlefield_permanents_named(0, "Forest").len();
        let spell = force_new_card_in_hand(&mut s, 0, "Planar Genesis");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Forest").len(),
            before + 1
        );
        assert!(hand(&s, 0).is_empty());
    }

    /// With no land among the top four, the caster takes a card to hand
    /// instead and no land enters.
    #[test]
    fn without_a_land_a_card_goes_to_hand() {
        let mut s = five_color_setup(&["Planar Genesis", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &["Bear Cub", "Bear Cub", "Bear Cub", "Bear Cub"]);
        let lands = s.battlefield_permanents_named(0, "Forest").len();
        let spell = force_new_card_in_hand(&mut s, 0, "Planar Genesis");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), lands);
        assert_eq!(hand(&s, 0).len(), 1);
    }

    /// The card taken to hand stays hidden from the opponent: no reveal event
    /// and nothing in the opponent's known-hand view.
    #[test]
    fn the_card_taken_to_hand_is_hidden_from_the_opponent() {
        use managym::agent::observation::Observation;
        use managym::state::game_object::PlayerId;
        let mut s = five_color_setup(&["Planar Genesis", "Bear Cub"]);
        clear_hand(&mut s, 0);
        pin_library_top(&mut s, 0, &["Bear Cub", "Bear Cub", "Bear Cub", "Bear Cub"]);
        let spell = force_new_card_in_hand(&mut s, 0, "Planar Genesis");
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        while s.action_space().kind == managym::agent::action::ActionSpaceKind::Priority {
            s.pass_priority();
        }
        select_cost_cards(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), 1);
        assert!(Observation::for_player(s.game(), PlayerId(1))
            .opponent
            .known_hand
            .is_empty());
        for event in s.drain_events() {
            assert!(
                !matches!(event, managym::flow::event::GameEvent::CardRevealed { .. }),
                "{event:?}"
            );
        }
    }
}

/// Invert Polarity: a won flip hands the spell to its caster (CR 108.4a);
/// a lost flip counters it.
mod invert_polarity {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        play::{cast_card, cast_owned, settle, spend_colorless},
    };
    use managym::state::{game_object::Target, player::ManaPayment};

    /// Player 0 casts Gray Ogre, player 1 answers with Invert Polarity on
    /// `seed`; the Ogre's controller afterwards, if it survived.
    fn ogre_controller_after(seed: u64) -> Option<usize> {
        let mut s = five_color_unfunded_setup(&["Gray Ogre", "Invert Polarity"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        s.set_player_mana_pool(0, "2R");
        let ogre = cast_owned(&mut s, "Gray Ogre");
        s.pass_priority();
        s.game_mut().reseed(seed);
        s.set_player_mana_pool(1, "UUR");
        let polarity = force_new_card_in_hand(&mut s, 1, "Invert Polarity");
        cast_card(&mut s, polarity);
        assert!(s.choose_target(Target::StackSpell(ogre)));
        s.pass_priority();
        s.pass_priority();
        let _ = spend_colorless;
        settle(&mut s);
        (0..2).find(|&p| !s.battlefield_permanents_named(p, "Gray Ogre").is_empty())
    }

    use crate::support::game::Scenario;
    use crate::support::{
        game::{five_color_setup, move_card},
        inspect::{offered_targets, top_spell},
        play::{cast, choose, target_opponent},
    };
    use managym::agent::action::Action;
    use managym::state::{
        game_object::{ObjectId, PlayerId},
        zone::ZoneType,
    };

    /// Player 0 casts a spell via `cast_spell`; player 1 answers with Invert
    /// Polarity on `seed`. `Some` when the flip was won: the spell is on the
    /// stack under player 1, waiting on the retarget decision (ruling 1).
    /// `None` when it was countered.
    fn invert(
        seed: u64,
        extra: &[&str],
        prepare: impl Fn(&mut Scenario),
        cast_spell: impl Fn(&mut Scenario) -> ObjectId,
    ) -> Option<Scenario> {
        let mut names = vec!["Invert Polarity"];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        prepare(&mut s);
        let spell = cast_spell(&mut s);
        s.pass_priority();
        s.game_mut().reseed(seed);
        s.set_player_mana_pool(1, "UUR");
        let polarity = force_new_card_in_hand(&mut s, 1, "Invert Polarity");
        cast_card(&mut s, polarity);
        assert!(s.choose_target(Target::StackSpell(spell)));
        s.pass_priority();
        s.pass_priority();
        let won = s.game().state.stack_objects.iter().any(|o| {
            matches!(o, managym::state::stack_object::StackObject::Spell(sp)
                if sp.object == spell && sp.controller == PlayerId(1))
        });
        won.then_some(s)
    }

    fn first_won(
        extra: &[&str],
        prepare: impl Fn(&mut Scenario) + Copy,
        cast_spell: impl Fn(&mut Scenario) -> ObjectId + Copy,
    ) -> Scenario {
        (0..32)
            .find_map(|seed| invert(seed, extra, prepare, cast_spell))
            .expect("some seed wins the flip")
    }

    fn cast_bolt(s: &mut Scenario) -> ObjectId {
        cast(s, "Lightning Bolt");
        target_opponent(s);
        top_spell(s).object
    }

    /// Ruling 1: a won flip offers a retarget decision; the new controller
    /// may aim the Bolt back at its caster.
    #[test]
    fn a_won_flip_offers_a_retarget() {
        let mut s = first_won(&["Lightning Bolt"], |_| {}, cast_bolt);
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Player(PlayerId(0))));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (17, 20));
    }

    /// Ruling 2: the new controller may keep the original target.
    #[test]
    fn a_won_flip_may_keep_the_original_target() {
        let mut s = first_won(&["Lightning Bolt"], |_| {}, cast_bolt);
        choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (20, 17));
    }

    /// A lost flip counters the spell and offers no decision.
    #[test]
    fn a_lost_flip_counters_without_a_retarget() {
        let s = (0..32).find_map(|seed| {
            let mut s = five_color_setup(&["Invert Polarity", "Lightning Bolt"]);
            s.game_mut().mana_payment = [ManaPayment::Auto; 2];
            let bolt = cast_bolt(&mut s);
            s.pass_priority();
            s.game_mut().reseed(seed);
            s.set_player_mana_pool(1, "UUR");
            let polarity = force_new_card_in_hand(&mut s, 1, "Invert Polarity");
            cast_card(&mut s, polarity);
            assert!(s.choose_target(Target::StackSpell(bolt)));
            s.pass_priority();
            s.pass_priority();
            s.game().state.stack_objects.is_empty().then_some(s)
        });
        let mut s = s.expect("some seed loses the flip");
        assert!(offered_targets(&s).is_empty());
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (20, 20));
    }

    /// Ruling 2 with CR 108.4a: "target creature you control" is judged for
    /// the new controller, so only player 1's creature is offered.
    #[test]
    fn new_targets_are_legal_for_the_new_controller() {
        let s = first_won(
            &["Snakeskin Veil", "Hill Giant"],
            |s| {
                s.force_permanent_on_battlefield(1, "Hill Giant");
            },
            |s| {
                let ogre = s.force_permanent_on_battlefield(0, "Hill Giant");
                cast(s, "Snakeskin Veil");
                assert!(s.choose_target(Target::Permanent(ogre)));
                top_spell(s).object
            },
        );
        let offered = offered_targets(&s);
        let controllers: Vec<_> = offered
            .iter()
            .filter_map(|t| match t {
                Target::Permanent(p) => {
                    Some(s.game().state.permanents[*p].as_ref().unwrap().controller)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            controllers,
            [PlayerId(1)],
            "only the new controller's creature"
        );
    }

    /// Rulings 3 and 4: the number of targets and the damage division stay
    /// as announced while the targets may change.
    #[test]
    fn retargeting_keeps_the_target_count_and_division() {
        let mut s = first_won(
            &["Twin Bolt", "Hill Giant"],
            |s| {
                s.force_permanent_on_battlefield(1, "Hill Giant");
            },
            |s| {
                cast(s, "Twin Bolt");
                target_opponent(s);
                let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
                assert!(s.choose_target(Target::Permanent(giant)));
                top_spell(s).object
            },
        );
        while !offered_targets(&s).is_empty() {
            choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        }
        assert_eq!(top_spell(&s).answers.chosen.len(), 2, "still two targets");
        settle(&mut s);
        assert_eq!(s.life(1), 19, "one damage each, as divided at cast");
        let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
        assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 1);
    }

    /// Invert Polarity fizzles when its target left the stack: no flip.
    #[test]
    fn it_fizzles_when_the_spell_left_the_stack() {
        let mut s = five_color_setup(&["Invert Polarity", "Lightning Bolt"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let bolt = cast_bolt(&mut s);
        s.pass_priority();
        let polarity = force_new_card_in_hand(&mut s, 1, "Invert Polarity");
        cast_card(&mut s, polarity);
        assert!(s.choose_target(Target::StackSpell(bolt)));
        move_card(&mut s, bolt, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!((s.life(0), s.life(1)), (20, 20));
        assert!(s.game().state.stack_objects.is_empty());
    }

    #[test]
    fn a_won_flip_takes_the_spell_and_a_lost_flip_counters_it() {
        let outcomes: Vec<_> = (0..16).map(ogre_controller_after).collect();
        assert!(
            outcomes.contains(&Some(1)),
            "a won flip: caster controls it"
        );
        assert!(outcomes.contains(&None), "a lost flip counters it");
        assert!(
            !outcomes.contains(&Some(0)),
            "never resolves for its caster"
        );
    }
}

/// Tune the Narrative draws a card and gives two energy.
#[test]
fn tune_the_narrative_draws_and_gains_two_energy() {
    let mut s = five_color_setup(&["Tune the Narrative"]);
    let before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    cast(&mut s, "Tune the Narrative");
    settle(&mut s);
    assert_eq!(energy_of(&s, 0), 2);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        before + 1,
        "the spell joined the hand and a card was drawn"
    );
}

/// Wrath of the Skies gives X energy, then destroys artifacts, creatures and
/// enchantments with mana value up to the energy paid; lands are untouched.
#[test]
fn wrath_of_the_skies_destroys_up_to_the_energy_paid() {
    for (pay, dies, left) in [(0, false, 3), (2, false, 1), (3, true, 0)] {
        let mut s = five_color_setup(&["Wrath of the Skies", "Gray Ogre", "Plains"]);
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.force_permanent_on_battlefield(1, "Plains");
        cast(&mut s, "Wrath of the Skies");
        choose_mode(&mut s, 3);
        spend_colorless(&mut s);
        s.pass_priority();
        s.pass_priority();
        assert_eq!(offer_labels(&s).len(), 4, "zero through three");
        s.step_action(pay);
        settle(&mut s);
        assert_eq!(energy_of(&s, 0), left);
        assert_eq!(
            s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
            dies,
            "paid {pay}"
        );
        assert_eq!(s.battlefield_permanents_named(1, "Plains").len(), 1);
    }
}

/// Paying no energy still destroys every artifact, creature and enchantment
/// with mana value 0, including tokens, while lands survive.
#[test]
fn wrath_of_the_skies_paying_zero_destroys_mana_value_zero_permanents() {
    let mut s = five_color_setup(&["Wrath of the Skies", "Gray Ogre", "Thraben Inspector"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    crate::support::play::enter_and_settle(&mut s, "Thraben Inspector");
    assert_eq!(s.battlefield_permanents_named(0, "Clue Token").len(), 1);
    cast(&mut s, "Wrath of the Skies");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    s.step_action(0);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 1);
    assert!(s.battlefield_permanents_named(0, "Clue Token").is_empty());
    assert_eq!(
        s.battlefield_permanents_named(0, "Thraben Inspector").len(),
        1
    );
}

/// Flare of Denial may be cast for {1}{U}{U} or by sacrificing a nontoken blue creature.
#[test]
fn flare_of_denial_counters_for_mana_or_by_sacrificing_a_nontoken_blue_creature() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, move_to_hand},
        inspect::{card_of, now, offer_labels, zone_of},
        play::{cast_card, castable, choose, select_card, settle},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            zone::ZoneType,
        },
    };
    let mut s =
        five_color_unfunded_setup(&["Flare of Denial", "Gray Ogre", "Wind Drake", "Hill Giant"]);
    clear_hand(&mut s, 0);
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, ogre);
    let flare = move_to_hand(&mut s, "Flare of Denial");
    assert!(
        !castable(&mut s, flare),
        "no creature to sacrifice, no mana"
    );
    s.force_permanent_on_battlefield(0, "Hill Giant");
    assert!(!castable(&mut s, flare), "a nonblue creature is not enough");
    s.game_mut()
        .create_token("token.fish", PlayerId(0))
        .unwrap();
    assert!(
        !castable(&mut s, flare),
        "a blue creature token is not nontoken"
    );
    let drake = s.force_permanent_on_battlefield(0, "Wind Drake");
    let drake = card_of(&s, drake);
    assert!(castable(&mut s, flare));
    cast_card(&mut s, flare);
    if offer_labels(&s)
        .iter()
        .any(|label| label.contains("Sacrifice"))
    {
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
    }
    assert!(s.choose_target(Target::StackSpell(now(&s, ogre))));
    select_card(&mut s, drake);
    settle(&mut s);
    assert_eq!(zone_of(&s, drake), Some(ZoneType::Graveyard));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

#[test]
fn skittering_precursor_is_colorless_and_makes_spawn_for_nontoken_sacrifices_only() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, permanent_named},
        play::{cast, resolve_everything, select_card, spend_colorless},
    };
    use managym::state::game_object::{PlayerId, Target};

    let mut s = five_color_setup(&["Skittering Precursor", "Fling", "Gray Ogre"]);
    let precursor = s.force_permanent_on_battlefield(0, "Skittering Precursor");
    assert!(s.game().characteristics(precursor).colors.is_empty());
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let fodder = card_of(&s, ogre);
    cast(&mut s, "Fling");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_card(&mut s, fodder);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Eldrazi Spawn Token")
            .len(),
        1
    );

    let spawn = card_of(&s, permanent_named(&s, "Eldrazi Spawn Token"));
    cast(&mut s, "Fling");
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    select_card(&mut s, spawn);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Eldrazi Spawn Token")
        .is_empty());
}

/// Fell the Profane destroys a creature; its Fell Mire back face offers the
/// pay-3-life shock choice and taps for {B}.
#[test]
fn fell_the_profane_destroys_a_creature_and_fell_mire_is_a_shock_land() {
    use crate::support::{
        game::move_to_hand,
        inspect::{permanent_of, tapped},
    };
    let mut s = five_color_setup(&["Fell the Profane", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, ogre);
    cast(&mut s, "Fell the Profane");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));

    for paid in [false, true] {
        let mut s = five_color_setup(&["Fell the Profane"]);
        let card = move_to_hand(&mut s, "Fell the Profane");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == card),
        );
        choose(&mut s, |a| {
            if paid {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        let mire = permanent_of(&s, card).unwrap();
        assert_eq!(s.game().characteristics(mire).name, "Fell Mire");
        assert_eq!(tapped(&s, mire), !paid);
        s.assert_life(0, if paid { 17 } else { 20 });
    }
}

/// Sundering Eruption destroys the land; its controller then may search for a
/// basic land that enters tapped (ruling: this happens even if the land is
/// indestructible and survives).
#[test]
fn sundering_eruption_destroys_a_land_and_its_controller_may_search() {
    for accept in [false, true] {
        let mut s = five_color_setup(&["Sundering Eruption", "Forest"]);
        let forest = s.force_permanent_on_battlefield(1, "Forest");
        let card = card_of(&s, forest);
        cast(&mut s, "Sundering Eruption");
        assert!(s.choose_target(Target::Permanent(forest)));
        spend_colorless(&mut s);
        while s.action_space().kind != ActionSpaceKind::Modal {
            s.pass_priority();
        }
        choose_mode(&mut s, usize::from(!accept));
        if accept {
            let pick = crate::support::inspect::library_card(&s, 1, "Forest");
            crate::support::play::select_card(&mut s, pick);
        }
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        let found = s.battlefield_permanents_named(1, "Forest");
        assert_eq!(found.len(), usize::from(accept));
        if accept {
            assert!(tapped(&s, found[0]));
        }
    }
}

/// Ruling 2024-06-07: a land that survives (indestructible) still lets its
/// controller search, and the can't-block effect still applies.
#[test]
fn sundering_eruption_indestructible_land_survives_but_still_searches_and_stops_blocks() {
    use crate::support::cards::blocks_against;
    let mut s = five_color_setup(&["Sundering Eruption", "Cascading Cataracts", "Gray Ogre"]);
    let land = s.force_permanent_on_battlefield(1, "Cascading Cataracts");
    let card = card_of(&s, land);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Sundering Eruption");
    assert!(s.choose_target(Target::Permanent(land)));
    spend_colorless(&mut s);
    while s.action_space().kind != ActionSpaceKind::Modal {
        s.pass_priority();
    }
    choose_mode(&mut s, 0);
    let pick = crate::support::inspect::library_card(&s, 1, "Forest");
    crate::support::play::select_card(&mut s, pick);
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
    assert_eq!(s.battlefield_permanents_named(1, "Forest").len(), 1);
    let asked = blocks_against(&mut s, attacker);
    assert_eq!(
        asked,
        [(ogre, vec![])],
        "the Ogre is offered no attacker to block"
    );
}

/// Ruling 2024-06-07: creatures without flying that enter later in the turn
/// can't block either, while a flier still can.
#[test]
fn sundering_eruption_stops_nonfliers_that_enter_later_but_not_fliers() {
    use crate::support::cards::blocks_against;
    let mut s = five_color_setup(&["Sundering Eruption", "Forest", "Gray Ogre", "Wind Drake"]);
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    cast(&mut s, "Sundering Eruption");
    assert!(s.choose_target(Target::Permanent(forest)));
    spend_colorless(&mut s);
    while s.action_space().kind != ActionSpaceKind::Modal {
        s.pass_priority();
    }
    choose_mode(&mut s, 1);
    settle(&mut s);
    let late_ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let drake = s.force_permanent_on_battlefield(1, "Wind Drake");
    let asked = blocks_against(&mut s, attacker);
    assert!(
        asked.contains(&(late_ogre, vec![])),
        "later nonflier is offered no attacker"
    );
    assert!(asked.contains(&(drake, vec![attacker])), "flier still can");
}

/// Ruling 2024-06-07: with its target illegal on resolution the spell does
/// not resolve: no search, and blockers are unrestricted.
#[test]
fn sundering_eruption_with_an_illegal_target_does_nothing() {
    use crate::support::cards::blocks_against;
    let mut s = five_color_setup(&["Sundering Eruption", "Forest", "Gray Ogre"]);
    let forest = s.force_permanent_on_battlefield(1, "Forest");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let card = card_of(&s, forest);
    cast(&mut s, "Sundering Eruption");
    assert!(s.choose_target(Target::Permanent(forest)));
    spend_colorless(&mut s);
    move_card(&mut s, card, ZoneType::Graveyard);
    settle(&mut s);
    assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);
    assert!(s.battlefield_permanents_named(1, "Forest").is_empty());
    assert_eq!(blocks_against(&mut s, attacker), [(ogre, vec![attacker])]);
}

/// The back face of a Modern Horizons 3 spell-land can be played as a land
/// from hand (CR 712.4), so the front-face spell card offers a land play.
#[test]
fn razorgrass_ambush_can_be_played_as_its_land_back_face() {
    let mut s = five_color_setup(&["Razorgrass Ambush"]);
    let card = force_new_card_in_hand(&mut s, 0, "Razorgrass Ambush");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(s.action_space().actions.iter().any(|a| matches!(
        a,
        Action::PlayLand { object, .. } if *object == card
    )));
}

/// Boggart Trawler exiles the targeted player's whole graveyard on entering.
#[test]
fn boggart_trawler_exiles_a_players_graveyard() {
    let mut s = five_color_setup(&["Boggart Trawler", "Lightning Bolt"]);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    let bolt = move_card(&mut s, bolt, ZoneType::Graveyard);
    crate::support::play::cast_owned(&mut s, "Boggart Trawler");
    spend_colorless(&mut s);
    crate::support::play::pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    settle(&mut s);
    assert_eq!(
        zone_of(&s, crate::support::inspect::now(&s, bolt)),
        Some(ZoneType::Exile)
    );
}

/// Disciple of Freyalise may sacrifice another creature to gain life and
/// draw cards equal to its power.
#[test]
fn disciple_of_freyalise_sacrifices_for_life_and_cards() {
    let mut s = five_color_setup(&["Disciple of Freyalise", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    let life = s.life(0);
    let cards = hand(&s, 0).len();
    crate::support::play::cast_owned(&mut s, "Disciple of Freyalise");
    pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(0, "Craw Wurm").is_empty());
    assert_eq!(s.life(0), life + 6);
    assert_eq!(hand(&s, 0).len(), cards + 6);
}

/// Disciple of Freyalise (ruling 8b84b43cef26, CR 608.2h): X is the
/// sacrificed creature's last-known power, counters included, and a token
/// (which ceases to exist) still counts.
#[test]
fn disciple_of_freyalise_uses_last_known_power_of_pumped_and_token_creatures() {
    use crate::support::game::set_counters;
    for (fodder, power) in [("Craw Wurm", 9), ("token.cat_1_1_w", 1)] {
        let mut s = five_color_setup(&["Disciple of Freyalise", "Craw Wurm"]);
        if fodder.starts_with("token") {
            s.game_mut().create_token(fodder, PlayerId(0)).unwrap();
        } else {
            let wurm = s.force_permanent_on_battlefield(0, fodder);
            set_counters(&mut s, wurm, CounterKind::PlusOnePlusOne, 3);
        }
        let life = s.life(0);
        let cards = hand(&s, 0).len();
        crate::support::play::cast_owned(&mut s, "Disciple of Freyalise");
        pay_rest(&mut s);
        crate::support::play::resolve_top(&mut s);
        crate::support::play::resolve_top(&mut s);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(s.life(0), life + power, "{fodder}");
        assert_eq!(hand(&s, 0).len() as i32, cards as i32 + power, "{fodder}");
    }
}

/// Declining the optional sacrifice gains no life and draws nothing.
#[test]
fn disciple_of_freyalise_declined_sacrifice_does_nothing() {
    let mut s = five_color_setup(&["Disciple of Freyalise", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Craw Wurm");
    let life = s.life(0);
    let cards = hand(&s, 0).len();
    crate::support::play::cast_owned(&mut s, "Disciple of Freyalise");
    pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    crate::support::play::resolve_top(&mut s);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Craw Wurm").len(), 1);
    assert_eq!(s.life(0), life);
    assert_eq!(hand(&s, 0).len(), cards);
}

/// Waterlogged Teachings finds an instant from the library.
#[test]
fn waterlogged_teachings_searches_for_an_instant() {
    let mut s = five_color_setup(&["Waterlogged Teachings", "Lightning Bolt"]);
    crate::support::play::cast_owned(&mut s, "Waterlogged Teachings");
    pay_rest(&mut s);
    crate::support::play::resolve_top(&mut s);
    let bolts: Vec<ObjectId> = library(&s, 0)
        .into_iter()
        .filter(|c| s.game().state.object(*c).unwrap().name == "Lightning Bolt")
        .collect();
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if bolts.contains(object)),
    );
    settle(&mut s);
    assert!(hand(&s, 0)
        .iter()
        .any(|c| s.game().state.object(*c).unwrap().name == "Lightning Bolt"));
}

/// Devourer of Destiny's cast trigger exiles a colored permanent.
#[test]
fn devourer_of_destiny_cast_trigger_exiles_a_colored_permanent() {
    let mut s = five_color_setup(&["Devourer of Destiny", "Craw Wurm", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    crate::support::play::cast_owned(&mut s, "Devourer of Destiny");
    pay_rest(&mut s);
    assert!(s.choose_target(Target::Permanent(wurm)));
    settle(&mut s);
    assert!(s.game().state.permanents[wurm].is_none());
}

/// Suppression Ray (CR 701.26a): only creatures the spell actually tapped can
/// take stun counters; one that was already tapped is not tapped this way.
#[test]
fn suppression_ray_stuns_only_creatures_it_tapped() {
    use managym::state::permanent::CounterKind;
    let mut s = five_color_setup(&["Suppression Ray", "Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 2);
    let fresh = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let spent = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[spent].as_mut().unwrap().tap();
    s.set_player_mana_pool(0, "3WW");
    let card = force_new_card_in_hand(&mut s, 0, "Suppression Ray");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    s.step_action(2);
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    assert_eq!(counters_of(&s, fresh, CounterKind::Stun), 1);
    assert_eq!(counters_of(&s, spent, CounterKind::Stun), 0);
    assert_eq!(energy_of(&s, 0), 0);
}

/// Suppression Ray (XMage `SuppressionRayTest`): paying 2 of 3 {E} against
/// three fresh and one tapped creature offers only the fresh ones, lets two be
/// stunned, and keeps the unpaid energy and the caster's own creature clean.
#[test]
fn suppression_ray_multi_pick_offers_only_fresh_creatures_and_keeps_change() {
    let mut s = five_color_setup(&["Suppression Ray", "Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 3);
    let fresh: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"))
        .collect();
    let spent = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().state.permanents[spent].as_mut().unwrap().tap();
    let own = s.force_permanent_on_battlefield(0, "Gray Ogre");
    s.set_player_mana_pool(0, "3WW");
    let card = force_new_card_in_hand(&mut s, 0, "Suppression Ray");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    s.step_action(2);
    let offered = s
        .action_space()
        .actions
        .iter()
        .filter(|a| matches!(a, Action::SelectCard { .. }))
        .count();
    assert_eq!(offered, 3, "the already-tapped creature is not offered");
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
    settle(&mut s);
    let stunned = fresh
        .iter()
        .filter(|&&p| counters_of(&s, p, CounterKind::Stun) == 1)
        .count();
    assert_eq!(stunned, 2);
    assert_eq!(counters_of(&s, spent, CounterKind::Stun), 0);
    assert_eq!(counters_of(&s, own, CounterKind::Stun), 0);
    assert!(!tapped(&s, own));
    assert_eq!(energy_of(&s, 0), 1);
}

/// Paying no {E} still taps every creature but stuns none.
#[test]
fn suppression_ray_with_no_energy_paid_taps_without_stunning() {
    let mut s = five_color_setup(&["Suppression Ray", "Gray Ogre"]);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 2);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3WW");
    let card = force_new_card_in_hand(&mut s, 0, "Suppression Ray");
    cast_card(&mut s, card);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    s.pass_priority();
    s.step_action(0);
    settle(&mut s);
    assert!(tapped(&s, ogre));
    assert_eq!(counters_of(&s, ogre, CounterKind::Stun), 0);
    assert_eq!(energy_of(&s, 0), 2);
}

/// Orderly Plaza (CR 712.11a) is played as a land and enters tapped.
#[test]
fn orderly_plaza_is_played_from_the_back_face_and_enters_tapped() {
    let mut s = five_color_setup(&["Suppression Ray"]);
    let card = force_new_card_in_hand(&mut s, 0, "Suppression Ray");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == card),
    );
    let plaza = permanent_named(&s, "Orderly Plaza");
    assert!(tapped(&s, plaza));
}

/// Play `front` from hand as its back-face land, untap it, and pay a real
/// one-colour spell with each of `colors` through its `ChooseOne` mana ability.
fn back_face_land_pays_each_color(front: &str, land: &str, colors: &str) {
    let spells = [
        ('W', "Healer's Hawk"),
        ('U', "Wind Drake"),
        ('B', "Typhoid Rats"),
        ('R', "Raging Goblin"),
        ('G', "Llanowar Elves"),
    ];
    for (color, spell) in spells {
        let mut s = five_color_unfunded_setup(&[front, spell]);
        let card = force_new_card_in_hand(&mut s, 0, front);
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(
            &mut s,
            |a| matches!(a, Action::PlayLand { object, profile: SpellProfile::BackFace, .. } if *object == card),
        );
        let plains = permanent_named(&s, land);
        assert!(tapped(&s, plains), "{land} enters tapped");
        s.game_mut().state.permanents[plains]
            .as_mut()
            .unwrap()
            .tapped = false;
        // Wind Drake is {2}{U}: the pool pays its generic part.
        s.set_player_mana_pool(0, if color == 'U' { "2" } else { "" });
        let id = force_new_card_in_hand(&mut s, 0, spell);
        assert_eq!(
            crate::support::play::castable(&mut s, id),
            colors.contains(color),
            "{land} for {color}"
        );
        if colors.contains(color) {
            cast_card(&mut s, id);
            settle(&mut s);
            assert!(tapped(&s, plains), "{land} pays {color}");
            assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
        }
    }
}

/// Orderly Plaza taps for {W} or {U}, and for nothing else.
#[test]
fn orderly_plaza_pays_white_or_blue_through_its_mana_ability() {
    back_face_land_pays_each_color("Suppression Ray", "Orderly Plaza", "WU");
}

/// Inundated Archive taps for {U} or {B}, and for nothing else.
#[test]
fn inundated_archive_pays_blue_or_black_through_its_mana_ability() {
    back_face_land_pays_each_color("Waterlogged Teachings", "Inundated Archive", "UB");
}

/// Devourer of Destiny's cast trigger resolves before the spell does: the
/// permanent is exiled while Devourer is still on the stack, and the trigger
/// still resolves if Devourer is countered in response.
#[test]
fn devourer_of_destiny_trigger_resolves_before_the_spell() {
    use crate::support::inspect::{now, zone_of};
    let mut s = five_color_setup(&["Devourer of Destiny", "Craw Wurm", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Sol Ring");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    let devourer = crate::support::play::cast_owned(&mut s, "Devourer of Destiny");
    pay_rest(&mut s);
    assert!(s.choose_target(Target::Permanent(wurm)));
    s.pass_priority();
    s.pass_priority();
    assert!(s.game().state.permanents[wurm].is_none());
    assert_eq!(s.game().state.stack_objects.len(), 1);
    assert_eq!(
        zone_of(&s, now(&s, devourer)),
        Some(ZoneType::Stack),
        "the spell waits below its trigger"
    );
}

/// Revealing two Devourers of Destiny from the opening hand puts two triggers
/// on the stack at the first upkeep, each resolving its own look-at-four.
#[test]
fn two_opening_reveals_of_devourer_of_destiny_give_two_upkeep_triggers() {
    use crate::support::game::{deck, Scenario};
    use managym::agent::action::ActionSpaceKind;
    let mut s = Scenario::opening(
        deck(&[("Devourer of Destiny", 2), ("Mountain", 9)]),
        deck(&[("Mountain", 11)]),
        3,
    );
    let (mut orderings, mut looks_after_ordering) = (0, 0);
    let mut ordered = false;
    for _ in 0..30 {
        match s.action_space().kind {
            ActionSpaceKind::OrderTriggers => {
                orderings += 1;
                ordered = true;
            }
            ActionSpaceKind::LookAndSelect if ordered => looks_after_ordering += 1,
            _ => {}
        }
        if s.current_step() == managym::flow::turn::StepKind::Draw {
            break;
        }
        s.step_action(0);
    }
    assert_eq!(orderings, 1, "both reveals queue triggers at one upkeep");
    assert_eq!(
        looks_after_ordering, 2,
        "one look at the top four per reveal"
    );
}
