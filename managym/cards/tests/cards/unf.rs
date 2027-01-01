use crate::support::{
    game::{five_color_setup, set_counters},
    play::{cast, settle},
};
use managym::state::game_object::Target;

#[test]
fn saw_in_half_uses_last_power_and_toughness_and_requires_death() {
    for replaced in [false, true] {
        let mut s = five_color_setup(&["Saw in Half", "Gray Ogre", "Rest in Peace"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        set_counters(
            &mut s,
            ogre,
            managym::state::permanent::CounterKind::PlusOnePlusOne,
            1,
        );
        if replaced {
            s.force_permanent_on_battlefield(0, "Rest in Peace");
        }
        s.set_player_mana_pool(0, "2B");
        cast(&mut s, "Saw in Half");
        assert!(s.choose_target(Target::Permanent(ogre)));
        settle(&mut s);
        let copies = s.battlefield_permanents_named(1, "Gray Ogre");
        assert_eq!(copies.len(), if replaced { 0 } else { 2 });
        for copy in copies {
            assert_eq!(s.game().characteristics(copy).pt(), (2, 2));
        }
    }
}

#[test]
fn saw_in_half_copies_a_token_and_includes_its_own_entry_triggers() {
    use crate::support::play::resolve_top;
    let mut s = five_color_setup(&["Saw in Half", "Rite of Replication", "Balamb T-Rexaur"]);
    let trex = s.force_permanent_on_battlefield(1, "Balamb T-Rexaur");
    s.set_player_mana_pool(0, "2UU");
    cast(&mut s, "Rite of Replication");
    assert!(s.choose_target(Target::Permanent(trex)));
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Balamb T-Rexaur")[0];
    s.assert_life(0, 23);
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Saw in Half");
    assert!(s.choose_target(Target::Permanent(token)));
    resolve_top(&mut s);
    settle(&mut s);
    s.assert_life(0, 29);
    let copies = s.battlefield_permanents_named(0, "Balamb T-Rexaur");
    assert_eq!(copies.len(), 2);
    for copy in copies {
        assert_eq!(s.game().characteristics(copy).pt(), (3, 3));
    }
}

#[test]
fn saw_in_half_replaces_the_power_and_toughness_cda() {
    use crate::support::game::move_from_library;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&[
        "Saw in Half",
        "Tarmogoyf",
        "Gray Ogre",
        "Opt",
        "Dragon Fodder",
    ]);
    for name in ["Gray Ogre", "Opt", "Dragon Fodder"] {
        move_from_library(&mut s, 0, name, ZoneType::Graveyard);
    }
    let goyf = s.force_permanent_on_battlefield(1, "Tarmogoyf");
    assert_eq!(s.game().characteristics(goyf).pt(), (3, 4));
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Saw in Half");
    assert!(s.choose_target(Target::Permanent(goyf)));
    settle(&mut s);
    let copies = s.battlefield_permanents_named(1, "Tarmogoyf");
    assert_eq!(copies.len(), 2);
    for copy in copies {
        assert_eq!(s.game().characteristics(copy).pt(), (2, 2));
    }
}

mod comet {
    use crate::support::{
        game::{five_color_setup, planeswalker_with_loyalty, plant_in_graveyard, Scenario},
        inspect::{can_activate, counters_of, zone_of},
        play::{activate, choose_mode, resolve_top, select_card, settle},
    };
    use managym::state::{
        card::Keyword, effect::Modification, game_object::PermanentId, permanent::CounterKind,
        zone::ZoneType,
    };

    const COMET: &str = "Comet, Stellar Pup";

    // First d6 roll for each seed, indexed by face minus one.
    const D6_SEEDS: [u64; 6] = [3, 2, 10, 0, 14, 4];

    /// A table with Comet at 5 loyalty whose next die roll is `face`.
    fn rolling(face: u8, cards: &[&str]) -> (Scenario, PermanentId) {
        let mut names = vec![COMET];
        names.extend_from_slice(cards);
        let mut s = five_color_setup(&names);
        let walker = planeswalker_with_loyalty(&mut s, COMET, 5);
        s.game_mut().reseed(D6_SEEDS[usize::from(face - 1)]);
        (s, walker)
    }

    fn roll(s: &mut Scenario, walker: PermanentId) {
        activate(s, walker, 0);
        resolve_top(s);
    }

    fn loyalty(s: &Scenario, walker: PermanentId) -> i32 {
        counters_of(s, walker, CounterKind::Loyalty)
    }

    #[test]
    fn one_or_two_adds_two_loyalty_and_two_hasty_squirrels() {
        use managym::flow::turn::StepKind;
        for face in [1, 2] {
            let (mut s, walker) = rolling(face, &[]);
            activate(&mut s, walker, 0);
            settle(&mut s);
            assert_eq!(loyalty(&s, walker), 7);
            let squirrels = s.battlefield_permanents_named(0, "Squirrel Token");
            assert_eq!(squirrels.len(), 2);
            for &squirrel in &squirrels {
                assert!(s
                    .game()
                    .characteristics(squirrel)
                    .keywords
                    .has(Keyword::Haste));
            }
            assert!(!can_activate(&s, walker));
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            crate::support::play::attack_with_group(&mut s, &squirrels);
            s.advance_to_active_step(0, StepKind::PostcombatMain);
            s.assert_life(1, 18);
        }
    }

    #[test]
    fn three_removes_one_loyalty_and_returns_a_cheap_card() {
        let (mut s, walker) = rolling(3, &["Lightning Bolt", "Serra Angel"]);
        let bolt = plant_in_graveyard(&mut s, 0, "Lightning Bolt");
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        activate(&mut s, walker, 0);
        resolve_top(&mut s);
        select_card(&mut s, bolt);
        settle(&mut s);
        assert!(!can_activate(&s, walker));
        assert_eq!(loyalty(&s, walker), 4);
        assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Graveyard));
    }

    #[test]
    fn four_or_five_deals_damage_equal_to_loyalty_then_loses_two() {
        for face in [4, 5] {
            let (mut s, walker) = rolling(face, &[]);
            let before = s.life(1);
            roll(&mut s, walker);
            choose_mode(&mut s, 1);
            settle(&mut s);
            assert_eq!(s.life(1), before - 5, "damage reads loyalty before the -2");
            assert!(!can_activate(&s, walker));
            assert_eq!(loyalty(&s, walker), 3);
        }
    }

    #[test]
    fn three_without_a_cheap_card_still_removes_one_loyalty() {
        let (mut s, walker) = rolling(3, &["Serra Angel"]);
        let angel = plant_in_graveyard(&mut s, 0, "Serra Angel");
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert_eq!(loyalty(&s, walker), 4);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Graveyard));
        assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
    }

    #[test]
    fn four_or_five_at_one_loyalty_deals_one_then_comet_leaves() {
        use crate::support::{game::set_counters, inspect::card_of};
        for face in [4, 5] {
            let (mut s, walker) = rolling(face, &[]);
            set_counters(&mut s, walker, CounterKind::Loyalty, 1);
            let card = card_of(&s, walker);
            let before = s.life(1);
            roll(&mut s, walker);
            choose_mode(&mut s, 1);
            settle(&mut s);
            assert_eq!(s.life(1), before - 1, "damage reads the lone counter");
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        }
    }

    #[test]
    fn six_adds_one_loyalty_and_allows_two_more_activations_this_turn() {
        let (mut s, walker) = rolling(6, &[]);
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert_eq!(loyalty(&s, walker), 6);
        for _ in 0..2 {
            assert!(can_activate(&s, walker));
            activate(&mut s, walker, 0);
            settle(&mut s);
        }
        assert!(
            !can_activate(&s, walker),
            "a sixth-face roll grants two more, not unlimited"
        );
    }

    #[test]
    fn six_records_the_grant_on_comet_itself() {
        let (mut s, walker) = rolling(6, &[]);
        activate(&mut s, walker, 0);
        settle(&mut s);
        let carried = s.game().effects_on(walker).any(|effect| {
            matches!(
                effect.modification,
                Modification::ExtraLoyaltyActivations(2)
            )
        });
        assert!(carried);
        let permanent = s.game().state.permanents[walker].as_ref().unwrap();
        assert!(permanent.loyalty_activated_this_turn);
    }

    #[test]
    fn four_or_five_may_choose_a_hexproof_creature_on_resolution() {
        use crate::support::{
            game::{clear_summoning_sickness, until_end_of_turn},
            inspect::card_of,
        };
        use managym::state::card::Keywords;
        let (mut s, walker) = rolling(4, &["Gray Ogre"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        until_end_of_turn(
            &mut s,
            ogre,
            Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
        );
        let ogre_card = card_of(&s, ogre);
        roll(&mut s, walker);
        choose_mode(&mut s, 0);
        s.step_action(0);
        settle(&mut s);
        assert_eq!(
            zone_of(&s, ogre_card),
            Some(ZoneType::Graveyard),
            "chosen on resolution, so hexproof is irrelevant"
        );
    }

    /// Fixed-cost loyalty ability supplied by another effect (Layer 6).
    fn granted_loyalty_ability() -> Modification {
        use managym::state::{
            ability::PaymentCost,
            card::{ActivatedAbilityDefinition, LoyaltyCost},
        };
        Modification::GrantActivated(Box::new(ActivatedAbilityDefinition {
            costs: vec![PaymentCost::Loyalty(LoyaltyCost::Fixed(0))],
            ..Default::default()
        }))
    }

    #[test]
    fn six_does_not_cover_a_loyalty_ability_another_effect_supplies() {
        use crate::support::game::until_end_of_turn;
        let (mut s, walker) = rolling(6, &[]);
        activate(&mut s, walker, 0);
        settle(&mut s);
        assert!(can_activate(&s, walker), "the printed ability is covered");
        until_end_of_turn(&mut s, walker, Modification::LoseAllAbilities);
        until_end_of_turn(&mut s, walker, granted_loyalty_ability());
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(
            !can_activate(&s, walker),
            "a granted ability gets only the one activation"
        );
    }

    #[test]
    fn six_covers_a_copy_of_comet() {
        use crate::support::play::{cast, resolve_top, spend_colorless};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[COMET, "Clever Impersonator"]);
        let original = s.force_permanent_on_battlefield(1, COMET);
        crate::support::game::set_counters(&mut s, original, CounterKind::Loyalty, 5);
        s.game_mut().reseed(D6_SEEDS[5]);
        cast(&mut s, "Clever Impersonator");
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::Permanent(original)));
        settle(&mut s);
        let copy = s.battlefield_permanents_named(0, COMET)[0];
        activate(&mut s, copy, 0);
        settle(&mut s);
        for _ in 0..2 {
            assert!(can_activate(&s, copy), "copied ability is printed to it");
            activate(&mut s, copy, 0);
            settle(&mut s);
        }
        assert!(!can_activate(&s, copy));
    }

    #[test]
    fn five_marks_damage_on_a_creature() {
        let (mut s, walker) = rolling(5, &["Ghalta, Primal Hunger"]);
        let target = s.force_permanent_on_battlefield(1, "Ghalta, Primal Hunger");
        roll(&mut s, walker);
        choose_mode(&mut s, 0);
        let object = crate::support::inspect::card_of(&s, target);
        select_card(&mut s, object);
        settle(&mut s);
        assert_eq!(crate::support::inspect::permanent(&s, target).damage, 5);
        s.assert_life(1, 20);
        assert_eq!(loyalty(&s, walker), 3);
        assert!(!can_activate(&s, walker));
    }

    #[test]
    fn chained_sixes_stack_extra_activations() {
        let (mut s, walker) = rolling(6, &["Ghalta, Primal Hunger"]);
        let target = s.force_permanent_on_battlefield(1, "Ghalta, Primal Hunger");
        for face in [6, 6, 1, 2] {
            s.game_mut().reseed(D6_SEEDS[face - 1]);
            activate(&mut s, walker, 0);
            settle(&mut s);
            assert!(can_activate(&s, walker));
        }
        assert_eq!(loyalty(&s, walker), 11);
        assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 4);
        s.game_mut().reseed(D6_SEEDS[3]);
        roll(&mut s, walker);
        choose_mode(&mut s, 0);
        let object = crate::support::inspect::card_of(&s, target);
        select_card(&mut s, object);
        settle(&mut s);
        assert_eq!(crate::support::inspect::permanent(&s, target).damage, 11);
        assert_eq!(loyalty(&s, walker), 9);
        assert!(!can_activate(&s, walker), "1 + 2 + 2 activations in all");
    }

    #[test]
    fn carth_adds_loyalty_to_each_extra_activation() {
        let (mut s, walker) = rolling(6, &["Carth the Lion"]);
        s.force_permanent_on_battlefield(0, "Carth the Lion");
        for face in [6, 1, 2] {
            s.game_mut().reseed(D6_SEEDS[face - 1]);
            let before = loyalty(&s, walker);
            activate(&mut s, walker, 0);
            assert_eq!(loyalty(&s, walker), before + 1);
            settle(&mut s);
        }
        assert_eq!(loyalty(&s, walker), 13);
        assert_eq!(s.battlefield_permanents_named(0, "Squirrel Token").len(), 4);
        assert!(!can_activate(&s, walker));
    }

    #[test]
    fn extra_activations_still_require_payment() {
        use managym::state::{
            ability::Actor,
            card::CardType,
            cost_modification::{CostModification, CostSubject},
            predicate::CardPredicate,
        };
        let (mut s, walker) = rolling(6, &[]);
        let source = s.force_permanent_on_battlefield(1, "Plains");
        let card = crate::support::inspect::card_of(&s, source);
        let walkers = CostSubject::activated(CardPredicate::card_type(CardType::Planeswalker));
        s.game_mut().state[card].statics.push(
            CostModification::increase(walkers, 1)
                .who(Actor::Opponent)
                .into(),
        );
        s.set_player_mana_pool(0, "2");
        for face in [6, 1] {
            s.game_mut().reseed(D6_SEEDS[face - 1]);
            activate(&mut s, walker, 0);
            settle(&mut s);
        }
        assert_eq!(loyalty(&s, walker), 8);
        assert!(!can_activate(&s, walker));
        s.set_player_mana_pool(0, "1");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_activate(&s, walker));
    }

    #[test]
    fn used_activations_survive_a_same_turn_control_change() {
        use managym::state::{effect::EffectDuration, game_object::PlayerId};
        let (mut s, walker) = rolling(6, &[]);
        activate(&mut s, walker, 0);
        settle(&mut s);
        let affected = s.game().affected_permanent(walker).unwrap();
        s.game_mut().apply_continuous(
            None,
            PlayerId(1),
            [affected],
            Modification::Control,
            EffectDuration::EndOfTurn,
        );
        let permanent = s.game().state.permanents[walker].as_ref().unwrap();
        assert_eq!(permanent.controller, PlayerId(1));
        assert!(permanent.loyalty_activated_this_turn);
        assert!(s.game().effects_on(walker).any(|effect| matches!(
            effect.modification,
            Modification::ExtraLoyaltyActivations(2)
        )));
    }
}
