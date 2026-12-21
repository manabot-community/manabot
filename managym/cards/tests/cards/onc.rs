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

    /// Ruling 2023-02-04: the Rebel enters as a 2/2 before the Equipment
    /// attaches, so enters-the-battlefield observers see an unequipped 2/2.
    #[test]
    fn the_rebel_enters_as_a_two_two_before_the_lens_attaches() {
        use crate::support::inspect::hand;
        let mut s = five_color_setup(&["Glimmer Lens", "Enduring Innocence"]);
        s.force_permanent_on_battlefield(0, "Enduring Innocence");
        let before = hand(&s, 0).len();
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Glimmer Lens");
        resolve_top(&mut s);
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + 1, "a 2/2 entered");
    }

    /// Ruling 2023-02-04: with two Rebels created, the Lens attaches to only
    /// one.
    #[test]
    fn two_rebels_leave_the_lens_attached_to_only_one() {
        let mut s = five_color_setup(&["Glimmer Lens", "Doubling Season"]);
        s.force_permanent_on_battlefield(0, "Doubling Season");
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Glimmer Lens");
        resolve_top(&mut s);
        settle(&mut s);
        let rebels = s.battlefield_permanents_named(0, "Rebel Token");
        assert_eq!(rebels.len(), 2);
        let lens = s.battlefield_permanents_named(0, "Glimmer Lens")[0];
        let attached = s.game().state.permanents[lens]
            .as_ref()
            .unwrap()
            .attached_object();
        let hosts = rebels
            .iter()
            .filter(|r| Some(s.game().state.permanents[**r].as_ref().unwrap().object) == attached)
            .count();
        assert_eq!(hosts, 1);
    }

    /// Ruling 2023-02-04: if the Rebel dies the Equipment stays, and it can be
    /// equipped to another creature.
    #[test]
    fn the_lens_stays_when_the_rebel_dies_and_can_move() {
        use crate::support::play::{activate, bolt};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Glimmer Lens", "Gray Ogre", "Lightning Bolt"]);
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.set_player_mana_pool(0, "1W");
        cast(&mut s, "Glimmer Lens");
        resolve_top(&mut s);
        settle(&mut s);
        let rebel = s.battlefield_permanents_named(0, "Rebel Token")[0];
        bolt(&mut s, rebel);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Rebel Token").is_empty());
        let lens = s.battlefield_permanents_named(0, "Glimmer Lens")[0];
        assert!(s.game().state.permanents[lens]
            .as_ref()
            .unwrap()
            .attached_object()
            .is_none());
        s.set_player_mana_pool(0, "1W");
        activate(&mut s, lens, 0);
        assert!(s.choose_target(Target::Permanent(ogre)));
        crate::support::play::spend_colorless(&mut s);
        settle(&mut s);
        let ogre_obj = s.game().state.permanents[ogre].as_ref().unwrap().object;
        assert_eq!(
            s.game().state.permanents[lens]
                .as_ref()
                .unwrap()
                .attached_object(),
            Some(ogre_obj)
        );
    }
}

mod otharri {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, plant_in_graveyard, Scenario},
        inspect::{permanent_named, tapped},
        play::{activate_card, attack_with, settle},
    };
    use managym::flow::turn::StepKind;
    use managym::state::{game_object::PlayerId, permanent::CounterKind, zone::ZoneType};

    fn experience(s: &Scenario) -> i32 {
        s.game().state.players[0]
            .counters
            .get(CounterKind::Experience)
    }

    fn attack_once(s: &mut Scenario, extra_experience: i32) {
        let otharri = s.force_permanent_on_battlefield(0, "Otharri, Suns' Glory");
        clear_summoning_sickness(s, otharri);
        s.game_mut().state.players[0]
            .counters
            .change(CounterKind::Experience, extra_experience);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(s, otharri);
        settle(s);
    }

    /// The first attack gets one counter and one tapped Rebel.
    #[test]
    fn first_attack_makes_one_tapped_rebel() {
        let mut s = five_color_setup(&["Otharri, Suns' Glory"]);
        attack_once(&mut s, 0);
        assert_eq!(experience(&s), 1);
        let rebels = s.battlefield_permanents_named(0, "Rebel Token");
        assert_eq!(rebels.len(), 1);
        assert!(tapped(&s, rebels[0]));
    }

    /// Experience belongs to the player: with one already, the next attack
    /// makes two Rebels.
    #[test]
    fn a_later_attack_makes_a_rebel_per_counter() {
        let mut s = five_color_setup(&["Otharri, Suns' Glory"]);
        attack_once(&mut s, 1);
        assert_eq!(experience(&s), 2);
        assert_eq!(s.battlefield_permanents_named(0, "Rebel Token").len(), 2);
    }

    /// Tapping an untapped Rebel pays the graveyard ability's cost.
    #[test]
    fn returns_from_the_graveyard_tapped_by_tapping_a_rebel() {
        let mut s = five_color_setup(&["Otharri, Suns' Glory"]);
        let card = plant_in_graveyard(&mut s, 0, "Otharri, Suns' Glory");
        let rebel = s
            .game_mut()
            .create_token("token.rebel_2_2_r", PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, "2WR");
        activate_card(&mut s, card, 0);
        settle(&mut s);
        assert!(tapped(&s, rebel));
        let otharri = permanent_named(&s, "Otharri, Suns' Glory");
        assert!(tapped(&s, otharri));
        assert_eq!(s.zone_size(0, ZoneType::Graveyard), 0);
    }

    /// Without an untapped Rebel the graveyard ability is not offered.
    #[test]
    fn graveyard_ability_needs_an_untapped_rebel() {
        let mut s = five_color_setup(&["Otharri, Suns' Glory"]);
        let card = plant_in_graveyard(&mut s, 0, "Otharri, Suns' Glory");
        s.set_player_mana_pool(0, "2WR");
        s.game_mut().scenario_refresh_priority().unwrap();
        let offered = s.action_space().actions.iter().any(|a| {
            matches!(a, managym::agent::action::Action::ActivateCardAbility { object, .. } if *object == card)
        });
        assert!(!offered);
    }

    /// Tapping the Rebel is a cost: it is already tapped while the ability waits on the stack,
    /// so no response can remove the Rebel to stop the payment.
    #[test]
    fn taps_the_rebel_as_a_cost_before_the_ability_resolves() {
        let mut s = five_color_setup(&["Otharri, Suns' Glory"]);
        let card = plant_in_graveyard(&mut s, 0, "Otharri, Suns' Glory");
        let rebel = s
            .game_mut()
            .create_token("token.rebel_2_2_r", PlayerId(0))
            .unwrap();
        s.set_player_mana_pool(0, "2WR");
        activate_card(&mut s, card, 0);
        s.step_action(0);
        assert!(tapped(&s, rebel));
        assert_eq!(s.game().state.stack_objects.len(), 1);
    }
}
