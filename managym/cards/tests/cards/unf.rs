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
