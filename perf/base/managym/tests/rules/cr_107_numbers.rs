use managym::{
    flow::turn::StepKind,
    state::{
        effect::Modification,
        mana::{Mana, ManaCost},
    },
};

use crate::support::{
    game::{clear_summoning_sickness, five_color_setup, until_end_of_turn},
    play::attack_with,
};

#[test]
fn cr_107_1b_negative_power_remains_a_number_but_deals_no_damage() {
    let mut s = five_color_setup(&["Giant Spider"]);
    let creature = s.force_permanent_on_battlefield(0, "Giant Spider");
    clear_summoning_sickness(&mut s, creature);
    until_end_of_turn(
        &mut s,
        creature,
        Modification::SetBasePt {
            power: Some(3),
            toughness: Some(4),
        },
    );
    until_end_of_turn(
        &mut s,
        creature,
        Modification::ModifyPt {
            power: -5,
            toughness: 0,
        },
    );
    let (power, toughness) = s.game().characteristics(creature).pt();
    assert_eq!((power, toughness, power + toughness), (-2, 4, 2));

    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, creature);
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    s.assert_life(1, 20);

    until_end_of_turn(
        &mut s,
        creature,
        Modification::ModifyPt {
            power: 3,
            toughness: 0,
        },
    );
    assert_eq!(s.game().characteristics(creature).pt(), (1, 4));
}

#[test]
fn cr_107_4e_two_hybrid_pips_accept_three_color_combinations() {
    let cost = ManaCost::parse("{G/W}{G/W}");
    for payment in ["GG", "GW", "WW"] {
        assert!(Mana::parse(payment).can_pay(&cost), "{payment}");
    }
    for payment in ["G", "W", "GR", "WU", "CC"] {
        assert!(!Mana::parse(payment).can_pay(&cost), "{payment}");
    }
}

#[test]
fn cr_107_4f_white_phyrexian_pips_allow_mana_life_or_both() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::top_spell,
        play::{cast_card, choose},
    };
    use managym::{
        agent::action::Action,
        state::{mana::Color, player::ManaPayment},
    };

    for (life_pips, mana) in [(0, 2), (1, 1), (2, 0)] {
        let mut s = five_color_unfunded_setup(&["Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let spell = move_to_hand(&mut s, "Gray Ogre");
        s.game_mut().state[spell].mana_cost = Some(ManaCost::parse("{W/P}{W/P}"));
        s.set_player_mana_pool(0, "WW");
        cast_card(&mut s, spell);
        for _ in 0..life_pips {
            choose(
                &mut s,
                |a| matches!(a, Action::ChooseMode {mode, ..} if *mode == Color::White as usize),
            );
        }
        if mana > 0 {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        assert_eq!(top_spell(&s).spent.total(), mana);
        s.assert_life(0, 20 - 2 * life_pips);
    }
}
