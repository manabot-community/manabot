//! Tests for cards filed in `src/akh.rs`, in card order.
use crate::support::game::{
    five_color_setup, force_new_card_in_hand, move_card, plant_in_graveyard,
};
use crate::support::inspect::permanent_named;
use crate::support::play::{bolt, enter_and_settle, settle};
use managym::state::card::Keyword;
use managym::state::game_object::PlayerId;
use managym::state::zone::ZoneType;

/// Enigma Drake's power counts instant and sorcery cards in its
/// controller's graveyard only, on the battlefield and in hand; its
/// toughness stays the printed 4.
#[test]
fn enigma_drake_counts_instants_and_sorceries_in_your_graveyard() {
    let mut s = five_color_setup(&[
        "Enigma Drake",
        "Stroke of Midnight",
        "Feed the Swarm",
        "Gray Ogre",
    ]);
    let drake = s.force_permanent_on_battlefield(0, "Enigma Drake");
    assert_eq!(s.game().characteristics(drake).pt(), (0, 4));
    plant_in_graveyard(&mut s, 0, "Stroke of Midnight");
    plant_in_graveyard(&mut s, 0, "Feed the Swarm");
    plant_in_graveyard(&mut s, 0, "Gray Ogre");
    plant_in_graveyard(&mut s, 1, "Stroke of Midnight");
    assert_eq!(s.game().characteristics(drake).pt(), (2, 4));
    let in_hand = force_new_card_in_hand(&mut s, 0, "Enigma Drake");
    assert_eq!(s.game().object_pt(in_hand), (2, 4));
    for zone in [ZoneType::Graveyard, ZoneType::Exile, ZoneType::Library] {
        let current = move_card(&mut s, in_hand, zone);
        assert_eq!(s.game().object_pt(current), (2, 4), "{zone:?}");
    }
}

#[test]
fn regal_caracal_tokens_keep_their_lifelink_after_the_lord_leaves() {
    let mut s = five_color_setup(&["Regal Caracal"]);
    let ordinary = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(0))
        .unwrap();
    let opponent = s
        .game_mut()
        .create_token("token.cat_1_1_w", PlayerId(1))
        .unwrap();
    let source = enter_and_settle(&mut s, "Regal Caracal");
    let lord = s
        .game()
        .characteristics(permanent_named(&s, "Regal Caracal"));
    assert_eq!(lord.pt(), (3, 3));
    assert!(!lord.keywords.has(Keyword::Lifelink));
    assert!(!s
        .game()
        .characteristics(opponent)
        .keywords
        .has(Keyword::Lifelink));
    let cats = s.battlefield_permanents_named(0, "Cat Token");
    assert_eq!(cats.len(), 3);
    assert!(cats.contains(&ordinary));
    for &cat in &cats {
        let view = s.game().characteristics(cat);
        assert_eq!(view.pt(), (2, 2));
        assert!(view.keywords.has(Keyword::Lifelink));
    }
    move_card(&mut s, source, ZoneType::Graveyard);
    for cat in cats {
        let view = s.game().characteristics(cat);
        assert_eq!(view.pt(), (1, 1));
        assert_eq!(view.keywords.has(Keyword::Lifelink), cat != ordinary);
    }
}

#[test]
fn cr_201_4a_dispossess_names_printed_artifacts() {
    use crate::support::{
        inspect::{now, offered_cards, zone_of},
        play::{cast, choose, choose_mode, resolve_top, select_card},
    };
    use managym::{
        agent::{action::Action, observation::Observation},
        cards::content_pack::default_content_pack,
        state::{
            card::CardType,
            effect::{Affected, EffectDuration, Modification},
            game_object::Target,
        },
    };

    let caster = PlayerId(0);
    let opponent = PlayerId(1);
    let mut s = five_color_setup(&["Dispossess", "Sol Ring"]);
    let island = s.force_permanent_on_battlefield(1, "Island");
    let island_object = s.game().permanent_object(island).unwrap();
    s.game_mut().apply_continuous(
        None,
        caster,
        [Affected::Object(island_object)],
        Modification::AddTypes(vec![CardType::Artifact]),
        EffectDuration::Indefinite,
    );
    assert!(s.game().characteristics(island).types.is_artifact());
    let graveyard_ring = plant_in_graveyard(&mut s, 1, "Sol Ring");
    let hand_ring = force_new_card_in_hand(&mut s, 1, "Sol Ring");
    s.set_player_mana_pool(0, "2B");
    cast(&mut s, "Dispossess");
    if s.action_space().actions.iter().any(|a| {
        matches!(a, Action::ChooseTarget { target: Target::Player(player), .. } if *player == opponent)
    }) {
        assert!(s.choose_target(Target::Player(opponent)));
    }
    resolve_top(&mut s);

    let pack = default_content_pack();
    let names = pack.name_candidates();
    let artifacts: Vec<_> = names
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            candidate
                .definition
                .is_some_and(|id| pack.definition(id).unwrap().types.is_artifact())
        })
        .map(|(row, _)| row)
        .collect();
    let group = Observation::for_player(s.game(), caster);
    let mut reachable = Vec::new();
    let mut ring = None;
    for (mode, action) in group.action_space.actions.iter().enumerate() {
        let [first, last] = action.name_group.unwrap();
        assert!(action.name_group_artifact_only);
        let mut branch = s.clone();
        choose_mode(&mut branch, mode);
        let leaf = Observation::for_player(branch.game(), caster);
        let offers = leaf.action_space.actions;
        assert!(offers.len() <= managym::cards::names::NAME_BRANCHING);
        for (choice, action) in offers.iter().enumerate() {
            let row = action.name_index.unwrap();
            assert!((first..=last).contains(&row));
            reachable.push(row);
            if names.get(row).unwrap().name == "Sol Ring" {
                ring = Some((branch.clone(), choice));
            }
        }
    }
    assert_eq!(reachable, artifacts);

    // Sol Ring is outside Standard. Dispossess can name it and can stop
    // before taking even a public match because it says "any number."
    let (mut s, choice) = ring.expect("Sol Ring is a legal name");
    choose_mode(&mut s, choice);
    assert!(offered_cards(&s).contains(&graveyard_ring));
    assert!(offered_cards(&s).contains(&hand_ring));
    let mut none = s.clone();
    choose(&mut none, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&none, graveyard_ring), Some(ZoneType::Graveyard));
    select_card(&mut s, graveyard_ring);
    select_card(&mut s, hand_ring);
    choose(&mut s, |a| matches!(a, Action::Decline { .. }));
    assert_eq!(zone_of(&s, now(&s, graveyard_ring)), Some(ZoneType::Exile));
    assert_eq!(zone_of(&s, now(&s, hand_ring)), Some(ZoneType::Exile));
}

/// CR 709.4c, 601.2f, 202.3. Oracle counts a split card once and preserves both blue pips.
#[test]
fn cryptic_serpent_counts_cards_and_only_reduces_generic_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand, plant_in_graveyard},
        inspect::top_spell,
        play::{cast_card, castable_with_pool},
    };
    let mut s =
        five_color_unfunded_setup(&["Cryptic Serpent", "Commit // Memory", "Divination", "Opt"]);
    let serpent = move_to_hand(&mut s, "Cryptic Serpent");
    plant_in_graveyard(&mut s, 0, "Commit // Memory");
    plant_in_graveyard(&mut s, 0, "Island");
    assert!(!castable_with_pool(&mut s, "3UU", serpent));
    assert!(castable_with_pool(&mut s, "4UU", serpent));
    for name in ["Divination", "Opt", "Divination", "Opt", "Opt"] {
        plant_in_graveyard(&mut s, 0, name);
    }
    assert!(!castable_with_pool(&mut s, "U", serpent));
    assert!(castable_with_pool(&mut s, "UU", serpent));
    cast_card(&mut s, serpent);
    assert_eq!(top_spell(&s).spent.total(), 2);
    assert_eq!(s.game().state[top_spell(&s).object].mana_value_with_x(0), 7);
}

