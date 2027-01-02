//! Tests for cards filed in `src/m10.rs`, in card order.
use crate::support::game::{
    clear_summoning_sickness, five_color_setup, force_new_card_in_hand, until_end_of_turn,
};
use crate::support::inspect::counters_of;
use crate::support::play::{cast_card, pass_until, settle, tap_for_mana};
use managym::agent::action::ActionSpaceKind;
use managym::flow::turn::StepKind;
use managym::state::effect::Modification;
use managym::state::game_object::{PlayerId, Target};
use managym::state::permanent::CounterKind;
use managym::state::player::ManaPayment;

/// Elvish Archdruid's mana ability counts the Elves its controller controls
/// as it is activated, itself included, and resolves at once (CR 605.3a).
/// Losing its other abilities keeps that mana ability (CR 605.1a) and ends
/// the lord bonus; losing the Elf type leaves nothing to count.
#[test]
fn elvish_archdruid_adds_green_for_each_elf_off_the_stack() {
    const GREEN: usize = 4;
    for (case, expected_green, token_pt) in [
        ("lord", 3, (2, 2)),
        ("nonmana abilities lost", 3, (1, 1)),
        ("no elf type", 2, (2, 2)),
    ] {
        let mut s = five_color_setup(&["Elvish Archdruid"]);
        s.allow_priority_floats();
        let druid = s.force_permanent_on_battlefield(0, "Elvish Archdruid");
        clear_summoning_sickness(&mut s, druid);
        let elves: Vec<_> = (0..2)
            .map(|_| {
                s.game_mut()
                    .create_token("token.elf_warrior_1_1_g", PlayerId(0))
                    .unwrap()
            })
            .collect();
        let opposing_elf = s
            .game_mut()
            .create_token("token.elf_warrior_1_1_g", PlayerId(1))
            .unwrap();
        match case {
            "nonmana abilities lost" => {
                until_end_of_turn(&mut s, druid, Modification::LoseNonManaAbilities)
            }
            "no elf type" => until_end_of_turn(
                &mut s,
                druid,
                Modification::SetCreatureTypes(vec!["Druid".into()]),
            ),
            _ => {}
        }
        assert_eq!(
            s.game().characteristics(elves[0]).pt(),
            token_pt,
            "{case}: lord bonus"
        );
        assert_eq!(s.game().characteristics(druid).pt(), (2, 2));
        assert_eq!(s.game().characteristics(opposing_elf).pt(), (1, 1));
        assert_eq!(
            s.game().characteristics(druid).activated_abilities.len(),
            1,
            "{case}: the mana ability stays"
        );
        s.set_player_mana_pool(0, "");
        s.game_mut().scenario_refresh_priority().unwrap();
        tap_for_mana(&mut s, druid);
        assert!(
            s.game().state.stack_objects.is_empty(),
            "{case}: off the stack"
        );
        assert_eq!(
            s.game().state.players[0].mana_pool.mana[GREEN],
            expected_green,
            "{case}: green added"
        );
    }
}

