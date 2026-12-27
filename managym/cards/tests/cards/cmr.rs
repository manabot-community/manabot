//! Tests for cards filed in `src/cmr.rs`, in card order.

use crate::support::inspect::permanent_of;
use crate::support::{
    game::{
        five_color_setup, five_color_unfunded_setup, inject_ability, move_to_hand, pin_top,
        Scenario,
    },
    inspect::{assert_choice_contract, card_of, now, tapped, zone_of},
    play::{cast, cast_card, choose, settle, spend_colorless},
};
use managym::{
    agent::action::{Action, ActionSpaceKind},
    flow::turn::StepKind,
    state::{
        ability::{
            Effect, EffectValue, PlayerSelector, TriggerCondition, TriggerSubject, TriggeredAbility,
        },
        card::{InsetSpell, PrintedCharacteristics, SpellProfile, StaticAbility},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::ManaCost,
        zone::ZoneType,
    },
};

use std::sync::Arc;

const DECK: [&str; 5] = [
    "Volcanic Torrent",
    "Hill Giant",
    "Gray Ogre",
    "Rending Volley",
    "Drannith Magistrate",
];

/// Cast Volcanic Torrent from hand over `top` (first on top) and resolve
/// cascade's trigger up to its first decision.
fn cascade_over(s: &mut Scenario, top: &[&str]) -> Vec<ObjectId> {
    let torrent = move_to_hand(s, "Volcanic Torrent");
    let pinned = pin_top(s, top);
    cast_card(s, torrent);
    spend_colorless(s);
    while s.action_space().kind == ActionSpaceKind::Priority
        && s.game().state.stack_objects.len() > 1
    {
        s.pass_priority();
    }
    current(s, &pinned)
}

/// The objects those cards are now, in the order given.
fn current(s: &Scenario, objects: &[ObjectId]) -> Vec<ObjectId> {
    objects.iter().map(|object| now(s, *object)).collect()
}

fn bottom(s: &Scenario, count: usize) -> Vec<ObjectId> {
    s.game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))
        .iter()
        .take(count)
        .copied()
        .collect()
}

fn sorted(mut objects: Vec<ObjectId>) -> Vec<ObjectId> {
    objects.sort();
    objects
}

/// Cascade passes a land and a nonland of equal mana value, offers the first
/// cheaper card, casts it free and bottoms the rest; the Torrent then counts
/// both spells cast this turn.
#[test]
fn volcanic_torrent_cascades_past_costly_cards_and_counts_spells_cast() {
    let mut s = five_color_setup(&DECK);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let pinned = cascade_over(&mut s, &["Forest", "Volcanic Torrent", "Hill Giant"]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_choice_contract(&s);
    for object in &pinned {
        assert_eq!(zone_of(&s, *object), Some(ZoneType::Exile));
        assert!(!s.game().state[*object].is_face_down());
    }
    let hit = pinned[2];
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == hit),
    );
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Stack));
    assert_eq!(sorted(bottom(&s, 2)), sorted(current(&s, &pinned[..2])));
    settle(&mut s);
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Battlefield));
    assert!(
        s.game().state.permanents[ogre].is_none(),
        "2 damage kills a 2/2"
    );
    assert_eq!(s.game().state.permanents[giant].as_ref().unwrap().damage, 2);
}

#[test]
fn volcanic_torrent_offers_regent_and_its_free_omen() {
    use crate::support::inspect::top_spell;

    let mut s = five_color_setup(&["Volcanic Torrent", "Scavenger Regent"]);
    let hit = cascade_over(&mut s, &["Scavenger Regent"])[0];
    let offers = &s.action_space().actions;
    assert_eq!(offers.len(), 3);
    assert!(offers
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == hit)));
    assert!(offers.iter().any(|a| matches!(a, Action::Decline { .. })));
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, profile: SpellProfile::Omen, .. } if *object == hit),
    );
    let spell = top_spell(&s);
    assert_eq!(spell.profile, SpellProfile::Omen);
    assert_eq!(spell.x, 0);
    assert!(spell.spent.is_empty());
}

/// Both controls change only the Regent's inset. The physical card must
/// still be the hit, with exactly one cast and the option to decline.
fn assert_only_regent_cascades(
    hand_profiles: &[SpellProfile],
    change: impl Fn(Arc<PrintedCharacteristics>) -> InsetSpell,
) {
    let mut s = five_color_setup(&["Volcanic Torrent", "Scavenger Regent"]);
    let regents: Vec<_> = s
        .game()
        .state
        .latest_objects()
        .filter(|(_, object)| object.name == "Scavenger Regent")
        .map(|(id, _)| id)
        .collect();
    for id in regents {
        let inset = &mut s.game_mut().state[id].inset;
        let Some(InsetSpell::Omen(program)) = inset.take() else {
            unreachable!()
        };
        *inset = Some(change(program));
    }
    let hand = move_to_hand(&mut s, "Scavenger Regent");
    let profiles: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::CastSpell {
                object, profile, ..
            } if *object == hand => Some(*profile),
            _ => None,
        })
        .collect();
    assert_eq!(profiles, hand_profiles);
    let hit = cascade_over(&mut s, &["Scavenger Regent"])[0];
    let offers = &s.action_space().actions;
    assert_eq!(offers.len(), 2);
    assert!(offers
        .iter()
        .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == hit)));
    assert!(offers.iter().any(|a| matches!(a, Action::Decline { .. })));
}

#[test]
fn volcanic_torrent_excludes_an_equal_value_omen_on_a_cheaper_hit() {
    assert_only_regent_cascades(&[SpellProfile::Front, SpellProfile::Omen], |mut omen| {
        Arc::make_mut(&mut omen).mana_cost = Some(ManaCost::parse("{3}{B}{B}"));
        InsetSpell::Omen(omen)
    });
}

#[test]
fn volcanic_torrent_cannot_cast_a_prepared_inset_from_the_physical_hit() {
    assert_only_regent_cascades(&[SpellProfile::Front], InsetSpell::Prepared);
}