/// Doomed Dissenter leaves a 2/2 black Zombie behind.
#[test]
fn doomed_dissenter_leaves_a_zombie() {
    let mut s = five_color_setup(&["Doomed Dissenter", "Lightning Bolt"]);
    let dissenter = s.force_permanent_on_battlefield(0, "Doomed Dissenter");
    bolt(&mut s, dissenter);
    settle(&mut s);
    let zombies = s.battlefield_permanents_named(0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert_eq!(s.game().characteristics(zombies[0]).pt(), (2, 2));
}

/// Vizier lets its controller cast the top creature card only at that card's
/// own timing: a flash creature, or one granted flash by a static ability, at
/// instant speed; any other creature card waits for a main phase (XMage
/// `VizierOfTheMenagerieTest` flash cases; Whirlwing Stormbrood's Dragon grant
/// stands in for Yeva's green grant, Ambush Wolf for Skylasher).
#[test]
fn vizier_casts_the_top_creature_at_instant_speed_only_with_flash() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::can_cast,
        play::cast_card,
    };
    use managym::flow::turn::StepKind;

    for (top, grant, castable) in [
        ("Shivan Dragon", true, true),
        ("Gray Ogre", true, false),
        ("Ambush Wolf", false, true),
        ("Gray Ogre", false, false),
    ] {
        let mut s = five_color_unfunded_setup(&[
            "Vizier of the Menagerie",
            "Whirlwing Stormbrood",
            "Shivan Dragon",
            "Gray Ogre",
            "Ambush Wolf",
        ]);
        s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
        if grant {
            s.force_permanent_on_battlefield(0, "Whirlwing Stormbrood");
        }
        let [card] = pin_top(&mut s, &[top]).try_into().unwrap();
        s.set_player_mana_pool(0, "WWWWWW");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(can_cast(&s, card), "{top} at sorcery timing");
        s.advance_to_step(StepKind::BeginningOfCombat);
        s.set_player_mana_pool(0, "WWWWWW");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, card), castable, "{top}, grant={grant}");
        let mut opponent_turn = s.clone();
        opponent_turn.advance_to_active_step(1, StepKind::Main);
        opponent_turn.set_player_mana_pool(0, "WWWWWW");
        opponent_turn.pass_priority();
        assert_eq!(opponent_turn.action_space().player, Some(PlayerId(0)));
        assert_eq!(
            can_cast(&opponent_turn, card),
            castable,
            "{top} on the opponent's turn"
        );
        if castable {
            cast_card(&mut s, card);
            settle(&mut s);
            assert_eq!(s.battlefield_permanents_named(0, top).len(), 1);
        }
    }
}

/// Mana of any type pays for creature spells only, and only while Vizier is
/// on the battlefield (XMage `testCanCastCreaturesWithAnyMana`,
/// `testCantCastNonCreatureWithAnyMana`, `testCanCastNonCreatureWithCorrectMana`,
/// `testOtherZones`; Raging Goblin and Lightning Bolt stand in for Bloodcrazed
/// Goblin and Banners Raised).
#[test]
fn vizier_spends_any_mana_only_on_creature_spells_from_the_battlefield() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::can_cast,
        play::cast_card,
    };

    let mut s = five_color_unfunded_setup(&[
        "Vizier of the Menagerie",
        "Raging Goblin",
        "Lightning Bolt",
        "Llanowar Elves",
    ]);
    // Vizier in hand, library and graveyard grants nothing.
    let elves = move_to_hand(&mut s, "Llanowar Elves");
    move_to_hand(&mut s, "Vizier of the Menagerie");
    plant_in_graveyard(&mut s, 0, "Vizier of the Menagerie");
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, elves));

    s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
    let goblin = move_to_hand(&mut s, "Raging Goblin");
    let bolt = move_to_hand(&mut s, "Lightning Bolt");
    s.set_player_mana_pool(0, "G");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, goblin) && can_cast(&s, elves));
    assert!(
        !can_cast(&s, bolt),
        "a noncreature spell needs its own color"
    );
    s.set_player_mana_pool(0, "R");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, bolt));
    s.set_player_mana_pool(0, "G");
    s.game_mut().scenario_refresh_priority().unwrap();
    cast_card(&mut s, goblin);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Raging Goblin").len(), 1);
}

#[test]
fn vizier_keeps_the_next_library_card_private_until_casting_finishes() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_cast, card_of, library_top, top_spell, zone_of},
        play::{cast_card, select_card},
    };
    use managym::{
        agent::observation::Observation,
        state::{
            ability::Condition, card::AlternativeCost, game_object::ObjectId, mana::ManaCost,
            player::ManaPayment,
        },
    };

    for alternative in [false, true] {
        let mut s = five_color_unfunded_setup(&[
            "Vizier of the Menagerie",
            "Arbiter of Woe",
            "Gray Ogre",
            "Bear Cub",
        ]);
        s.game_mut().mana_payment[0] = ManaPayment::Auto;
        s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
        let [arbiter, next] = pin_top(&mut s, &["Arbiter of Woe", "Bear Cub"])
            .try_into()
            .unwrap();
        if alternative {
            // Give the real spell an alternate mana payment. Its printed
            // sacrifice is still owed on either payment path (CR 118.9d).
            s.game_mut().state[arbiter]
                .alternative_costs
                .push(AlternativeCost::pay_mana(
                    ManaCost::parse("{1}{B}"),
                    Condition::YourTurn,
                ));
        }
        let looks = |s: &crate::support::game::Scenario, viewer, card: ObjectId| {
            let obs = Observation::for_player(s.game(), PlayerId(viewer));
            obs.agent_cards
                .iter()
                .chain(&obs.opponent_cards)
                .any(|o| o.zone == ZoneType::Library && o.id == s.game().state[card].id.0 as i32)
        };
        let mut without_priority = s.clone();
        without_priority.pass_priority();
        assert_eq!(without_priority.action_space().player, Some(PlayerId(1)));
        assert!(without_priority.game().state.stack_objects.is_empty());
        assert!(looks(&without_priority, 0, arbiter));
        assert!(!looks(&without_priority, 1, arbiter));

        s.set_player_mana_pool(0, if alternative { "B" } else { "3BB" });
        s.game_mut().scenario_refresh_priority().unwrap();
        assert!(!can_cast(&s, arbiter), "mana is still owed");
        let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let spare = s.force_permanent_on_battlefield(0, "Bear Cub");
        let sacrifice = card_of(&s, ogre);
        s.set_player_mana_pool(0, if alternative { "1B" } else { "4BB" });
        cast_card(&mut s, arbiter);
        assert_eq!(library_top(&s, 0), next);
        assert!(!looks(&s, 0, next));
        assert!(!looks(&s, 1, next));
        select_card(&mut s, sacrifice);
        assert_eq!(zone_of(&s, sacrifice), Some(ZoneType::Graveyard));
        assert_eq!(top_spell(&s).spent.total(), if alternative { 2 } else { 6 });
        assert!(looks(&s, 0, next), "cast, not resolution, unlocks the look");
        assert!(!looks(&s, 1, next));
        assert!(s.game().state.permanents[spare].is_some());
    }
}

