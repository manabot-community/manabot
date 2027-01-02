//! Tests for cards filed in `src/clb.rs`, in card order.

use crate::support::game::planeswalker_with_loyalty;
use crate::support::{
    game::{five_color_unfunded_setup, force_new_card_in_hand},
    inspect::{card_of, offer_labels, permanent_named, tapped, top_spell, zone_of},
    play::{cast_card, choose, settle, tap_for_mana},
};
use managym::{
    agent::action::Action,
    flow::turn::StepKind,
    state::{
        card::Keyword,
        game_object::PlayerId,
        mana::{Color, SpendEffect},
        player::ManaPayment,
        zone::ZoneType,
    },
};

#[test]
fn carnelian_orb_gives_haste_only_to_a_dragon_its_mana_paid_for() {
    for auto in [false, true] {
        // Six mana for Shivan Dragon from the Orb and five Mountains: the
        // payment has no choice in it, so both settings spend the Orb's mana.
        let mut s = five_color_unfunded_setup(&[
            "Carnelian Orb of Dragonkind",
            "Shivan Dragon",
            "Gray Ogre",
        ]);
        let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
        for _ in 0..5 {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        if auto {
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        let dragon = force_new_card_in_hand(&mut s, 0, "Shivan Dragon");
        cast_card(&mut s, dragon);
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), 6, "auto={auto}");
        let from_orb: Vec<_> = spell
            .spent
            .mana()
            .iter()
            .filter(|unit| unit.source.unwrap().object == card_of(&s, orb))
            .collect();
        let [unit] = from_orb[..] else {
            panic!("one unit came from the Orb, auto={auto}")
        };
        assert_eq!(unit.color, Color::Red as u8);
        assert!(matches!(
            unit.effect,
            Some(SpendEffect::SpellGainsKeyword {
                keyword: Keyword::Haste,
                ..
            })
        ));
        // The spell has haste on the stack, and the Dragon keeps it this turn.
        assert!(spell.spent.keywords_gained().has(Keyword::Haste));
        let context = s.game().decision_context(PlayerId(0)).unwrap();
        assert!(
            context
                .pending
                .iter()
                .any(|line| line.contains("it gains haste until end of turn")),
            "{:?}",
            context.pending
        );
        settle(&mut s);
        let dragon = permanent_named(&s, "Shivan Dragon");
        assert!(s
            .game()
            .characteristics(dragon)
            .keywords
            .has(Keyword::Haste));

        // The same forced payment for a non-Dragon: the unit is spent, its
        // rider does not apply, and nothing gains haste.
        let mut s = five_color_unfunded_setup(&["Carnelian Orb of Dragonkind", "Gray Ogre"]);
        let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
        for _ in 0..2 {
            s.force_permanent_on_battlefield(0, "Mountain");
        }
        if auto {
            s.game_mut().mana_payment[0] = ManaPayment::Auto;
        }
        let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        cast_card(&mut s, ogre);
        let spell = top_spell(&s);
        assert!(tapped(&s, orb));
        assert_eq!(spell.spent.total(), 3);
        assert!(spell.spent.mana().iter().all(|unit| unit.effect.is_none()));
        settle(&mut s);
        let ogre = permanent_named(&s, "Gray Ogre");
        assert!(!s.game().characteristics(ogre).keywords.has(Keyword::Haste));
    }
}