/// Declining the cast bottoms the hit with every other exiled card.
#[test]
fn volcanic_torrent_cascade_may_be_declined() {
    let mut s = five_color_setup(&DECK);
    let pinned = cascade_over(&mut s, &["Mountain", "Gray Ogre"]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(sorted(bottom(&s, 2)), sorted(current(&s, &pinned)));
    assert_eq!(s.game().state.zones.size(ZoneType::Exile, PlayerId(0)), 0);
}

/// A hit with no legal target can't be cast, and cascade stops there anyway;
/// a library with no cheaper nonland is exiled whole and returned.
#[test]
fn volcanic_torrent_cascade_without_a_castable_hit_bottoms_everything() {
    let mut s = five_color_setup(&DECK);
    let pinned = cascade_over(&mut s, &["Rending Volley", "Gray Ogre"]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(bottom(&s, 1), current(&s, &pinned[..1]));
    assert_eq!(zone_of(&s, pinned[1]), Some(ZoneType::Library));
    settle(&mut s);

    let mut s = five_color_setup(&DECK);
    let torrent = move_to_hand(&mut s, "Volcanic Torrent");
    let kept = pin_top(&mut s, &["Island", "Volcanic Torrent"]);
    let removed = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Library, PlayerId(0))
        .iter()
        .copied()
        .filter(|object| !kept.contains(object))
        .collect::<Vec<_>>();
    for object in removed {
        s.game_mut().state.zones.remove_object(object);
    }
    cast_card(&mut s, torrent);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(sorted(bottom(&s, 2)), sorted(current(&s, &kept)));
}

/// Cascade's free cast is a cast from exile, which Drannith Magistrate
/// forbids; the hit goes to the bottom.
#[test]
fn volcanic_torrent_cascade_respects_hand_only_casting() {
    let mut s = five_color_setup(&DECK);
    s.force_permanent_on_battlefield(1, "Drannith Magistrate");
    let pinned = cascade_over(&mut s, &["Hill Giant"]);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert_eq!(bottom(&s, 1), current(&s, &pinned));
}

/// Sakashima offers only creatures its controller controls, enters as a
/// copy that keeps the legend-rule exemption (CR 707.9b), so both legendary
/// Rhys stay without a legend-rule choice.
#[test]
fn sakashima_copies_a_legend_you_control_and_both_stay() {
    let mut s = five_color_setup(&[
        "Sakashima of a Thousand Faces",
        "Rhys the Redeemed",
        "Gray Ogre",
    ]);
    let rhys = s.force_permanent_on_battlefield(0, "Rhys the Redeemed");
    s.force_permanent_on_battlefield(1, "Gray Ogre");
    let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
    cast_card(&mut s, sakashima);
    spend_colorless(&mut s);
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);
    let offered: Vec<_> = s
        .action_space()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ChooseTarget { target, .. } => Some(*target),
            _ => None,
        })
        .collect();
    assert_eq!(offered, vec![Target::Permanent(rhys)]);
    assert!(s.choose_target(Target::Permanent(rhys)));
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Rhys the Redeemed").len(),
        2
    );
    let copy = permanent_of(&s, sakashima).expect("entered");
    assert!(s
        .game()
        .characteristics(copy)
        .exempt_sbas
        .contains(managym::state::card::StateBasedAction::LegendRule));
    assert!(s
        .game()
        .characteristics(copy)
        .static_abilities
        .contains(&StaticAbility::continuous(
            managym::state::card::StaticScope::you_control(
                managym::state::predicate::CardPredicate::default(),
            ),
            None,
            vec![
                managym::state::effect::Modification::StateBasedActionDoesntApply(
                    managym::state::card::StateBasedAction::LegendRule,
                )
            ],
        )));
}

#[test]
fn countering_the_cascade_hit_keeps_the_bottom_order_and_rng() {
    use crate::support::game::move_from_library;
    let mut s = five_color_setup(&["Volcanic Torrent", "Hill Giant", "Counterspell"]);
    let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let pinned = cascade_over(&mut s, &["Forest", "Volcanic Torrent", "Hill Giant"]);
    let hit = pinned[2];
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == hit),
    );
    let order = bottom(&s, 2);
    let rng = s.game().state.rng.get_word_pos();
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == counter),
    );
    let target = now(&s, hit);
    assert!(s.choose_target(Target::StackSpell(target)));
    while !s.game().state.stack_objects.is_empty() {
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        s.pass_priority();
    }
    assert_eq!(zone_of(&s, hit), Some(ZoneType::Graveyard));
    assert_eq!(bottom(&s, 2), order);
    assert_eq!(s.game().state.rng.get_word_pos(), rng);
}

#[test]
fn cascade_uses_last_known_mana_value_when_its_spell_is_countered() {
    use crate::support::game::move_from_library;
    let mut s = five_color_setup(&["Volcanic Torrent", "Hill Giant", "Counterspell"]);
    let counter = move_from_library(&mut s, 1, "Counterspell", ZoneType::Hand);
    let torrent = move_to_hand(&mut s, "Volcanic Torrent");
    let pinned = pin_top(&mut s, &["Forest", "Volcanic Torrent", "Hill Giant"]);
    cast_card(&mut s, torrent);
    spend_colorless(&mut s);
    let torrent_on_stack = now(&s, torrent);
    s.pass_priority();
    choose(
        &mut s,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == counter),
    );
    assert!(s.choose_target(Target::StackSpell(torrent_on_stack)));
    // Resolve Counterspell so Volcanic Torrent leaves the stack before cascade resolves.
    while s.action_space().kind == ActionSpaceKind::Priority
        && !s.game().state.stack_objects.is_empty()
    {
        s.pass_priority();
    }
    assert_eq!(zone_of(&s, torrent), Some(ZoneType::Graveyard));
    let hit = now(&s, pinned[2]);
    choose(
        &mut s,
        |a| matches!(a, Action::SelectCard { object, .. } if *object == hit),
    );
    settle(&mut s);
    assert!(permanent_of(&s, hit).is_some());
}