#[test]
fn vizier_does_not_make_the_library_top_a_card_in_hand() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_activate_card, can_cast, offered_cards},
        play::{cast_card, pass_until},
    };
    use managym::agent::action::ActionSpaceKind;

    let mut s = five_color_unfunded_setup(&[
        "Vizier of the Menagerie",
        "Saber-Tooth Moose-Lion",
        "Burglar Rat",
        "Gray Ogre",
        "Bear Cub",
        "Hill Giant",
    ]);
    s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
    let rat = crate::support::game::move_from_library(&mut s, 1, "Burglar Rat", ZoneType::Hand);
    for name in ["Gray Ogre", "Bear Cub", "Hill Giant"] {
        crate::support::game::move_to_hand(&mut s, name);
    }
    let lion = pin_top(&mut s, &["Saber-Tooth Moose-Lion"])[0];
    s.set_player_mana_pool(0, "7");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, lion));
    assert!(!can_activate_card(&s, lion));

    s.advance_to_active_step(1, managym::flow::turn::StepKind::Main);
    s.set_player_mana_pool(1, "1B");
    cast_card(&mut s, rat);
    pass_until(&mut s, ActionSpaceKind::Discard);
    assert!(offered_cards(&s).len() >= 2);
    assert!(!offered_cards(&s).contains(&lion));
}

/// Vizier of the Menagerie lets its controller cast the top creature card,
/// but Dryad Arbor is a land and can't be cast (CR 305.9, 601.2), nor does
/// the permission let it be played.
#[test]
fn vizier_cannot_cast_or_play_a_land_creature_from_the_top() {
    use crate::support::{
        game::{five_color_unfunded_setup, pin_top},
        inspect::{can_cast, has_action},
    };
    use managym::agent::action::Action;

    for top in ["Dryad Arbor", "Gray Ogre"] {
        let mut s =
            five_color_unfunded_setup(&["Vizier of the Menagerie", "Dryad Arbor", "Gray Ogre"]);
        s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
        let [card] = pin_top(&mut s, &[top]).try_into().unwrap();
        s.set_player_mana_pool(0, "GGGGGG");
        s.game_mut().scenario_refresh_priority().unwrap();
        assert_eq!(can_cast(&s, card), top == "Gray Ogre", "{top}");
        assert!(!has_action(
            &s,
            |a| matches!(a, Action::PlayLand { object, .. } if *object == card)
        ));
    }
}

#[test]
fn vizier_keeps_jegantha_mana_eligible_after_the_generic_pip_is_funded() {
    use crate::support::{
        game::{clear_summoning_sickness, five_color_unfunded_setup, pin_top},
        inspect::{can_cast, top_spell},
        play::{cast_card, tap_for_mana},
    };

    let name = "Heartfire Immolator";
    let mut s =
        five_color_unfunded_setup(&["Vizier of the Menagerie", "Jegantha, the Wellspring", name]);
    let player = PlayerId(0);
    s.force_permanent_on_battlefield(0, "Vizier of the Menagerie");
    let jegantha = s.force_permanent_on_battlefield(0, "Jegantha, the Wellspring");
    clear_summoning_sickness(&mut s, jegantha);
    let card = pin_top(&mut s, &[name])[0];
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, card));
    s.set_player_mana_pool(0, "C");
    cast_card(&mut s, card);

    s.assert_exact_restore(|s| {
        let context = s.game().decision_context(player).unwrap();
        assert_eq!(context.mana_cost.0.as_deref(), Some("{1}{Any}"));
        assert_eq!(context.mana_progress.unwrap().remaining, "{Any}");
        assert!(s.game().continuation_frames(player).iter().any(|frame| {
            frame.any_mana == 1
                && frame
                    .mana_remaining
                    .as_ref()
                    .is_some_and(|cost| cost.any_mana == 1 && cost.cost[6] == 1)
        }));

        tap_for_mana(s, jegantha);
        let spent = top_spell(s).spent.mana();
        assert_eq!(spent.len(), 2);
        let source = s.game().state.permanents[jegantha].as_ref().unwrap().object;
        use managym::state::mana::Color;
        assert!(spent
            .iter()
            .any(|unit| unit.color == Color::Colorless as u8));
        assert!(spent
            .iter()
            .any(|unit| unit.source.is_some_and(|origin| origin.object == source)));
    });
}

/// Anointed Procession doubles tokens created under its controller's control
/// and leaves the opponent's token creation alone.
#[test]
fn anointed_procession_doubles_only_its_controllers_tokens() {
    use crate::support::play::play_and_settle;
    for (owner, copies, goblins) in [(0, 1, 4), (0, 2, 8), (0, 3, 16), (1, 1, 2)] {
        let mut s = five_color_setup(&["Anointed Procession", "Dragon Fodder"]);
        for _ in 0..copies {
            s.force_permanent_on_battlefield(owner, "Anointed Procession");
        }
        play_and_settle(&mut s, "Dragon Fodder");
        crate::assert_creature_tokens(
            &s,
            "Goblin",
            goblins,
            (1, 1),
            &[managym::state::mana::Color::Red],
            &[],
        );
    }
}

#[test]
fn anointed_procession_doubles_each_kind_in_one_entry_batch() {
    use crate::support::{
        inspect::{counters, keywords},
        play::{cast, spend_colorless, target_opponent},
    };

    for copies in 0..=1 {
        let mut s = five_color_setup(&[
            "Anointed Procession",
            "Face Yourself",
            "Good-Fortune Unicorn",
            "Gray Ogre",
        ]);
        for _ in 0..copies {
            s.force_permanent_on_battlefield(0, "Anointed Procession");
        }
        s.force_permanent_on_battlefield(1, "Good-Fortune Unicorn");
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        cast(&mut s, "Face Yourself");
        target_opponent(&mut s);
        spend_colorless(&mut s);
        settle(&mut s);

        for (name, expected_counters) in [
            ("Good-Fortune Unicorn", (1 << copies) - 1),
            ("Gray Ogre", 1 << copies),
        ] {
            let tokens = s.battlefield_permanents_named(0, name);
            assert_eq!(tokens.len(), 1 << copies, "{name}");
            let view = s.game().characteristics(tokens[0]);
            for token in tokens {
                assert_eq!(s.game().characteristics(token), view);
                assert!(keywords(&s, token).has(Keyword::Haste));
                // Every Unicorn can see every other member of the batch enter.
                assert_eq!(counters(&s, token), expected_counters);
            }
        }
    }
}

#[test]
fn regal_caracal_does_not_duplicate_lifelink() {
    let mut s = five_color_setup(&["Regal Caracal"]);
    enter_and_settle(&mut s, "Regal Caracal");
    let attacker = s.battlefield_permanents_named(0, "Cat Token")[0];
    crate::support::cards::assert_one_lifelink_gain(&mut s, attacker, 2);
}

