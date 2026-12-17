//! Phyrexia: All Will Be One Commander card behavior.

use crate::support::{
    game::five_color_setup,
    inspect::{counters_of, permanent_named},
    play::{activate, enter_and_settle, settle},
};
use managym::state::permanent::CounterKind;

/// Staff of the Storyteller: its own Spirit token counts, and the counter pays
/// for one draw.
#[test]
fn staff_of_the_storyteller_counts_its_own_token_and_draws() {
    let mut s = five_color_setup(&["Staff of the Storyteller"]);
    enter_and_settle(&mut s, "Staff of the Storyteller");
    let staff = permanent_named(&s, "Staff of the Storyteller");
    assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    assert_eq!(counters_of(&s, staff, CounterKind::Story), 1);
    let hand_before = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    activate(&mut s, staff, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, staff, CounterKind::Story), 0);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand_before + 1
    );
}

mod glimmer_lens {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_top, settle},
    };

    /// For Mirrodin!: a 2/2 Rebel is created and the Lens is attached to it.
    #[test]
    fn enters_attached_to_a_new_rebel() {
        let mut s = five_color_setup(&["Glimmer Lens"]);
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Glimmer Lens");
        resolve_top(&mut s);
        settle(&mut s);
        let rebels = s.battlefield_permanents_named(0, "Rebel Token");
        assert_eq!(rebels.len(), 1);
        let lens = s.battlefield_permanents_named(0, "Glimmer Lens")[0];
        let rebel_obj = s.game().state.permanents[rebels[0]]
            .as_ref()
            .unwrap()
            .object;
        assert_eq!(
            s.game().state.permanents[lens]
                .as_ref()
                .unwrap()
                .attached_object(),
            Some(rebel_obj)
        );
    }
}