/// Mold Adder may grow when an opponent casts a blue or black spell: the
/// controller accepts or declines, a blue-black spell triggers it once, and a
/// red spell or its controller's own blue spell not at all.
#[test]
fn mold_adder_may_grow_when_an_opponent_casts_a_blue_or_black_spell() {
    let mut s = five_color_setup(&[
        "Mold Adder",
        "Consider",
        "Foggy Swamp Spirit Keeper",
        "Lightning Bolt",
        "Counterspell",
    ]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let adder = s.force_permanent_on_battlefield(0, "Mold Adder");
    let own = force_new_card_in_hand(&mut s, 0, "Consider");
    cast_card(&mut s, own);
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
    let consider = force_new_card_in_hand(&mut s, 1, "Consider");
    cast_card(&mut s, consider);
    pass_until(&mut s, ActionSpaceKind::Modal);
    let pending = s.game().clone();
    for accept in [false, true] {
        *s.game_mut() = pending.clone();
        crate::support::play::choose_mode(&mut s, usize::from(!accept));
        settle(&mut s);
        assert_eq!(
            counters_of(&s, adder, CounterKind::PlusOnePlusOne),
            i32::from(accept)
        );
    }
    let keeper = force_new_card_in_hand(&mut s, 1, "Foggy Swamp Spirit Keeper");
    cast_card(&mut s, keeper);
    assert_eq!(s.game().state.stack_objects.len(), 2, "one trigger");
    let mut countered = s.clone();
    countered.set_player_mana_pool(0, "UU");
    crate::counter_pending_spell(&mut countered, keeper, 0);
    assert_eq!(countered.game().state.stack_objects.len(), 1);
    pass_until(&mut countered, ActionSpaceKind::Modal);
    crate::support::play::choose_mode(&mut countered, 0);
    settle(&mut countered);
    assert_eq!(
        counters_of(&countered, adder, CounterKind::PlusOnePlusOne),
        2
    );
    pass_until(&mut s, ActionSpaceKind::Modal);
    crate::support::play::choose_mode(&mut s, 0);
    settle(&mut s);
    assert_eq!(counters_of(&s, adder, CounterKind::PlusOnePlusOne), 2);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    cast_card(&mut s, bolt);
    assert!(s.choose_target(Target::Player(PlayerId(0))));
    assert_eq!(s.game().state.stack_objects.len(), 1);
    settle(&mut s);
}

#[test]
fn foundations_spell_essence_scatter() {
    crate::check_counterspell("Essence Scatter", "Gray Ogre", "Sol Ring");
    crate::check_counterspell("Essence Scatter", "Solemn Simulacrum", "Sol Ring");
}

#[test]
fn cr_613_5_honor_of_the_pure_reads_the_layer_five_color() {
    use crate::support::game::{five_color_setup, until_end_of_turn};
    use managym::state::{
        effect::Modification,
        mana::{Color, Colors},
    };

    let mut s = five_color_setup(&["Honor of the Pure", "Diregraf Ghoul"]);
    s.force_permanent_on_battlefield(0, "Honor of the Pure");
    let knight = s.force_permanent_on_battlefield(0, "Diregraf Ghoul");
    for (color, pt) in [
        (Color::Black, (2, 2)),
        (Color::White, (3, 3)),
        (Color::Red, (2, 2)),
    ] {
        until_end_of_turn(
            &mut s,
            knight,
            Modification::SetColors(Colors::from_iter([color])),
        );
        assert_eq!(s.game().characteristics(knight).pt(), pt);
    }
}

#[test]
fn cr_613_6_act_of_treason_changes_control_and_grants_haste() {
    use crate::support::{
        game::{five_color_setup, force_new_card_in_hand},
        inspect::{card_of, keywords, permanent, permanent_of, tapped},
        play::{attack_with, cast, cast_card, settle, spend_colorless},
    };
    use managym::{
        flow::turn::StepKind,
        state::{card::Keyword, game_object::PlayerId},
    };

    let mut s = five_color_setup(&[
        "Act of Treason",
        "Gray Ogre",
        "Bear Cub",
        "Blanchwood Armor",
        "Basilisk Collar",
    ]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let cub = s.force_permanent_on_battlefield(0, "Bear Cub");
    let sword = s.force_permanent_on_battlefield(1, "Basilisk Collar");
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "4G");
    let aura = force_new_card_in_hand(&mut s, 1, "Blanchwood Armor");
    cast_card(&mut s, aura);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    let aura = permanent_of(&s, aura).unwrap();
    crate::support::play::activate(&mut s, sword, 0);
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    s.advance_to_active_step(0, StepKind::Main);
    // A legal target need not be tapped or controlled by an opponent.
    s.set_player_mana_pool(0, "2R");
    let mut own = s.clone();
    cast(&mut own, "Act of Treason");
    assert!(own.choose_target(Target::Permanent(cub)));
    spend_colorless(&mut own);
    settle(&mut own);
    assert!(keywords(&own, cub).has(Keyword::Haste));

    s.game_mut().state.permanents[ogre].as_mut().unwrap().tapped = true;
    cast(&mut s, "Act of Treason");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(0));
    for attachment in [aura, sword] {
        assert_eq!(permanent(&s, attachment).controller, PlayerId(1));
        assert_eq!(
            permanent(&s, attachment).attached_object(),
            Some(card_of(&s, ogre))
        );
    }
    assert!(!tapped(&s, ogre));
    assert!(keywords(&s, ogre).has(Keyword::Haste));
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ogre);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(permanent(&s, ogre).controller, PlayerId(1));
    assert!(!keywords(&s, ogre).has(Keyword::Haste));
}

