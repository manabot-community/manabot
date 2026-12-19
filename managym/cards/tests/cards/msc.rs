use crate::support::{
    game::{enters_battlefield_with_triggers, five_color_setup},
    play::{settle, stack_departures},
};
use managym::state::game_object::PlayerId;

const OKOYE: &str = "Okoye, Mighty and Adored";

#[test]
fn okoye_mighty_and_adored_crowns_each_controller_on_entry() {
    let mut s = five_color_setup(&[OKOYE]);
    for seat in [0, 1] {
        enters_battlefield_with_triggers(&mut s, seat, OKOYE);
        stack_departures(&mut s);
        settle(&mut s);
        assert_eq!(s.game().state.monarch, Some(PlayerId(seat)));
    }
}