#[test]
fn sakashima_copies_a_clone_of_a_token_and_passes_on_the_exception() {
    use crate::support::{
        game::set_counters,
        inspect::{card_of, counters_of, tapped},
        play::{cast_clone_as, resolve_top},
    };
    use managym::state::{card::StateBasedAction, permanent::CounterKind};

    let mut s = five_color_setup(&["Sakashima of a Thousand Faces", "Clone"]);
    let token = s
        .game_mut()
        .create_token("token.soldier", PlayerId(0))
        .unwrap();
    let clone = cast_clone_as(&mut s, token);
    let clone = permanent_of(&s, clone).unwrap();
    set_counters(&mut s, clone, CounterKind::PlusOnePlusOne, 2);
    s.game_mut().state.permanents[clone]
        .as_mut()
        .unwrap()
        .tapped = true;

    let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
    cast_card(&mut s, sakashima);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.choose_target(Target::Permanent(clone)));
    settle(&mut s);
    let sakashima = permanent_of(&s, sakashima).unwrap();
    let next = cast_clone_as(&mut s, sakashima);
    for copy in [sakashima, permanent_of(&s, next).unwrap()] {
        assert!(s.game().state[card_of(&s, copy)].is_card());
        let face = s.game().characteristics(copy);
        assert_eq!(face.name, "Soldier Token");
        assert_eq!(face.pt(), (2, 2));
        assert_eq!(counters_of(&s, copy, CounterKind::PlusOnePlusOne), 0);
        assert!(!tapped(&s, copy));
        assert!(face.exempt_sbas.contains(StateBasedAction::LegendRule));
    }
}

#[test]
fn sakashima_and_clone_cannot_copy_a_simultaneous_entrant() {
    use crate::support::{game::plant_in_graveyard, play::resolve_top};
    let mut s = five_color_setup(&[
        "Rise of the Dark Realms",
        "Sakashima of a Thousand Faces",
        "Clone",
        "Gray Ogre",
    ]);
    let sakashima = plant_in_graveyard(&mut s, 0, "Sakashima of a Thousand Faces");
    let clone = plant_in_graveyard(&mut s, 0, "Clone");
    let ogre = plant_in_graveyard(&mut s, 0, "Gray Ogre");
    let rise = move_to_hand(&mut s, "Rise of the Dark Realms");
    cast_card(&mut s, rise);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
    assert!(permanent_of(&s, sakashima).is_some());
    assert!(permanent_of(&s, ogre).is_some());
    assert_eq!(zone_of(&s, clone), Some(ZoneType::Graveyard));
}

#[test]
fn sakashima_inherits_entry_triggers_and_replacements() {
    use crate::support::{inspect::tapped, play::resolve_top};
    for (name, draws, enters_tapped) in [
        ("Wall of Omens", true, false),
        ("Wolf Cove Villager", false, true),
    ] {
        let mut s = five_color_setup(&["Sakashima of a Thousand Faces", name]);
        let target = s.force_permanent_on_battlefield(0, name);
        let sakashima = move_to_hand(&mut s, "Sakashima of a Thousand Faces");
        cast_card(&mut s, sakashima);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        let hand = s.zone_size(0, ZoneType::Hand);
        assert!(s.choose_target(Target::Permanent(target)));
        settle(&mut s);
        assert_eq!(s.zone_size(0, ZoneType::Hand), hand + usize::from(draws));
        assert_eq!(
            tapped(&s, permanent_of(&s, sakashima).unwrap()),
            enters_tapped
        );
    }
}

#[test]
fn sakashima_copies_printed_cost_and_types_not_animation_or_the_original_x() {
    use crate::support::{
        game::{animate, set_counters},
        inspect::card_of,
        play::{choose_mode, resolve_top},
    };
    use managym::state::{card::CardType, permanent::CounterKind};

    let mut s = five_color_setup(&[
        "Sakashima of a Thousand Faces",
        "Wildwood Scourge",
        "Sol Ring",
    ]);
    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");
    animate(&mut s, ring);
    set_counters(&mut s, ring, CounterKind::PlusOnePlusOne, 1);

    let scourge = move_to_hand(&mut s, "Wildwood Scourge");
    cast_card(&mut s, scourge);
    choose_mode(&mut s, 2);
    spend_colorless(&mut s);
    settle(&mut s);
    let scourge = permanent_of(&s, scourge).unwrap();
    assert_eq!(s.game().characteristics(scourge).pt(), (2, 2));

    for target in [ring, scourge] {
        let mut line = s.clone();
        let copy = move_to_hand(&mut line, "Sakashima of a Thousand Faces");
        cast_card(&mut line, copy);
        spend_colorless(&mut line);
        resolve_top(&mut line);
        assert!(line.choose_target(Target::Permanent(target)));
        settle(&mut line);
        if target == ring {
            let copy = permanent_of(&line, copy).unwrap();
            let face = line.game().characteristics(copy);
            assert!(face.types.types.contains(&CardType::Artifact));
            assert!(!face.types.is_creature());
            assert_eq!(face.name, "Sol Ring");
            assert_eq!(
                line.game().state[card_of(&line, copy)].mana_value_with_x(0),
                1
            );
        } else {
            assert_eq!(
                zone_of(&line, copy),
                Some(ZoneType::Graveyard),
                "copied X is zero, not the 2 originally paid"
            );
        }
    }
}

#[test]
fn volcanic_torrent_counts_a_cast_prepared_copy_but_not_a_stack_copy() {
    use crate::support::{
        inspect::{permanent, top_spell},
        play::{cast, enter_and_settle},
    };
    use managym::state::player::ManaPayment;

    let mut s = five_color_setup(&[
        "Volcanic Torrent",
        "Hill Giant",
        "Fork",
        "Scathing Shadelock",
        "Pacifism",
    ]);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    let shadelock = enter_and_settle(&mut s, "Scathing Shadelock");
    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.advance_to_active_step(0, managym::flow::turn::StepKind::Main);
    settle(&mut s);
    let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
    let prepared = s
        .game()
        .state
        .zones
        .zone_objects(ZoneType::Exile, PlayerId(0))
        .iter()
        .copied()
        .find(|&id| s.game().state[id].name == "Venomous Words")
        .unwrap();
    s.set_player_mana_pool(0, "10BBBRRRR");
    cast_card(&mut s, prepared);
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::Permanent(permanent_of(&s, shadelock).unwrap())));
    }
    let stacked = top_spell(&s).object;
    cast(&mut s, "Fork");
    if s.action_space().kind == ActionSpaceKind::ChooseTarget {
        assert!(s.choose_target(Target::StackSpell(stacked)));
    }
    settle(&mut s);

    assert_eq!(
        s.game()
            .characteristics(permanent_of(&s, shadelock).unwrap())
            .power,
        8
    );
    cascade_over(&mut s, &["Pacifism"]);
    assert!(s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::Decline { .. })));
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    // Add toughness after cascade offers a choice so the marked damage is visible.
    crate::support::game::until_end_of_turn(
        &mut s,
        giant,
        managym::state::effect::Modification::pump(0, 8),
    );
    settle(&mut s);
    assert_eq!(
        permanent(&s, giant).damage,
        3,
        "inset, Fork, and Torrent only"
    );
}

