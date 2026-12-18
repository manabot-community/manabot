//! Mana payment search work on fixed workloads, counted by
//! `managym::benchmark_payments` (plans, witness calls, expanded states) with
//! wall time beside it. `replay <script.py>` replays a reporter script's SEED,
//! DECKS and ACTIONS literals on a scalar `Env` and reports the heaviest
//! steps; `boards` builds priority positions with many mana sources and one
//! spell whose cost passes the optimistic bounds, and reports the work of
//! refreshing priority and building the observation. Each board counts allocations
//! on a separate, identical refresh. `coupled` runs only the Citadel pair.
//! In replay mode a digest folds every action count
//! so a behavior change shows beside the counts. Run in release:
//! `cargo run --release --features benchmark --example bench_payment --manifest-path managym/Cargo.toml -- boards`.
use managym::agent::action::{ActionSpaceKind, ActionType};
use managym::agent::env::Env;
use managym::allocator;
use managym::benchmark_payments::{reset, snapshot, Metrics};
use managym::state::player::ManaFloats;
use managym::state::player::{DecklistMode, GameSetup, PlayerConfig};
use std::collections::BTreeMap;
use std::time::Instant;

fn literal<'a>(source: &'a str, name: &str, close: &str) -> &'a str {
    let start = source.find(&format!("\n{name} = ")).unwrap() + name.len() + 4;
    let end = start + source[start..].find(close).unwrap() + close.len() - 1;
    source[start..end].trim()
}

fn replay(path: &str) {
    let source = std::fs::read_to_string(path).unwrap();
    let seed: u64 = literal(&source, "SEED", "\n").parse().unwrap();
    let decks: Vec<BTreeMap<String, usize>> =
        serde_json::from_str(literal(&source, "DECKS", "\n]\n")).unwrap();
    let actions: Vec<i64> = serde_json::from_str(literal(&source, "ACTIONS", "]\n")).unwrap();
    let players = decks
        .into_iter()
        .enumerate()
        .map(|(seat, deck)| PlayerConfig::new(format!("seat {seat}"), deck).submit_to_world())
        .collect();
    let mut env = Env::new(seed, true, false);
    env.reset(GameSetup {
        sealed_packs: None,
        format: None,
        players,
        decklists: DecklistMode::Closed,
        mana_floats: [ManaFloats::Off; 2],
        mana_payment: Default::default(),
        minimum_deck_size: managym::format::constructed::CONSTRUCTED_MIN_CARDS as u16,
    })
    .unwrap();
    let mut digest = env.action_count().unwrap() as u64;
    let mut total = Metrics::default();
    let mut steps: Vec<(u64, usize, Metrics, f64)> = Vec::new();
    for (number, action) in actions.iter().enumerate() {
        reset();
        let start = Instant::now();
        env.step(*action).unwrap();
        let seconds = start.elapsed().as_secs_f64();
        let m = snapshot();
        let count = if env.is_game_over() {
            0
        } else {
            env.action_count().unwrap()
        };
        digest = digest
            .wrapping_mul(31)
            .wrapping_add(count as u64 * 7 + *action as u64);
        total.witness_digest = total
            .witness_digest
            .wrapping_mul(31)
            .wrapping_add(m.witness_digest);
        total.plans += m.plans;
        total.calls += m.calls;
        total.states += m.states;
        total.coupled_forks += m.coupled_forks;
        total.coupled_source_models += m.coupled_source_models;
        total.max_plan_calls = total.max_plan_calls.max(m.max_plan_calls);
        total.plans_over_1k += m.plans_over_1k;
        total.max_sources = total.max_sources.max(m.max_sources);
        steps.push((m.calls, number + 1, m, seconds));
    }
    let max_step_s = steps.iter().map(|s| s.3).fold(0.0, f64::max);
    steps.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    println!(
        "{}",
        serde_json::json!({"workload":"replay","steps":actions.len(),"digest":digest,
            "total":total,"max_step_s":max_step_s,
            "heaviest_steps":steps.iter().take(5).map(|(_, number, m, seconds)|
                serde_json::json!({"step":number,"seconds":seconds,"payment":m})).collect::<Vec<_>>()})
    );
}

fn deck(cards: &[(&str, usize)]) -> BTreeMap<String, usize> {
    cards
        .iter()
        .map(|&(name, n)| (name.to_string(), n))
        .collect()
}

/// One priority position for seat 0: `battlefield` forced ready, `hand` the
/// only cards in hand. Leave priority stale until the measured refresh.
fn position(battlefield: &[(&str, usize)], hand: &[&str]) -> Env {
    let mut cards: BTreeMap<String, usize> = BTreeMap::new();
    for (name, n) in battlefield {
        *cards.entry(name.to_string()).or_default() += n;
    }
    for name in hand {
        *cards.entry(name.to_string()).or_default() += 1;
    }
    // Padding keeps the library non-empty; it never reaches the battlefield.
    *cards.entry("Plains".into()).or_default() += 20;
    let mut env = Env::new(7, true, false);
    env.reset(vec![
        PlayerConfig::new("subject", cards),
        PlayerConfig::new("idle", deck(&[("Plains", 40)])),
    ])
    .unwrap();
    // The game opens on mulligan decisions; boards are edited at the first priority.
    while env.action_space_kind() != Some(ActionSpaceKind::Priority) {
        env.step(0).unwrap();
    }
    env.scenario_clear_hand(0).unwrap();
    for (name, n) in battlefield {
        for _ in 0..*n {
            env.scenario_force_battlefield(0, name, true).unwrap();
        }
    }
    for name in hand {
        env.scenario_force_card_in_hand(0, name).unwrap();
    }
    env
}

