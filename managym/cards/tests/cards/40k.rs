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
