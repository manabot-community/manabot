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
