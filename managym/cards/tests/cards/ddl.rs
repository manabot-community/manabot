use crate::support::{
    game::{five_color_setup, move_card, move_to_hand, until_end_of_turn, Scenario},
    inspect::{card_of, counters_of},
    play::{activate, cast_card, choose, choose_mode, pass_until, settle},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::event::{DamageTarget, GameEvent},
    state::{
        effect::Modification,
        game_object::{ObjectId, PermanentId},
        permanent::{CounterKind, Designation},
        player::ManaPayment,
        target::Target,
        zone::ZoneType,
    },
};

const HYDRA: &str = "Polukranos, World Eater";

fn announce(s: &mut Scenario, hydra: PermanentId, x: usize) {
    s.set_player_mana_pool(0, &format!("{}G", 2 * x));
    activate(s, hydra, 0);
    assert_eq!(s.action_space().actions.len(), x + 1);
    choose_mode(s, x);
    assert_eq!(s.game().state.players[0].mana_pool.total(), 0);
}

fn damage(s: &Scenario) -> Vec<(ObjectId, PermanentId, u32)> {
    s.game()
        .state
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::DamageDealt {
                source: Some(source),
                target: DamageTarget::Permanent(id),
                amount,
                ..
            } => Some((*source, *id, *amount)),
            _ => None,
        })
        .collect()
}

#[test]
fn polukranos_zero_becomes_monstrous_without_targets_and_cannot_repeat() {
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_setup(&[HYDRA, "Hill Giant"]);
        s.game_mut().mana_payment[0] = payment;
        let hydra = s.force_permanent_on_battlefield(0, HYDRA);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        announce(&mut s, hydra, 0);
        settle(&mut s);
        assert!(s.game().state.permanents[hydra]
            .as_ref()
            .unwrap()
            .has_designation(Designation::Monstrous));
        let events = &s.game().state.events;
        assert!(events.iter().any(|event| matches!(event,
            GameEvent::BecameMonstrous { permanent, amount: 0 } if *permanent == hydra
        )));
        assert!(!events.iter().any(|event| matches!(event,
            GameEvent::CountersPut { permanent, .. } if *permanent == hydra
        )));
        announce(&mut s, hydra, 2);
        settle(&mut s);
        assert_eq!(counters_of(&s, hydra, CounterKind::PlusOnePlusOne), 0);
        assert!(damage(&s).is_empty());
    }
}

#[test]
fn polukranos_divides_before_each_creature_hits_back_even_if_lethally_damaged() {
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_setup(&[HYDRA, "Vampire Nighthawk", "Hill Giant"]);
        s.game_mut().mana_payment[0] = payment;
        let hydra = s.force_permanent_on_battlefield(0, HYDRA);
        let hawk = s.force_permanent_on_battlefield(1, "Vampire Nighthawk");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (h, v, g) = (card_of(&s, hydra), card_of(&s, hawk), card_of(&s, giant));
        let life = s.life(1);
        announce(&mut s, hydra, 4);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(!s.choose_target(Target::Permanent(hydra)));
        assert!(s.choose_target(Target::Permanent(hawk)));
        assert!(s.choose_target(Target::Permanent(giant)));
        assert_eq!(s.action_space().actions.len(), 3);
        s.assert_exact_restore(|s| {
            choose_mode(s, 3);
            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            settle(s);
        });
        assert_eq!(
            damage(&s),
            [(h, hawk, 3), (h, giant, 1), (v, hydra, 2), (g, hydra, 3)]
        );
        assert_eq!(s.life(1), life + 2);
        assert!(s.game().state.permanents[hawk].is_none());
        assert!(s.game().state.permanents[hydra].is_none());
    }
}

