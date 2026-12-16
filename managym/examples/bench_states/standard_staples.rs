use super::{
    actions, advance_to, before_resolution, follow, hob,
    msh::{choose, permanent},
    until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::trigger::ExileLink,
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

const CURATOR: &str = "Keen-Eyed Curator";

pub(super) const STATES: &[State] = &[
    State::new("cover-up-evidence", "Deadly Cover-Up collects evidence from N distinct graveyard cards, including a half-reserved payment"),
    State::new("cover-up-search", "Deadly Cover-Up names a Forest with N more in the opponent's graveyard, hand and library"),
    State::new("totentanz-rats", "Song of Totentanz creates N hasty Rats, then an Ogre attacks into the Rats and one legal blocker"),
    State::new("curator-exile", "One Keen-Eyed Curator with N linked exiled cards cycling four types"),
    State::new("curator-links", "N Keen-Eyed Curators each with one linked card in exile"),
    State::new("curator-control", "N Keen-Eyed Curators with the same N exiled cards but no links"),
    State::new("aurlock-plot", "N Slickshot Show-Offs in hand under Doc Aurlock"),
    State::new("aurlock-control", "N Slickshot Show-Offs with a Gray Ogre instead of Doc Aurlock"),
    State::new("map-targets", "N Map tokens beside N distinct vanilla creatures, with mana to activate one"),
    State::new("map-control", "N Mutagens with the same activation costs and N targets as the Maps"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "cover-up-evidence" | "cover-up-search" => {
            a.hand.push("Deadly Cover-Up".into());
            if name == "cover-up-evidence" {
                // Two picks always meet the threshold. Every half-paid checkpoint
                // still offers both finishing and selecting another card.
                a.graveyard = hob::distinct_cards(n, |c| {
                    c.types.is_creature()
                        && c.mana_cost
                            .as_ref()
                            .is_some_and(|cost| cost.mana_value >= 3)
                        && c.activated_abilities.is_empty()
                        && c.statics.is_empty()
                });
            } else {
                a.graveyard = vec!["Gray Ogre".into(), "Hill Giant".into()];
                // One extra Forest is exiled to establish the name.
                b.graveyard = vec!["Forest".into(); 1 + n / 3];
                b.hand = vec!["Forest".into(); n / 3];
                b.library_top = vec!["Forest".into(); n - 2 * (n / 3)];
            }
        }
        "totentanz-rats" => {
            a.hand.push("Song of Totentanz".into());
            a.add("Gray Ogre", 1);
            b.add("Gray Ogre", 1);
        }
        "curator-exile" | "curator-links" | "curator-control" => {
            a.add(CURATOR, if name == "curator-exile" { 1 } else { n });
            a.hand.push("Plains".into());
            a.graveyard = ["Forest", "Gray Ogre", "Lightning Bolt", "Sol Ring"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
        }
        "aurlock-plot" | "aurlock-control" => {
            a.add(
                if name == "aurlock-plot" {
                    "Doc Aurlock, Grizzled Genius"
                } else {
                    "Gray Ogre"
                },
                1,
            );
            a.hand = vec!["Slickshot Show-Off".into(); n];
        }
        "map-targets" | "map-control" => {
            let token = if name == "map-targets" {
                "token.map"
            } else {
                "token.mutagen"
            };
            a.cycle(&[token], n);
            a.battlefield = hob::vanilla_creatures(n);
        }
        _ => unreachable!(),
    }
    if matches!(name, "cover-up-search" | "totentanz-rats") {
        b.add("Mountain", 1);
        b.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "cover-up-evidence" | "cover-up-search" => "3BB".into(),
        "totentanz-rats" => format!("{}R", r.size),
        "aurlock-plot" | "aurlock-control" => "1R".into(),
        "map-targets" | "map-control" => "1".into(),
        "curator-exile" | "curator-links" | "curator-control" => {
            let sources = g.state.zones.battlefield_objects(PlayerId(0)).to_vec();
            let cards = g
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec();
            for (i, card) in cards.into_iter().enumerate() {
                let exiled_object = g.move_object(card, ZoneType::Exile);
                if r.state != "curator-control" {
                    let source = sources[i % sources.len()];
                    let ability_set = AbilitySet::Printed(g.state[source].definition_id);
                    let turn = g.state.turn.turn_number;
                    g.state.exile_links.push(ExileLink {
                        source,
                        ability_set,
                        exiled_object,
                        turn,
                        return_to: None,
                    });
                }
            }
            return;
        }
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    let n = r.size;
    match r.state.as_str() {
        "cover-up-evidence" | "cover-up-search" => {
            let mut e = follow(root, &[("cast", 0)]);
            let pay = |a: &Action| matches!(a, Action::PayCost { .. });
            let pick = |a: &Action| matches!(a, Action::SelectCard { .. });
            rows.push(("optional".into(), e.fork().unwrap()));
            choose(&mut e, pay);
            if r.state == "cover-up-evidence" {
                rows.push(("payment".into(), e.fork().unwrap()));
                for _ in 0..n / 2 {
                    choose(&mut e, pick);
                }
                rows.push(("half-paid".into(), e));
            } else {
                choose(&mut e, pick);
                let pass = before_resolution(e, false);
                // The initial graveyard pick folds to one Forest and auto-resolves.
                let mut search = follow(&pass, &[("resolve", 0)]);
                rows.push(("resolution".into(), pass));
                assert!(actions(&mut search)
                    .iter()
                    .any(|a| matches!(a, Action::Decline { .. })));
                rows.push(("search".into(), search.fork().unwrap()));
                for _ in 0..n / 2 {
                    choose(&mut search, pick);
                }
                assert_eq!(
                    search
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(1))
                        .len(),
                    1 + n / 2
                );
                rows.push(("half-searched".into(), search));
            }
        }
        "totentanz-rats" => {
            let mut e = follow(root, &[("cast", 0)]);
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
            );
            let pass = before_resolution(e, false);
            let mut rats = follow(&pass, &[("resolve", 0)]);
            assert_eq!(hob::battlefield_named(&mut rats, 0, "Rat Token"), n);
            rows.push(("resolution".into(), pass));
            let attack = until(rats.fork().unwrap(), "opposing attack", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker)
                    && e.current_agent_index() == Some(1)
            });
            rows.push(("haste".into(), rats));
            let mut block = advance_to(
                follow(&attack, &[("attack", 0)]),
                ActionSpaceKind::DeclareBlocker,
            );
            let ogre = permanent(&mut block, "Gray Ogre");
            assert!(
                matches!(actions(&mut block)[0], Action::DeclareBlocker { blocker, .. } if blocker == ogre)
            );
            rows.push(("block".into(), block));
        }
        "map-targets" | "map-control" => {
            let target = follow(root, &[("activate", 0)]);
            assert_eq!(
                target.action_space_kind(),
                Some(ActionSpaceKind::ChooseTarget)
            );
            assert_eq!(target.action_count().unwrap(), n);
            rows.push(("target".into(), target));
        }
        "curator-exile" | "curator-links" | "curator-control" => {
            let env = &mut rows[0].1;
            let id = permanent(env, CURATOR);
            let boosted = r.state == "curator-exile" && n >= 4;
            assert_eq!(
                env.fixture_game_mut().characteristics(id).power,
                if boosted { 7 } else { 3 }
            );
        }
        "aurlock-plot" | "aurlock-control" => {
            assert!(actions(&mut rows[0].1)
                .iter()
                .any(|a| matches!(a, Action::Plot { .. })));
        }
        _ => unreachable!(),
    }
    rows
}

#[test]
fn evidence_offers_one_choice_per_unreserved_card() {
    for n in [4, 8, 16] {
        let r = super::recipe("cover-up-evidence", n);
        let mut rows = checkpoints(&super::build(&r), &r);
        for (label, count) in [("payment", n), ("half-paid", n / 2)] {
            let (_, env) = rows.iter_mut().find(|(name, _)| name == label).unwrap();
            let offered = actions(env);
            assert_eq!(
                offered
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                count
            );
            assert_eq!(
                offered.iter().any(|a| matches!(a, Action::PayCost { .. })),
                label == "half-paid"
            );
        }
    }
}
