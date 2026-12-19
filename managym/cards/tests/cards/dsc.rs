use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{now, top_spell, zone_of},
    play::{cast_card, castable, choose, settle},
};
use managym::state::{
    game_object::{PlayerId, Target},
    zone::ZoneType,
};

#[test]
fn ancient_cellarspawn_reads_the_receipt_of_a_countered_improvise_spell() {
    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Herald of Anguish",
        "Sol Ring",
        "Counterspell",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let herald = force_new_card_in_hand(&mut s, 0, "Herald of Anguish");
    s.set_player_mana_pool(0, "BB");
    assert!(!castable(&mut s, herald));
    s.set_player_mana_pool(0, "3BB");
    cast_card(&mut s, herald);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let counterspell = force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.set_player_mana_pool(0, "UU");
    cast_card(&mut s, counterspell);
    assert!(s.choose_target(Target::StackSpell(now(&s, herald))));
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, herald)), Some(ZoneType::Graveyard));
    assert_eq!(s.life(1), 18);
}

#[test]
fn ancient_cellarspawn_counts_announced_x() {
    let mut s =
        five_color_unfunded_setup(&["Ancient Cellarspawn", "Whir of Invention", "Sol Ring"]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "UUU");
    cast_card(&mut s, whir);
    crate::support::play::choose_mode(&mut s, 1);
    choose(
        &mut s,
        |action| matches!(action, managym::agent::action::Action::WaterbendTap { permanent, .. } if *permanent == ring),
    );
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    assert_eq!(top_spell(&s).x, 1);
    crate::support::play::resolve_top(&mut s);
    assert_eq!(s.life(1), 19);
}

#[test]
fn ancient_cellarspawn_discounts_a_changeling_once() {
    use crate::support::play::castable_with_pool;
    let mut s = five_color_unfunded_setup(&["Ancient Cellarspawn", "Chameleon Colossus"]);
    let changeling = force_new_card_in_hand(&mut s, 0, "Chameleon Colossus");
    assert!(!castable_with_pool(&mut s, "1GG", changeling));
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    assert!(!castable_with_pool(&mut s, "GG", changeling));
    assert!(castable_with_pool(&mut s, "1GG", changeling));
}

#[test]
fn ancient_cellarspawn_reduces_its_controllers_kindred_spell_and_respects_tax_and_floor() {
    use crate::support::play::{castable_with_pool, resolve_top};

    for taxed in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Ancient Cellarspawn",
            "Nameless Inversion",
            "Infernal Grasp",
            "Thalia, Guardian of Thraben",
        ]);
        let source = s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
        let inversion = force_new_card_in_hand(&mut s, 0, "Nameless Inversion");
        let unlisted = force_new_card_in_hand(&mut s, 0, "Infernal Grasp");
        assert!(!castable_with_pool(&mut s, "", inversion));
        assert!(!castable_with_pool(&mut s, "B", unlisted));

        let mut opponent_cast = s.clone();
        let opposing = force_new_card_in_hand(&mut opponent_cast, 1, "Nameless Inversion");
        opponent_cast.set_player_mana_pool(1, "B");
        opponent_cast.pass_priority();
        assert!(!castable(&mut opponent_cast, opposing));
        opponent_cast.set_player_mana_pool(1, "1B");
        assert!(castable(&mut opponent_cast, opposing));

        if taxed {
            s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
            assert!(!castable_with_pool(&mut s, "B", inversion));
        }
        assert!(castable_with_pool(
            &mut s,
            if taxed { "1B" } else { "B" },
            inversion
        ));
        cast_card(&mut s, inversion);
        assert!(s.choose_target(Target::Permanent(source)));
        if !taxed {
            assert!(s.choose_target(Target::Player(PlayerId(1))));
            resolve_top(&mut s);
        }
        assert_eq!(s.game().state.stack_objects.len(), 1);
        assert_eq!(top_spell(&s).spent.total(), if taxed { 2 } else { 1 });
        s.assert_life(1, if taxed { 20 } else { 19 });
        settle(&mut s);
    }
}