#[test]
fn carnelian_orb_mana_floated_first_is_a_distinct_unit_the_player_may_keep() {
    // Tapped at priority, the Orb's unit waits in the pool with its rider.
    let mut s =
        five_color_unfunded_setup(&["Carnelian Orb of Dragonkind", "Shivan Dragon", "Gray Ogre"]);
    let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
    let mountains: Vec<_> = (0..3)
        .map(|_| s.force_permanent_on_battlefield(0, "Mountain"))
        .collect();
    s.allow_priority_floats();
    tap_for_mana(&mut s, orb);
    assert!(tapped(&s, orb));
    // A Mountain's unit floats beside it.
    tap_for_mana(&mut s, mountains[0]);

    // Gray Ogre costs three and four red are available. The Orb's floating
    // unit could pay any pip the other Mountains' mana pays, with its rider
    // kept or spent, so their mana is not committed as it is made: which red
    // units pay is the player's choice at spending, and the Orb's is its own
    // class.
    let ogre = force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    cast_card(&mut s, ogre);
    tap_for_mana(&mut s, mountains[1]);
    let last = mountains[2];
    choose(
        &mut s,
        |a| matches!(a, Action::TapForMana { permanent, .. } if *permanent == last),
    );
    // The spell is on the stack from its announcement (CR 601.2a); spend
    // until it is cast (CR 601.2i).
    while s.game().state.turn.casts.this_turn[0].is_empty() {
        let labels = offer_labels(&s);
        assert!(
            labels.iter().any(|label| label.contains("haste")),
            "{labels:?}"
        );
        let plain = labels
            .iter()
            .position(|label| label.starts_with("Spend") && !label.contains("haste"))
            .unwrap_or_else(|| panic!("an ordinary red unit is offered: {labels:?}"));
        s.step_action(plain);
    }
    let spell = top_spell(&s);
    assert_eq!(spell.spent.total(), 3);
    assert!(spell
        .spent
        .mana()
        .iter()
        .all(|unit| unit.source.unwrap().object != card_of(&s, orb)));
    assert_eq!(s.game().state.players[0].mana_pool.total(), 1);
    settle(&mut s);
    let ogre = permanent_named(&s, "Gray Ogre");
    assert!(!s.game().characteristics(ogre).keywords.has(Keyword::Haste));
}

/// Floated beside ordinary red, the Orb's unit is the automatic payer's
/// first choice for a Dragon, which its rider gives haste, and its last for
/// any other spell, which would waste the rider.
#[test]
fn automatic_payment_spends_the_orbs_unit_first_on_a_dragon_and_last_otherwise() {
    for (name, cost, on_receipt) in [("Shivan Dragon", 6, true), ("Gray Ogre", 3, false)] {
        let mut s = five_color_unfunded_setup(&[
            "Carnelian Orb of Dragonkind",
            "Shivan Dragon",
            "Gray Ogre",
        ]);
        let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
        s.allow_priority_floats();
        tap_for_mana(&mut s, orb);
        // Exactly the spell's cost in ordinary red as well: one unit is left.
        s.game_mut().state.players[0].mana_pool.add(
            &managym::state::mana::Mana {
                mana: [0, 0, 0, cost, 0, 0],
                ..Default::default()
            },
            None,
        );
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let card = force_new_card_in_hand(&mut s, 0, name);
        cast_card(&mut s, card);
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), u16::from(cost), "{name}");
        let from_orb = spell.spent.mana().iter().any(|unit| {
            unit.source
                .is_some_and(|origin| origin.object == card_of(&s, orb))
        });
        assert_eq!(from_orb, on_receipt, "{name}");
        let left = &s.game().state.players[0].mana_pool;
        assert_eq!(left.total(), 1, "{name}");
        // The unit left is the Orb's own class unless the Dragon took it.
        assert_eq!(left.classes().is_empty(), on_receipt, "{name}");
    }
}