fn board(
    label: &str,
    battlefield: &[(&str, usize)],
    hand: &[&str],
    life: Option<i32>,
) -> (Metrics, bool) {
    let prepare = || {
        let mut env = position(battlefield, hand);
        if let Some(life) = life {
            env.scenario_set_life(0, life).unwrap();
        }
        env
    };
    let mut env = prepare();
    reset();
    let start = Instant::now();
    let observation = env.scenario_refresh().unwrap();
    let seconds = start.elapsed().as_secs_f64();
    let payment = snapshot();

    let mut counted = prepare();
    reset();
    allocator::start();
    let repeated = counted.scenario_refresh().unwrap();
    let (allocations, allocated_bytes) = allocator::stop();
    assert_eq!(observation.action_space, repeated.action_space, "{label}");
    assert_eq!(
        serde_json::to_value(&payment).unwrap(),
        serde_json::to_value(snapshot()).unwrap(),
        "{label}"
    );

    let actions = &observation.action_space.actions;
    let cast = actions
        .iter()
        .any(|action| action.action_type == ActionType::PriorityCastSpell);
    let permanents: usize = battlefield.iter().map(|(_, n)| n).sum();
    println!(
        "{}",
        serde_json::json!({"workload":label,"permanents":permanents,"hand":hand,
            "actions":actions.len(),"cast":cast,"seconds":seconds,"payment":payment,
            "allocations":allocations,"allocated_bytes":allocated_bytes})
    );
    (payment, cast)
}

fn coupled() {
    // At 28 life the Angel powers up the Audience. Even its two green
    // mana plus both Citadels leave Gilded Lotus one mana short.
    for (label, forests) in [("citadel-unpayable", 0), ("citadel-payable", 1)] {
        let battlefield = [
            ("Tarnished Citadel", 2),
            ("Angel of Vitality", 1),
            ("Raucous Audience", 1),
            ("Forest", forests),
        ];
        let (payment, cast) = board(label, &battlefield, &["Gilded Lotus"], Some(28));
        assert!(payment.coupled_forks > 0, "{label} skipped coupled search");
        assert_eq!(cast, forests == 1, "{label}");
    }
    // Orcish Lumberjack's {G}{G}{G} plus the sacrificed Forest's own {G}
    // makes four, so Gilded Lotus needs a second Forest and a bounded board
    // of sacrifice candidates stays on the coupled path.
    for (label, forests, payable) in [
        ("lumberjack-unpayable", 1, false),
        ("lumberjack-payable", 2, true),
        ("lumberjack-forests-8", 8, true),
    ] {
        let battlefield = [("Orcish Lumberjack", 1), ("Forest", forests)];
        let (payment, cast) = board(label, &battlefield, &["Gilded Lotus"], None);
        assert!(payment.coupled_forks > 0, "{label} skipped coupled search");
        assert_eq!(cast, payable, "{label}");
    }
}

fn boards(max_lands: usize) {
    coupled();
    for lands in (6..=max_lands).step_by(2) {
        // A two-color land's optimistic output is both colors at once.
        board(
            &format!("dual-unpayable-{lands}"),
            &[("Forest", lands), ("Airship Engine Room", 1)],
            &["Sokka, Bold Boomeranger"],
            None,
        );
        // Herbalist's any-color ability is optimistically one of each color.
        board(
            &format!("herbalist-unpayable-{lands}"),
            &[("Forest", lands), ("Hermitic Herbalist", 1)],
            &["Sokka, Bold Boomeranger"],
            None,
        );
        board(
            &format!("herbalist-payable-{lands}"),
            &[("Forest", lands), ("Hermitic Herbalist", 2)],
            &["Dragonfly Swarm"],
            None,
        );
        // A paid filter nests a payment inside the unpayable one.
        board(
            &format!("filter-unpayable-{lands}"),
            &[("Forest", lands), ("Prophetic Prism", 1)],
            &["Sokka, Bold Boomeranger"],
            None,
        );
        // Three creatures fund only one activation. Sokka needs two colors.
        board(
            &format!("counted-tap-unpayable-{lands}"),
            &[
                ("Forest", lands),
                ("Supportive Parents", 1),
                ("Compassionate Healer", 2),
            ],
            &["Sokka, Bold Boomeranger"],
            None,
        );
        // Lesson-only mana beside a non-Lesson and a Lesson spell.
        board(
            &format!("herbalist-lesson-{lands}"),
            &[("Mountain", lands), ("Hermitic Herbalist", 1)],
            &["Crashing Wave", "Waterbending Lesson"],
            None,
        );
        // Waterbend X: one payment question per X over lands and helpers.
        board(
            &format!("waterbend-x-{lands}"),
            &[
                ("Forest", lands),
                ("Katara, Water Tribe's Hope", 1),
                ("Bender's Waterskin", 1),
                ("Hermitic Herbalist", 1),
            ],
            &["Sokka, Bold Boomeranger"],
            None,
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("replay") => replay(&args[2]),
        Some("coupled") => coupled(),
        Some("boards") => boards(args.get(2).map_or(12, |n| n.parse().unwrap())),
        _ => panic!("usage: bench_payment replay <script.py> | boards [max_lands] | coupled"),
    }
}
