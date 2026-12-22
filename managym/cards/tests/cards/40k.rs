//! Warhammer 40,000 Commander card behavior.

/// Ghyrson Starn answers exactly 1 damage from another source you control
/// with 2 more to the same recipient (Weftstalker Ardent pings once per
/// entering creature; Ghyrson's own 2 damage does not recurse).
use managym::state::stack_object::AdditionalCostKind;
#[test]
fn ghyrson_starn_adds_two_to_exactly_one_damage() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Weftstalker Ardent",
        "Gray Ogre",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    s.assert_life(1, 17);
}

/// Each separate 1-damage instance from another source triggers Ghyrson
/// again, so two entering creatures cost the opponent 3 life apiece.
#[test]
fn ghyrson_starn_triggers_for_every_one_damage_instance() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Weftstalker Ardent",
        "Gray Ogre",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(0, "Weftstalker Ardent");
    enter_and_settle(&mut s, "Gray Ogre");
    enter_and_settle(&mut s, "Hill Giant");
    s.assert_life(1, 14);
}

/// The damaged recipient may be a permanent: Walking Ballista's single ping
/// at a 3/3 becomes 3 damage and kills it.
#[test]
fn ghyrson_starn_adds_two_to_one_damage_dealt_to_a_creature() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::permanent_named,
        play::{activate, cast_card, choose_mode, settle},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&[
        "Ghyrson Starn, Kelermorph",
        "Walking Ballista",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    s.force_permanent_on_battlefield(1, "Hill Giant");
    let card = force_new_card_in_hand(&mut s, 0, "Walking Ballista");
    s.set_player_mana_pool(0, "2");
    cast_card(&mut s, card);
    choose_mode(&mut s, 1);
    settle(&mut s);
    let giant = s.battlefield_permanents_named(1, "Hill Giant")[0];
    let ballista = permanent_named(&s, "Walking Ballista");
    activate(&mut s, ballista, 1);
    assert!(s.choose_target(Target::Permanent(giant)));
    settle(&mut s);
    assert!(s.battlefield_permanents_named(1, "Hill Giant").is_empty());
}

/// A spell is "another source you control": Lava Dart's single point at a
/// 2/2 becomes 3 damage.
#[test]
fn ghyrson_starn_answers_one_damage_from_a_spell() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, resolve_everything},
    };
    use managym::state::game_object::Target;
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Lava Dart", "Gray Ogre"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    cast(&mut s, "Lava Dart");
    assert!(s.choose_target(Target::Permanent(ogre)));
    resolve_everything(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
}

/// One spell dealing 1 damage to several recipients at once triggers
/// Ghyrson once per recipient: Fire Magic's 1 damage to each creature
/// leaves the 6/4 with 1 + 2 damage.
#[test]
fn ghyrson_starn_triggers_per_recipient_of_simultaneous_one_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, resolve_everything},
    };
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Fire Magic", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Fire Magic");
    choose_mode(&mut s, 0);
    resolve_everything(&mut s);
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 3);
}

/// Negative control: exactly 2 damage is not "exactly 1".
#[test]
fn ghyrson_starn_ignores_two_damage() {
    use crate::support::{
        game::five_color_setup,
        play::{cast, choose_mode, resolve_everything, spend_colorless},
    };
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph", "Fire Magic", "Craw Wurm"]);
    s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    let wurm = s.force_permanent_on_battlefield(1, "Craw Wurm");
    cast(&mut s, "Fire Magic");
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    resolve_everything(&mut s);
    assert_eq!(s.game().state.permanents[wurm].as_ref().unwrap().damage, 2);
}

/// Negative control: Ghyrson is "another source" only for other permanents,
/// so its own 1 combat damage (shrunk to 1 power) is not answered with 2 more.
#[test]
fn ghyrson_starn_ignores_its_own_one_damage() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, until_end_of_turn},
        play::attack_with,
    };
    use managym::{flow::turn::StepKind, state::effect::Modification};
    let mut s = five_color_setup(&["Ghyrson Starn, Kelermorph"]);
    let ghyrson = s.force_permanent_on_battlefield(0, "Ghyrson Starn, Kelermorph");
    until_end_of_turn(
        &mut s,
        ghyrson,
        Modification::SetBasePt {
            power: Some(1),
            toughness: Some(1),
        },
    );
    clear_summoning_sickness(&mut s, ghyrson);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, ghyrson);
    s.advance_to_active_step(0, StepKind::EndOfCombat);
    s.assert_life(1, 19);
}

