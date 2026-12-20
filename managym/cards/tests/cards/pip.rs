use crate::support::{
    game::{five_color_setup, move_to_hand, set_counters, Scenario},
    inspect::{card_of, counters_of, observed, permanent_named, tapped, top_spell},
    play::{activate, cast_card, castable_with_pool, pass_until, settle, spend_colorless},
};
use managym::flow::event::GameEvent;
use managym::state::{
    game_object::PermanentId,
    permanent::{CounterKind, Designation},
    player::ManaPayment,
    target::Target,
};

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

fn monstrous(s: &Scenario, id: PermanentId) -> bool {
    s.game().state.permanents[id]
        .as_ref()
        .unwrap()
        .has_designation(Designation::Monstrous)
}

fn settle_destroying_ogre(s: &mut Scenario) {
    pass_until(s, managym::agent::action::ActionSpaceKind::ChooseTarget);
    s.choose_target_named("Gray Ogre");
    settle(s);
}

#[test]
fn alpha_deathclaw_enters_and_destroys_target_permanent() {
    for payment in [ManaPayment::Manual, ManaPayment::Auto] {
        let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = payment;
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let claw = move_to_hand(&mut s, "Alpha Deathclaw");
        s.set_player_mana_pool(0, "4BG");
        cast_card(&mut s, claw);
        settle_destroying_ogre(&mut s);
        assert!(s.game().state.permanents[ogre].is_none());
        let claw = permanent_named(&s, "Alpha Deathclaw");
        assert!(!monstrous(&s, claw));

        let next = s.force_permanent_on_battlefield(1, "Gray Ogre");
        s.set_player_mana_pool(0, "5BG");
        activate(&mut s, claw, 0);
        settle_destroying_ogre(&mut s);
        assert!(s.game().state.permanents[next].is_none());
        assert!(monstrous(&s, claw));
    }
}

#[test]
fn alpha_deathclaw_monstrosity_only_happens_once() {
    let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    // Two stacked activations: the first resolves normally, the second does nothing.
    s.set_player_mana_pool(0, "10BBGG");
    activate(&mut s, claw, 0);
    spend_colorless(&mut s);
    activate(&mut s, claw, 0);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle_destroying_ogre(&mut s);
    assert_eq!(counters_of(&s, claw, CounterKind::PlusOnePlusOne), 4);
    assert!(monstrous(&s, claw));
    assert!(s.game().state.permanents[ogre].is_none());
    assert_eq!(observed(&s, claw).designations, ["monstrous"]);
    // A later activation also does nothing.
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    s.assert_exact_restore(settle);
    assert!(monstrous(&s, claw));
    assert_eq!(counters_of(&s, claw, CounterKind::PlusOnePlusOne), 4);
}

#[test]
fn alpha_deathclaw_leaving_before_monstrosity_resolves_does_not_trigger() {
    use crate::support::game::move_card;
    let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    let object = card_of(&s, claw);
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    move_card(&mut s, object, managym::state::zone::ZoneType::Graveyard);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_some());
    assert!(s.game().state.pending_triggers.is_empty());
}

#[test]
fn alpha_deathclaw_stays_monstrous_after_losing_abilities() {
    use crate::support::{game::until_end_of_turn, play::offers_ability};
    use managym::state::effect::Modification;
    let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    settle_destroying_ogre(&mut s);
    assert!(monstrous(&s, claw));
    until_end_of_turn(&mut s, claw, Modification::LoseAllAbilities);
    assert!(monstrous(&s, claw));
    s.set_player_mana_pool(0, "5BG");
    assert!(!offers_ability(&mut s, claw, 0));
}

#[test]
fn alpha_deathclaw_leaving_and_returning_is_not_monstrous() {
    use crate::support::game::move_card;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    settle_destroying_ogre(&mut s);
    assert!(monstrous(&s, claw));
    let object = card_of(&s, claw);
    let hand = move_card(&mut s, object, ZoneType::Hand);
    let back = s.game_mut().move_object(hand, ZoneType::Battlefield);
    let claw = s.game().state.permanent_of(back).unwrap();
    assert!(!monstrous(&s, claw));
}