/// Indestructible, and {5} makes any five colors, all at once.
#[test]
fn cascading_cataracts_survives_and_filters_into_five_mana() {
    use crate::support::{
        game::{five_color_unfunded_setup, force_new_card_in_hand},
        inspect::can_cast,
        play::{cast_card, settle},
    };
    use managym::state::{card::Keyword, player::ManaPayment};

    let mut s = five_color_unfunded_setup(&["Cascading Cataracts", "Sliver Overlord"]);
    s.game_mut().mana_payment = [ManaPayment::Auto; 2];
    let land = s.force_permanent_on_battlefield(0, "Cascading Cataracts");
    assert!(s
        .game()
        .characteristics(land)
        .keywords
        .has(Keyword::Indestructible));
    let overlord = force_new_card_in_hand(&mut s, 0, "Sliver Overlord");
    s.set_player_mana_pool(0, "4");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(!can_cast(&s, overlord), "{{4}} cannot pay the {{5}}");
    s.set_player_mana_pool(0, "5");
    s.game_mut().scenario_refresh_priority().unwrap();
    assert!(can_cast(&s, overlord));
    cast_card(&mut s, overlord);
    settle(&mut s);
    assert_eq!(
        s.battlefield_permanents_named(0, "Sliver Overlord").len(),
        1
    );
}

mod glorybringer {
    use crate::support::game::{clear_summoning_sickness, five_color_setup, Scenario};
    use crate::support::inspect::{permanent_named, tapped};
    use crate::support::play::settle;
    use managym::agent::action::{Action, ActionSpaceKind};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PermanentId;

    /// Declare `attacker` attacking, exerted or not, declining everything else.
    fn attack(s: &mut Scenario, attacker: PermanentId, exert: bool) {
        while s.action_space().kind == ActionSpaceKind::DeclareAttacker {
            let index = s.action_space().actions.iter().position(|action| {
                matches!(action, Action::DeclareAttacker { permanent, attack: Some(_), exert: e, .. }
                    if *permanent == attacker && *e == exert)
            });
            match index {
                Some(index) => s.step_action(index),
                None => s.decline_attack(),
            }
        }
    }

    fn setup() -> (Scenario, PermanentId) {
        let mut s = five_color_setup(&["Glorybringer", "Gray Ogre"]);
        let dragon = s.force_permanent_on_battlefield(0, "Glorybringer");
        clear_summoning_sickness(&mut s, dragon);
        s.advance_to_step(StepKind::DeclareAttackers);
        (s, dragon)
    }

    /// Both an exerting and a plain attack are offered (CR 701.43a); exerting
    /// deals 4 to a non-Dragon creature before blockers, and the dragon skips
    /// its controller's next untap step but untaps in the one after.
    #[test]
    fn exerting_deals_four_damage_and_skips_one_untap() {
        let mut s = five_color_setup(&["Glorybringer", "Gray Ogre"]);
        let dragon = s.force_permanent_on_battlefield(0, "Glorybringer");
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        clear_summoning_sickness(&mut s, dragon);
        s.advance_to_step(StepKind::DeclareAttackers);
        let offers = &s.action_space().actions;
        assert!(offers.iter().any(|a| matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(_),
                exert: true,
                ..
            }
        )));
        assert!(offers.iter().any(|a| matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(_),
                exert: false,
                ..
            }
        )));
        attack(&mut s, dragon, true);
        settle(&mut s);
        assert!(
            s.battlefield_permanents_named(1, "Gray Ogre").is_empty(),
            "{ogre:?}"
        );
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(tapped(&s, permanent_named(&s, "Glorybringer")));
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, permanent_named(&s, "Glorybringer")));
    }

    /// A recorded exerting-attack Command replays across a cold snapshot
    /// restore and an in-memory fork to the same state digest, and the
    /// exerted declaration differs from another offer.
    #[test]
    fn recorded_exert_command_replays_across_cold_restore_and_fork() {
        use managym::decision::Command;
        let (mut s, _dragon) = setup();
        s.force_permanent_on_battlefield(1, "Gray Ogre");
        let snapshot = s.snapshot();
        let mut env = snapshot.restore(Default::default()).unwrap();
        let mut cold = snapshot.restore(Default::default()).unwrap();
        let mut fork = env.fork().unwrap();
        let frame = env.semantic_decision_frame().unwrap();
        let command_for = |suffix: &str| {
            let offer = frame
                .offers
                .iter()
                .find(|o| o.label.ends_with(suffix))
                .unwrap_or_else(|| {
                    panic!(
                        "no offer ending {suffix}: {:?}",
                        frame
                            .offers
                            .iter()
                            .map(|o| o.label.clone())
                            .collect::<Vec<_>>()
                    )
                });
            Command {
                command_id: suffix.into(),
                expected_revision: frame.revision,
                offer_id: offer.id.0,
                object_preconditions: vec![],
            }
        };
        let exert = command_for("with Glorybringer (exert)");
        let recorded = serde_json::to_string(&exert).unwrap();
        env.execute_semantic_command(&exert).unwrap();
        cold.execute_semantic_command(&serde_json::from_str(&recorded).unwrap())
            .unwrap();
        fork.execute_semantic_command(&exert).unwrap();
        let digest = env.state_digest().unwrap();
        assert_eq!(cold.state_digest().unwrap(), digest);
        assert_eq!(fork.state_digest().unwrap(), digest);

        let mut plain = snapshot.restore(Default::default()).unwrap();
        plain
            .execute_semantic_command(&command_for("DeclareAttacker"))
            .unwrap();
        assert_ne!(plain.state_digest().unwrap(), digest);
    }

    /// Attacking without exert queues no trigger and untaps normally.
    #[test]
    fn declining_to_exert_deals_no_damage_and_untaps_normally() {
        let (mut s, dragon) = setup();
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        attack(&mut s, dragon, false);
        settle(&mut s);
        assert_eq!(s.battlefield_permanents_named(1, "Gray Ogre"), vec![ogre]);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, permanent_named(&s, "Glorybringer")));
    }

    /// CR 701.43a: the exert choice is part of the declaration, so the
    /// decision surface offers plain and exerted attacks as distinct single
    /// offers rather than a grouped plan with no exert flag.
    #[test]
    fn decision_surface_offers_exert_as_distinct_single_offers() {
        let (s, _) = setup();
        let decision = s
            .game()
            .decision(Some(managym::state::game_object::PlayerId(0)))
            .expect("attack decision");
        assert_eq!(
            decision.spec,
            managym::flow::decision_group::DecisionSpec::Single
        );
        let labels: Vec<_> = decision.offers.iter().map(|o| o.label.as_str()).collect();
        assert!(
            labels
                .iter()
                .any(|l| l.ends_with("with Glorybringer (exert)")),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.ends_with("with Glorybringer")),
            "{labels:?}"
        );
    }

    /// Exert is still offered with no legal target for its trigger; the
    /// creature stays exerted (Glorybringer ruling, 2017-04-18).
    #[test]
    fn exert_is_legal_without_a_target_and_still_exerts() {
        let (mut s, dragon) = setup();
        attack(&mut s, dragon, true);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(tapped(&s, permanent_named(&s, "Glorybringer")));
    }

    /// A Dragon is never a legal target for the reflexive trigger.
    #[test]
    fn exert_trigger_cannot_target_dragons() {
        let (mut s, dragon) = setup();
        let other = s.force_permanent_on_battlefield(1, "Glorybringer");
        attack(&mut s, dragon, true);
        settle(&mut s);
        assert_eq!(
            s.battlefield_permanents_named(1, "Glorybringer"),
            vec![other]
        );
    }

    /// Exert and plain attacks on a player differ in the observation's offer
    /// description, not only in the policy input.
    #[test]
    fn exert_offer_is_described_in_the_observation() {
        use managym::agent::observation::Observation;
        use managym::state::game_object::PlayerId;
        let (s, _) = setup();
        let observation = Observation::for_player(s.game(), PlayerId(0));
        let offers = &observation.action_space.actions;
        let described = |exert: bool| {
            offers
                .iter()
                .zip(&s.action_space().actions)
                .filter(|(_, a)| matches!(a, Action::DeclareAttacker { attack: Some(_), exert: e, .. } if *e == exert))
                .map(|(o, _)| o.description.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            described(true),
            vec![Some("Attack Seat 2 with Glorybringer (exert)".to_string())]
        );
        assert_eq!(described(false), vec![None]);
    }

    /// An exerted creature already untapped at its next untap step loses the
    /// exert effect without doing anything, so a later plain attack untaps
    /// normally (Glorybringer ruling, 2017-04-18).
    #[test]
    fn exert_expires_when_the_creature_is_already_untapped() {
        let (mut s, dragon) = setup();
        attack(&mut s, dragon, true);
        settle(&mut s);
        s.game_mut().state.permanents[dragon]
            .as_mut()
            .unwrap()
            .tapped = false;
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, dragon));
        s.advance_to_step(StepKind::DeclareAttackers);
        attack(&mut s, dragon, false);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        assert!(!tapped(&s, dragon));
    }

    /// A stolen Glorybringer exerted this turn untaps in its owner's next
    /// untap step, since only its exerting controller's untap step is skipped
    /// (Glorybringer ruling, 2017-04-18).
    #[test]
    fn stolen_exerted_dragon_untaps_in_its_owners_untap_step() {
        use crate::support::play::cast;
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&["Glorybringer", "Act of Treason"]);
        let dragon = s.force_permanent_on_battlefield(1, "Glorybringer");
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "2R");
        cast(&mut s, "Act of Treason");
        assert!(s.choose_target(Target::Permanent(dragon)));
        settle(&mut s);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack(&mut s, dragon, true);
        settle(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        assert!(!tapped(&s, dragon));
    }
}