/// CR 704.3: after Pyroclasm kills Elvish Archdruid, state-based actions
/// check again and the Elf it was holding at 3/3 dies with 2 damage.
/// Wildborn Preserver stands in for Nettle Sentinel.
#[test]
fn elvish_archdruid_dying_drops_a_damaged_elf_below_lethal() {
    use crate::support::play::{cast, spend_colorless};

    let mut s = five_color_setup(&["Elvish Archdruid", "Wildborn Preserver", "Pyroclasm"]);
    let druid = s.force_permanent_on_battlefield(0, "Elvish Archdruid");
    let elf = s.force_permanent_on_battlefield(0, "Wildborn Preserver");
    assert_eq!(s.game().characteristics(elf).pt(), (3, 3));
    cast(&mut s, "Pyroclasm");
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(s.game().state.permanents[druid].is_none());
    assert!(s.game().state.permanents[elf].is_none());
}

/// Divination draws its controller two cards.
#[test]
fn divination_draws_two_cards() {
    use crate::support::play::{cast, settle};
    let mut s = five_color_setup(&["Divination"]);
    cast(&mut s, "Divination");
    let hand = s.zone_size(0, managym::state::zone::ZoneType::Hand);
    settle(&mut s);
    assert_eq!(
        s.zone_size(0, managym::state::zone::ZoneType::Hand),
        hand + 2
    );
}

/// Runeclaw Bear is a vanilla 2/2.
#[test]
fn runeclaw_bear_is_a_vanilla_two_two() {
    crate::printed_creature_combat("Runeclaw Bear", 2, 2, &[]);
}

/// Goblin Chieftain has haste itself and gives other Goblin creatures its
/// controller controls +1/+1 and haste, later entrants included; it never
/// helps the opponent's Goblins or non-Goblins.
#[test]
fn goblin_chieftain_pumps_and_hastes_only_your_other_goblins() {
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Goblin Chieftain", "Gray Ogre"]);
    let chief = s.force_permanent_on_battlefield(0, "Goblin Chieftain");
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let mine = s
        .game_mut()
        .create_token("token.goblin_1_1_r", PlayerId(0))
        .unwrap();
    let theirs = s
        .game_mut()
        .create_token("token.goblin_1_1_r", PlayerId(1))
        .unwrap();
    let chars = |s: &crate::support::game::Scenario, id| s.game().characteristics(id);
    assert_eq!(chars(&s, chief).pt(), (2, 2));
    assert!(chars(&s, chief).keywords.has(Keyword::Haste));
    assert_eq!(chars(&s, mine).pt(), (2, 2));
    assert!(chars(&s, mine).keywords.has(Keyword::Haste));
    assert_eq!(chars(&s, theirs).pt(), (1, 1));
    assert!(!chars(&s, theirs).keywords.has(Keyword::Haste));
    assert_eq!(chars(&s, ogre).pt(), (2, 2));
    assert!(!chars(&s, ogre).keywords.has(Keyword::Haste));
}