#[test]
fn carnelian_orb_haste_can_come_from_alternative_or_additional_payment() {
    use crate::support::game::move_to_hand;
    use managym::state::{
        ability::Condition,
        card::{AdditionalCost, AlternativeCost},
        mana::ManaCost,
    };

    for alternative in [false, true] {
        let mut s = five_color_unfunded_setup(&["Carnelian Orb of Dragonkind", "Shivan Dragon"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
        let dragon = move_to_hand(&mut s, "Shivan Dragon");
        if alternative {
            s.game_mut().state[dragon]
                .alternative_costs
                .push(AlternativeCost::pay_mana(
                    ManaCost::parse("{R}"),
                    Condition::YourTurn,
                ));
        } else {
            s.game_mut().state[dragon]
                .additional_costs
                .push(AdditionalCost::Kicker(
                    managym::state::ability::PaymentCost::Mana(ManaCost::parse("{R}")),
                ));
            s.set_player_mana_pool(0, "4RR");
        }
        cast_card(&mut s, dragon);
        if s.action_space().kind == managym::agent::action::ActionSpaceKind::PayOrNot {
            choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        }
        let spell = top_spell(&s);
        assert_eq!(spell.spent.total(), if alternative { 1 } else { 7 });
        assert!(tapped(&s, orb));
        settle(&mut s);
        let dragon = permanent_named(&s, "Shivan Dragon");
        assert!(crate::support::inspect::keywords(&s, dragon).has(Keyword::Haste));
        s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
        assert!(!crate::support::inspect::keywords(&s, dragon).has(Keyword::Haste));
    }
}

#[test]
fn carnelian_orb_does_not_give_haste_to_later_dragons() {
    use crate::support::game::{move_to_hand, until_end_of_turn};
    use managym::state::effect::Modification;

    let mut s = five_color_unfunded_setup(&[
        "Carnelian Orb of Dragonkind",
        "Gray Ogre",
        "Clone Legion",
        "Shivan Dragon",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let orb = s.force_permanent_on_battlefield(0, "Carnelian Orb of Dragonkind");
    s.force_permanent_on_battlefield(1, "Shivan Dragon");
    s.set_player_mana_pool(0, "2");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, ogre);
    assert!(tapped(&s, orb));
    settle(&mut s);
    let ogre = permanent_named(&s, "Gray Ogre");
    until_end_of_turn(
        &mut s,
        ogre,
        Modification::AddSubtypes(vec!["Dragon".into()]),
    );
    assert!(s.game().characteristics(ogre).has_subtype("Dragon"));
    assert!(!crate::support::inspect::keywords(&s, ogre).has(Keyword::Haste));

    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(0, "6UU");
    let legion = move_to_hand(&mut s, "Clone Legion");
    cast_card(&mut s, legion);
    assert!(s.choose_target(managym::state::game_object::Target::Player(PlayerId(1))));
    assert!(tapped(&s, orb));
    assert!(!top_spell(&s).spent.keywords_gained().has(Keyword::Haste));
    settle(&mut s);
    let [dragon] = s.battlefield_permanents_named(0, "Shivan Dragon")[..] else {
        panic!("Clone Legion copies the opponent's Dragon");
    };
    assert!(!crate::support::inspect::keywords(&s, dragon).has(Keyword::Haste));
}

mod ancient_copper_dragon {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        play::{attack_with, resolve_everything},
    };
    use managym::flow::turn::StepKind;

    const DRAGON: &str = "Ancient Copper Dragon";

    /// CR 706.2: the d20 result (1..=20) is the number of Treasures created,
    /// and the same seed rolls the same result.
    #[test]
    fn combat_damage_to_a_player_rolls_a_d20_for_that_many_treasures() {
        let mut counts = Vec::new();
        for _ in 0..2 {
            let mut s = five_color_setup(&[DRAGON]);
            let dragon = s.force_permanent_on_battlefield(0, DRAGON);
            clear_summoning_sickness(&mut s, dragon);
            s.advance_to_active_step(0, StepKind::DeclareAttackers);
            attack_with(&mut s, dragon);
            resolve_everything(&mut s);
            s.advance_to_active_step(0, StepKind::Main);
            counts.push(s.battlefield_permanents_named(0, "Treasure Token").len());
        }
        assert!((1..=20).contains(&counts[0]), "rolled {}", counts[0]);
        assert_eq!(counts[0], counts[1]);
    }
}

/// CR 122.1 and 602.2b: coin counters enter with the artifact and removing
/// one is part of the activation cost.
#[test]
fn nobles_purse_enters_tapped_with_three_coins_and_spends_one() {
    use crate::support::{inspect::counters_of, play::activate};
    use managym::state::permanent::CounterKind;

    let mut s = five_color_unfunded_setup(&["Noble's Purse"]);
    let card = force_new_card_in_hand(&mut s, 0, "Noble's Purse");
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, card);
    settle(&mut s);
    let purse = permanent_named(&s, "Noble's Purse");
    assert!(tapped(&s, purse));
    assert_eq!(counters_of(&s, purse, CounterKind::Coin), 3);
    s.game_mut().state.permanents[purse]
        .as_mut()
        .unwrap()
        .tapped = false;
    activate(&mut s, purse, 0);
    assert!(tapped(&s, purse));
    assert_eq!(counters_of(&s, purse, CounterKind::Coin), 2);
    settle(&mut s);
    permanent_named(&s, "Treasure Token");
}

/// Patron of the Arts makes a Treasure when it enters and again when it dies.
#[test]
fn patron_of_the_arts_makes_a_treasure_on_entering_and_dying() {
    use crate::support::{
        game::five_color_setup,
        play::{enter_and_settle, move_and_settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Patron of the Arts"]);
    let patron = enter_and_settle(&mut s, "Patron of the Arts");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
    let card = crate::support::inspect::now(&s, patron);
    move_and_settle(&mut s, card, ZoneType::Graveyard);
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
}

#[test]
fn young_blue_dragon_sand_augury_scrys_then_draws() {
    use crate::support::{
        game::{five_color_setup, move_to_hand},
        inspect::zone_of,
        play::{cast_profile, castable, pay_rest, settle},
    };
    use managym::state::{card::SpellProfile, zone::ZoneType};

    let mut s = five_color_setup(&["Young Blue Dragon", "Island"]);
    let card = move_to_hand(&mut s, "Young Blue Dragon");
    let hand = s.zone_size(0, ZoneType::Hand);
    cast_profile(&mut s, card, SpellProfile::Adventure);
    pay_rest(&mut s);
    settle(&mut s);
    // The Adventure left the hand and drew one card.
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert!(castable(&mut s, card));
}

/// Gut, True Soul Zealot: sacrificing on attack makes a tapped-and-attacking Skeleton.
mod gut_true_soul_zealot {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup},
        inspect::tapped,
        play::{attack_with, choose, pass_until, settle},
    };
    use managym::agent::action::{Action, ActionSpaceKind};

    #[test]
    fn sacrificing_another_creature_creates_an_attacking_skeleton() {
        let mut s = five_color_setup(&["Gut, True Soul Zealot", "Gray Ogre"]);
        let gut = s.force_permanent_on_battlefield(0, "Gut, True Soul Zealot");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, gut);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, gut);
        for _ in 0..6 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());
        let skeleton = s.battlefield_permanents_named(0, "Skeleton Token");
        assert_eq!(skeleton.len(), 1);
        assert!(tapped(&s, skeleton[0]));
        assert_eq!(s.game().characteristics(skeleton[0]).pt(), (4, 1));
    }

    /// Ruling a2d5c16554f4: if Gut somehow becomes an artifact, it may be
    /// sacrificed to its own ability (CR 701.21). Stone by Sunlight makes Gut an
    /// artifact creature, and with no other creature or artifact Gut is the
    /// only sacrifice offered.
    #[test]
    fn an_artifact_gut_may_sacrifice_itself() {
        use crate::support::play::{cast, choose_mode, spend_colorless};
        use managym::state::target::Target;

        let mut s = five_color_setup(&["Gut, True Soul Zealot", "Stone by Sunlight"]);
        let gut = s.force_permanent_on_battlefield(0, "Gut, True Soul Zealot");
        clear_summoning_sickness(&mut s, gut);
        cast(&mut s, "Stone by Sunlight");
        choose_mode(&mut s, 1);
        assert!(s.choose_target(Target::Permanent(gut)));
        spend_colorless(&mut s);
        settle(&mut s);
        assert!(s.game().characteristics(gut).types.is_artifact());
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, gut);
        for _ in 0..6 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert!(s
            .battlefield_permanents_named(0, "Gut, True Soul Zealot")
            .is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Skeleton Token").len(), 1);
    }

    /// Rulings 8e5f096ca141 and 96f3c35b3a58: an attack tax (Dáin) only
    /// applies when attackers are declared, so the Skeleton enters attacking
    /// for free, and Gut's controller chooses the player or planeswalker it
    /// attacks (CR 508.4).
    #[test]
    fn the_skeleton_skips_the_attack_tax_and_chooses_its_defender() {
        use crate::support::{game::set_counters, inspect::offered_targets};
        use managym::{
            flow::{combat::AttackTarget, turn::StepKind},
            state::{
                game_object::{PlayerId, Target},
                permanent::CounterKind,
            },
        };

        let mut s = five_color_setup(&[
            "Gut, True Soul Zealot",
            "Gray Ogre",
            "Dáin, Lord of the Iron Hills",
            "Ajani Resolute",
            "Plains",
        ]);
        let gut = s.force_permanent_on_battlefield(0, "Gut, True Soul Zealot");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, gut);
        s.force_permanent_on_battlefield(1, "Dáin, Lord of the Iron Hills");
        s.game_mut().state.players[1].enduring_story = true;
        let lands = [
            s.force_permanent_on_battlefield(0, "Plains"),
            s.force_permanent_on_battlefield(0, "Plains"),
        ];
        let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
        set_counters(&mut s, walker, CounterKind::Loyalty, 4);
        let walker_object = s.game().permanent_object(walker).unwrap();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with(&mut s, gut);
        if s.action_space().kind == ActionSpaceKind::PayOrNot {
            s.step_action(0);
        }
        for _ in 0..6 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        let offered = offered_targets(&s);
        assert!(offered.contains(&Target::Player(PlayerId(1))));
        assert!(offered.contains(&Target::Permanent(walker)));
        assert!(s.choose_target(Target::Permanent(walker)));
        let skeleton = s.battlefield_permanents_named(0, "Skeleton Token")[0];
        assert_eq!(
            s.game().state.combat.as_ref().unwrap().defender(skeleton),
            Some(AttackTarget::Permanent(walker_object))
        );
        let tapped_lands = lands.iter().filter(|&&l| tapped(&s, l)).count();
        assert_eq!(tapped_lands, 1, "only Gut's declaration paid the tax");
    }

    /// Gut need not attack, and a Skeleton put onto the battlefield attacking
    /// was never declared, so "whenever you attack" does not trigger again.
    #[test]
    fn gut_stays_home_and_the_skeleton_is_not_a_declared_attacker() {
        let mut s = five_color_setup(&["Gut, True Soul Zealot", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Gut, True Soul Zealot");
        let attacker = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.force_permanent_on_battlefield(0, "Gray Ogre");
        clear_summoning_sickness(&mut s, attacker);
        pass_until(&mut s, ActionSpaceKind::DeclareAttacker);
        attack_with(&mut s, attacker);
        for _ in 0..6 {
            if s.action_space().kind != ActionSpaceKind::Priority {
                break;
            }
            s.pass_priority();
        }
        assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert!(s.game().state.stack_objects.is_empty());
        assert_eq!(s.battlefield_permanents_named(0, "Skeleton Token").len(), 1);
    }
}

mod displacer_kitten {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose, settle},
    };
    use managym::{agent::action::Action, state::game_object::Target};

    /// Casting a noncreature spell blinks a nonland permanent you control:
    /// the Etali-style ETB of a flickered Portable Hole style creature
    /// triggers again.
    #[test]
    fn noncreature_spell_blinks_a_nonland_permanent() {
        let mut s =
            five_color_setup(&["Displacer Kitten", "Lightning Bolt", "Gray Ogre", "Forest"]);
        s.force_permanent_on_battlefield(0, "Displacer Kitten");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        s.game_mut().state.permanents[ogre].as_mut().unwrap().damage = 0;
        let old_object = s.game().state.permanents[ogre].as_ref().unwrap().object;
        s.set_player_mana_pool(0, "R");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(managym::state::game_object::PlayerId(1))));
        choose(
            &mut s,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == ogre),
        );
        settle(&mut s);
        let ogres = s.battlefield_permanents_named(0, "Gray Ogre");
        assert_eq!(ogres.len(), 1);
        assert_ne!(
            s.game().state.permanents[ogres[0]].as_ref().unwrap().object,
            old_object
        );
    }
}