mod soul_scar_mage {
    use super::*;
    use crate::support::{
        game::{clear_summoning_sickness, set_counters, until_end_of_turn, Scenario},
        inspect::{counters_of, mode_labels, permanent},
        play::{activate, attack_with, cast, cast_card, choose, choose_mode, pass_until},
    };
    use managym::{
        agent::action::{Action, ActionSpaceKind},
        flow::{event::GameEvent, turn::StepKind},
        state::{
            card::Keywords,
            effect::Modification,
            game_object::{PermanentId, Target},
            permanent::CounterKind::{MinusOneMinusOne, PlusOnePlusOne},
            player::ManaPayment,
        },
    };
    const MAGE: &str = "Soul-Scar Mage";
    const WALL: &str = "Wall of Stone";

    fn setup(extra: &[&str]) -> (Scenario, PermanentId, PermanentId) {
        let mut names = vec![MAGE, WALL, "Lightning Bolt"];
        names.extend_from_slice(extra);
        let mut s = five_color_setup(&names);
        s.game_mut().mana_payment = [ManaPayment::Auto; 2];
        let mage = s.force_permanent_on_battlefield(0, MAGE);
        let wall = s.force_permanent_on_battlefield(1, WALL);
        (s, mage, wall)
    }

    #[test]
    fn prowess_and_indestructible() {
        let (mut s, mage, _) = setup(&["Hill Giant"]);
        cast(&mut s, "Hill Giant");
        settle(&mut s);
        assert_eq!(s.game().characteristics(mage).pt(), (1, 2));
        let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
        until_end_of_turn(
            &mut s,
            giant,
            Modification::AddKeywords(Keywords::of(&[Keyword::Indestructible])),
        );
        bolt(&mut s, giant);
        settle(&mut s);
        assert!(s.game().state.permanents[giant].is_none());
        assert_eq!(s.game().characteristics(mage).pt(), (2, 3));
        s.advance_to_active_step(1, StepKind::Main);
        assert_eq!(s.game().characteristics(mage).pt(), (1, 2));
    }

    #[test]
    fn affected_controller_orders_damage() {
        for (other, seat, expected) in [("Twinflame Tyrant", 0, 6), ("Crystal Barricade", 1, 0)] {
            let (mut s, _, wall) = setup(&[other]);
            s.force_permanent_on_battlefield(seat, other);
            bolt(&mut s, wall);
            pass_until(&mut s, ActionSpaceKind::Modal);
            assert_eq!(s.action_space().player, Some(PlayerId(1)));
            let labels = mode_labels(&s);
            assert_eq!(labels.len(), 2);
            for (first, count) in [(MAGE, 3), (other, expected)] {
                let mut branch = s.clone();
                choose_mode(
                    &mut branch,
                    labels
                        .iter()
                        .position(|label| label.starts_with(first))
                        .unwrap(),
                );
                settle(&mut branch);
                assert_eq!(counters_of(&branch, wall, MinusOneMinusOne), count);
                assert_eq!(permanent(&branch, wall).damage, 0);
            }
        }
    }

    #[test]
    fn unpreventable_damage() {
        let (mut s, _, _) = setup(&["Urza's Rage", "Darksteel Colossus"]);
        let colossus = s.force_permanent_on_battlefield(1, "Darksteel Colossus");
        cast(&mut s, "Urza's Rage");
        choose(&mut s, |a| matches!(a, Action::PayCost { .. }));
        assert!(s.choose_target(Target::Permanent(colossus)));
        settle(&mut s);
        assert_eq!(counters_of(&s, colossus, MinusOneMinusOne), 10);
        assert_eq!(permanent(&s, colossus).damage, 0);
    }

    #[test]
    fn fight_uses_each_sources_controller() {
        for caster in [0, 1] {
            let (mut s, _, _) = setup(&["Bushwhack", "Vampire Nighthawk", "Hill Giant"]);
            s.advance_to_active_step(caster, StepKind::Main);
            let hawk = s.force_permanent_on_battlefield(0, "Vampire Nighthawk");
            let giant = s.force_permanent_on_battlefield(1, "Hill Giant");
            let spell = force_new_card_in_hand(&mut s, caster, "Bushwhack");
            s.set_player_mana_pool(caster, "G");
            cast_card(&mut s, spell);
            choose_mode(&mut s, 1);
            for seat in [caster, 1 - caster] {
                assert!(s.choose_target(Target::Permanent([hawk, giant][seat])));
            }
            settle(&mut s);
            s.assert_life(0, 20);
            assert!(s.game().state.permanents[hawk].is_none());
            assert_eq!(permanent(&s, giant).damage, 0);
            assert_eq!(counters_of(&s, giant, MinusOneMinusOne), 2);
        }
    }

    #[test]
    fn stolen_firebrand_uses_last_controller() {
        let (mut s, _, wall) = setup(&["Act of Treason", "Fanatical Firebrand"]);
        let firebrand = s.force_permanent_on_battlefield(1, "Fanatical Firebrand");
        cast(&mut s, "Act of Treason");
        assert!(s.choose_target(Target::Permanent(firebrand)));
        settle(&mut s);
        activate(&mut s, firebrand, 0);
        assert!(s.choose_target(Target::Permanent(wall)));
        assert!(s.game().state.permanents[firebrand].is_none());
        settle(&mut s);
        assert_eq!(counters_of(&s, wall, MinusOneMinusOne), 1);
        assert_eq!(permanent(&s, wall).damage, 0);
    }

