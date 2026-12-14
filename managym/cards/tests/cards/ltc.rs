#[test]
fn crucible_legolas_grants_a_tap_trigger_to_the_target() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::{card_of, keywords, zone_of},
        play::{attack_with, cast, settle},
    };
    use managym::state::{card::Keyword, game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&[
        "Legolas's Quick Reflexes",
        "Llanowar Elves",
        "Savannah Lions",
        "Gray Ogre",
    ]);
    let elf = s.force_permanent_on_battlefield(0, "Llanowar Elves");
    clear_summoning_sickness(&mut s, elf);
    let lion = s.force_permanent_on_battlefield(1, "Savannah Lions");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let lion_card = card_of(&s, lion);
    cast(&mut s, "Legolas's Quick Reflexes");
    assert!(s.choose_target(Target::Permanent(elf)));
    settle(&mut s);
    assert!(keywords(&s, elf).has(Keyword::Hexproof));
    assert!(keywords(&s, elf).has(Keyword::Reach));
    s.advance_to_active_step(0, managym::flow::turn::StepKind::DeclareAttackers);
    attack_with(&mut s, elf);
    assert!(s.choose_target(Target::Permanent(lion)));
    settle(&mut s);
    assert_eq!(zone_of(&s, lion_card), Some(ZoneType::Graveyard));
}

/// Galadriel's Dismissal: unkicked, one target creature phases out; kicked,
/// each creature the target player controls phases out instead.
#[test]
fn galadriels_dismissal_phases_out_one_creature_or_every_creature_when_kicked() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, resolve_top, spend_colorless},
    };
    use managym::{
        agent::action::Action,
        state::game_object::{PlayerId, Target},
    };

    for kicked in [false, true] {
        let mut s = five_color_setup(&["Galadriel's Dismissal", "Gray Ogre", "Savannah Lions"]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let lion = s.force_permanent_on_battlefield(1, "Savannah Lions");
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        cast(&mut s, "Galadriel's Dismissal");
        choose(&mut s, |a| {
            if kicked {
                matches!(a, Action::PayCost { .. })
            } else {
                matches!(a, Action::Decline { .. })
            }
        });
        if kicked {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
        } else {
            assert!(s.choose_target(Target::Permanent(ogre)));
        }
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.game().is_phased_out(ogre));
        assert_eq!(s.game().is_phased_out(lion), kicked);
        assert!(!s.game().is_phased_out(mine));
    }
}

/// Galadriel's Dismissal: the phased-out creature phases back in during its
/// controller's next untap step (CR 502.12).
#[test]
fn galadriels_dismissal_creature_phases_in_at_its_controllers_untap() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, resolve_top, spend_colorless},
    };
    use managym::{agent::action::Action, flow::turn::StepKind, state::game_object::Target};

    let mut s = five_color_setup(&["Galadriel's Dismissal", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Galadriel's Dismissal");
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().is_phased_out(ogre));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(!s.game().is_phased_out(ogre));
}