/// Delayed Blast Fireball deals 2 damage from hand and 5 instead when cast
/// from exile (here after foretelling it on an earlier turn); the damage hits
/// each opponent and each creature they control, never the caster's own.
#[test]
fn delayed_blast_fireball_deals_five_only_when_cast_from_exile() {
    let mut s =
        five_color_unfunded_setup(&["Delayed Blast Fireball", "Gray Ogre", "Shivan Dragon"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let dragon = s.force_permanent_on_battlefield(1, "Shivan Dragon");
    let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let fireball = force_new_card_in_hand(&mut s, 0, "Delayed Blast Fireball");

    s.set_player_mana_pool(0, "1RR");
    cast_card(&mut s, fireball);
    settle(&mut s);
    assert_eq!(s.life(1), 18);
    assert_eq!(s.life(0), 20);
    assert!(s.game().state.permanents[ogre].is_none());
    assert!(s.game().state.permanents[dragon].is_some());
    assert!(s.game().state.permanents[mine].is_some());

    let foretold = force_new_card_in_hand(&mut s, 0, "Delayed Blast Fireball");
    s.set_player_mana_pool(0, "2");
    s.game_mut().scenario_refresh_priority().unwrap();
    choose(
        &mut s,
        |a| matches!(a, Action::Foretell { object, .. } if *object == foretold),
    );
    assert_eq!(zone_of(&s, foretold), Some(ZoneType::Exile));
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "4RR");
    cast_card(&mut s, foretold);
    settle(&mut s);
    assert_eq!(s.life(1), 13);
    assert_eq!(s.life(0), 20);
    assert!(s.game().state.permanents[dragon].is_none());
    assert!(s.game().state.permanents[mine].is_some());
}

/// "Cast from exile" is not "foretold": Delayed Blast Fireball impulse-exiled by
/// Light Up the Stage and cast for its ordinary mana cost still deals 5.
#[test]
fn delayed_blast_fireball_deals_five_when_cast_from_exile_without_foretell() {
    use crate::support::game::pin_library_top;
    let mut s =
        five_color_unfunded_setup(&["Light Up the Stage", "Delayed Blast Fireball", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let light = force_new_card_in_hand(&mut s, 0, "Light Up the Stage");
    let top = pin_library_top(&mut s, 0, &["Delayed Blast Fireball", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    cast_card(&mut s, light);
    settle(&mut s);
    assert_eq!(zone_of(&s, top[0]), Some(ZoneType::Exile));
    s.set_player_mana_pool(0, "1RR");
    cast_card(&mut s, top[0]);
    settle(&mut s);
    assert_eq!(s.life(1), 15);
    assert_eq!(s.life(0), 20);
    assert!(s.game().state.permanents[ogre].is_none());
}

const MINSC_BOO: &str = "Minsc & Boo, Timeless Heroes";

/// +1: three +1/+1 counters on a creature with trample or haste, never on
/// one with neither.
#[test]
fn minsc_and_boo_plus_one_pumps_only_tramplers_and_hasters() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters_of, offered_targets},
        play::activate,
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    let mut s = five_color_setup(&[MINSC_BOO, "Gray Ogre"]);
    let walker = planeswalker_with_loyalty(&mut s, MINSC_BOO, 3);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let boo = s.game_mut().create_token("token.boo", PlayerId(0)).unwrap();
    activate(&mut s, walker, 0);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Permanent(boo)));
    assert!(!offered.contains(&Target::Permanent(ogre)));
    assert!(s.choose_target(Target::Permanent(boo)));
    settle(&mut s);
    assert_eq!(counters_of(&s, boo, CounterKind::PlusOnePlusOne), 3);
}

/// Entering, and each upkeep, offers a Boo.
#[test]
fn minsc_and_boo_makes_boo_on_entering() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_top, spend_colorless},
    };
    let mut s = five_color_setup(&[MINSC_BOO]);
    cast(&mut s, MINSC_BOO);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    resolve_top(&mut s);
    choose(&mut s, |a| !matches!(a, Action::Decline { .. }));
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Boo").len(), 1);
}