    #[test]
    fn prohibited_placement_erases_damage() {
        let (mut s, _, wall) = setup(&["Blossombind", "Doubling Season"]);
        cast(&mut s, "Blossombind");
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        s.force_permanent_on_battlefield(1, "Doubling Season");
        bolt(&mut s, wall);
        settle(&mut s);
        assert_eq!(permanent(&s, wall).damage, 0);
        assert_eq!(counters_of(&s, wall, MinusOneMinusOne), 0);
        assert!(!s.game().state.events.iter().any(|e| matches!(
            e,
            GameEvent::DamageDealt { .. } | GameEvent::CountersPut { .. }
        )));
    }

    #[test]
    fn simultaneous_packets_keep_placement_attribution() {
        let doc = "Doc Samson, Super Psychiatrist";
        let (mut s, mage, wall) = setup(&["Pyroclasm", "Doubling Season", doc]);
        let second = s.force_permanent_on_battlefield(1, WALL);
        set_counters(&mut s, wall, PlusOnePlusOne, 1);
        s.force_permanent_on_battlefield(1, "Doubling Season");
        s.force_permanent_on_battlefield(1, doc);
        cast(&mut s, "Pyroclasm");
        settle(&mut s);
        assert_eq!(permanent(&s, mage).damage, 2);
        assert_eq!(counters_of(&s, wall, PlusOnePlusOne), 0);
        assert_eq!(counters_of(&s, wall, MinusOneMinusOne), 3);
        assert_eq!(counters_of(&s, second, MinusOneMinusOne), 4);
        assert!(s.game().state.events.iter().any(|e| matches!(
            e, GameEvent::CountersPut { permanent, by: PlayerId(0), count: 4, .. }
                if *permanent == wall
        )));
    }

    #[test]
    fn combat_still_marks_damage() {
        let (mut s, mage, wall) = setup(&[]);
        clear_summoning_sickness(&mut s, mage);
        s.advance_to_step(StepKind::DeclareAttackers);
        attack_with(&mut s, mage);
        s.advance_to_step(StepKind::DeclareBlockers);
        s.declare_block();
        s.advance_to_step(StepKind::EndOfCombat);
        assert_eq!(permanent(&s, wall).damage, 1);
        assert_eq!(counters_of(&s, wall, MinusOneMinusOne), 0);
    }

    #[test]
    fn opponents_spell_still_damages_their_own_creature() {
        let (mut s, _, wall) = setup(&[]);
        s.advance_to_active_step(1, StepKind::Main);
        let spell = force_new_card_in_hand(&mut s, 1, "Lightning Bolt");
        s.set_player_mana_pool(1, "R");
        cast_card(&mut s, spell);
        assert!(s.choose_target(Target::Permanent(wall)));
        settle(&mut s);
        assert_eq!(permanent(&s, wall).damage, 3);
    }

    #[test]
    fn player_friendly_creature_and_departed_mage() {
        let (mut s, mage, wall) = setup(&[]);
        let own = s.force_permanent_on_battlefield(0, WALL);
        cast(&mut s, "Lightning Bolt");
        assert!(s.choose_target(Target::Player(PlayerId(1))));
        settle(&mut s);
        s.assert_life(1, 17);
        bolt(&mut s, own);
        settle(&mut s);
        assert_eq!(permanent(&s, own).damage, 3);
        bolt(&mut s, wall);
        let object = permanent(&s, mage).object;
        move_card(&mut s, object, ZoneType::Graveyard);
        settle(&mut s);
        assert_eq!(permanent(&s, wall).damage, 3);
    }
}

mod approach_of_the_second_sun {
    use crate::support::game::{five_color_setup, plant_in_graveyard, shorten_library};
    use crate::support::inspect::library;
    use crate::support::play::{cast, resolve_top, spend_colorless};
    use managym::flow::turn::StepKind;
    use managym::state::game_object::PlayerId;
    use managym::state::zone::ZoneType;

    const APPROACH: &str = "Approach of the Second Sun";

    fn name_at(s: &crate::support::game::Scenario, index: usize) -> String {
        let object = library(s, 0)[index];
        s.game().state[object].name.to_string()
    }

    /// The first cast gains 7 and goes seventh from the top: six cards come
    /// off before it.
    #[test]
    fn first_cast_gains_seven_and_goes_seventh_from_the_top() {
        let mut s = five_color_setup(&[APPROACH]);
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.assert_life(0, 27);
        let cards = library(&s, 0);
        assert_eq!(name_at(&s, cards.len() - 7), APPROACH);
        s.assert_zone_size(0, ZoneType::Graveyard, 0);
    }

    /// A library of fewer than six cards puts it on the bottom (CR 401.4).
    #[test]
    fn short_library_puts_it_on_the_bottom() {
        let mut s = five_color_setup(&[APPROACH]);
        let hand_card = crate::support::game::move_to_hand(&mut s, APPROACH);
        shorten_library(&mut s, 0, 3);
        crate::support::play::cast_card(&mut s, hand_card);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_eq!(name_at(&s, 0), APPROACH);
        assert_eq!(library(&s, 0).len(), 4);
    }

    /// The second cast from hand wins, in the same turn or a later one.
    #[test]
    fn second_cast_from_hand_wins_in_the_same_turn() {
        let mut s = five_color_setup(&[APPROACH]);
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.assert_winner(0);
    }

    #[test]
    fn second_cast_from_hand_wins_after_the_turn_changes() {
        let mut s = five_color_setup(&[APPROACH]);
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.advance_to_active_step(1, StepKind::Main);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.assert_winner(0);
    }

