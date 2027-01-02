from pathlib import Path
cards=Path('managym/cards/tests/cards')
p=cards/'snc.rs'
s=p.read_text()
a=s.index('/// The shield counter absorbs')
s=s[:a]+'''#[test]
fn stomp_removes_the_shield_even_though_it_deals_damage() {
    use crate::support::{
        game::{move_to_hand, set_counters},
        inspect::permanent,
        play::{cast_profile, pay_rest},
    };
    use managym::state::{card::SpellProfile, permanent::CounterKind};

    for extra in [0, 2] {
        let mut s = five_color_setup(&["Disciplined Duelist", "Bonecrusher Giant"]);
        cast(&mut s, "Disciplined Duelist");
        settle(&mut s);
        let duelist = s.battlefield_permanents_named(0, "Disciplined Duelist")[0];
        let card = card_of(&s, duelist);
        set_counters(&mut s, duelist, PlusOnePlusOne, extra);
        let giant = move_to_hand(&mut s, "Bonecrusher Giant");
        cast_profile(&mut s, giant, SpellProfile::Adventure);
        assert!(s.choose_target(Target::Permanent(duelist)));
        pay_rest(&mut s);
        settle(&mut s);
        if extra == 0 {
            assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        } else {
            // Surviving makes the extra effect of prevention observable (CR 615.12).
            assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 0);
            assert_eq!(permanent(&s, duelist).damage, 2);
        }
    }
}

#[test]
fn murder_removes_only_one_shield_counter() {
    use crate::support::game::set_counters;
    use managym::state::permanent::CounterKind;

    let mut s = five_color_setup(&["Disciplined Duelist", "Murder"]);
    let duelist = s.force_permanent_on_battlefield(1, "Disciplined Duelist");
    set_counters(&mut s, duelist, CounterKind::Shield, 2);
    cast(&mut s, "Murder");
    assert!(s.choose_target(Target::Permanent(duelist)));
    settle(&mut s);
    assert_eq!(counters_of(&s, duelist, CounterKind::Shield), 1);
}

'''+s[a:]
a=s.index('    /// Modes 1 and 2: destroy')
s=s[:a]+'''    #[test]
    fn a_shield_does_not_save_deaths_shadow_from_already_marked_damage() {
        use crate::support::play::select_card;

        let mut s = five_color_setup(&["Titan of Industry", "Death's Shadow"]);
        s.game_mut().state.players[0].life = 7;
        let shadow = s.force_permanent_on_battlefield(0, "Death's Shadow");
        let card = card_of(&s, shadow);
        s.game_mut().state.permanents[shadow].as_mut().unwrap().damage = 1;
        enter(&mut s, [1, 3]);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        select_card(&mut s, card);
        settle(&mut s);
        s.assert_life(0, 12);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    }

'''+s[a:]
p.write_text(s)
p=cards/'ltr.rs'
s=p.read_text()
a=s.index('/// The One Ring ruling 2023-06-16: protection from everything')
b=s.index('/// The One Ring: with its ability',a)
s=s[:a]+'''fn attack_into_ring_protection(attacker: &str) -> crate::support::game::Scenario {
    use crate::support::{game::clear_summoning_sickness, play::attack_with};
    use managym::flow::turn::StepKind;

    let mut s = five_color_setup(&[ONE_RING, attacker]);
    cast(&mut s, ONE_RING);
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    let creature = s.force_permanent_on_battlefield(1, attacker);
    clear_summoning_sickness(&mut s, creature);
    s.advance_to_active_step(1, StepKind::DeclareAttackers);
    attack_with(&mut s, creature);
    s.advance_to_active_step(1, StepKind::PostcombatMain);
    s
}

/// The One Ring ruling 2023-06-16: protection from everything prevents damage
/// to you, but damage that can't be prevented (Questing Beast) still reduces
/// your life total.
#[test]
fn the_one_ring_does_not_stop_unpreventable_damage() {
    let s = attack_into_ring_protection("Questing Beast");
    s.assert_life(0, 16);
}

#[test]
fn the_one_ring_prevents_ragavans_combat_damage_trigger() {
    let s = attack_into_ring_protection("Ragavan, Nimble Pilferer");
    s.assert_life(0, 20);
    assert!(s.battlefield_permanents_named(1, "Treasure Token").is_empty());
    assert_eq!(s.zone_size(0, ZoneType::Exile), 0);
}

'''+s[b:]
p.write_text(s)
