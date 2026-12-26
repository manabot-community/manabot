use crate::support::{
    game::{five_color_unfunded_setup, move_to_hand},
    inspect::{card_of, now, offered_cards, top_spell, zone_of},
    play::{cast_profile, select_card},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{card::SpellProfile, player::ManaPayment, zone::ZoneType},
};

#[test]
fn cr_716_3a_adventure_offers_respect_timing_and_sacrifice_cost() {
    use SpellProfile::{Adventure, Front};
    for (step, can_sacrifice, expected) in [
        (StepKind::Upkeep, false, &[][..]),
        (StepKind::Upkeep, true, &[Adventure][..]),
        (StepKind::Main, false, &[Front][..]),
        (StepKind::Main, true, &[Front, Adventure][..]),
    ] {
        let mut s = five_color_unfunded_setup(&["My Precious", "Gray Ogre", "Bear Cub"]);
        s.game_mut().skip_trivial = true;
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Mountain");
        s.allow_priority_floats();
        s.advance_to_active_step(0, step);
        let sacrifices = can_sacrifice.then(|| {
            ["Gray Ogre", "Bear Cub"].map(|name| {
                let creature = s.force_permanent_on_battlefield(0, name);
                card_of(&s, creature)
            })
        });
        let card = move_to_hand(&mut s, "My Precious");
        s.set_player_mana_pool(0, "BBB");
        s.game_mut().scenario_refresh_priority().unwrap();
        let profiles: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::CastSpell {
                    object, profile, ..
                } if *object == card => Some(*profile),
                _ => None,
            })
            .collect();
        assert_eq!(
            profiles.len(),
            expected.len(),
            "{step:?}, sacrifice {can_sacrifice}"
        );
        for &profile in expected {
            assert!(
                profiles.contains(&profile),
                "{profile:?} missing from {profiles:?}"
            );
            let mut cast = s.clone();
            cast_profile(&mut cast, card, profile);
            if profile == Adventure {
                assert_eq!(offered_cards(&cast).len(), 2);
                let [chosen, spared] = sacrifices.unwrap();
                select_card(&mut cast, chosen);
                assert_eq!(zone_of(&cast, chosen), Some(ZoneType::Graveyard));
                assert_eq!(zone_of(&cast, spared), Some(ZoneType::Battlefield));
            }
            let spell = top_spell(&cast);
            assert_eq!(spell.object, now(&cast, card));
            assert_eq!(spell.profile, profile);
            assert_eq!(
                spell.spent.total(),
                if profile == Adventure { 2 } else { 3 }
            );
        }
    }
}

/// CR 716.3a — a graveyard cast permission limited to the Adventure face offers
/// only the Adventure, and only at the Adventure's own timing.
#[test]
fn adventure_only_permission_offers_the_adventure_from_the_graveyard() {
    use managym::state::{
        card::{SpellProfile, StaticAbility},
        permission::{PlayFace, PlayScope, PlayTerms, StaticPlay},
    };
    for (step, expected) in [
        (StepKind::Main, &[SpellProfile::Adventure][..]),
        (StepKind::Upkeep, &[][..]),
    ] {
        let mut s = five_color_unfunded_setup(&["Mosswood Dreadknight", "Sol Ring"]);
        s.game_mut().skip_trivial = true;
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.allow_priority_floats();
        let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
        let source = s.game().permanent_object(ring).unwrap();
        s.game_mut().state[source]
            .statics
            .push(StaticAbility::PlayPermission(
                StaticPlay::new(
                    PlayScope::Zone {
                        zone: ZoneType::Graveyard,
                        owner: managym::state::ability::Actor::You,
                    },
                    PlayTerms {
                        face: PlayFace::AdventureOnly,
                        ..PlayTerms::default()
                    },
                )
                .into(),
            ));
        // Keep the permission source from paying for the test cast.
        s.game_mut().state.permanents[ring].as_mut().unwrap().tapped = true;
        s.advance_to_active_step(0, step);
        let knight = move_to_hand(&mut s, "Mosswood Dreadknight");
        let knight = s.game_mut().move_object(knight, ZoneType::Graveyard);
        s.set_player_mana_pool(0, "BB");
        s.game_mut().scenario_refresh_priority().unwrap();
        let profiles: Vec<_> = s
            .action_space()
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::CastSpell {
                    object, profile, ..
                } if *object == knight => Some(*profile),
                _ => None,
            })
            .collect();
        assert_eq!(profiles, expected, "{step:?}");
    }
}

/// CR 716.2a / CR 707.2 / CR 708.2 / CR 613.1f: an Adventurer is a card with
/// an Adventure face. On the battlefield that fact comes from the copiable
/// printed card, so a copy keeps it, a face-down permanent loses it, and
/// ability removal does not touch it.
mod battlefield_adventurer {
    use crate::support::{
        game::{layer_fixture, pin_top, response_priority_setup},
        inspect::permanent_of,
        play::cast_clone_as,
    };
    use managym::state::{
        ability::{EffectValue, TriggeredAbility},
        card::{
            CardType, CardTypes, PrintedCharacteristics, StaticAbility, StaticContinuous,
            StaticScope,
        },
        effect::Modification,
        game_object::{PermanentId, PlayerId},
        mana::ManaCost,
        predicate::CardPredicate,
    };

