use crate::support::{
    game::{
        clear_summoning_sickness, enter_battlefield, five_color_setup, move_card, until_end_of_turn,
    },
    inspect::{card_of, counters, hand, permanent_named, permanent_of},
    play::{
        attack_with, cast, cast_clone_as, choose_mode, copy_creature_spell, resolve_top, settle,
        spend_colorless,
    },
};
use managym::{
    flow::turn::StepKind,
    state::{effect::Modification, zone::ZoneType},
};

const RABBIT: &str = "Jacked Rabbit";

#[test]
fn jacked_rabbit_ravenous_checks_x_even_when_counters_double_or_it_leaves() {
    for (x, double, leaves) in [
        (4, false, false),
        (4, true, false),
        (5, false, false),
        (5, false, true),
    ] {
        let mut s = five_color_setup(&[RABBIT, "Doubling Season"]);
        if double {
            s.force_permanent_on_battlefield(0, "Doubling Season");
        }
        cast(&mut s, RABBIT);
        choose_mode(&mut s, x);
        spend_colorless(&mut s);
        let before = hand(&s, 0).len();
        resolve_top(&mut s);
        let rabbit = permanent_named(&s, RABBIT);
        assert_eq!(counters(&s, rabbit), x as i32 * if double { 2 } else { 1 });
        assert_eq!(s.game().state.stack_objects.len(), usize::from(x >= 5));
        if leaves {
            let card = card_of(&s, rabbit);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(hand(&s, 0).len(), before + usize::from(x >= 5));
    }
}

#[test]
fn jacked_rabbit_only_spell_copies_keep_x() {
    let mut s = five_color_setup(&[RABBIT, "Clone", "Choreographed Sparks"]);
    let spell = cast(&mut s, RABBIT);
    choose_mode(&mut s, 5);
    spend_colorless(&mut s);
    copy_creature_spell(&mut s, spell);
    let before = hand(&s, 0).len();
    settle(&mut s);
    let rabbits = s.battlefield_permanents_named(0, RABBIT);
    assert_eq!(rabbits.len(), 2);
    for &id in &rabbits {
        assert_eq!(counters(&s, id), 5);
    }
    assert_eq!(hand(&s, 0).len(), before + 2);
    let clone = cast_clone_as(&mut s, rabbits[0]);
    assert_eq!(counters(&s, permanent_of(&s, clone).unwrap()), 0);
    let before = hand(&s, 0).len();
    let uncast = enter_battlefield(&mut s, RABBIT);
    settle(&mut s);
    assert_eq!(counters(&s, uncast), 0);
    assert_eq!(hand(&s, 0).len(), before);
}

#[test]
fn jacked_rabbit_attack_uses_current_or_last_known_power() {
    for (power, leaves, tokens) in [(2, false, 5), (2, true, 5), (-4, false, 0)] {
        let mut s = five_color_setup(&[RABBIT]);
        cast(&mut s, RABBIT);
        choose_mode(&mut s, 2);
        spend_colorless(&mut s);
        settle(&mut s);
        let rabbit = permanent_named(&s, RABBIT);
        clear_summoning_sickness(&mut s, rabbit);
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, rabbit);
        until_end_of_turn(
            &mut s,
            rabbit,
            Modification::ModifyPt {
                power,
                toughness: 0,
            },
        );
        if leaves {
            let card = card_of(&s, rabbit);
            move_card(&mut s, card, ZoneType::Graveyard);
        }
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(0, "Rabbit Token").len(),
            tokens
        );
    }
}