#[test]
fn akromas_will_first_mode_grants_flying_vigilance_and_double_strike() {
    use crate::support::{
        inspect::keywords,
        play::{cast_owned, choose_mode, settle, spend_colorless},
    };
    use managym::state::card::Keyword;
    let mut s = crate::support::game::five_color_setup(&["Akroma's Will", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
    assert!(!keywords(&s, ogre).has(Keyword::Flying));
    assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
    cast_owned(&mut s, "Akroma's Will");
    choose_mode(&mut s, 0);
    spend_colorless(&mut s);
    settle(&mut s);
    assert!(!keywords(&s, ogre).has(Keyword::Lifelink));
    for keyword in [Keyword::Flying, Keyword::Vigilance, Keyword::DoubleStrike] {
        assert!(keywords(&s, ogre).has(keyword));
    }
}

#[test]
fn jeskas_will_exile_mode_exiles_the_top_three_cards() {
    use crate::support::play::{cast_owned, choose_mode, settle, spend_colorless};
    use managym::state::zone::ZoneType;
    let mut s = crate::support::game::five_color_setup(&["Jeska's Will"]);
    cast_owned(&mut s, "Jeska's Will");
    let library = s.zone_size(0, ZoneType::Library);
    choose_mode(&mut s, 1);
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 3);
    assert_eq!(s.zone_size(0, ZoneType::Exile), 3);
}

/// Opposition Agent (CR 701.23, 614.1a): its controller chooses what the
/// searching opponent finds; the card is exiled and playable by the controller.
#[test]
fn opposition_agent_chooses_and_exiles_what_an_opponent_finds() {
    use crate::support::{
        game::five_color_unfunded_setup,
        inspect::{library_card, offered_cards},
        play::{cast, castable, pass_until, resolve_top, select_card},
    };
    use managym::{
        agent::observation::Observation,
        flow::turn::StepKind,
        state::{
            effect::{Affected, EffectDuration, Modification},
            player::{DecklistDisclosure, ManaPayment},
        },
    };

    let mut s = five_color_unfunded_setup(&["Idyllic Tutor", "Bitterblossom", "Opposition Agent"]);
    s.game_mut().state.disclosure = DecklistDisclosure::Closed;
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let agent = s.force_permanent_on_battlefield(1, "Opposition Agent");
    s.set_player_mana_pool(0, "2W");
    cast(&mut s, "Idyllic Tutor");
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let found = library_card(&s, 0, "Bitterblossom");
    assert!(offered_cards(&s).contains(&found));
    let owner = PlayerId(0);
    let chooser = PlayerId(1);
    assert!(s.game().unseen_objects(owner, owner).contains(&found));
    assert!(!s.game().unseen_objects(owner, chooser).contains(&found));
    let owner_id = s.game().state.players[owner.0].id.0 as i32;
    let visible = |s: &Scenario, viewer| {
        let observation = Observation::for_player(s.game(), viewer);
        observation
            .agent_cards
            .iter()
            .chain(&observation.opponent_cards)
            .any(|card| card.owner_id == owner_id && card.zone == ZoneType::Library)
    };
    assert!(!visible(&s, owner));
    assert!(visible(&s, chooser));
    let snapshot = s.snapshot();
    let known = s.game().known_decklist(chooser).unwrap();
    s.restore(&snapshot);
    assert_eq!(s.game().known_decklist(chooser).unwrap(), known);
    assert!(!s.game().unseen_objects(owner, chooser).contains(&found));
    assert!(!s.game().decision_offer_subjects(PlayerId(1)).is_empty());
    assert!(s.game().decision_offer_subjects(PlayerId(0)).is_empty());
    select_card(&mut s, found);
    settle(&mut s);
    assert!(!visible(&s, chooser));
    let unseen = library_card(&s, 0, "Bitterblossom");
    assert!(s.game().unseen_objects(owner, chooser).contains(&unseen));
    let found = now(&s, found);
    assert_eq!(zone_of(&s, found), Some(ZoneType::Exile));
    assert_eq!(s.game().decision_controller(PlayerId(0)), PlayerId(0));

    // The Agent's new controller does not inherit the permission it granted.
    let agent_object = s.game().permanent_object(agent).unwrap();
    s.game_mut().apply_continuous(
        None,
        owner,
        [Affected::Object(agent_object)],
        Modification::Control,
        EffectDuration::Indefinite,
    );
    assert_eq!(
        s.game().state.permanents[agent]
            .as_ref()
            .unwrap()
            .controller,
        owner
    );
    s.set_player_mana_pool(0, "1B");
    assert!(!castable(&mut s, found));
    s.advance_to_active_step(1, StepKind::Main);
    s.set_player_mana_pool(1, "2U");
    assert!(castable(&mut s, found));
    cast_card(&mut s, found);
    resolve_top(&mut s);
    let returned = now(&s, found);
    assert_eq!(zone_of(&s, returned), Some(ZoneType::Battlefield));
    let permanent = permanent_of(&s, returned).unwrap();
    assert_eq!(
        s.game().state.permanents[permanent]
            .as_ref()
            .unwrap()
            .controller,
        PlayerId(1)
    );
    let exiled_again = s.game_mut().move_object(returned, ZoneType::Exile);
    assert_ne!(exiled_again, found);
    s.set_player_mana_pool(1, "2U");
    assert!(!castable(&mut s, exiled_again));
}

/// Opposition Agent controls only the opponent's search of their own library:
/// a Bribery search of the Agent controller's library stays with its caster
/// and the creature enters the battlefield instead of being exiled.
#[test]
fn opposition_agent_does_not_touch_bribery_searching_its_controllers_library() {
    use crate::support::{
        inspect::{library_card, offered_cards},
        play::{cast, resolve_top, select_card, spend_colorless, target_opponent},
    };

    let mut s = five_color_setup(&["Bribery", "Cloudblazer", "Opposition Agent"]);
    s.force_permanent_on_battlefield(1, "Opposition Agent");
    let creature = library_card(&s, 1, "Cloudblazer");
    cast(&mut s, "Bribery");
    target_opponent(&mut s);
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(s.action_space().kind, ActionSpaceKind::LookAndSelect);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    assert!(offered_cards(&s).contains(&creature));
    select_card(&mut s, creature);
    settle(&mut s);
    let creature = now(&s, creature);
    assert_eq!(zone_of(&s, creature), Some(ZoneType::Battlefield));
}

/// An optional search ("you may search") is still the opponent's search, so
/// the Agent's controller makes the pick once the opponent accepts.
#[test]
fn opposition_agent_picks_for_an_optional_search_and_exiles_the_find() {
    use crate::support::{
        inspect::offered_cards,
        play::{cast, choose_mode, pass_until, resolve_top, select_card, spend_colorless},
    };

    let mut s = five_color_setup(&["Transit Mage", "Wreck Remover", "Opposition Agent"]);
    s.force_permanent_on_battlefield(1, "Opposition Agent");
    cast(&mut s, "Transit Mage");
    spend_colorless(&mut s);
    resolve_top(&mut s);
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    let found = offered_cards(&s)[0];
    select_card(&mut s, found);
    settle(&mut s);
    let found = now(&s, found);
    assert_eq!(zone_of(&s, found), Some(ZoneType::Exile));
    assert!(s
        .game()
        .state
        .cast_permissions
        .grants
        .iter()
        .any(|grant| grant.object == found && grant.player == PlayerId(1)));
}

#[test]
fn opposition_agent_controls_named_searches_of_the_searchers_own_library() {
    use crate::support::{
        game::move_from_library,
        inspect::{library_card, offered_cards},
        play::{cast, castable, resolve_top, select_card},
    };
    use managym::flow::{decision::Decision, turn::StepKind};

    let caster = PlayerId(0);
    let agent_controller = PlayerId(1);
    for owner in [caster, agent_controller] {
        let own_library = owner == caster;
        let mut s = five_color_setup(&["Lobotomy", "Gray Ogre", "Hill Giant", "Opposition Agent"]);
        s.force_permanent_on_battlefield(agent_controller.0, "Opposition Agent");
        let hand_match = move_from_library(&mut s, owner.0, "Gray Ogre", ZoneType::Hand);
        move_from_library(&mut s, owner.0, "Hill Giant", ZoneType::Hand);
        let library_match = library_card(&s, owner.0, "Gray Ogre");
        s.set_player_mana_pool(caster.0, "2UB");
        cast(&mut s, "Lobotomy");
        assert!(s.choose_target(Target::Player(owner)));
        resolve_top(&mut s);
        assert_eq!(s.action_space().player, Some(caster));
        select_card(&mut s, hand_match);

        let pending = s.game().state.suspended_decision.as_ref().unwrap();
        assert!(matches!(pending.decision, Decision::SearchNamed { .. }));
        let chooser = if own_library {
            agent_controller
        } else {
            caster
        };
        assert_eq!(s.action_space().player, Some(chooser));
        assert!(offered_cards(&s).contains(&library_match));
        select_card(&mut s, library_match);
        choose(&mut s, |action| matches!(action, Action::Decline { .. }));
        settle(&mut s);
        let exiled = now(&s, library_match);
        assert_eq!(zone_of(&s, exiled), Some(ZoneType::Exile));

        s.advance_to_active_step(agent_controller.0, StepKind::Main);
        s.set_player_mana_pool(agent_controller.0, "3U");
        assert_eq!(castable(&mut s, exiled), own_library);
    }
}

fn opposition_agent_grim_tutor(s: &mut Scenario, name: &str) -> ObjectId {
    use crate::support::{
        inspect::library_card,
        play::{cast, resolve_top, select_card},
    };

    s.force_permanent_on_battlefield(1, "Opposition Agent");
    s.set_player_mana_pool(0, "1BB");
    cast(s, "Grim Tutor");
    spend_colorless(s);
    resolve_top(s);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::Decline { .. })));
    let found = library_card(s, 0, name);
    select_card(s, found);
    settle(s);
    assert_eq!(zone_of(s, found), Some(ZoneType::Exile));
    now(s, found)
}

