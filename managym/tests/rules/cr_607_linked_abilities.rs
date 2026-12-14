use crate::support::{
    game::five_color_setup,
    inspect::observed,
    play::{cast, choose_mode, resolve_top, settle, spend_colorless},
};

#[test]
fn cr_607_5a_shapeshifter_never_chose_a_color_for_voice_of_all() {
    let mut s = five_color_setup(&["Unstable Shapeshifter", "Voice of All"]);
    let shifter = s.force_permanent_on_battlefield(0, "Unstable Shapeshifter");
    cast(&mut s, "Voice of All");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    choose_mode(&mut s, 3);
    let voice = s.battlefield_permanents_named(0, "Voice of All")[0];
    settle(&mut s);
    assert_eq!(s.game().characteristics(shifter).name, "Voice of All");
    assert_eq!(observed(&s, voice).protection_from, ["red"]);
    assert!(observed(&s, shifter).protection_from.is_empty());
}
