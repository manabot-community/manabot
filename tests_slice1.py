HEAD = '''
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
'''
T = {}
T['ktk'] = r'''
    #[test]
    fn stubborn_denial_counters_unless_paid_and_ferocious_counters_outright() {
        for ferocious in [false, true] {
            let mut s = five_color_setup(&["Stubborn Denial", "Shock", "Serra Angel"]);
            if ferocious {
                s.force_permanent_on_battlefield(0, "Serra Angel");
            }
            cast(&mut s, "Shock");
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            pay_rest(&mut s);
            cast(&mut s, "Stubborn Denial");
            pay_rest(&mut s);
            resolve_top(&mut s);
            assert_eq!(s.action_space().kind == ActionSpaceKind::PayOrNot, !ferocious);
            settle(&mut s);
            s.assert_life(1, 20);
        }
    }
'''
T['frf'] = r'''
    #[test]
    fn temporal_trespass_delves_generic_only_takes_a_turn_and_exiles_itself() {
        let mut s = five_color_setup(&["Temporal Trespass"]);
        for _ in 0..9 {
            plant_in_graveyard(&mut s, 0, "Forest");
        }
        let spell = move_to_hand(&mut s, "Temporal Trespass");
        assert!(!castable_with_pool(&mut s, "UU", spell), "delve never pays {{U}}");
        assert!(castable_with_pool(&mut s, "UUU", spell));
        cast_card(&mut s, spell);
        pay_rest(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 1);
        settle(&mut s);
        assert_eq!(zone_of(&s, spell), Some(ZoneType::Exile));
        s.advance_to_step(StepKind::Cleanup);
        s.advance_to_step(StepKind::Upkeep);
        assert_eq!(s.active_player(), 0);
    }
'''
T['znr'] = r'''
    #[test]
    fn valakut_awakening_bottoms_any_number_and_draws_one_more() {
        for bottomed in [0, 2] {
            let mut s = five_color_setup(&["Valakut Awakening"]);
            let kept = force_new_card_in_hand(&mut s, 0, "Plains");
            let chosen = [
                force_new_card_in_hand(&mut s, 0, "Island"),
                force_new_card_in_hand(&mut s, 0, "Swamp"),
            ];
            cast(&mut s, "Valakut Awakening");
            pay_rest(&mut s);
            resolve_top(&mut s);
            for card in chosen.iter().take(bottomed) {
                select_card(&mut s, *card);
            }
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), 3 + 1);
            assert_eq!(zone_of(&s, kept), Some(ZoneType::Hand));
            for card in chosen.iter().take(bottomed) {
                assert_eq!(zone_of(&s, *card), Some(ZoneType::Library));
            }
        }
    }

    #[test]
    fn valakut_stoneforge_is_a_tapped_land() {
        let mut s = five_color_setup(&["Valakut Awakening"]);
        let land = play_land(&mut s, "Valakut Awakening");
        assert!(tapped(&s, land));
    }
'''
T['mom'] = r'''
    #[test]
    fn volcanic_spite_draws_only_if_a_card_was_bottomed() {
        for bottom in [false, true] {
            let mut s = five_color_setup(&["Volcanic Spite", "Serra Angel"]);
            let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
            let angel_card = card_of(&s, angel);
            let card = force_new_card_in_hand(&mut s, 0, "Island");
            cast(&mut s, "Volcanic Spite");
            assert!(s.choose_target(Target::Permanent(angel)));
            pay_rest(&mut s);
            resolve_top(&mut s);
            if bottom {
                select_card(&mut s, card);
            }
            settle(&mut s);
            assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
            assert_eq!(zone_of(&s, card) == Some(ZoneType::Library), bottom);
            assert_eq!(zone_of(&s, angel_card), Some(ZoneType::Graveyard));
        }
    }

    #[test]
    fn knight_errant_counts_the_creatures_that_convoked_it() {
        let mut s = five_color_setup(&["Knight-Errant of Eos", "Savannah Lions"]);
        let lions: Vec<_> = (0..2)
            .map(|_| s.force_permanent_on_battlefield(0, "Savannah Lions"))
            .collect();
        let top = pin_library_top(&mut s, 0, &["Savannah Lions", "Savannah Lions", "Plains"]);
        let knight = move_to_hand(&mut s, "Knight-Errant of Eos");
        s.set_player_mana_pool(0, "WWW");
        cast_card(&mut s, knight);
        for &lion in &lions {
            assert!(s.choose_waterbend_tap(lion));
        }
        pay_rest(&mut s);
        resolve_top(&mut s);
        resolve_top(&mut s);
        select_card(&mut s, top[0]);
        select_card(&mut s, top[1]);
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    }

    #[test]
    fn knight_errant_that_was_not_cast_finds_only_mana_value_zero() {
        let mut s = five_color_setup(&["Knight-Errant of Eos", "Savannah Lions"]);
        pin_library_top(&mut s, 0, &["Savannah Lions"]);
        enter_and_settle(&mut s, "Knight-Errant of Eos");
        assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
    }
'''
T['dom'] = r'''
    #[test]
    fn wizards_lightning_costs_one_red_with_a_wizard() {
        let mut s = five_color_setup(&["Wizard's Lightning", "Harmonic Prodigy"]);
        let spell = move_to_hand(&mut s, "Wizard's Lightning");
        assert!(!castable_with_pool(&mut s, "R", spell));
        s.force_permanent_on_battlefield(0, "Harmonic Prodigy");
        assert!(castable_with_pool(&mut s, "R", spell));
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(1, 17);
    }
'''
T['mat'] = r'''
    #[test]
    fn coppercoat_vanguard_pumps_and_wards_only_other_humans() {
        let mut s = five_color_setup(&["Coppercoat Vanguard", "Shock"]);
        let first = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        assert_eq!(s.game().characteristics(first).power, 2);
        let second = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        assert_eq!(s.game().characteristics(first).power, 3);
        assert_eq!(s.game().characteristics(second).power, 3);
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "RRR");
        force_new_card_in_hand(&mut s, 1, "Shock");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
        assert!(s.choose_target(Target::Permanent(first)));
        pay_rest(&mut s);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot, "ward asks");
    }
'''
T['jou'] = r'''
    #[test]
    fn eidolon_punishes_only_spells_with_mana_value_three_or_less() {
        let mut s = five_color_setup(&["Eidolon of the Great Revel", "Shock", "Serra Angel"]);
        cast(&mut s, "Eidolon of the Great Revel");
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(0, 20);
        cast(&mut s, "Serra Angel");
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(0, 20);
        cast(&mut s, "Shock");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        pay_rest(&mut s);
        settle(&mut s);
        s.assert_life(0, 18);
        s.assert_life(1, 18);
    }
'''
T['ori'] = r'''
    #[test]
    fn faerie_miscreant_draws_only_beside_another_miscreant() {
        let mut s = five_color_setup(&["Faerie Miscreant"]);
        enter_and_settle(&mut s, "Faerie Miscreant");
        assert_eq!(s.zone_size(0, ZoneType::Hand), 0);
        enter_and_settle(&mut s, "Faerie Miscreant");
        assert_eq!(s.zone_size(0, ZoneType::Hand), 1);
    }
'''
T['neo'] = r'''
    #[test]
    fn greasefang_returns_a_vehicle_until_your_next_end_step() {
        let mut s = five_color_setup(&["Greasefang, Okiba Boss", "Smuggler's Copter"]);
        s.force_permanent_on_battlefield(0, "Greasefang, Okiba Boss");
        let copter = plant_in_graveyard(&mut s, 0, "Smuggler's Copter");
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::GraveyardCard(copter)));
        settle(&mut s);
        assert_eq!(zone_of(&s, copter), Some(ZoneType::Battlefield));
        s.advance_to_step(StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, copter), Some(ZoneType::Hand));
    }

    #[test]
    fn moon_circuit_hacker_discards_unless_it_entered_this_turn() {
        for fresh in [false, true] {
            let mut s = five_color_setup(&["Moon-Circuit Hacker"]);
            let hacker = if fresh {
                s.advance_to_active_step(0, StepKind::Main);
                let card = enter_and_settle(&mut s, "Moon-Circuit Hacker");
                permanent_of(&s, card).unwrap()
            } else {
                s.force_permanent_on_battlefield(0, "Moon-Circuit Hacker")
            };
            if !fresh {
                s.advance_to_active_step(1, StepKind::Main);
                s.advance_to_active_step(0, StepKind::Main);
            }
            clear_summoning_sickness(&mut s, hacker);
            clear_hand(&mut s, 0);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, hacker);
            settle_answering_may(&mut s, true);
            assert_eq!(s.zone_size(0, ZoneType::Hand), usize::from(fresh));
        }
    }
'''
T['ala'] = r'''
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
'''
T['mid'] = r'''
    #[test]
    fn lunarch_veteran_disturbs_back_as_a_phantom_that_exiles_itself() {
        let mut s = five_color_setup(&["Lunarch Veteran", "Savannah Lions"]);
        let veteran = plant_in_graveyard(&mut s, 0, "Lunarch Veteran");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, veteran);
        pay_rest(&mut s);
        settle(&mut s);
        let phantom = card_of(&s, permanent_named(&s, "Luminous Phantom"));
        let lions = s.force_permanent_on_battlefield(0, "Savannah Lions");
        let lions = card_of(&s, lions);
        move_and_settle(&mut s, lions, ZoneType::Graveyard);
        s.assert_life(0, 21);
        move_and_settle(&mut s, phantom, ZoneType::Graveyard);
        assert_eq!(zone_of(&s, phantom), Some(ZoneType::Exile));
    }
'''
T['soi'] = r'''
    #[test]
    fn thalias_lieutenant_counters_other_humans_then_grows() {
        let mut s = five_color_setup(&["Thalia's Lieutenant", "Coppercoat Vanguard"]);
        let vanguard = s.force_permanent_on_battlefield(0, "Coppercoat Vanguard");
        let lieutenant = enter_and_settle(&mut s, "Thalia's Lieutenant");
        let lieutenant = permanent_of(&s, lieutenant).unwrap();
        assert_eq!(counters(&s, vanguard), 1);
        assert_eq!(counters(&s, lieutenant), 0);
        let second = enter_and_settle(&mut s, "Coppercoat Vanguard");
        assert_eq!(counters(&s, lieutenant), 1);
        assert_eq!(counters(&s, permanent_of(&s, second).unwrap()), 0);
    }
'''
T['khm'] = r'''
    #[test]
    fn reidane_taxes_only_opposing_large_noncreature_spells() {
        let mut s = five_color_setup(&["Reidane, God of the Worthy", "Wrath of God", "Serra Angel"]);
        let wrath = move_to_hand(&mut s, "Wrath of God");
        assert!(castable_with_pool(&mut s, "WWWW", wrath));
        s.force_permanent_on_battlefield(1, "Reidane, God of the Worthy");
        assert!(!castable_with_pool(&mut s, "WWWW", wrath));
        assert!(castable_with_pool(&mut s, "WWWWWW", wrath));
        let angel = move_to_hand(&mut s, "Serra Angel");
        assert!(castable_with_pool(&mut s, "WWWWW", angel));
    }

    #[test]
    fn valkmira_prevents_one_and_taxes_targeting() {
        let mut s = five_color_setup(&["Reidane, God of the Worthy", "Shock"]);
        let front = move_to_hand(&mut s, "Reidane, God of the Worthy");
        let back = cast_profiles(&mut s, front).pop().unwrap();
        cast_profile(&mut s, front, back);
        pay_rest(&mut s);
        settle(&mut s);
        permanent_named(&s, "Valkmira, Protector's Shield");
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "RR");
        force_new_card_in_hand(&mut s, 1, "Shock");
        s.game_mut().scenario_refresh_priority().unwrap();
        choose(&mut s, |a| matches!(a, Action::CastSpell { .. }));
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        pay_rest(&mut s);
        resolve_top(&mut s);
        pay_or_decline(&mut s, true);
        settle(&mut s);
        s.assert_life(0, 19);
    }
'''
for set_, body in T.items():
    p = f'managym/cards/tests/cards/{set_}.rs'
    s = open(p).read()
    assert 'mod mtgo_pioneer_3' not in s
    open(p, 'w').write(s.rstrip('\n') + '\n' + HEAD + body + '}\n')