#[test]
fn ancient_cellarspawn_reads_the_cast_face_and_locks_the_discount_before_payment() {
    use crate::support::{
        inspect::card_of,
        play::{activate, castable_with_pool, choose_mode, pay_rest, select_card},
    };
    use managym::{
        agent::action::Action,
        state::{card::SpellProfile, mana::Color},
    };

    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Food Chain",
        "Gollum, Silent Slinker",
        "Thalia, Guardian of Thraben",
    ]);
    let cellarspawn = s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let source = card_of(&s, cellarspawn);
    let gollum = force_new_card_in_hand(&mut s, 0, "Gollum, Silent Slinker");
    assert!(castable_with_pool(&mut s, "2B", gollum));
    s.set_player_mana_pool(0, "");
    assert!(!castable(&mut s, gollum));
    s.set_player_mana_pool(0, "B");
    assert!(castable(&mut s, gollum));
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Adventure, .. } if *object == gollum
        )));

    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Front, .. } if *object == gollum
        )));
    let mut taxed = s.clone();
    taxed.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    assert!(!castable_with_pool(&mut taxed, "B", gollum));
    assert!(castable_with_pool(&mut taxed, "1B", gollum));

    let chain = s.force_permanent_on_battlefield(0, "Food Chain");
    s.set_player_mana_pool(0, "");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(&mut s, |action| {
        matches!(action,
            Action::CastSpell { object, profile: SpellProfile::Front, .. } if *object == gollum
        )
    });
    activate(&mut s, chain, 0);
    select_card(&mut s, source);
    choose_mode(&mut s, Color::Black as usize);
    pay_rest(&mut s);
    assert_eq!(zone_of(&s, now(&s, source)), Some(ZoneType::Exile));
    assert_eq!(top_spell(&s).spent.total(), 3);
    assert_eq!(s.game().state.stack_objects.len(), 1);
}

#[test]
fn ancient_cellarspawn_retains_the_first_cast_receipt_after_the_card_is_recast() {
    use crate::support::{
        game::move_card,
        play::{choose_mode, resolve_top},
    };

    let mut s = five_color_unfunded_setup(&[
        "Ancient Cellarspawn",
        "Whir of Invention",
        "Glider Staff",
        "Counterspell",
        "Thalia, Guardian of Thraben",
    ]);
    s.force_permanent_on_battlefield(0, "Ancient Cellarspawn");
    let staff = s.force_permanent_on_battlefield(0, "Glider Staff");
    let whir = force_new_card_in_hand(&mut s, 0, "Whir of Invention");
    s.set_player_mana_pool(0, "3UUU");
    cast_card(&mut s, whir);
    choose_mode(&mut s, 4);
    assert!(s.choose_waterbend_tap(staff));
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    let first = now(&s, whir);
    assert_eq!(s.game().state[first].mana_value_with_x(top_spell(&s).x), 7);
    assert_eq!(top_spell(&s).spent.total(), 6);

    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.set_player_mana_pool(1, "UU");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(first)));
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, now(&s, whir)), Some(ZoneType::Graveyard));
    assert_eq!(s.game().state.stack_objects.len(), 1);

    // Construct the recovery and tax position with the first trigger still pending.
    let recovered = move_card(&mut s, whir, ZoneType::Hand);
    s.force_permanent_on_battlefield(1, "Thalia, Guardian of Thraben");
    s.set_player_mana_pool(0, "2UUU");
    cast_card(&mut s, recovered);
    choose_mode(&mut s, 1);
    let second = now(&s, recovered);
    assert_ne!(first, second);
    assert_eq!(s.game().state[second].mana_value_with_x(top_spell(&s).x), 4);
    assert_eq!(top_spell(&s).spent.total(), 5);
    assert_eq!(s.game().state.stack_objects.len(), 2);
    settle(&mut s);
    s.assert_life(1, 19);
}

#[test]
fn metamorphosis_fanatic_miracle_casts_for_one_black_and_reanimates_with_lifelink() {
    use crate::support::{
        game::{pin_top, plant_in_graveyard},
        inspect::{counters_of, keywords, offered_targets, permanent_of},
        play::{cast_owned, resolve_top, select_card},
    };
    use managym::{
        agent::action::ActionType,
        state::{card::Keyword, permanent::CounterKind},
    };

    let fanatic = "Metamorphosis Fanatic";
    let mut s = five_color_unfunded_setup(&[fanatic, "Divination", "Gray Ogre"]);
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Gray Ogre");
    let top = pin_top(&mut s, &[fanatic, fanatic]);
    s.set_player_mana_pool(0, "UCC");
    cast_owned(&mut s, "Divination");
    resolve_top(&mut s);
    assert!(s.take_action_by_type(ActionType::PayCost));
    s.set_player_mana_pool(0, "BC");
    resolve_top(&mut s);
    select_card(&mut s, top[0]);
    assert_eq!(zone_of(&s, now(&s, top[1])), Some(ZoneType::Hand));
    assert_eq!(
        s.game().state.players[0].mana_pool.mana.iter().sum::<u8>(),
        0
    );
    resolve_top(&mut s);
    assert_eq!(offered_targets(&s), [Target::GraveyardCard(ogre)]);
    assert!(s.choose_target(Target::GraveyardCard(ogre)));
    settle(&mut s);
    let returned = permanent_of(&s, ogre).unwrap();
    assert_eq!(counters_of(&s, returned, CounterKind::Lifelink), 1);
    assert!(keywords(&s, returned).has(Keyword::Lifelink));
    assert!(keywords(&s, permanent_of(&s, top[0]).unwrap()).has(Keyword::Lifelink));
}