#[test]
fn opposition_agent_grants_a_land_play_subject_to_turn_and_remaining_plays() {
    use crate::support::{game::five_color_unfunded_setup, play::play_land_as};
    use managym::flow::turn::StepKind;

    let mut s = five_color_unfunded_setup(&["Grim Tutor", "Opposition Agent"]);
    let land = opposition_agent_grim_tutor(&mut s, "Island");
    let can_play = |s: &Scenario| {
        s.action_space()
            .actions
            .iter()
            .any(|action| matches!(action, Action::PlayLand { object, .. } if *object == land))
    };
    s.pass_priority();
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert!(!can_play(&s));
    s.advance_to_active_step(1, StepKind::Main);
    assert!(can_play(&s));
    let mut spent = s.clone();
    play_land_as(&mut spent, 1, "Swamp");
    assert!(!can_play(&spent));
    choose(
        &mut s,
        |action| matches!(action, Action::PlayLand { object, .. } if *object == land),
    );
    assert_eq!(zone_of(&s, land), Some(ZoneType::Battlefield));
}

#[test]
fn opposition_agent_preserves_mandatory_and_alternative_cast_costs() {
    use crate::support::{
        game::{clear_hand, five_color_unfunded_setup, force_new_card_in_hand},
        play::castable,
    };
    use managym::state::player::ManaPayment;

    let setup = || {
        five_color_unfunded_setup(&[
            "Grim Tutor",
            "Opposition Agent",
            "Culling the Weak",
            "Force of Will",
            "Counterspell",
            "Gray Ogre",
        ])
    };
    let mut s = setup();
    let culling = opposition_agent_grim_tutor(&mut s, "Culling the Weak");
    let agent = s.battlefield_permanents_named(1, "Opposition Agent")[0];
    let agent_card = crate::support::inspect::card_of(&s, agent);
    s.game_mut().move_object(agent_card, ZoneType::Graveyard);
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.pass_priority();
    s.set_player_mana_pool(1, "U");
    assert!(!castable(&mut s, culling));
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(castable(&mut s, culling));
    cast_card(&mut s, culling);
    settle(&mut s);
    assert!(s.game().state.permanents[ogre].is_none());

    let mut s = setup();
    let force = opposition_agent_grim_tutor(&mut s, "Force of Will");
    clear_hand(&mut s, 1);
    let blue = force_new_card_in_hand(&mut s, 1, "Counterspell");
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.set_player_mana_pool(0, "2R");
    let ogre = crate::support::play::cast(&mut s, "Gray Ogre");
    s.pass_priority();
    assert!(castable(&mut s, force));
    cast_card(&mut s, force);
    if s.action_space()
        .actions
        .iter()
        .any(|action| matches!(action, Action::PayCost { .. }))
    {
        choose(&mut s, |action| matches!(action, Action::PayCost { .. }));
    }
    assert!(s.choose_target(Target::StackSpell(ogre)));
    settle(&mut s);
    s.assert_life(1, 19);
    assert_eq!(zone_of(&s, blue), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
}

/// Hullbreacher replaces an opponent's draws except the first of their draw
/// step with a Treasure for Hullbreacher's controller (CR 614.1a), and draws
/// of its own controller are untouched.
#[test]
fn hullbreacher_turns_extra_opponent_draws_into_treasures_for_its_controller() {
    use crate::support::{game::five_color_setup, inspect::hand, play::enter_and_settle};
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Hullbreacher"]);
    enter_and_settle(&mut s, "Hullbreacher");
    let own = hand(&s, 0).len();
    s.game_mut().draw_cards(PlayerId(0), 1);
    assert_eq!(hand(&s, 0).len(), own + 1, "its controller draws normally");

    s.advance_to_active_step(1, StepKind::Upkeep);
    let theirs = hand(&s, 1).len();
    s.game_mut().draw_cards(PlayerId(1), 2);
    assert_eq!(hand(&s, 1).len(), theirs, "upkeep draws are replaced");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
    assert!(s
        .battlefield_permanents_named(1, "Treasure Token")
        .is_empty());

    s.advance_to_active_step(1, StepKind::Draw);
    assert_eq!(hand(&s, 1).len(), theirs + 1, "the draw step's first draw");
    s.game_mut().draw_cards(PlayerId(1), 1);
    assert_eq!(hand(&s, 1).len(), theirs + 1, "a second draw that step");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 3);
}

