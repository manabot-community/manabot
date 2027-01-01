use crate::support::{
    game::{deck, force_new_card_in_hand, Scenario},
    inspect::{hand, offered_cards},
    play::{cast_card, resolve_top, select_card, settle},
};
use managym::{
    flow::turn::StepKind,
    state::{
        game_object::{ObjectLookupError, PlayerId},
        player::{GameSetup, ManaPayment, PlayerConfig, SealedPacks},
    },
};

fn scenario(source: Option<SealedPacks>) -> Scenario {
    let mut setup = GameSetup::from(vec![
        PlayerConfig::new(
            "a",
            deck(&[("Swamp", 30), ("Booster Tutor", 5), ("Dragon Fodder", 5)]),
        ),
        PlayerConfig::new("b", deck(&[("Island", 35), ("Fork", 5)])),
    ]);
    setup.sealed_packs = source.map(Into::into);
    start(setup)
}

fn start(setup: GameSetup) -> Scenario {
    let mut s = Scenario::opening_with_setup(setup, 71);
    s.keep_opening_hands();
    s.advance_to_active_step(0, StepKind::Main);
    s.game_mut().mana_payment[0] = ManaPayment::Auto;
    s
}

fn cast(s: &mut Scenario, name: &str, mana: &str) {
    s.set_player_mana_pool(0, mana);
    let card = force_new_card_in_hand(s, 0, name);
    cast_card(s, card);
    resolve_top(s);
}

fn literal(names: &[&str]) -> SealedPacks {
    SealedPacks::Packs {
        seats: [vec![names.iter().map(|s| s.to_string()).collect()], vec![]],
    }
}

fn has_card(s: &Scenario, name: &str) -> bool {
    hand(s, 0).iter().any(|&id| s.game().state[id].name == name)
}

#[test]
fn booster_tutor_adds_only_the_pick_and_it_can_be_cast() {
    let mut s = scenario(Some(literal(&["Opt", "Dark Ritual"])));
    assert!(!s.game().may_sample(PlayerId(1)));
    cast(&mut s, "Dragon Fodder", "1R");
    settle(&mut s);
    cast(&mut s, "Booster Tutor", "B");
    let cards = offered_cards(&s);
    assert_eq!(cards.len(), 2);
    assert!(s.game().may_sample(PlayerId(1)));
    let decision = &s.game().state.suspended_decision.as_ref().unwrap().decision;
    assert_eq!(decision.publicly_revealed().len(), 2);
    assert!(cards
        .iter()
        .all(|id| decision.publicly_revealed().contains(id)));
    for &card in &cards {
        assert!(s.game().state.is_outside_game(card));
        assert_eq!(s.game().state.zones.zone_of(card), None);
    }
    let pick = *cards
        .iter()
        .find(|&&id| s.game().state[id].name == "Dark Ritual")
        .unwrap();
    let other = *cards.iter().find(|&&id| id != pick).unwrap();
    let physical = s.game().state.card_id(pick).unwrap();
    select_card(&mut s, pick);
    settle(&mut s);
    assert!(matches!(
        s.game().state.object(other),
        Err(ObjectLookupError::Stale)
    ));
    let player = &s.game().state.players[0];
    assert!(player.sideboard.is_empty());
    assert_eq!(player.deck.len(), 41);
    assert!(player.deck.contains(&physical));
    assert!(has_card(&s, "Dark Ritual"));
    assert!(!has_card(&s, "Opt"));
    let known = s.game().known_decklist(PlayerId(1)).unwrap();
    assert_eq!(known.known_main["Dark Ritual"], 1);
    assert!(!known.known_main.contains_key("Opt"));
    assert!(known.known_sideboard.is_empty());
    s.set_player_mana_pool(0, "B");
    let ritual = s.game().state.object_of(physical);
    cast_card(&mut s, ritual);
    resolve_top(&mut s);
    settle(&mut s);
    cast(&mut s, "Booster Tutor", "B");
    settle(&mut s);
    assert_eq!(s.game().state.players[0].deck.len(), 41);
}

#[test]
fn booster_tutor_one_card_is_mandatory() {
    for skip in [false, true] {
        let mut s = scenario(Some(literal(&["Opt"])));
        s.set_player_mana_pool(0, "B");
        let tutor = force_new_card_in_hand(&mut s, 0, "Booster Tutor");
        cast_card(&mut s, tutor);
        s.pass_priority();
        s.game_mut().skip_trivial = skip;
        s.pass_priority();
        if !skip {
            let cards = offered_cards(&s);
            assert_eq!(cards.len(), 1);
            assert_eq!(s.action_space().actions.len(), 1);
            select_card(&mut s, cards[0]);
        }
        assert!(has_card(&s, "Opt"));
    }
}