/// Hazel's Brewmaster: exiled creature cards lend their activated abilities
/// to Foods, and a lone illegal target fizzles the Food too.
mod hazels_brewmaster {
    use crate::support::{
        game::{five_color_setup, move_card, plant_in_graveyard},
        play::{enter_and_settle, enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};

    #[test]
    fn foods_gain_activated_abilities_of_creatures_exiled_with_it() {
        let mut s = five_color_setup(&["Hazel's Brewmaster", "Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 1, "Shivan Dragon");
        enter_until_target(&mut s, "Hazel's Brewmaster");
        assert!(s.choose_target(Target::GraveyardCard(dragon)));
        settle(&mut s);
        let food = s.battlefield_permanents_named(0, "Food Token");
        assert_eq!(food.len(), 1);
        // Food's own sacrifice ability plus Shivan Dragon's firebreathing.
        assert_eq!(
            s.game().characteristics(food[0]).activated_abilities.len(),
            2
        );
    }

    /// Ruling 2024-07-26: Foods gain activated abilities only, not keywords
    /// or triggered abilities.
    #[test]
    fn the_grant_covers_activated_abilities_only() {
        use crate::support::inspect::keywords;
        use managym::state::card::Keyword;
        let mut s = five_color_setup(&["Hazel's Brewmaster", "Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 1, "Shivan Dragon");
        enter_until_target(&mut s, "Hazel's Brewmaster");
        assert!(s.choose_target(Target::GraveyardCard(dragon)));
        settle(&mut s);
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        assert!(!keywords(&s, food).has(Keyword::Flying));
        assert!(s
            .game()
            .characteristics(food)
            .triggered_abilities
            .is_empty());
    }

    /// Ruling 2024-07-26: a creature with triggered and static abilities
    /// lends the Food nothing, so only the Food's own ability remains.
    #[test]
    fn exiling_a_creature_without_activated_abilities_grants_nothing() {
        use crate::support::inspect::keywords;
        use managym::state::card::Keyword;
        const ELAS: &str = "Elas il-Kor, Sadistic Pilgrim";
        let mut s = five_color_setup(&["Hazel's Brewmaster", ELAS]);
        let elas = plant_in_graveyard(&mut s, 1, ELAS);
        enter_until_target(&mut s, "Hazel's Brewmaster");
        assert!(s.choose_target(Target::GraveyardCard(elas)));
        settle(&mut s);
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        let characteristics = s.game().characteristics(food);
        assert_eq!(characteristics.activated_abilities.len(), 1);
        assert!(characteristics.triggered_abilities.is_empty());
        assert!(!keywords(&s, food).has(Keyword::Deathtouch));
    }

    /// Ruling 2024-07-26: a granted ability is the Food's own, so activating
    /// it puts an ability from the Food on the stack.
    #[test]
    fn a_granted_ability_is_activated_as_the_foods_own() {
        use crate::support::play::activate;
        use managym::state::stack_object::StackObject;
        let mut s = five_color_setup(&["Hazel's Brewmaster", "Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 1, "Shivan Dragon");
        enter_until_target(&mut s, "Hazel's Brewmaster");
        assert!(s.choose_target(Target::GraveyardCard(dragon)));
        settle(&mut s);
        let food = s.battlefield_permanents_named(0, "Food Token")[0];
        s.set_player_mana_pool(0, "R");
        activate(&mut s, food, 1);
        let object = s.game().state.permanents[food].as_ref().unwrap().object;
        let top = s
            .game()
            .state
            .stack_objects
            .last()
            .expect("ability stacked");
        assert!(
            matches!(top, StackObject::ActivatedAbility(a)
                if a.source_object == object && a.ability_index == 1),
            "{top:?}"
        );
    }

    /// Ruling 2024-11-08: an illegal chosen target means the ability does
    /// not resolve and no Food is created.
    #[test]
    fn an_illegal_target_makes_no_food() {
        let mut s = five_color_setup(&["Hazel's Brewmaster", "Shivan Dragon"]);
        let dragon = plant_in_graveyard(&mut s, 1, "Shivan Dragon");
        enter_until_target(&mut s, "Hazel's Brewmaster");
        assert!(s.choose_target(Target::GraveyardCard(dragon)));
        move_card(&mut s, dragon, ZoneType::Exile);
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Food Token").is_empty());
    }

    #[test]
    fn no_target_still_makes_a_plain_food() {
        let mut s = five_color_setup(&["Hazel's Brewmaster"]);
        enter_and_settle(&mut s, "Hazel's Brewmaster");
        let food = s.battlefield_permanents_named(0, "Food Token");
        assert_eq!(food.len(), 1);
        assert_eq!(
            s.game().characteristics(food[0]).activated_abilities.len(),
            1
        );
    }
}
