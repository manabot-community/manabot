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