/// Two Hullbreachers each want to replace the same draw, but a draw is replaced
/// once (CR 616.1, 614.5): the opponent's extra draw yields one Treasure.
#[test]
fn two_hullbreachers_make_one_treasure_per_replaced_draw() {
    use crate::support::{game::five_color_setup, inspect::hand, play::settle};
    use managym::{flow::turn::StepKind, state::game_object::PlayerId};

    let mut s = five_color_setup(&["Hullbreacher"]);
    s.force_permanent_on_battlefield(0, "Hullbreacher");
    s.force_permanent_on_battlefield(0, "Hullbreacher");
    s.advance_to_active_step(1, StepKind::Upkeep);
    let theirs = hand(&s, 1).len();
    s.game_mut().draw_cards(PlayerId(1), 1);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), theirs, "the draw is replaced");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 1);
}

/// Hullbreacher has flash, so it can enter in response to an opponent's draw
/// spell and replace both of that spell's draws (CR 614.1a).
#[test]
fn hullbreacher_cast_in_response_to_a_draw_spell_replaces_its_draws() {
    use crate::support::{game::force_new_card_in_hand, inspect::hand};
    use managym::{flow::turn::StepKind, state::player::ManaPayment};

    let mut s = five_color_setup(&["Hullbreacher", "Divination"]);
    for _ in 0..3 {
        s.force_permanent_on_battlefield(0, "Island");
        s.force_permanent_on_battlefield(1, "Island");
    }
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let hull = force_new_card_in_hand(&mut s, 0, "Hullbreacher");
    s.advance_to_active_step(1, StepKind::Main);
    let divination = force_new_card_in_hand(&mut s, 1, "Divination");
    cast_card(&mut s, divination);
    let theirs = hand(&s, 1).len();
    s.pass_priority();
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, hull);
    settle(&mut s);
    assert_eq!(hand(&s, 1).len(), theirs, "both draws were replaced");
    assert_eq!(s.battlefield_permanents_named(0, "Treasure Token").len(), 2);
}