#[test]
fn booster_tutor_without_a_source_does_nothing() {
    let mut s = scenario(None);
    cast(&mut s, "Booster Tutor", "B");
    settle(&mut s);
    assert_eq!(s.game().state.cards.len(), 80);
}

#[test]
fn booster_tutor_draws_a_seeded_cube_pack_without_replacement() {
    let names = [
        "Swamp",
        "Forest",
        "Island",
        "Plains",
        "Mountain",
        "Opt",
        "Dark Ritual",
        "Lightning Bolt",
        "Counterspell",
        "Sol Ring",
        "Dragon Fodder",
        "Ancestral Recall",
        "Booster Tutor",
        "Llanowar Elves",
        "Gray Ogre",
        "Bear Cub",
        "Giant Growth",
    ];
    let open = |count: usize, seed| {
        let mut s = scenario(Some(SealedPacks::Cube {
            pool: names[..count].iter().map(|name| name.to_string()).collect(),
        }));
        s.game_mut().reseed(seed);
        cast(&mut s, "Booster Tutor", "B");
        let mut pack: Vec<_> = offered_cards(&s)
            .into_iter()
            .map(|card| s.game().state[card].name.to_string())
            .collect();
        pack.sort();
        pack.dedup();
        assert_eq!(pack.len(), count.min(15));
        pack
    };
    assert_eq!(open(17, 11), open(17, 11));
    assert_ne!(open(17, 11), open(17, 12));
    assert_eq!(open(2, 11), ["Forest", "Swamp"]);
}

#[test]
fn copied_booster_tutor_opens_the_copy_controllers_pack_first() {
    let mut s = scenario(Some(SealedPacks::Packs {
        seats: [
            vec![vec!["Opt".into()]],
            vec![vec!["Forest".into(), "Mountain".into()]],
        ],
    }));
    s.game_mut().mana_payment[1] = ManaPayment::Auto;
    s.set_player_mana_pool(0, "B");
    let tutor = force_new_card_in_hand(&mut s, 0, "Booster Tutor");
    cast_card(&mut s, tutor);
    let original = s.game().state.stack_objects.last().unwrap().as_target();
    s.pass_priority();
    s.set_player_mana_pool(1, "RR");
    let fork = force_new_card_in_hand(&mut s, 1, "Fork");
    cast_card(&mut s, fork);
    assert!(s.choose_target(original));
    resolve_top(&mut s);
    resolve_top(&mut s);
    let choices = offered_cards(&s);
    assert_eq!(choices.len(), 2);
    assert!(choices
        .iter()
        .all(|&id| s.game().state[id].owner == PlayerId(1)));
    assert!(!s.game().may_sample(PlayerId(0)));
    for pick in choices {
        let mut branch = s.clone();
        let physical = branch.game().state.card_id(pick).unwrap();
        select_card(&mut branch, pick);
        assert!(branch.game().state.players[1].deck.contains(&physical));
        resolve_top(&mut branch);
        let offers = offered_cards(&branch);
        assert_eq!(offers.len(), 1);
        assert_eq!(branch.game().state[offers[0]].name, "Opt");
        select_card(&mut branch, offers[0]);
        assert!(has_card(&branch, "Opt"));
        assert!(branch.game().may_sample(PlayerId(0)));
    }
}

#[test]
fn cunning_wish_offers_the_sideboard_instant_only_after_a_pick() {
    let setup = GameSetup::from(vec![
        PlayerConfig::new(
            "a",
            deck(&[("Swamp", 30), ("Booster Tutor", 5), ("Cunning Wish", 5)]),
        )
        .with_sideboard(deck(&[("Counterspell", 1)])),
        PlayerConfig::new("b", deck(&[("Island", 40)])),
    ])
    .with_sealed_packs(literal(&["Opt", "Dark Ritual"]));
    let mut s = start(setup);
    cast(&mut s, "Booster Tutor", "B");
    let pack = offered_cards(&s);
    assert_eq!(pack.len(), 2);
    select_card(&mut s, pack[0]);
    settle(&mut s);
    cast(&mut s, "Cunning Wish", "2U");
    let choices = offered_cards(&s);
    assert_eq!(choices.len(), 1);
    assert_eq!(s.game().state[choices[0]].name, "Counterspell");
}