#[test]
fn great_sable_stag_has_protection_from_blue_and_black_only() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::game_object::Target;

    let mut s = five_color_setup(&["Great Sable Stag", "Gray Ogre", "Fatal Push"]);
    let stag = s.force_permanent_on_battlefield(0, "Great Sable Stag");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let push = force_new_card_in_hand(&mut s, 1, "Fatal Push");
    s.pass_priority();
    cast_card(&mut s, push);
    assert!(!s.choose_target(Target::Permanent(stag)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    let _ = (cast, settle, spend_colorless);
}

/// Great Sable Stag can't be countered (CR 101.2): a Counterspell targeting it
/// resolves without effect and the Stag enters.
#[test]
fn great_sable_stag_survives_a_counterspell() {
    use crate::support::game::{five_color_setup, force_new_card_in_hand};
    use crate::support::inspect::{now, zone_of};
    use crate::support::play::{cast, cast_card, settle, spend_colorless};
    use managym::state::{game_object::Target, zone::ZoneType};

    let mut s = five_color_setup(&["Great Sable Stag", "Counterspell"]);
    let stag = cast(&mut s, "Great Sable Stag");
    spend_colorless(&mut s);
    let spell = match s.game().state.stack_objects.last().unwrap() {
        managym::state::stack_object::StackObject::Spell(spell) => spell.object,
        _ => panic!("a spell"),
    };
    s.pass_priority();
    let counter = force_new_card_in_hand(&mut s, 1, "Counterspell");
    cast_card(&mut s, counter);
    assert!(s.choose_target(Target::StackSpell(spell)));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(zone_of(&s, now(&s, stag)), Some(ZoneType::Battlefield));
}

mod harms_way {
    use super::*;
    use crate::support::inspect::permanent;
    use crate::support::play::{cast, select_card};

    const HARMS_WAY: &str = "Harm's Way";

    /// Player 0 bolts player 1 (Hill Giant is player 0's); player 1 answers
    /// with Harm's Way aimed at the Giant (`at_giant`) or player 0, naming
    /// the bolt as the source.
    fn bolted(
        at_giant: bool,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        bolted_then(at_giant, false)
    }

    /// As `bolted`; with `giant_leaves` the Giant returns to its owner's hand
    /// after Harm's Way resolves and before the bolt does.
    fn bolted_then(
        at_giant: bool,
        giant_leaves: bool,
    ) -> (
        crate::support::game::Scenario,
        managym::state::game_object::PermanentId,
    ) {
        let mut s = five_color_setup(&["Lightning Bolt", "Hill Giant", HARMS_WAY]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let bolt = cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(&mut s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        let aim = if at_giant {
            Target::Permanent(giant)
        } else {
            Target::Player(PlayerId(0))
        };
        assert!(s.choose_target(aim));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        select_card(&mut s, bolt);
        if giant_leaves {
            let giant_card = crate::support::inspect::card_of(&s, giant);
            crate::support::game::move_card(
                &mut s,
                giant_card,
                managym::state::zone::ZoneType::Hand,
            );
        }
        settle(&mut s);
        (s, giant)
    }

    /// CR 614.9: two of the bolt's three damage go to the chosen player.
    #[test]
    fn redirects_two_of_three_damage_to_any_player() {
        let (s, _) = bolted(false);
        s.assert_life(0, 18);
        s.assert_life(1, 19);
    }

    /// The destination may be a creature; the unredirected point stays.
    #[test]
    fn redirects_damage_to_a_creature() {
        let (s, giant) = bolted(true);
        assert_eq!(permanent(&s, giant).damage, 2);
        s.assert_life(0, 20);
        s.assert_life(1, 19);
    }

    /// Oracle: "you and/or permanents you control" — a bolt aimed at the
    /// caster's own creature has two of its damage redirected to a player.
    #[test]
    fn redirects_damage_dealt_to_a_permanent_you_control() {
        let mut s = five_color_setup(&["Lightning Bolt", "Hill Giant", HARMS_WAY]);
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        let bolt = cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Permanent(giant)));
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(&mut s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        select_card(&mut s, bolt);
        settle(&mut s);
        assert_eq!(permanent(&s, giant).damage, 1);
        s.assert_life(0, 18);
        s.assert_life(1, 20);
    }

    /// Ruling 2009-10-01: it can't redirect damage that's already been dealt.
    #[test]
    fn does_not_affect_damage_already_dealt() {
        let mut s = five_color_setup(&["Lightning Bolt", "Hill Giant", HARMS_WAY]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 17);
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(&mut s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Permanent(giant)));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        let giant_card = crate::support::inspect::card_of(&s, giant);
        select_card(&mut s, giant_card);
        settle(&mut s);
        s.assert_life(1, 17);
        assert_eq!(permanent(&s, giant).damage, 0);
    }

    /// Ruling 2009-10-01: the target isn't rechecked, but a destination that
    /// can't be dealt damage any more leaves the damage with its recipient.
    #[test]
    fn damage_goes_to_the_original_recipient_when_the_destination_left() {
        let (s, _) = bolted_then(true, true);
        s.assert_life(1, 17);
        s.assert_life(0, 20);
    }

    /// Player 0 casts Pyroclasm (2 damage to each creature) over `ogres` Gray
    /// Ogres player 1 controls; player 1 answers with Harm's Way naming it,
    /// redirecting to player 0. Stops at the first prompt after the source choice.
    fn pyroclasm_over(
        ogres: usize,
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::PermanentId>,
    ) {
        let mut s = five_color_setup(&["Pyroclasm", "Gray Ogre", HARMS_WAY]);
        let ogres = (0..ogres)
            .map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"))
            .collect();
        let pyroclasm = cast(&mut s, "Pyroclasm");
        shield_against(&mut s, pyroclasm, Target::Player(PlayerId(0)));
        (s, ogres)
    }

    fn shield_against(
        s: &mut crate::support::game::Scenario,
        pyroclasm: managym::state::game_object::ObjectId,
        destination: Target,
    ) {
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(s, card);
        assert!(s.choose_target(destination));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        select_card(s, pyroclasm);
    }

    /// CR 616.1 then 614.9. Choose between distinct destinations, divide
    /// the first shield, then divide only the damage still bound for Ogres.
    #[test]
    fn second_shield_uses_the_remaining_damage_in_recipient_order() {
        use crate::support::play::choose_mode;
        let mut s = five_color_setup(&["Pyroclasm", "Gray Ogre", "Hill Giant", HARMS_WAY]);
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let ogres = [(); 3].map(|_| s.force_permanent_on_battlefield(1, "Gray Ogre"));
        let pyroclasm = cast(&mut s, "Pyroclasm");
        shield_against(&mut s, pyroclasm, Target::Player(PlayerId(0)));
        shield_against(&mut s, pyroclasm, Target::Permanent(giant));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no replacement order".into(),
        );
        assert_eq!(modes(&s), vec![0, 1]);
        choose_mode(&mut s, 0);
        assert_eq!(modes(&s), vec![0, 1, 2]);
        choose_mode(&mut s, 1);
        choose_mode(&mut s, 1);
        // Remaining damage is 1, 1, 2. Protect the first and third Ogres.
        assert_eq!(modes(&s), vec![0, 1]);
        choose_mode(&mut s, 1);
        assert_eq!(modes(&s), vec![0, 1]);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(ogres.map(|id| permanent(&s, id).damage), [0, 1, 1]);
        s.assert_life(0, 18);
        assert!(s.game().state.permanents[giant].is_none());
    }

    fn modes(s: &crate::support::game::Scenario) -> Vec<usize> {
        use managym::agent::action::Action;
        assert_eq!(s.action_space().kind, ActionSpaceKind::Modal);
        s.action_space()
            .actions
            .iter()
            .map(|a| match a {
                Action::ChooseMode { mode, .. } => *mode,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    /// CR 614.9, 616.1: Pyroclasm deals 2 to each of two Ogres at once; the
    /// shield's 2 points are divided as its controller chooses, here 1 + 1.
    #[test]
    fn splits_the_shield_across_simultaneous_noncombat_damage() {
        use crate::support::play::choose_mode;
        let (mut s, ogres) = pyroclasm_over(2);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no allocation".into(),
        );
        assert_eq!(modes(&s), vec![0, 1, 2]);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert_eq!(permanent(&s, ogres[0]).damage, 1);
        assert_eq!(permanent(&s, ogres[1]).damage, 1);
        s.assert_life(0, 18);
        s.assert_life(1, 20);
    }

    /// All of the shield may go to one recipient; the other takes full damage.
    #[test]
    fn the_shield_may_cover_one_recipient_entirely() {
        use crate::support::play::choose_mode;
        for (first, survivor) in [(2, 0), (0, 1)] {
            let (mut s, ogres) = pyroclasm_over(2);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "no allocation".into(),
            );
            choose_mode(&mut s, first);
            settle(&mut s);
            assert_eq!(permanent(&s, ogres[survivor]).damage, 0);
            assert!(s.game().state.permanents[ogres[1 - survivor]].is_none());
            s.assert_life(0, 18);
        }
    }

    /// With three recipients the division takes two steps; the last
    /// recipient's amount is forced, so it is never offered.
    #[test]
    fn a_forced_tail_is_not_offered() {
        use crate::support::play::choose_mode;
        let (mut s, ogres) = pyroclasm_over(3);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no allocation".into(),
        );
        assert_eq!(modes(&s), vec![0, 1, 2]);
        choose_mode(&mut s, 1);
        assert_eq!(modes(&s), vec![0, 1]);
        choose_mode(&mut s, 0);
        settle(&mut s);
        assert_eq!(permanent(&s, ogres[0]).damage, 1);
        assert!(s.game().state.permanents[ogres[1]].is_none());
        assert_eq!(permanent(&s, ogres[2]).damage, 1);
        s.assert_life(0, 18);
    }

    /// One affected recipient has nothing to divide: the shield applies
    /// without a prompt.
    #[test]
    fn a_lone_recipient_is_redirected_without_a_prompt() {
        let (mut s, ogres) = pyroclasm_over(1);
        settle(&mut s);
        assert_eq!(permanent(&s, ogres[0]).damage, 0);
        s.assert_life(0, 18);
    }

    /// Ruling 2009-10-01: redirecting 1 of the shield's 2 points from a
    /// 1-damage source leaves the remaining point for that source's next
    /// damage this turn.
    #[test]
    fn one_damage_redirect_leaves_the_rest_of_the_shield() {
        use crate::support::inspect::card_of;
        use crate::support::play::activate;

        let mut s = five_color_setup(&["Goblin Bombardment", "Gray Ogre", "Hill Giant", HARMS_WAY]);
        let bombardment = s.force_permanent_on_battlefield(0, "Goblin Bombardment");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
        let source = card_of(&s, bombardment);
        activate(&mut s, bombardment, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let fodder = card_of(&s, ogre);
        select_card(&mut s, fodder);
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(&mut s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        select_card(&mut s, source);
        settle(&mut s);
        s.assert_life(1, 20);
        s.assert_life(0, 19);

        activate(&mut s, bombardment, 0);
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        let fodder = card_of(&s, giant);
        select_card(&mut s, fodder);
        settle(&mut s);
        s.assert_life(1, 20);
        s.assert_life(0, 18);
    }

    /// Player 0 attacks with `attackers`, blocked per `block_map`
    /// (blocker index, attacker index); player 1 casts Harm's Way naming the
    /// first attacker once blockers are declared. Stops after the source choice.
    fn combat_shield(
        attackers: &[&str],
        blockers: &[&str],
        block_map: &[(usize, usize)],
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::PermanentId>,
        Vec<managym::state::game_object::PermanentId>,
    ) {
        use crate::support::play::{attack_with_group, choose};
        use crate::support::{game::clear_summoning_sickness, inspect::card_of};
        use managym::agent::action::Action;
        let mut names = vec![HARMS_WAY];
        names.extend(attackers);
        names.extend(blockers);
        let mut s = five_color_setup(&names);
        let atk: Vec<_> = attackers
            .iter()
            .map(|n| {
                let id = s.force_permanent_on_battlefield(0, n);
                clear_summoning_sickness(&mut s, id);
                id
            })
            .collect();
        let blk: Vec<_> = blockers
            .iter()
            .map(|n| s.force_permanent_on_battlefield(1, n))
            .collect();
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        attack_with_group(&mut s, &atk);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareBlocker,
            "blockers".into(),
        );
        while s.action_space().kind == ActionSpaceKind::DeclareBlocker {
            choose(&mut s, |a| match a {
                Action::DeclareBlocker {
                    blocker,
                    attacker: Some(chosen),
                    ..
                } => block_map
                    .iter()
                    .any(|&(b, a)| blk[b] == *blocker && atk[a] == *chosen),
                Action::DeclareBlocker { attacker: None, .. } => true,
                _ => false,
            });
        }
        s.advance_until(
            |s| {
                s.action_space().kind == ActionSpaceKind::Priority
                    && s.action_space().player == Some(PlayerId(1))
            },
            "no priority".into(),
        );
        let card = force_new_card_in_hand(&mut s, 1, HARMS_WAY);
        s.set_player_mana_pool(1, "W");
        s.game_mut().scenario_refresh_priority().unwrap();
        cast_card(&mut s, card);
        assert!(s.choose_target(Target::Player(PlayerId(0))));
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::LookAndSelect,
            "no source choice".into(),
        );
        let source = card_of(&s, atk[0]);
        select_card(&mut s, source);
        (s, atk, blk)
    }

    /// CR 614.9, 510.1c: a trampler's combat damage to its blocker and to the
    /// defending player is dealt at once, so Harm's Way's controller divides
    /// the shield's 2 points between them.
    #[test]
    fn splits_the_shield_between_a_blocker_and_the_player_under_trample() {
        use crate::support::play::choose_mode;
        let (mut s, _, blk) = combat_shield(&["War Mammoth"], &["Llanowar Elves"], &[(0, 0)]);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no assignment".into(),
        );
        assert_eq!(s.action_space().player, Some(PlayerId(0)));
        choose_mode(&mut s, 1); // 1 to the Elf, 2 to the player
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no allocation".into(),
        );
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        // The Elf absorbs at most 1 point, so the player's share is forced.
        assert_eq!(modes(&s), vec![0, 1]);
        choose_mode(&mut s, 1);
        settle(&mut s);
        assert!(
            s.game().state.permanents[blk[0]].is_some(),
            "the Elf survives"
        );
        s.assert_life(1, 19);
        s.assert_life(0, 18);
    }

    /// CR 614.9: one attacker blocked by two creatures deals combat damage to
    /// both at once, so the shield is divided between the two blockers.
    #[test]
    fn splits_the_shield_between_two_blockers_of_one_attacker() {
        use crate::support::play::choose_mode;
        let (mut s, _, blk) = combat_shield(
            &["Hill Giant"],
            &["Gray Ogre", "Gray Ogre"],
            &[(0, 0), (1, 0)],
        );
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::Modal,
            "no prompt".into(),
        );
        while s.action_space().player == Some(PlayerId(0)) {
            // Lethal 2 to the first Ogre; the remaining 1 goes to the second.
            let most = modes(&s).into_iter().min_by_key(|m| m.abs_diff(2)).unwrap();
            choose_mode(&mut s, most);
            s.advance_until(
                |s| s.action_space().kind == ActionSpaceKind::Modal,
                "no allocation".into(),
            );
        }
        assert_eq!(s.action_space().player, Some(PlayerId(1)));
        // 2 + 1 damage against a 2-point shield: the second Ogre can absorb at
        // most 1, so the first Ogre takes at least 1 of the shield.
        assert_eq!(modes(&s), vec![1, 2]);
        choose_mode(&mut s, 2);
        settle(&mut s);
        let mut damage = [permanent(&s, blk[0]).damage, permanent(&s, blk[1]).damage];
        damage.sort();
        assert_eq!(damage, [0, 1], "the shield covered one Ogre entirely");
        s.assert_life(0, 18);
    }
}