/// An opponent's own draw replacement competes with Hullbreacher's; the
/// affected player orders them (CR 616.1) and only the chosen one applies.
#[test]
fn hullbreacher_competes_with_the_drawing_players_replacement() {
    use crate::support::{game::force_new_card_in_hand, inspect::hand, play::pass_until};
    use managym::{flow::turn::StepKind, state::player::ManaPayment};

    let mut s = five_color_setup(&["Hullbreacher", "Eruth, Tormented Prophet", "Divination"]);
    s.force_permanent_on_battlefield(0, "Hullbreacher");
    s.force_permanent_on_battlefield(1, "Eruth, Tormented Prophet");
    for _ in 0..3 {
        s.force_permanent_on_battlefield(1, "Island");
    }
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    s.advance_to_active_step(1, StepKind::Main);
    let divination = force_new_card_in_hand(&mut s, 1, "Divination");
    cast_card(&mut s, divination);
    let theirs = hand(&s, 1).len();
    let exiled = s.zone_size(1, ZoneType::Exile);
    pass_until(&mut s, ActionSpaceKind::Modal);
    assert_eq!(s.action_space().player, Some(PlayerId(1)));
    assert_eq!(s.action_space().actions.len(), 2);
    let mut outcomes = Vec::new();
    for mode in 0..2 {
        let mut branch = s.clone();
        choose(
            &mut branch,
            |a| matches!(a, Action::ChooseMode { mode: m, .. } if *m == mode),
        );
        settle(&mut branch);
        assert_eq!(hand(&branch, 1).len(), theirs, "no card is drawn");
        outcomes.push((
            branch.zone_size(1, ZoneType::Exile) - exiled,
            branch
                .battlefield_permanents_named(0, "Treasure Token")
                .len(),
        ));
    }
    outcomes.sort();
    // The first draw is ordered; the chosen replacement then decides the second.
    assert_ne!(outcomes[0], outcomes[1], "the two orders differ");
}

/// Player 0 casts Fall from Favor on `seat`'s Gray Ogre.
fn fall_from_favor_on(seat: usize) -> (Scenario, PermanentId) {
    let mut s = five_color_unfunded_setup(&["Fall from Favor", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(seat, "Gray Ogre");
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Fall from Favor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    (s, ogre)
}

/// CR 726.2: entering taps the enchanted creature and crowns the Aura's
/// controller.
#[test]
fn fall_from_favor_taps_its_creature_and_crowns_its_controller() {
    let (s, ogre) = fall_from_favor_on(1);
    assert!(tapped(&s, ogre));
    assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
}

/// CR 502.3: the enchanted creature skips its controller's untap step until
/// that player becomes the monarch.
#[test]
fn fall_from_favor_keeps_an_opposing_creature_tapped_until_its_controller_is_monarch() {
    let (mut s, ogre) = fall_from_favor_on(1);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(tapped(&s, ogre), "the Aura's controller is the monarch");
    s.game_mut().state.monarch = Some(PlayerId(1));
    s.advance_to_active_step(0, StepKind::Upkeep);
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert!(!tapped(&s, ogre), "its controller took the crown");
}

/// The check follows the enchanted creature's controller, not the Aura's:
/// on your own creature it untaps only while you are the monarch.
#[test]
fn fall_from_favor_on_your_own_creature_untaps_it_only_while_you_are_monarch() {
    let (mut s, ogre) = fall_from_favor_on(0);
    assert!(tapped(&s, ogre));
    let mut kept = s.clone();
    kept.advance_to_active_step(1, StepKind::Upkeep);
    kept.advance_to_active_step(0, StepKind::Upkeep);
    assert!(!tapped(&kept, ogre), "its controller is still the monarch");
    s.game_mut().state.monarch = Some(PlayerId(1));
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    assert!(tapped(&s, ogre), "the opponent took the crown");
}

/// CR 303.4f, 701.3a: an Aura entering attached to its host has become
/// attached, so "whenever an Aura becomes attached" watchers see it.
#[test]
fn an_aura_entering_attached_becomes_attached() {
    let mut s = five_color_unfunded_setup(&["Fall from Favor", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    let watcher = s.force_permanent_on_battlefield(0, "Gray Ogre");
    let watcher_card = card_of(&s, watcher);
    inject_ability(
        &mut s,
        watcher_card,
        TriggeredAbility {
            intervening_if: None,
            condition: TriggerCondition::BecomesAttached {
                subject: TriggerSubject::Matching {
                    whose: Default::default(),
                    another: false,
                    predicate: Box::new(managym::state::predicate::CardPredicate {
                        subtype: Some("Aura".into()),
                        ..Default::default()
                    }),
                },
            },
            program: vec![Effect::GainLife {
                who: PlayerSelector::You,
                amount: EffectValue::Fixed(1),
            }]
            .into(),
        },
    );
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Fall from Favor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(0, 21);
}

mod emberwilde_captain {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_setup, force_new_card_in_hand},
        play::{attack_with, attack_with_group, enter_and_settle, settle},
    };
    use managym::{
        agent::action::ActionSpaceKind, flow::turn::StepKind, state::game_object::PlayerId,
    };

    fn opponent_attacks(monarch: bool, hand: usize) -> crate::support::game::Scenario {
        let mut s = five_color_setup(&["Emberwilde Captain", "Gray Ogre"]);
        enter_and_settle(&mut s, "Emberwilde Captain");
        if !monarch {
            s.game_mut().state.monarch = Some(PlayerId(1));
        }
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, ogre);
        for _ in 0..hand {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareAttacker,
            "opponent declares attackers".into(),
        );
        attack_with(&mut s, ogre);
        settle(&mut s);
        s
    }

    #[test]
    fn becomes_the_monarch_when_it_enters() {
        let mut s = five_color_setup(&["Emberwilde Captain"]);
        enter_and_settle(&mut s, "Emberwilde Captain");
        assert_eq!(s.game().state.monarch, Some(PlayerId(0)));
    }

    #[test]
    fn deals_damage_equal_to_the_attackers_hand_size() {
        let s = opponent_attacks(true, 3);
        assert!(s.life(1) <= 17, "life {}", s.life(1));
    }

    #[test]
    fn does_nothing_when_you_are_not_the_monarch() {
        let s = opponent_attacks(false, 3);
        s.assert_life(1, 20);
    }

    fn attack_setup(
        ogres: usize,
        hand: usize,
        walker: bool,
    ) -> (
        crate::support::game::Scenario,
        Vec<managym::state::game_object::PermanentId>,
    ) {
        let mut s =
            five_color_setup(&["Emberwilde Captain", "Gray Ogre", "Jace, Telepath Unbound"]);
        enter_and_settle(&mut s, "Emberwilde Captain");
        if walker {
            crate::support::game::planeswalker_with_loyalty(&mut s, "Jace, Telepath Unbound", 3);
        }
        let attackers: Vec<_> = (0..ogres)
            .map(|_| {
                let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
                clear_summoning_sickness(&mut s, ogre);
                ogre
            })
            .collect();
        for _ in 0..hand {
            force_new_card_in_hand(&mut s, 1, "Gray Ogre");
        }
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_until(
            |s| s.action_space().kind == ActionSpaceKind::DeclareAttacker,
            "opponent declares attackers".into(),
        );
        (s, attackers)
    }

    /// CR 508.1b ruling: one trigger per attacking player, however many
    /// creatures that player attacks with.
    #[test]
    fn triggers_once_per_attacking_player() {
        let (mut s, ogres) = attack_setup(2, 1, false);
        let hand = s
            .game()
            .state
            .zones
            .zone_objects(managym::state::zone::ZoneType::Hand, PlayerId(1))
            .len() as i32;
        attack_with_group(&mut s, &ogres);
        settle(&mut s);
        assert_eq!(s.life(1), 20 - hand, "damaged once by the hand size");
    }

    /// An attack on a planeswalker you control does not attack you.
    #[test]
    fn does_not_trigger_when_only_a_planeswalker_is_attacked() {
        use managym::{agent::action::Action, flow::combat::AttackTarget};
        let (mut s, ogres) = attack_setup(1, 1, true);
        let ogre = ogres[0];
        crate::support::play::choose(
            &mut s,
            |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(AttackTarget::Permanent(_)), .. } if *permanent == ogre),
        );
        settle(&mut s);
        s.assert_life(1, 20);
    }

    /// The monarchy changing before the trigger resolves does not stop it.
    #[test]
    fn resolves_even_if_the_attacker_became_the_monarch() {
        let (mut s, ogres) = attack_setup(1, 1, false);
        let hand = s
            .game()
            .state
            .zones
            .zone_objects(managym::state::zone::ZoneType::Hand, PlayerId(1))
            .len() as i32;
        attack_with(&mut s, ogres[0]);
        s.game_mut().state.monarch = Some(PlayerId(1));
        settle(&mut s);
        assert_eq!(s.life(1), 20 - hand);
    }
}