#[test]
fn alpha_deathclaw_losing_abilities_before_resolution_does_not_trigger() {
    let mut s = five_color_setup(&["Alpha Deathclaw", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    crate::support::game::until_end_of_turn(
        &mut s,
        claw,
        managym::state::effect::Modification::LoseAllAbilities,
    );
    settle(&mut s);
    assert!(monstrous(&s, claw));
    assert_eq!(counters_of(&s, claw, CounterKind::PlusOnePlusOne), 4);
    assert!(s.game().state.permanents[ogre].is_some());
}

#[test]
fn alpha_deathclaw_becomes_monstrous_even_when_counter_count_changes() {
    for (bound, expected) in [(false, 8), (true, 0)] {
        let mut s = five_color_setup(&[
            "Alpha Deathclaw",
            "Gray Ogre",
            "Doubling Season",
            "Blossombind",
        ]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
        s.force_permanent_on_battlefield(0, "Doubling Season");
        if bound {
            let aura = move_to_hand(&mut s, "Blossombind");
            cast_card(&mut s, aura);
            assert!(s.choose_target(Target::Permanent(claw)));
            settle(&mut s);
            assert!(tapped(&s, claw));
        }
        s.set_player_mana_pool(0, "5BG");
        activate(&mut s, claw, 0);
        settle_destroying_ogre(&mut s);
        assert!(monstrous(&s, claw));
        assert_eq!(counters_of(&s, claw, CounterKind::PlusOnePlusOne), expected);
        let events = &s.game().state.events;
        assert!(events.iter().any(|event| matches!(event,
            GameEvent::BecameMonstrous { permanent, amount: 4 } if *permanent == claw
        )));
        if expected == 0 {
            assert!(!events.iter().any(|event| matches!(event,
                GameEvent::CountersPut { permanent, .. } if *permanent == claw
            )));
        }
        assert!(s.game().state.permanents[ogre].is_none());
    }
}

#[test]
fn clone_of_alpha_deathclaw_does_not_copy_monstrosity() {
    use crate::support::{
        inspect::permanent_of,
        play::{cast, resolve_top},
    };
    let mut s = five_color_setup(&["Alpha Deathclaw", "Clone", "Gray Ogre"]);
    let claw = s.force_permanent_on_battlefield(0, "Alpha Deathclaw");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "5BG");
    activate(&mut s, claw, 0);
    settle_destroying_ogre(&mut s);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "3U");
    let clone = cast(&mut s, "Clone");
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(claw)));
    settle_destroying_ogre(&mut s);
    let copy = permanent_of(&s, clone).unwrap();
    assert!(monstrous(&s, claw));
    assert!(!monstrous(&s, copy));
    assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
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

#[test]
fn synth_eradicator_pays_three_energy_to_deal_three_damage() {
    use crate::support::game::{clear_summoning_sickness, five_color_setup};
    use crate::support::play::{activate, settle, settle_targeting_opponent};
    use managym::state::permanent::CounterKind;
    let _ = CounterKind::Nest;
    let mut s = five_color_setup(&["Synth Eradicator"]);
    let synth = s.force_permanent_on_battlefield(0, "Synth Eradicator");
    clear_summoning_sickness(&mut s, synth);
    let life = s.game().state.players[1].life;
    assert!(s.game().state.players[0].counters.get(CounterKind::Energy) == 0);
    s.game_mut().state.players[0]
        .counters
        .change(CounterKind::Energy, 3);
    activate(&mut s, synth, 0);
    settle_targeting_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.game().state.players[1].life, life - 3);
    assert_eq!(
        s.game().state.players[0].counters.get(CounterKind::Energy),
        0
    );
}