#[test]
fn sicarian_infiltrator_draws_for_each_arrival_including_spell_copies() {
    use crate::support::{
        game::five_color_setup,
        inspect::{hand, top_spell},
        play::{cast, choose_mode, copy_creature_spell, settle},
    };
    use managym::state::player::ManaPayment;
    const NAME: &str = "Sicarian Infiltrator";
    for (count, copy) in [(0, false), (2, false), (2, true)] {
        let mut s = five_color_setup(&[NAME, "Choreographed Sparks", "Gray Ogre"]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        // Flash allows casting in response to the Ogre.
        cast(&mut s, "Gray Ogre");
        let spell = cast(&mut s, NAME);
        choose_mode(&mut s, count);
        if copy {
            copy_creature_spell(&mut s, spell);
        }
        assert_eq!(
            top_spell(&s)
                .announced_costs
                .paid_count(AdditionalCostKind::Squad) as usize,
            count
        );
        let before = hand(&s, 0).len();
        settle(&mut s);
        let bodies = (1 + count) * (1 + usize::from(copy));
        assert_eq!(s.battlefield_permanents_named(0, NAME).len(), bodies);
        assert_eq!(hand(&s, 0).len(), before + bodies);
    }
}

/// Mawloc fights up to one opposing creature as it enters; a creature that
/// would die from the fight is exiled instead.
#[test]
fn mawloc_fights_and_exiles_the_creature_it_kills() {
    use crate::support::{
        game::five_color_setup,
        inspect::zone_of,
        play::{enter_until_target, settle},
    };
    use managym::state::{game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Mawloc", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let ogre_card = crate::support::inspect::card_of(&s, ogre);
    enter_until_target(&mut s, "Mawloc");
    assert!(s.choose_target(Target::Permanent(ogre)));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre_card), Some(ZoneType::Exile));
}

/// Ravenous: Mawloc enters with X counters, and draws only when X is 5 or more.
#[test]
fn mawloc_ravenous_draws_only_when_x_is_five_or_more() {
    use crate::support::{
        game::five_color_setup,
        inspect::{counters, hand, permanent_named},
        play::{cast, choose_mode, settle, spend_colorless},
    };
    for x in [4, 5] {
        let mut s = five_color_setup(&["Mawloc", "Gray Ogre", "Hill Giant"]);
        cast(&mut s, "Mawloc");
        choose_mode(&mut s, x);
        spend_colorless(&mut s);
        let before = hand(&s, 0).len();
        settle(&mut s);
        let mawloc = permanent_named(&s, "Mawloc");
        assert_eq!(counters(&s, mawloc), x as i32);
        assert_eq!(hand(&s, 0).len(), before + usize::from(x >= 5), "X={x}");
    }
}

fn pass_until_selection(s: &mut crate::support::game::Scenario) {
    for _ in 0..5 {
        if crate::support::inspect::has_action(s, |a| {
            matches!(a, managym::agent::action::Action::SelectCard { .. })
        }) {
            return;
        }
        s.pass_priority();
    }
}