/// CR 608.2b: Fall from Favor whose creature left before resolution is
/// countered on resolution, so it never enters and nobody becomes the monarch.
#[test]
fn fall_from_favor_with_an_illegal_target_never_enters_or_crowns() {
    use crate::support::game::move_card;
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Fall from Favor", "Gray Ogre"]);
    let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
    s.set_player_mana_pool(0, "2U");
    cast(&mut s, "Fall from Favor");
    assert!(s.choose_target(Target::Permanent(ogre)));
    spend_colorless(&mut s);
    let object = s.game().permanent_object(ogre).expect("ogre object");
    move_card(&mut s, object, ZoneType::Graveyard);
    settle(&mut s);
    assert!(s
        .battlefield_permanents_named(0, "Fall from Favor")
        .is_empty());
    assert_eq!(s.game().state.monarch, None);
}

mod courts {
    use super::*;
    use crate::support::{
        game::enters_battlefield_with_triggers,
        play::{pass_until, stack_departures},
    };
    use managym::flow::turn::StepKind;

    fn upkeep(names: &[&str], monarch: bool, court: &str) -> Scenario {
        let mut s = five_color_setup(names);
        s.force_permanent_on_battlefield(0, court);
        s.game_mut().state.monarch = monarch.then_some(PlayerId(0));
        s
    }

    #[test]
    fn courts_make_their_controller_the_monarch_when_they_enter() {
        for court in ["Court of Bounty", "Court of Grace"] {
            let mut s = five_color_setup(&[court]);
            assert_eq!(s.game().state.monarch, None);
            enters_battlefield_with_triggers(&mut s, 0, court);
            stack_departures(&mut s);
            settle(&mut s);
            assert_eq!(s.game().state.monarch, Some(PlayerId(0)), "{court}");
        }
    }

    /// CR 726.1: only one player is the monarch; another becoming the monarch
    /// stops the Court's controller being it.
    #[test]
    fn court_of_grace_makes_a_spirit_without_the_crown_and_an_angel_with_it() {
        for (monarch, token) in [(false, "Spirit Token"), (true, "Angel Token")] {
            let mut s = upkeep(&["Court of Grace"], monarch, "Court of Grace");
            s.advance_to_active_step(0, StepKind::Upkeep);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, token).len(), 1, "{token}");
            let other = if monarch {
                "Spirit Token"
            } else {
                "Angel Token"
            };
            assert!(s.battlefield_permanents_named(0, other).is_empty());
        }
    }

    #[test]
    fn court_of_grace_makes_an_opponent_monarch_spirit_only() {
        let mut s = upkeep(&["Court of Grace"], false, "Court of Grace");
        s.game_mut().state.monarch = Some(PlayerId(1));
        s.advance_to_active_step(0, StepKind::Upkeep);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Spirit Token").len(), 1);
    }

    #[test]
    fn court_of_bounty_only_offers_lands_unless_monarch() {
        for (monarch, creature_ok) in [(false, false), (true, true)] {
            let mut s = upkeep(
                &["Court of Bounty", "Gray Ogre", "Forest"],
                monarch,
                "Court of Bounty",
            );
            let ogre = move_to_hand(&mut s, "Gray Ogre");
            let forest = move_to_hand(&mut s, "Forest");
            s.advance_to_active_step(0, StepKind::Upkeep);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let offered = |id: ObjectId| {
                s.action_space()
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { object, .. } if *object == id))
            };
            assert!(offered(forest));
            assert_eq!(offered(ogre), creature_ok);
        }
    }

    /// Putting a land onto the battlefield is not a land play (ruling).
    #[test]
    fn court_of_bounty_land_does_not_use_the_land_drop() {
        let mut s = upkeep(&["Court of Bounty", "Forest"], false, "Court of Bounty");
        move_to_hand(&mut s, "Forest");
        s.advance_to_active_step(0, StepKind::Upkeep);
        pass_until(&mut s, ActionSpaceKind::LookAndSelect);
        choose(&mut s, |a| matches!(a, Action::SelectCard { .. }));
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(0, "Forest").len(), 1);
        assert_eq!(s.game().state.turn.lands_played, 0);
    }
}
