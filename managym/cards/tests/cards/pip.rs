use crate::support::{
    game::{five_color_setup, move_to_hand, set_counters},
    inspect::{card_of, permanent_named, tapped, top_spell},
    play::{cast_card, castable_with_pool, settle},
};
use managym::state::{permanent::CounterKind, player::ManaPayment};

#[test]
fn lumbering_megasloth_counts_every_counter_and_keeps_printed_mana_value() {
    let mut s = five_color_setup(&["Lumbering Megasloth", "Gray Ogre"]);
    s.game_mut().mana_payment[0] = ManaPayment::Manual;
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    set_counters(&mut s, ogre, CounterKind::Shield, 2);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Poison, 1);
    s.game_mut().state.players[1]
        .counters
        .change(CounterKind::Poison, 2);
    let sloth = move_to_hand(&mut s, "Lumbering Megasloth");
    assert!(!castable_with_pool(&mut s, "4GG", sloth));
    assert!(castable_with_pool(&mut s, "5GG", sloth));
    cast_card(&mut s, sloth);
    assert_eq!(s.action_space().player.unwrap().0, 0);
    assert_eq!(top_spell(&s).spent.total(), 7);
    settle(&mut s);
    let sloth = permanent_named(&s, "Lumbering Megasloth");
    assert!(tapped(&s, sloth));
    assert_eq!(s.game().state[card_of(&s, sloth)].mana_value_with_x(0), 12);
}

#[test]
fn securitron_squadron_tokens_see_each_other() {
    const SQUADRON: &str = "Securitron Squadron";
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{counters, permanent},
        play::{choose_mode, flicker_permanent, resolve_top},
    };
    use managym::{agent::observation::Observation, state::game_object::PlayerId};
    for (payment, count) in [(ManaPayment::Auto, 3), (ManaPayment::Manual, 2)] {
        let mut s = five_color_unfunded_setup(&[SQUADRON, "Unsummon"]);
        s.game_mut().mana_payment[0] = payment;
        let card = move_to_hand(&mut s, SQUADRON);
        let generic = 1 + 3 * count;
        s.set_player_mana_pool(0, &format!("{generic}W"));
        cast_card(&mut s, card);
        choose_mode(&mut s, count);
        assert_eq!(top_spell(&s).spent.total() as usize, generic + 1);
        assert_eq!(s.game().state[top_spell(&s).object].mana_value_with_x(0), 2);
        for _ in 0..2 {
            let obs = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(obs.stack_objects.len(), 1);
            let item = &obs.stack_objects[0];
            assert_eq!(item.additional_cost_count as usize, count);
            assert!(!item.kicked);
            resolve_top(&mut s);
        }
        settle(&mut s);
        assert_eq!(s.game().state.turn.spells_cast_so_far(), 1);
        let bodies = s.battlefield_permanents_named(0, SQUADRON);
        assert_eq!(bodies.len(), count + 1);
        let original = *bodies
            .iter()
            .find(|&&id| permanent(&s, id).spell_entry.is_some())
            .unwrap();
        for id in bodies {
            assert_eq!(
                counters(&s, id),
                if id == original { 0 } else { count as i32 + 1 }
            );
            assert_eq!(permanent(&s, id).spell_entry.is_some(), id == original);
        }
        s.set_player_mana_pool(0, "U");
        flicker_permanent(&mut s, original);
        settle(&mut s);
        let after = s.battlefield_permanents_named(0, SQUADRON);
        assert_eq!(after.len(), count + 1);
        assert!(after
            .iter()
            .all(|&id| permanent(&s, id).spell_entry.is_none()));
    }
}

#[test]
fn securitron_squadron_free_cast_checks_abilities_only_on_entry() {
    const SQUADRON: &str = "Securitron Squadron";
    use crate::support::{
        game::{creature_static, five_color_unfunded_setup},
        play::{choose_mode, resolve_top},
    };
    use managym::state::effect::Modification;
    for before in [true, false] {
        let mut s = five_color_unfunded_setup(&[SQUADRON, "Omniscience"]);
        s.force_permanent_on_battlefield(0, "Omniscience");
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = move_to_hand(&mut s, SQUADRON);
        s.set_player_mana_pool(0, "3");
        cast_card(&mut s, card);
        choose_mode(&mut s, 1);
        assert_eq!(top_spell(&s).spent.total(), 3);
        if before {
            creature_static(&mut s, Modification::LoseAllAbilities);
        }
        resolve_top(&mut s);
        if !before {
            creature_static(&mut s, Modification::LoseAllAbilities);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, SQUADRON).len(),
            if before { 1 } else { 2 }
        );
    }
}

#[test]
fn securitron_squadron_must_enter_but_can_leave_before_squad_resolves() {
    use crate::support::play::{cast, choose_mode, resolve_top};
    use managym::state::target::Target;

    const NAME: &str = "Securitron Squadron";
    for counter in [true, false] {
        let mut s = five_color_setup(&[NAME, "Unsummon", "Counterspell"]);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let spell = cast(&mut s, NAME);
        choose_mode(&mut s, 2);
        if counter {
            crate::counter_pending_spell(&mut s, spell, 1);
        } else {
            resolve_top(&mut s);
            let original = permanent_named(&s, NAME);
            s.set_player_mana_pool(0, "U");
            cast(&mut s, "Unsummon");
            assert!(s.choose_target(Target::Permanent(original)));
        }
        settle(&mut s);
        let tokens = s.battlefield_permanents_named(0, NAME);
        assert_eq!(tokens.len(), if counter { 0 } else { 2 });
        for id in tokens {
            assert_eq!(crate::support::inspect::counters(&s, id), 2);
        }
    }
}
