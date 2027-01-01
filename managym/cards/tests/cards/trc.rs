//! Tests for cards filed in `data/trc.json`, in card order.

mod voq_torchbearer {
    use crate::support::{
        game::{five_color_setup, plant_in_graveyard},
        inspect::{keywords, zone_of},
        play::{cast, resolve_top, settle},
    };
    use managym::agent::action::Action;
    use managym::state::{card::Keyword, zone::ZoneType};

    const VOQ: &str = "Voq, Torchbearer";

    #[test]
    fn copies_a_graveyard_creature_and_adds_klingon_spy_and_menace() {
        let mut s = five_color_setup(&[VOQ, "Craw Wurm"]);
        let wurm = plant_in_graveyard(&mut s, 1, "Craw Wurm");
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, VOQ);
        resolve_top(&mut s);
        assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(wurm)));
        settle(&mut s);
        let voq = s.battlefield_permanents_named(0, "Craw Wurm");
        assert_eq!(voq.len(), 1, "Voq entered as a Craw Wurm");
        let c = s.game().characteristics(voq[0]);
        assert_eq!((c.power, c.toughness), (6, 4));
        for subtype in ["Wurm", "Klingon", "Spy"] {
            assert!(c.subtypes.iter().any(|t| t == subtype), "{subtype}");
        }
        assert!(keywords(&s, voq[0]).has(Keyword::Menace));
        assert_eq!(
            zone_of(&s, wurm),
            Some(ZoneType::Graveyard),
            "the card stays"
        );
    }

    /// Voq enters as the chosen card, so its "when this enters" ability works.
    #[test]
    fn the_copied_creatures_enter_trigger_fires() {
        let mut s = five_color_setup(&[VOQ, "Wall of Omens"]);
        let wall = plant_in_graveyard(&mut s, 1, "Wall of Omens");
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, VOQ);
        resolve_top(&mut s);
        let before = crate::support::inspect::hand(&s, 0).len();
        assert!(s.choose_target(managym::state::game_object::Target::GraveyardCard(wall)));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Wall of Omens").len(), 1);
        assert_eq!(crate::support::inspect::hand(&s, 0).len(), before + 1);
    }

    #[test]
    fn voq_copies_the_front_face_and_can_decline_after_blinking() {
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[VOQ, "Delver of Secrets", "Ephemerate"]);
        let delver = plant_in_graveyard(&mut s, 0, "Delver of Secrets");
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, VOQ);
        resolve_top(&mut s);
        assert!(s.choose_target(Target::GraveyardCard(delver)));
        settle(&mut s);
        let copy = s.battlefield_permanents_named(0, "Delver of Secrets")[0];
        let view = s.game().characteristics(copy);
        assert_eq!(view.pt(), (1, 1));
        for subtype in ["Wizard", "Klingon"] {
            assert!(view.subtypes.iter().any(|t| t == subtype));
        }

        s.set_player_mana_pool(0, "W");
        cast(&mut s, "Ephemerate");
        assert!(s.choose_target(Target::Permanent(copy)));
        resolve_top(&mut s);
        crate::support::play::choose(&mut s, |a| matches!(a, Action::Decline { .. }));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Delver of Secrets")
            .is_empty());
        let returned = s.battlefield_permanents_named(0, VOQ)[0];
        assert_eq!(s.game().characteristics(returned).pt(), (4, 3));
    }

    #[test]
    fn declining_keeps_the_printed_four_three() {
        let mut s = five_color_setup(&[VOQ, "Craw Wurm"]);
        plant_in_graveyard(&mut s, 0, "Craw Wurm");
        s.set_player_mana_pool(0, "3B");
        cast(&mut s, VOQ);
        resolve_top(&mut s);
        let decline = s
            .action_space()
            .actions
            .iter()
            .position(|a| matches!(a, Action::Decline { .. }))
            .expect("decline the copy");
        s.step_action(decline);
        settle(&mut s);
        let voq = s.battlefield_permanents_named(0, VOQ);
        let c = s.game().characteristics(voq[0]);
        assert_eq!((c.power, c.toughness), (4, 3));
        assert!(keywords(&s, voq[0]).has(Keyword::Menace));
    }
}

/// Deliver from Chaos exiles the target and creates Borgs equal to its mana value.
#[test]
fn deliver_from_chaos_creates_borgs_equal_to_mana_value() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    for (name, borgs) in [("Gray Ogre", 3), ("Mox Pearl", 0)] {
        let mut s = five_color_setup(&["Deliver from Chaos", name]);
        let target = s.force_permanent_on_battlefield(1, name);
        let card = card_of(&s, target);
        cast(&mut s, "Deliver from Chaos");
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
        assert_eq!(s.battlefield_permanents_named(0, "Borg Token").len(), borgs);
    }
}

/// [2026-10-07] With an illegal target the spell fizzles and creates no Borgs.
#[test]
fn deliver_from_chaos_with_an_illegal_target_creates_no_borgs() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Deliver from Chaos", "Gray Ogre"]);
    let target = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let card = card_of(&s, target);
    cast(&mut s, "Deliver from Chaos");
    assert!(s.choose_target(Target::Permanent(target)));
    s.game_mut().move_object(card, ZoneType::Graveyard);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Borg Token").len(), 0);
}

/// [2026-10-07] The count is the exiled permanent's mana value as it last existed on the
/// battlefield, so a Clone copying a four-mana creature makes four Borgs.
#[test]
fn deliver_from_chaos_uses_the_battlefield_mana_value_of_a_copy() {
    use crate::support::{
        game::five_color_setup,
        inspect::card_of,
        play::{cast, cast_clone_as, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Deliver from Chaos", "Clone", "Hill Giant", "Serra Angel"]);
    let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
    let _ = card_of(&s, angel);
    cast_clone_as(&mut s, angel);
    settle(&mut s);
    let clone = s.battlefield_permanents_named(0, "Serra Angel")[0];
    cast(&mut s, "Deliver from Chaos");
    assert!(s.choose_target(Target::Permanent(clone)));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Borg Token").len(), 5);
}