    /// An enchantment giving +10/+10 to every battlefield permanent whose
    /// card has an Adventure.
    fn adventure_lord(s: &mut crate::support::game::Scenario, extra: Vec<TriggeredAbility>) {
        let definition = PrintedCharacteristics {
            name: "Adventure lord".into(),
            types: CardTypes::new([CardType::Enchantment]),
            mana_cost: Some(ManaCost::parse("{1}")),
            statics: vec![StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::all(CardPredicate {
                    has_adventure: true,
                    ..Default::default()
                }),
                condition: None,
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::ModifyPt {
                    power: EffectValue::Fixed(10),
                    toughness: EffectValue::Fixed(10),
                }],
            })],
            abilities: extra,
            ..Default::default()
        };
        layer_fixture(s, "Gray Ogre", definition);
    }

    fn boosted(s: &crate::support::game::Scenario, id: PermanentId) -> bool {
        s.game().characteristics(id).power >= 10
    }

    #[test]
    fn copies_and_ability_removal_keep_it_but_face_down_loses_it() {
        let mut s = response_priority_setup(&[
            "Clone",
            "Mosswood Dreadknight",
            "Gray Ogre",
            "Hill Giant",
            "Shivan Dragon",
        ]);
        adventure_lord(&mut s, vec![]);
        let knight = s.force_permanent_on_battlefield(0, "Mosswood Dreadknight");
        let plain = s.force_permanent_on_battlefield(0, "Shivan Dragon");
        s.allow_priority_floats();
        assert!(boosted(&s, knight));
        assert!(!boosted(&s, plain));

        // CR 707.2: a copy of an Adventurer is an Adventurer.
        let clone = cast_clone_as(&mut s, knight);
        let copy = permanent_of(&s, clone).unwrap();
        assert!(boosted(&s, copy));

        // CR 613.1f: Layer 6 ability removal leaves the printed Adventure.
        let remover = PrintedCharacteristics {
            name: "Ability remover".into(),
            types: CardTypes::new([CardType::Enchantment]),
            mana_cost: Some(ManaCost::parse("{1}")),
            statics: vec![StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::all(CardPredicate::creature()),
                condition: None,
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::LoseAllAbilities],
            })],
            ..Default::default()
        };
        layer_fixture(&mut s, "Hill Giant", remover);
        assert!(boosted(&s, knight));

        // CR 708.2: a face-down Adventurer has no characteristics but the
        // face-down ones, including no Adventure.
        let card = pin_top(&mut s, &["Mosswood Dreadknight"])[0];
        let face_down = s.game_mut().manifest(card, PlayerId(0));
        let manifested = s.game().lookup_current_permanent(face_down).unwrap();
        assert!(s.game().state[face_down].is_face_down());
        assert!(!boosted(&s, manifested));
    }

    /// CR 603.10a / CR 400.7: a dies trigger reads the Adventurer's last
    /// battlefield facts, so it still sees the Adventure after the card has
    /// left and its abilities were removed.
    #[test]
    fn departure_reads_the_last_known_adventure() {
        use crate::support::{
            game::{five_color_setup, inject_ability, move_to_hand},
            inspect::card_of,
            play::{cast_card, resolve_top, settle},
        };
        use managym::state::{
            ability::{Effect, ObjectClause, ObjectSelector, TriggerCondition, TriggerSubject},
            zone::ZoneType,
        };
        let mut s = five_color_setup(&[
            "Day of Judgment",
            "Mosswood Dreadknight",
            "Gray Ogre",
            "Hill Giant",
            "Sol Ring",
        ]);
        let watcher = s.force_permanent_on_battlefield(0, "Sol Ring");
        let watcher = card_of(&s, watcher);
        inject_ability(
            &mut s,
            watcher,
            TriggeredAbility {
                condition: TriggerCondition::dies(TriggerSubject::any(CardPredicate {
                    has_adventure: true,
                    ..Default::default()
                })),
                intervening_if: None,
                program: vec![Effect::draw_cards(EffectValue::Fixed(1))].into(),
            },
        );
        let remover = PrintedCharacteristics {
            name: "Ability remover".into(),
            types: CardTypes::new([CardType::Enchantment]),
            statics: vec![StaticAbility::Continuous(StaticContinuous {
                scope: StaticScope::all(CardPredicate::creature()),
                condition: None,
                characteristic_defining: false,
                in_zone: None,
                modifications: vec![Modification::LoseAllAbilities],
            })],
            ..Default::default()
        };
        layer_fixture(&mut s, "Hill Giant", remover);
        let knight = s.force_permanent_on_battlefield(0, "Mosswood Dreadknight");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let knight = card_of(&s, knight);
        let ogre = card_of(&s, ogre);
        let spell = move_to_hand(&mut s, "Day of Judgment");
        s.game_mut().state[spell].spell_effects = vec![Effect::destroy(ObjectSelector::each(
            ObjectClause::permanent(CardPredicate::creature()),
        ))]
        .into();
        s.set_player_mana_pool(0, "WWWW");
        let before = s.zone_size(0, ZoneType::Hand);
        cast_card(&mut s, spell);
        resolve_top(&mut s);
        for dead in [knight, ogre] {
            assert_eq!(
                crate::support::inspect::zone_of(&s, dead),
                Some(ZoneType::Graveyard)
            );
        }
        settle(&mut s);
        // One draw for the Adventurer; the plain Gray Ogre adds none. The
        // Day of Judgment cast itself left the hand.
        assert_eq!(s.zone_size(0, ZoneType::Hand), before - 1 + 1);
    }
}
