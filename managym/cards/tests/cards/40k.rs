//! Warhammer 40,000 Commander card behavior.

/// Ghyrson Starn answers exactly 1 damage from another source you control
/// with 2 more to the same recipient (Weftstalker Ardent pings once per
/// entering creature; Ghyrson's own 2 damage does not recurse).
#[test]
fn ghyrson_starn_adds_two_to_exactly_one_damage() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Weftstalker Ardent",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 17);
}

/// Each separate 1-damage instance from another source triggers Ghyrson
/// again, so two entering creatures cost the opponent 3 life apiece.
#[test]
fn ghyrson_starn_triggers_for_every_one_damage_instance() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Weftstalker Ardent",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    enter_and_settle(&mut s, "Hill Giant");
    s.assert_life(1, 14);
}

/// The damaged recipient may be a permanent: Walking Ballista's single ping
/// at a 3/3 becomes 3 damage and kills it.
#[test]
fn ghyrson_starn_adds_two_to_one_damage_dealt_to_a_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::permanent_named,
        play::{activate, cast_card, choose_mode, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Walking Ballista",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
    let ballista = permanent_named(&s, "Walking Ballista");
    activate(&mut s, ballista, 1);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// A spell is "another source you control": Lava Dart's single point at a
/// 2/2 becomes 3 damage.
#[test]
fn ghyrson_starn_answers_one_damage_from_a_spell() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Lava Dart", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Lava Dart");
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// One spell dealing 1 damage to several recipients at once triggers
/// Ghyrson once per recipient: Fire Magic's 1 damage to each creature
/// leaves the 6/4 with 1 + 2 damage.
#[test]
fn ghyrson_starn_triggers_per_recipient_of_simultaneous_one_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, resolve_everything},
    };
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Fire Magic", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Fire Magic");
    choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 3);
}

/// Negative control: exactly 2 damage is not "exactly 1".
#[test]
fn ghyrson_starn_ignores_two_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Fire Magic", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Fire Magic");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 2);
}

/// Negative control: Ghyrson is "another source" only for other permanents,
/// so its own 1 combat damage (shrunk to 1 power) is not answered with 2 more.
#[test]
fn ghyrson_starn_ignores_its_own_one_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, until_end_of_turn},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::effect::Modification};
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph"]);
    let ghyrson = s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    until_end_of_turn(
        &mut s,
        ghyrson,
        Modification::SetBasePt {
            power: Some(1),
            toughness: Some(1),
        },
    );
    clear_summoning_sickness(&mut s, ghyrson);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ghyrson);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 19);
}

#[test]
fn sicarian_infiltrator_draws_for_each_arrival_including_spell_copies() {
    use crate::support::{
        game::five_color_setup,
        inspect::{hand, top_spell},
        play::{cast, choose_mode, copy_creature_spell, settle},
    };
    use managym::state::player::ManaPayment;
    const NAME: &str = "Sicarian Infiltrator";
    for (count, copy) in [(0, false), (2, false), (2, true)] {
        let mut s = five_color_setup(&[NAME, "Choreographed Sparks", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        // Flash allows casting in response to the Ogre.
        cast(&mut s, "Gray Ogre");
        let spell = cast(&mut s, NAME);
        choose_mode(&mut s, count);
        if copy {
            copy_creature_spell(&mut s, spell);
        }
        assert_eq!(top_spell(&s).announced_costs.squad_count() as usize, count);
        let before = hand(&s, 0).len();
        settle(&mut s);
        let bodies = (1 + count) * (1 + usize::from(copy));
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), bodies);
        assert_eq!(hand(&s, 0).len(), before + bodies);
    }
}

/// Chaos Defiler's Battle Cannon fires on entering and on dying; the
/// destroyed permanent is chosen, so protection from targeting is irrelevant
/// and lands are never offered.
#[test]
fn chaos_defiler_destroys_a_chosen_nonland_permanent_on_enter_and_die() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{select_card, settle},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&["Chaos Defiler", "Gray Ogre", "Hill Giant", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let island = s.force_permanent_on_battlefield(1, "Island");
    s.game_mut().scenario_refresh_priority().unwrap();
    let card = crate::support::inspect::library_card(&s, 0, "Chaos Defiler");
    crate::support::game::move_card(&mut s, card, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    for _ in 0..5 {
        if crate::support::inspect::has_action(&s, |a| {
            matches!(a, managym::agent::action::Action::SelectCard { .. })
        }) {
            break;
        }
        s.pass_priority();
    }
    let object = |s: &crate::support::game::Scenario,
                  p: managym::state::game_object::PermanentId| {
        s.game().state.permanents[p].as_ref().map(|p| p.object)
    };
    let offered: Vec<_> = crate::support::inspect::offered_cards(&s);
    assert!(
        !offered.contains(&object(&s, island).unwrap()),
        "lands are not offered"
    );
    let giant_object = object(&s, giant).unwrap();
    select_card(&mut s, giant_object);
    settle(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert!(s.game().state.permanents[ogre].is_some());
    assert!(s.game().state.permanents[ring].is_some());
    assert!(s.game().state.permanents[island].is_some());
    let _ = zone_of;
    let _ = ZoneType::Graveyard;
}
