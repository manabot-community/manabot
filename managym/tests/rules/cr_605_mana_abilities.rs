use managym::{
    agent::action::ActionSpaceKind,
    state::{
        ability::{
            Actor, Effect, ObjectSelector, PaymentCost, SpellTargetFilter, TriggerCondition,
            TriggeredAbility,
        },
        card::{ActivatedAbilityDefinition, ActivationRestrictions, Restriction},
        effect::Modification,
        game_object::PermanentId,
        mana::Mana,
        payment::How,
        predicate::CardPredicate,
    },
};

use crate::support::{
    game::*,
    inspect::{card_of, tapped},
    play::{activate, offers_ability, tap_for_mana},
};

#[test]
fn cr_605_2_zero_output_or_a_tapped_source_does_not_change_ability_kind() {
    let mut s = five_color_unfunded_setup(&["Sol Ring", "Gray Ogre"]);
    let artifact = s.force_permanent_on_battlefield(0, "Sol Ring");
    let object = card_of(&s, artifact);
    let object = &mut s.game_mut().state[object];
    object.mana_abilities.clear();
    object.activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped)],
        effects: vec![Effect::AddMana {
            mana: Mana::parse("G"),
            amount: ObjectSelector::each_you_control(CardPredicate::creature()).count(),
            until_end_of_combat: false,
        }]
        .into(),
        ..Default::default()
    }];
    s.allow_priority_floats();
    assert!(s.game().characteristics(artifact).activated_abilities[0].is_mana_ability());
    tap_for_mana(&mut s, artifact);
    assert!(tapped(&s, artifact));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
    assert!(s.game().state.stack_objects.is_empty());

    s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(s.game().characteristics(artifact).activated_abilities[0].is_mana_ability());
    assert!(!offers_ability(&mut s, artifact, 0));
}

/// "{T}, Discard a card: Add {G}" — a mana ability by CR 605.1a that the
/// payment engine cannot activate inline.
fn discard_for_green() -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Sol Ring", "Gray Ogre"]);
    let source = s.force_permanent_on_battlefield(0, "Sol Ring");
    let object = card_of(&s, source);
    let object = &mut s.game_mut().state[object];
    object.mana_abilities.clear();
    object.activated_abilities = vec![ActivatedAbilityDefinition {
        costs: vec![PaymentCost::source(How::Tapped), PaymentCost::Discard],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }];
    s.force_card_in_hand(0, "Gray Ogre");
    (s, source)
}

#[test]
fn cr_605_1a_a_discard_cost_keeps_an_ability_a_mana_ability() {
    for modification in [
        Modification::LoseNonManaAbilities,
        Modification::Restriction(Restriction::CantActivateNonmanaAbilities),
    ] {
        let (mut s, source) = discard_for_green();
        until_end_of_turn(&mut s, source, modification);
        assert!(s.game().characteristics(source).activated_abilities[0].is_mana_ability());
        assert!(offers_ability(&mut s, source, 0));
    }
}

#[test]
#[ignore = "5103d9: a mana ability the payment engine cannot pay inline uses the stack"]
fn cr_605_3b_every_mana_ability_resolves_without_the_stack() {
    let (mut s, source) = discard_for_green();
    watch_nonmana_activations(&mut s, source);
    activate(&mut s, source, 0);
    // Pay the discard if the engine asks which card.
    while s.action_space().kind != ActionSpaceKind::Priority {
        s.step_action(0);
    }

    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}

fn watch_nonmana_activations(s: &mut Scenario, source: PermanentId) {
    let object = card_of(s, source);
    inject_ability(
        s,
        object,
        TriggeredAbility {
            condition: TriggerCondition::ActivatesAbility {
                who: Actor::You,
                source: CardPredicate::default(),
                exhaust_only: false,
                nonmana_only: true,
                targets: SpellTargetFilter::Any,
                any_zone: false,
            },
            intervening_if: None,
            program: vec![Effect::gain_life(1)].into(),
        },
    );
}

#[test]
fn cr_605_3b_priority_only_mana_ignores_nonmana_locks_and_triggers() {
    let (mut s, source) = discard_for_green();
    let object = card_of(&s, source);
    let ability = &mut s.game_mut().state[object].activated_abilities[0];
    ability.costs = vec![PaymentCost::DiscardHand, PaymentCost::source(How::Tapped)];
    ability.restrictions = ActivationRestrictions::instant();
    watch_nonmana_activations(&mut s, source);
    until_end_of_turn(
        &mut s,
        source,
        Modification::Restriction(Restriction::CantActivateNonmanaAbilities),
    );
    s.game_mut().skip_trivial = false;
    activate(&mut s, source, 0);
    s.step_action(0); // Confirm the sole green output.
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
}
