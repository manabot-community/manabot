//! New Capenna Commander behavior through ordinary play.
#[test]
fn named_coil_upkeep_copies_only_another_controlled_nonland() {
    use crate::support::inspect::offered_targets;
    use crate::support::{game::five_color_setup, inspect::card_of, play::settle};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::{PlayerId, Target};
    use managym::state::{
        ability::{Ability, Effect, TriggerCondition, TriggerSubject},
        effect::{Affected, EffectDuration, Modification},
    };
    let mut s = five_color_setup(&["Extravagant Replication", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Extravagant Replication");
    let coil = s
        .game_mut()
        .create_token("token.komas_coil", PlayerId(0))
        .unwrap();
    let clue = s
        .game_mut()
        .create_token("token.clue", PlayerId(0))
        .unwrap();
    s.force_permanent_on_battlefield(0, "Island");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(s.game().state.stack_objects.is_empty() && offered_targets(&s).is_empty());
    s.advance_to_active_step(0, StepKind::Upkeep);
    let targets = offered_targets(&s);
    assert_eq!(targets.len(), 2);
    for candidate in [coil, clue] {
        assert!(targets.contains(&Target::Permanent(candidate)));
    }
    assert!(s.choose_target(Target::Permanent(coil)));
    let object = card_of(&s, coil);
    s.game_mut().apply_continuous(
        None,
        PlayerId(0),
        [Affected::Object(object)],
        Modification::GrantTriggered(Box::new(Ability::Triggered {
            condition: TriggerCondition::dies(TriggerSubject::This),
            intervening_if: None,
            program: vec![Effect::gain_life(3)].into(),
        })),
        EffectDuration::EndOfTurn,
    );
    settle(&mut s);
    let coils = s.battlefield_permanents_named(0, "Koma's Coil");
    assert_eq!(coils.len(), 2);
    for id in coils {
        assert_eq!(
            s.game().characteristics(id).triggered_abilities.len(),
            usize::from(id == coil)
        );
    }
}

mod currency_converter {
    use crate::support::{
        game::{
            clear_hand, clear_summoning_sickness, five_color_unfunded_setup, force_lands,
            force_new_card_in_hand,
        },
        inspect::{now, zone_of},
        play::{activate, cast_card, choose_mode, resolve_top, select_card, settle},
    };
    use managym::state::zone::ZoneType;

    /// A discarded card may be exiled with the Converter; tapping it puts
    /// that card into its owner's graveyard, and a land makes a Treasure.
    #[test]
    fn exiles_a_discard_then_converts_a_land_to_treasure() {
        let mut s =
            five_color_unfunded_setup(&["Currency Converter", "Thrill of Possibility", "Forest"]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    }

    /// Nonland cards come back as a 2/2 black Rogue, not a Treasure.
    #[test]
    fn converts_a_nonland_to_a_rogue() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Gray Ogre",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Graveyard));
        assert_eq!(s.battlefield_permanents_named(0, "Rogue Token").len(), 1);
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    /// The trigger says "from your graveyard": a card Rest in Peace already
    /// exiled never reached the graveyard, so it is not linked to the Converter.
    #[test]
    fn ignores_a_discard_exiled_by_rest_in_peace() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Gray Ogre",
            "Rest in Peace",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        assert!(s.battlefield_permanents_named(0, "Rogue Token").is_empty());
        assert!(s
            .battlefield_permanents_named(0, "Treasure Token")
            .is_empty());
    }

    /// A land linked before Rest in Peace arrived is still a land card when the
    /// graveyard move is replaced into exile: the Treasure still comes.
    #[test]
    fn a_land_replaced_into_exile_by_rest_in_peace_still_makes_a_treasure() {
        let mut s = five_color_unfunded_setup(&[
            "Currency Converter",
            "Thrill of Possibility",
            "Forest",
            "Rest in Peace",
        ]);
        force_lands(&mut s, 0, "Mountain", 2);
        let conv = s.force_permanent_on_battlefield(0, "Currency Converter");
        clear_summoning_sickness(&mut s, conv);
        clear_hand(&mut s, 0);
        let spell = force_new_card_in_hand(&mut s, 0, "Thrill of Possibility");
        let fodder = force_new_card_in_hand(&mut s, 0, "Forest");
        cast_card(&mut s, spell);
        select_card(&mut s, fodder);
        resolve_top(&mut s);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        s.force_permanent_on_battlefield(0, "Rest in Peace");
        activate(&mut s, conv, 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, now(&s, fodder)), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
        assert!(s.battlefield_permanents_named(0, "Rogue Token").is_empty());
    }
}