#[test]
fn polukranos_uses_announced_x_despite_doubled_or_prevented_counters() {
    for bound in [false, true] {
        let mut s = five_color_setup(&[HYDRA, "Hill Giant", "Doubling Season", "Blossombind"]);
        let hydra = s.force_permanent_on_battlefield(0, HYDRA);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        if bound {
            let aura = move_to_hand(&mut s, "Blossombind");
            cast_card(&mut s, aura);
            assert!(s.choose_target(Target::Permanent(hydra)));
            settle(&mut s);
        }
        announce(&mut s, hydra, 2);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(giant)));
        settle(&mut s);
        assert_eq!(
            counters_of(&s, hydra, CounterKind::PlusOnePlusOne),
            if bound { 0 } else { 4 }
        );
        assert_eq!(
            damage(&s),
            [
                (card_of(&s, hydra), giant, 2),
                (card_of(&s, giant), hydra, 3)
            ]
        );
    }
}

#[test]
fn polukranos_keeps_only_legal_shares_and_uses_departed_source() {
    for (lose_giant, lose_hydra) in [(false, false), (true, false), (false, true)] {
        let mut s = five_color_setup(&[HYDRA, "Gray Ogre", "Hill Giant"]);
        let hydra = s.force_permanent_on_battlefield(0, HYDRA);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let (h, o, g) = (card_of(&s, hydra), card_of(&s, ogre), card_of(&s, giant));
        announce(&mut s, hydra, 3);
        pass_until(&mut s, ActionSpaceKind::ChooseTarget);
        assert!(s.choose_target(Target::Permanent(ogre)));
        assert!(s.choose_target(Target::Permanent(giant)));
        choose_mode(&mut s, 1);
        move_card(&mut s, o, ZoneType::Hand);
        if lose_giant {
            move_card(&mut s, g, ZoneType::Hand);
        }
        if lose_hydra {
            move_card(&mut s, h, ZoneType::Hand);
        }
        settle(&mut s);
        if lose_giant {
            assert!(damage(&s).is_empty());
        } else if lose_hydra {
            assert_eq!(damage(&s), [(h, giant, 2)]);
        } else {
            assert_eq!(damage(&s), [(h, giant, 2), (g, hydra, 3)]);
        }
    }
}

#[test]
fn polukranos_must_still_have_the_trigger_when_it_becomes_monstrous() {
    for leaves in [false, true] {
        let mut s = five_color_setup(&[HYDRA, "Hill Giant"]);
        let hydra = s.force_permanent_on_battlefield(0, HYDRA);
        s.force_permanent_on_battlefield(1, "Hill Giant");
        announce(&mut s, hydra, 2);
        if leaves {
            let h = card_of(&s, hydra);
            move_card(&mut s, h, ZoneType::Hand);
        } else {
            until_end_of_turn(&mut s, hydra, Modification::LoseAllAbilities);
        }
        settle(&mut s);
        assert_eq!(
            s.game().state.events.iter().any(
                |e| matches!(e, GameEvent::BecameMonstrous { permanent, amount: 2 } if *permanent == hydra)
            ),
            !leaves
        );
        assert!(damage(&s).is_empty());
    }
}

#[test]
fn polukranos_can_choose_no_targets_and_a_clone_is_not_monstrous() {
    use crate::support::{game::force_new_card_in_hand, inspect::permanent_of, play::resolve_top};
    use managym::flow::turn::StepKind;
    let mut s = five_color_setup(&[HYDRA, "Hill Giant", "Clone"]);
    let hydra = s.force_permanent_on_battlefield(0, HYDRA);
    s.force_permanent_on_battlefield(1, "Hill Giant");
    announce(&mut s, hydra, 2);
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert!(damage(&s).is_empty());
    until_end_of_turn(&mut s, hydra, Modification::LoseAllAbilities);
    assert!(s.game().state.permanents[hydra]
        .as_ref()
        .unwrap()
        .has_designation(Designation::Monstrous));

    s.advance_to_active_step(1, StepKind::Main);
    let clone = force_new_card_in_hand(&mut s, 1, "Clone");
    s.set_player_mana_pool(1, "3U");
    cast_card(&mut s, clone);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(hydra)));
    settle(&mut s);
    let copy = permanent_of(&s, clone).unwrap();
    assert!(!s.game().state.permanents[copy]
        .as_ref()
        .unwrap()
        .has_designation(Designation::Monstrous));
}