/// −2: sacrifice a creature, then X damage where X is its power; a Hamster
/// also draws X cards, anything else draws none.
#[test]
fn minsc_and_boo_minus_two_deals_power_and_draws_only_for_a_hamster() {
    use crate::support::{
        game::five_color_setup,
        inspect::hand,
        play::{activate, resolve_top, select_card},
    };
    use managym::state::{game_object::Target, permanent::CounterKind};
    for (sacrifice_boo, power, draws) in [(false, 3, 0), (true, 4, 4)] {
        let mut s = five_color_setup(&[MINSC_BOO, "Hill Giant"]);
        let walker = planeswalker_with_loyalty(&mut s, MINSC_BOO, 3);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let boo = s.game_mut().create_token("token.boo", PlayerId(0)).unwrap();
        crate::support::game::set_counters(&mut s, boo, CounterKind::PlusOnePlusOne, 3);
        let victim = if sacrifice_boo { boo } else { giant };
        let before = hand(&s, 0).len();
        activate(&mut s, walker, 1);
        resolve_top(&mut s);
        let object = s.game().state.permanents[victim].as_ref().unwrap().object;
        select_card(&mut s, object);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 20 - power);
        assert_eq!(hand(&s, 0).len(), before + draws, "boo={sacrifice_boo}");
    }
}