/// Chaos Defiler's Battle Cannon fires on entering and on dying; the
/// destroyed permanent is chosen, so hexproof is irrelevant and lands are
/// never offered.
#[test]
fn chaos_defiler_destroys_a_chosen_nonland_permanent_on_enter_and_die() {
    use crate::support::{
        game::{five_color_setup, move_card, until_end_of_turn},
        inspect::{card_of, library_card, offered_cards},
        play::{select_card, settle},
    };
    use managym::state::{
        card::{Keyword, Keywords},
        effect::Modification,
        zone::ZoneType,
    };

    let mut s = five_color_setup(&["Chaos Defiler", "Gray Ogre", "Hill Giant", "Sol Ring"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let island = s.force_permanent_on_battlefield(1, "Island");
    for hexproof in [ogre, giant] {
        until_end_of_turn(
            &mut s,
            hexproof,
            Modification::AddKeywords(Keywords::of(&[Keyword::Hexproof])),
        );
    }
    let island_object = card_of(&s, island);
    let ogre_object = card_of(&s, ogre);
    let giant_object = card_of(&s, giant);
    s.game_mut().scenario_refresh_priority().unwrap();
    let card = library_card(&s, 0, "Chaos Defiler");
    move_card(&mut s, card, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until_selection(&mut s);
    let offered = offered_cards(&s);
    assert!(!offered.contains(&island_object), "lands are not offered");
    assert!(offered.contains(&giant_object), "hexproof does not hide it");
    select_card(&mut s, giant_object);
    settle(&mut s);
    assert!(s.game().state.permanents[giant].is_none());
    assert!(s.game().state.permanents[ogre].is_some());
    assert!(s.game().state.permanents[ring].is_some());
    assert!(s.game().state.permanents[island].is_some());

    let defiler = s
        .battlefield_permanents_named(0, "Chaos Defiler")
        .into_iter()
        .next()
        .unwrap();
    s.game_mut().state.permanents[defiler]
        .as_mut()
        .unwrap()
        .damage = 20;
    pass_until_selection(&mut s);
    assert!(s.game().state.permanents[defiler].is_none());
    let offered = offered_cards(&s);
    assert!(!offered.contains(&island_object), "lands are not offered");
    assert!(offered.contains(&ogre_object), "hexproof does not hide it");
    select_card(&mut s, ogre_object);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());
    assert!(s.game().state.permanents[ring].is_some());
    assert!(s.game().state.permanents[island].is_some());
}

/// Player 0's first main phase with Old One Eye in the graveyard and exactly
/// `cards` cards in hand (set after the draw step, before the trigger resolves).
fn old_one_eye_first_main(
    cards: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    use crate::support::game::{
        clear_hand, five_color_unfunded_setup, force_new_card_in_hand, plant_in_graveyard,
    };
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Old One Eye", "Gray Ogre", "Hill Giant", "Bear Cub"]);
    let eye = plant_in_graveyard(&mut s, 0, "Old One Eye");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    clear_hand(&mut s, 0);
    for name in ["Gray Ogre", "Hill Giant", "Bear Cub"]
        .into_iter()
        .take(cards)
    {
        force_new_card_in_hand(&mut s, 0, name);
    }
    s.game_mut().scenario_refresh_priority().unwrap();
    (s, eye)
}

fn old_one_eye_zone(
    s: &crate::support::game::Scenario,
    eye: managym::state::game_object::ObjectId,
) -> Option<managym::state::zone::ZoneType> {
    crate::support::inspect::zone_of(s, crate::support::inspect::now(s, eye))
}

/// Pass priority until the stack is empty. A discard prompt may appear but
/// must offer no card to discard, only declining.
fn assert_no_fast_healing_discards(s: &mut crate::support::game::Scenario) {
    use crate::support::{inspect::offered_cards, play::choose};
    use managym::agent::action::{Action, ActionSpaceKind};
    for _ in 0..10 {
        if s.action_space().kind == ActionSpaceKind::Discard {
            assert!(offered_cards(s).is_empty(), "no card may be offered");
            choose(s, |a| matches!(a, Action::Decline { .. }));
        }
        if s.action_space().kind == ActionSpaceKind::Priority
            && s.game().state.stack_objects.is_empty()
        {
            return;
        }
        s.pass_priority();
    }
    panic!("the stack never emptied");
}

/// CR 118.3: with fewer than two cards in hand the discard can't be paid, so
/// Fast Healing offers nothing and the card stays in the graveyard.
#[test]
fn old_one_eye_offers_no_payment_with_fewer_than_two_cards() {
    use managym::state::zone::ZoneType;
    for cards in [0, 1] {
        let (mut s, eye) = old_one_eye_first_main(cards);
        assert_no_fast_healing_discards(&mut s);
        assert_eq!(
            old_one_eye_zone(&s, eye),
            Some(ZoneType::Graveyard),
            "{cards} in hand"
        );
        assert_eq!(s.zone_size(0, ZoneType::Hand), cards);
    }
}

/// Declining leaves the hand and the graveyard alone.
#[test]
fn old_one_eye_may_decline_to_discard() {
    use crate::support::play::{choose, pass_until};
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    let (mut s, eye) = old_one_eye_first_main(2);
    pass_until(&mut s, ActionSpaceKind::Discard);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    crate::support::play::resolve_everything(&mut s);
    assert_eq!(old_one_eye_zone(&s, eye), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
}

/// Discarding two cards returns Old One Eye during the same resolution: the
/// action after the second discard is priority with the stack already empty
/// and the card in hand (ruling: no player can respond in between).
#[test]
fn old_one_eye_returns_to_hand_after_discarding_two_cards() {
    use crate::support::play::{choose, pass_until};
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        state::zone::ZoneType,
    };
    let (mut s, eye) = old_one_eye_first_main(3);
    for _ in 0..2 {
        pass_until(&mut s, ActionSpaceKind::Discard);
        choose(&mut s, |action| matches!(action, Action::SelectCard { .. }));
    }
    assert!(s.game().state.stack_objects.is_empty());
    assert_eq!(old_one_eye_zone(&s, eye), Some(ZoneType::Hand));
    // Three cards, two discarded, plus the returned Old One Eye.
    assert_eq!(s.zone_size(0, ZoneType::Hand), 2);
    assert_eq!(s.zone_size(0, ZoneType::Graveyard), 2);
}

/// The ability functions only in the graveyard: on the battlefield nothing
/// triggers at the first main phase.
#[test]
fn old_one_eye_on_the_battlefield_does_not_trigger() {
    use crate::support::game::{five_color_unfunded_setup, force_new_card_in_hand};
    use managym::flow::turn::StepKind;
    let mut s = five_color_unfunded_setup(&["Old One Eye", "Gray Ogre", "Hill Giant"]);
    s.force_permanent_on_battlefield(0, "Old One Eye");
    s.advance_to_active_step(1, StepKind::Main);
    s.advance_to_active_step(0, StepKind::Main);
    force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    force_new_card_in_hand(&mut s, 0, "Hill Giant");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(s.game().state.stack_objects.is_empty());
    assert_no_fast_healing_discards(&mut s);
}

/// Entering makes a 5/5 green Tyranid, and every other creature you control
/// (the token included) gets trample while the opponent's creatures do not.
#[test]
fn old_one_eye_makes_a_tyranid_and_gives_other_creatures_trample() {
    use crate::support::{game::five_color_setup, inspect::keywords, play::enter_and_settle};
    use managym::state::card::Keyword;
    let mut s = five_color_setup(&["Old One Eye", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let theirs = s.force_permanent_on_battlefield(1, "Gray Ogre");
    enter_and_settle(&mut s, "Old One Eye");
    let tokens = s.battlefield_permanents_named(0, "Tyranid Token");
    assert_eq!(tokens.len(), 1);
    assert_eq!(s.game().characteristics(tokens[0]).pt(), (5, 5));
    assert!(keywords(&s, tokens[0]).has(Keyword::Trample));
    assert!(keywords(&s, ogre).has(Keyword::Trample));
    assert!(!keywords(&s, theirs).has(Keyword::Trample));
}

/// Night Scythe makes a 2/2 Necron Warrior when it enters.
#[test]
fn night_scythe_creates_a_necron_warrior() {
    use crate::support::{game::five_color_setup, play::enter_and_settle};
    let mut s = five_color_setup(&["Night Scythe"]);
    enter_and_settle(&mut s, "Night Scythe");
    assert_eq!(
        s.battlefield_permanents_named(0, "Necron Warrior Token")
            .len(),
        1
    );
}

/// Necron Deathmark's enter trigger destroys up to one creature and mills
/// the targeted player three cards.
#[test]
fn necron_deathmark_destroys_a_creature_and_mills_three() {
    use crate::support::{
        game::five_color_setup,
        inspect::library_card,
        play::{pass_until, settle, target_opponent},
    };
    use managym::agent::action::ActionSpaceKind;
    use managym::state::zone::ZoneType;
    let mut s = five_color_setup(&["Necron Deathmark", "Gray Ogre"]);
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let lib = s.zone_size(1, ZoneType::Library);
    let id = library_card(&s, 0, "Necron Deathmark");
    s.game_mut().move_object(id, ZoneType::Battlefield);
    s.game_mut().scenario_refresh_priority().unwrap();
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    s.choose_target_named("Gray Ogre");
    pass_until(&mut s, ActionSpaceKind::ChooseTarget);
    target_opponent(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(1, ZoneType::Library), lib - 3);
    assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre").len(), 0);
}