#[test]
fn doom_blade_destroys_only_a_nonblack_creature() {
    use crate::support::{
        game::five_color_setup,
        inspect::{card_of, zone_of},
        play::{cast, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Doom Blade", "Gray Ogre", "Typhoid Rats"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let rats = s.force_permanent_on_battlefield(1, "Typhoid Rats");
    let ogre_card = card_of(&s, ogre);
    cast(&mut s, "Doom Blade");
    assert!(!s.choose_target(Target::Permanent(rats)));
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Graveyard));
}

/// Silence stops the opponent from casting spells for the turn, but not the
/// caster, and it does not stop spells already on the stack.
#[test]
fn silence_stops_opponents_from_casting_spells_this_turn() {
    let mut s = five_color_setup(&["Silence", "Lightning Bolt"]);
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    cast_card_silence(&mut s);
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!crate::support::play::castable(&mut s, bolt));
}

fn cast_card_silence(s: &mut crate::support::game::Scenario) {
    crate::support::play::cast_owned(s, "Silence");
    crate::support::play::spend_colorless(s);
    settle(s);
}

/// The caster may still cast spells after Silence resolves.
#[test]
fn silence_does_not_stop_its_caster_from_casting() {
    let mut s = five_color_setup(&["Silence", "Lightning Bolt"]);
    let bolt = force_new_card_in_hand(&mut s, 0, "Lightning Bolt");
    cast_card_silence(&mut s);
    s.set_player_mana_pool(0, "R");
    assert!(crate::support::play::castable(&mut s, bolt));
}

/// Silence stops only casting: an opponent may still activate abilities, and
/// may still cast spells in response before Silence resolves.
#[test]
fn silence_leaves_abilities_and_responses_alone() {
    use managym::agent::action::Action;
    let mut s = five_color_setup(&["Silence", "Lightning Bolt", "Mishra's Bauble"]);
    s.force_permanent_on_battlefield(1, "Mishra's Bauble");
    let bolt = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
    s.set_player_mana_pool(1, "R");
    crate::support::play::cast_owned(&mut s, "Silence");
    crate::support::play::spend_colorless(&mut s);
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(crate::support::play::castable(&mut s, bolt), "in response");
    s.pass_priority();
    settle(&mut s);
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    s.set_player_mana_pool(1, "R");
    assert!(
        !crate::support::play::castable(&mut s, bolt),
        "after Silence"
    );
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::ActivateAbility { .. })));
}