/// Ruling 2022-06-10: if the reflexive trigger's target is illegal on
/// resolution, no damage is dealt and no cards are drawn.
#[test]
fn minsc_and_boo_reflexive_trigger_with_an_illegal_target_deals_nothing_and_draws_nothing() {
    use crate::support::{
        game::{five_color_setup, move_from_library, set_counters},
        inspect::hand,
        play::{activate, choose, resolve_top, select_card},
    };
    use managym::{
        agent::action::Action,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
            zone::ZoneType,
        },
    };
    let mut s = five_color_setup(&[MINSC_BOO, "Teferi's Protection"]);
    let walker = planeswalker_with_loyalty(&mut s, MINSC_BOO, 3);
    let boo = s.game_mut().create_token("token.boo", PlayerId(0)).unwrap();
    set_counters(&mut s, boo, CounterKind::PlusOnePlusOne, 3);
    let protection = move_from_library(&mut s, 1, "Teferi's Protection", ZoneType::Hand);
    s.game_mut().mana_payment = [managym::state::player::ManaPayment::Auto; 2];
    s.set_player_mana_pool(1, "2W");
    let before = hand(&s, 0).len();
    activate(&mut s, walker, 1);
    resolve_top(&mut s);
    let object = s.game().state.permanents[boo].as_ref().unwrap().object;
    select_card(&mut s, object);
    assert!(s.choose_target(Target::Player(PlayerId(1))));
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == protection),
    );
    settle(&mut s);
    s.assert_life(1, 20);
    assert_eq!(hand(&s, 0).len(), before, "no cards drawn");
}

#[test]
fn campfire_gains_life_or_exiles_itself_to_shuffle_only_your_graveyard() {
    use crate::support::{game::plant_in_graveyard, play::activate};

    let mut s = five_color_unfunded_setup(&["Campfire"]);
    let fire = s.force_permanent_on_battlefield(0, "Campfire");
    let card = card_of(&s, fire);
    let own = plant_in_graveyard(&mut s, 0, "Forest");
    let theirs = plant_in_graveyard(&mut s, 1, "Island");

    let mut life = s.clone();
    life.set_player_mana_pool(0, "1");
    activate(&mut life, fire, 0);
    settle(&mut life);
    life.assert_life(0, 22);
    assert!(tapped(&life, fire));
    assert_eq!(zone_of(&life, own), Some(ZoneType::Graveyard));

    s.set_player_mana_pool(0, "2");
    activate(&mut s, fire, 1);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, own), Some(ZoneType::Graveyard));
    settle(&mut s);
    assert_eq!(zone_of(&s, own), Some(ZoneType::Library));
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, theirs), Some(ZoneType::Graveyard));
}