mod pre_war_formalwear {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{keywords, observed, permanent},
        play::{enter_until_target, settle},
    };
    use managym::state::{card::Keyword, game_object::Target};

    /// Returns a creature card with mana value 3 or less and attaches itself:
    /// +2/+2 and vigilance.
    #[test]
    fn enters_returning_a_cheap_creature_and_equipping_it() {
        let mut s = five_color_setup(&["Pre-War Formalwear", "Gray Ogre", "Craw Wurm"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let wurm = plant_in_graveyard(&mut s, 0, "Craw Wurm");
        enter_until_target(&mut s, "Pre-War Formalwear");
        assert!(
            !s.choose_target(Target::GraveyardCard(wurm)),
            "mana value 6 is not offered"
        );
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let gear = s.battlefield_permanents_named(0, "Pre-War Formalwear")[0];
        assert_eq!(
            permanent(&s, gear).attached_object(),
            Some(permanent(&s, ogre).object)
        );
        assert_eq!(
            (observed(&s, ogre).power, observed(&s, ogre).toughness),
            (4, 4)
        );
        assert!(keywords(&s, ogre).has(Keyword::Vigilance));
    }

    /// If the returned creature cannot be equipped (here: protection from
    /// artifacts) it still returns, and the Equipment stays unattached.
    #[test]
    fn a_returned_creature_that_cannot_be_equipped_leaves_it_unattached() {
        use managym::state::card::{CardType, SourceQuality, StaticAbility};
        let mut s = five_color_setup(&["Pre-War Formalwear", "Gray Ogre"]);
        let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
        let object = crate::support::inspect::now(&s, ogre);
        s.game_mut().state[object]
            .statics
            .push(StaticAbility::Protection(SourceQuality::CardType(
                CardType::Artifact,
            )));
        enter_until_target(&mut s, "Pre-War Formalwear");
        assert!(s.choose_target(Target::GraveyardCard(ogre)));
        settle(&mut s);
        let ogre = s.battlefield_permanents_named(0, "Gray Ogre")[0];
        let gear = s.battlefield_permanents_named(0, "Pre-War Formalwear")[0];
        assert!(permanent(&s, gear).attached_to.is_none());
        assert_eq!(observed(&s, ogre).power, 2);
    }
}

/// A land exiled with Synth Eradicator's attack trigger is played under the
/// normal timing rules: not during combat, only in a main phase with an empty
/// stack.
#[test]
fn synth_eradicator_land_played_from_exile_follows_normal_timing() {
    use crate::support::game::{clear_summoning_sickness, pin_top};
    use crate::support::inspect::{can_play_land, now, zone_of};
    use crate::support::play::{attack_with, choose_mode};
    use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind, state::zone::ZoneType};

    let mut s = five_color_setup(&["Synth Eradicator", "Mountain"]);
    let synth = s.force_permanent_on_battlefield(0, "Synth Eradicator");
    clear_summoning_sickness(&mut s, synth);
    let top = pin_top(&mut s, &["Mountain"])[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, synth);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 1);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
    assert!(!can_play_land(&s, now(&s, top)), "not during combat");
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(can_play_land(&s, now(&s, top)), "in a main phase");
}

/// Choosing the first mode of the attack trigger gets {E}{E} and leaves the
/// exiled card unplayable.
#[test]
fn synth_eradicator_attack_trigger_energy_branch_gets_two_energy_and_no_play() {
    use crate::support::game::{clear_summoning_sickness, pin_top};
    use crate::support::inspect::{can_play_land, now, zone_of};
    use crate::support::play::{attack_with, choose_mode};
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::permanent::CounterKind,
        state::zone::ZoneType,
    };

    let mut s = five_color_setup(&["Synth Eradicator", "Mountain"]);
    let synth = s.force_permanent_on_battlefield(0, "Synth Eradicator");
    clear_summoning_sickness(&mut s, synth);
    let top = pin_top(&mut s, &["Mountain"])[0];
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, synth);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));
    assert_eq!(
        s.game().state.players[0].counters.get(CounterKind::Energy),
        2
    );
    s.advance_to_active_step(0, StepKind::PostcombatMain);
    assert!(!can_play_land(&s, now(&s, top)), "no permission to play it");
}