    /// The opponent's cast of the same name does not count for you.
    #[test]
    fn the_opponents_cast_does_not_count() {
        use crate::support::game::force_new_card_in_hand;
        use crate::support::play::cast_card;
        let mut s = five_color_setup(&[APPROACH]);
        s.advance_to_active_step(1, StepKind::Main);
        s.set_player_mana_pool(1, "20WWWWUUUUBBBBRRRRGGGG");
        let theirs = force_new_card_in_hand(&mut s, 1, APPROACH);
        cast_card(&mut s, theirs);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.advance_to_active_step(0, StepKind::Main);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.game().winner_index().is_none());
        s.assert_life(0, 27);
    }

    /// Cast Approach, counter it with a Counterspell the caster also holds:
    /// the cast is recorded even though the spell never resolves.
    fn cast_and_counter_approach(s: &mut crate::support::game::Scenario) {
        use crate::support::game::force_new_card_in_hand;
        use crate::support::play::cast_card;
        use managym::state::game_object::Target;
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(s, APPROACH);
        spend_colorless(s);
        let approach = crate::support::inspect::top_spell(s).object;
        let counter = force_new_card_in_hand(s, 0, "Counterspell");
        cast_card(s, counter);
        assert!(s.choose_target(Target::StackSpell(approach)));
        spend_colorless(s);
        resolve_top(s);
        assert!(s.game().winner_index().is_none());
    }

    /// The second Approach checks that the first was cast, not that it
    /// resolved: a countered first cast still counts.
    #[test]
    fn a_countered_first_cast_still_counts() {
        let mut s = five_color_setup(&[APPROACH, "Counterspell"]);
        cast_and_counter_approach(&mut s);
        assert_eq!(
            s.game()
                .state
                .turn
                .casts
                .times_cast_named(PlayerId(0), APPROACH),
            1
        );
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.assert_winner(0);
    }

    /// A countered second Approach never resolves, so it wins nothing.
    #[test]
    fn a_countered_second_cast_does_not_win() {
        let mut s = five_color_setup(&[APPROACH, "Counterspell"]);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        cast_and_counter_approach(&mut s);
        assert_eq!(
            s.game()
                .state
                .turn
                .casts
                .times_cast_named(PlayerId(0), APPROACH),
            2
        );
        assert!(s.game().winner_index().is_none());
    }

    /// A copy of a spell is not cast, so it adds nothing to the history.
    #[test]
    fn a_copy_is_not_cast_and_does_not_count() {
        use crate::support::game::force_new_card_in_hand;
        use crate::support::play::cast_card;
        use managym::state::ability::{CopyTargets, Effect, ObjectSelector, TargetSpec};
        use managym::state::game_object::Target;
        let mut s = five_color_setup(&[APPROACH, "Counterspell"]);
        s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        let original = crate::support::inspect::top_spell(&s).object;
        let copier = force_new_card_in_hand(&mut s, 0, "Counterspell");
        s.game_mut().state[copier].spell_effects = vec![Effect::CopySpell {
            what: ObjectSelector::target(TargetSpec::spell()),
            exceptions: vec![],
            targets: CopyTargets::MayChooseNew,
        }]
        .into();
        cast_card(&mut s, copier);
        assert!(s.choose_target(Target::StackSpell(original)));
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert_ne!(crate::support::inspect::top_spell(&s).object, original);
        assert_eq!(
            s.game()
                .state
                .turn
                .casts
                .times_cast_named(PlayerId(0), APPROACH),
            1,
            "only the original was cast"
        );
        let size = library(&s, 0).len();
        resolve_top(&mut s);
        s.assert_life(0, 27);
        assert_eq!(library(&s, 0).len(), size);
        resolve_top(&mut s);
        s.assert_life(0, 34);
        assert_eq!(library(&s, 0).len(), size + 1);
        assert!(s.game().winner_index().is_none());
    }

    #[test]
    fn drawing_and_recasting_the_same_approach_wins() {
        use crate::support::{inspect::now, play::cast_card};
        let mut s = five_color_setup(&[APPROACH]);
        let card = cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        s.game_mut().draw_cards(PlayerId(0), 7);
        let drawn = now(&s, card);
        s.set_player_mana_pool(0, "6W");
        cast_card(&mut s, drawn);
        resolve_top(&mut s);
        s.assert_winner(0);
    }

    #[test]
    fn approach_cast_outside_hand_counts_but_cannot_win() {
        use crate::support::{
            game::{force_new_card_in_hand, move_card},
            play::{cast_card, pass_until, settle},
        };
        use managym::{
            agent::action::ActionSpaceKind,
            flow::cast_permission::PlayGrant,
            state::{game_object::Target, permission::PlayDuration},
        };
        const MASTERY: &str = "Mizzix's Mastery";
        for copy in [false, true] {
            let mut s = five_color_setup(&[APPROACH, MASTERY]);
            for life in [27, 34] {
                let card = force_new_card_in_hand(&mut s, 0, APPROACH);
                let grave = move_card(&mut s, card, ZoneType::Graveyard);
                let mastery = copy.then(|| force_new_card_in_hand(&mut s, 0, MASTERY));
                let size = library(&s, 0).len();
                if let Some(mastery) = mastery {
                    s.set_player_mana_pool(0, "3R");
                    cast_card(&mut s, mastery);
                    assert!(s.choose_target(Target::GraveyardCard(grave)));
                    pass_until(&mut s, ActionSpaceKind::LookAndSelect);
                    s.step_action(0);
                } else {
                    s.game_mut().state.cast_permissions.grant(PlayGrant::new(
                        grave,
                        PlayerId(0),
                        PlayDuration::ThisTurn,
                        managym::state::permission::PlayTerms::default(),
                    ));
                    s.set_player_mana_pool(0, "6W");
                    cast_card(&mut s, grave);
                }
                settle(&mut s);
                assert!(s.game().winner_index().is_none());
                s.assert_life(0, life);
                assert_eq!(library(&s, 0).len(), size + usize::from(!copy));
            }
            s.set_player_mana_pool(0, "6W");
            cast(&mut s, APPROACH);
            resolve_top(&mut s);
            s.assert_winner(0);
        }
    }

    /// A card in the graveyard that was never cast does not count either.
    #[test]
    fn an_uncast_copy_in_the_graveyard_does_not_count() {
        let mut s = five_color_setup(&[APPROACH]);
        plant_in_graveyard(&mut s, 0, APPROACH);
        cast(&mut s, APPROACH);
        spend_colorless(&mut s);
        resolve_top(&mut s);
        assert!(s.game().winner_index().is_none());
    }
}

/// Commit tucks a spell or nonland permanent second from the top; Memory is
/// aftermath and resets both players to seven cards.
#[test]
fn commit_memory_tucks_a_permanent_and_memory_refills_hands() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, plant_in_graveyard},
        inspect::{hand, zone_of},
        play::{cast_profile, resolve_top, spend_colorless},
    };
    use managym::state::{card::SpellProfile, game_object::Target, zone::ZoneType};
    let mut s = five_color_setup(&["Commit // Memory", "Sol Ring"]);
    let card = move_to_hand(&mut s, "Commit // Memory");
    let ring = s.force_permanent_on_battlefield(1, "Sol Ring");
    let ring_card = crate::support::inspect::card_of(&s, ring);
    cast_profile(&mut s, card, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::Permanent(ring)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert!(s.game().state.permanents[ring].is_none());
    assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Library));

    let mut s = five_color_setup(&["Commit // Memory"]);
    let card = plant_in_graveyard(&mut s, 0, "Commit // Memory");
    s.set_player_mana_pool(0, "4UU");
    cast_profile(&mut s, card, SpellProfile::SplitRight);
    resolve_top(&mut s);
    crate::support::play::settle(&mut s);
    assert_eq!(hand(&s, 0).len(), 7);
    assert_eq!(hand(&s, 1).len(), 7);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Exile));
}

/// Rulings 2017-04-18 (CR 701.24, 111.7, 704.5e): Commit puts a spell into its
/// owner's library second from the top without countering it, even an
/// uncounterable one; with an empty library it becomes the only card; a copy of
/// a spell ceases to exist instead of staying in the library.
#[test]
fn commit_tucks_uncounterable_spells_into_any_library_and_copies_cease() {
    use crate::support::{
        game::{five_color_setup, move_to_hand, shorten_library},
        inspect::{library, zone_of},
        play::{cast, cast_card, cast_profile, resolve_top, settle, spend_colorless},
    };
    use managym::state::{
        ability::{CopyTargets, Effect, ObjectSelector, TargetSpec},
        card::SpellProfile,
        game_object::Target,
        zone::ZoneType,
    };

    // Uncounterable spell tucked second from the top of a full library.
    let mut s = five_color_setup(&["Commit // Memory", "Savage Summoning"]);
    let commit = move_to_hand(&mut s, "Commit // Memory");
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Savage Summoning");
    let summoning = crate::support::inspect::top_spell(&s).object;
    cast_profile(&mut s, commit, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::StackSpell(summoning)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(zone_of(&s, summoning), Some(ZoneType::Library));
    let cards = library(&s, 0);
    assert_eq!(
        cards
            .iter()
            .rposition(|&o| o == crate::support::inspect::now(&s, summoning)),
        Some(cards.len() - 2)
    );
    assert!(
        s.game().state.stack_objects.is_empty(),
        "removed, not resolved"
    );

    // Empty library: the tucked spell is the only card.
    let mut s = five_color_setup(&["Commit // Memory", "Savage Summoning"]);
    let commit = move_to_hand(&mut s, "Commit // Memory");
    let spell = move_to_hand(&mut s, "Savage Summoning");
    shorten_library(&mut s, 0, 0);
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast_card(&mut s, spell);
    let summoning = crate::support::inspect::top_spell(&s).object;
    cast_profile(&mut s, commit, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::StackSpell(summoning)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    assert_eq!(
        library(&s, 0),
        vec![crate::support::inspect::now(&s, summoning)]
    );

    // A copy of a spell tucked into a library ceases to exist.
    let mut s = five_color_setup(&["Commit // Memory", "Savage Summoning", "Counterspell"]);
    let commit = move_to_hand(&mut s, "Commit // Memory");
    let copier = crate::support::game::force_new_card_in_hand(&mut s, 0, "Counterspell");
    s.game_mut().state[copier].spell_effects = vec![Effect::CopySpell {
        what: ObjectSelector::target(TargetSpec::spell()),
        exceptions: vec![],
        targets: CopyTargets::MayChooseNew,
    }]
    .into();
    s.set_player_mana_pool(0, "20WWWWUUUUBBBBRRRRGGGG");
    cast(&mut s, "Savage Summoning");
    let original = crate::support::inspect::top_spell(&s).object;
    cast_card(&mut s, copier);
    assert!(s.choose_target(Target::StackSpell(original)));
    resolve_top(&mut s);
    let copy = crate::support::inspect::top_spell(&s).object;
    assert_ne!(copy, original);
    cast_profile(&mut s, commit, SpellProfile::SplitLeft);
    assert!(s.choose_target(Target::StackSpell(copy)));
    spend_colorless(&mut s);
    resolve_top(&mut s);
    settle(&mut s);
    assert!(!library(&s, 0).contains(&crate::support::inspect::now(&s, copy)));
    assert_ne!(zone_of(&s, copy), Some(ZoneType::Library));
    assert_eq!(
        zone_of(&s, original),
        Some(ZoneType::Graveyard),
        "the original resolved"
    );
}

/// Hazoret the Fervent attacks only while its controller holds one or fewer
/// cards, and its attack stays declared when the hand refills afterwards.
#[test]
fn hazoret_the_fervent_attacks_only_with_one_or_fewer_cards_in_hand() {
    use crate::support::{
        game::{clear_hand, clear_summoning_sickness},
        play::{attack_with, offers_attack},
    };
    use managym::flow::turn::StepKind;

    for (hand, attacks) in [(0, true), (1, true), (2, false)] {
        let mut s = five_color_setup(&["Hazoret the Fervent", "Gray Ogre"]);
        let god = s.force_permanent_on_battlefield(0, "Hazoret the Fervent");
        clear_summoning_sickness(&mut s, god);
        clear_hand(&mut s, 0);
        for _ in 0..hand {
            force_new_card_in_hand(&mut s, 0, "Gray Ogre");
        }
        s.advance_to_active_step(0, StepKind::DeclareAttackers);
        assert_eq!(offers_attack(&mut s, god), attacks, "{hand} cards in hand");
    }

    let mut s = five_color_setup(&["Hazoret the Fervent", "Gray Ogre"]);
    let god = s.force_permanent_on_battlefield(0, "Hazoret the Fervent");
    clear_summoning_sickness(&mut s, god);
    clear_hand(&mut s, 0);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, god);
    for _ in 0..3 {
        force_new_card_in_hand(&mut s, 0, "Gray Ogre");
    }
    assert!(crate::support::inspect::tapped(&s, god), "still attacking");
}

/// Hazoret's discard ability deals 2 damage to each opponent.
#[test]
fn hazoret_the_fervent_discards_a_card_to_hit_each_opponent_for_two() {
    use crate::support::{
        game::clear_hand,
        play::{activate, select_cost_cards, settle, spend_colorless},
    };

    let mut s = five_color_setup(&["Hazoret the Fervent", "Gray Ogre"]);
    let god = s.force_permanent_on_battlefield(0, "Hazoret the Fervent");
    clear_hand(&mut s, 0);
    s.force_card_in_hand(0, "Gray Ogre");
    let before = s.life(1);
    activate(&mut s, god, 0);
    select_cost_cards(&mut s);
    spend_colorless(&mut s);
    settle(&mut s);
    s.assert_life(1, before - 2);
    s.assert_life(0, 20);
    s.assert_zone_size(0, ZoneType::Hand, 0);
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
}

fn censor_against_ogre(
    spare: usize,
) -> (
    crate::support::game::Scenario,
    managym::state::game_object::ObjectId,
) {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::stack_spell_card,
        play::{cast, cast_card},
    };
    use managym::{
        agent::action::ActionSpaceKind,
        state::game_object::{PlayerId, Target},
    };
    let mut s = five_color_unfunded_setup(&["Censor", "Gray Ogre"]);
    s.set_player_mana_pool(0, "2R");
    let ogre = move_to_hand(&mut s, "Gray Ogre");
    cast_card(&mut s, ogre);
    let ogre = stack_spell_card(&s, "Gray Ogre");
    s.set_player_mana_pool(0, "1U");
    cast(&mut s, "Censor");
    assert!(s.choose_target(Target::StackSpell(ogre)));
    s.set_player_mana_pool(0, &spare.to_string());
    s.pass_priority();
    s.pass_priority();
    assert_eq!(s.action_space().kind, ActionSpaceKind::PayOrNot);
    assert_eq!(s.action_space().player, Some(PlayerId(0)));
    (s, ogre)
}

#[test]
fn censor_counters_unless_its_controller_pays_one() {
    use crate::support::{
        inspect::zone_of,
        play::{settle, spend_colorless},
    };
    use managym::{agent::action::ActionType, state::zone::ZoneType};
    let (mut s, ogre) = censor_against_ogre(1);
    assert!(s.take_action_by_type(ActionType::DeclineChoice));
    settle(&mut s);
    assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
    let (mut s, _) = censor_against_ogre(1);
    assert!(s.take_action_by_type(ActionType::PayCost));
    spend_colorless(&mut s);
    settle(&mut s);
    assert_eq!(s.battlefield_permanents_named(0, "Gray Ogre").len(), 1);
}

#[test]
fn censor_cycles_for_blue() {
    use crate::support::{
        game::{five_color_unfunded_setup, move_to_hand},
        inspect::zone_of,
        play::{activate_card, settle},
    };
    use managym::state::zone::ZoneType;
    let mut s = five_color_unfunded_setup(&["Censor", "Gray Ogre"]);
    let censor = move_to_hand(&mut s, "Censor");
    s.set_player_mana_pool(0, "U");
    let library = s.zone_size(0, ZoneType::Library);
    activate_card(&mut s, censor, 0);
    settle(&mut s);
    assert_eq!(zone_of(&s, censor), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Library), library - 1);
}
