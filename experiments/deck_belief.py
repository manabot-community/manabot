"""Live-gameplay opponent deck hypothesizer benchmark and closed-root demo on TLA.

Trains `OpponentDeckHypothesizer` strictly from completed closed-decklist games
recorded through `managym.recording` (`games/*.jsonl`) with zero external corpus
passed to the learner, and compares against both Same-Stream EM (64) and
Full-Corpus EM (64) on sequestered held-out TLA pools and closed games.
"""

from __future__ import annotations

import argparse
from bisect import bisect_right
from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
import json
from pathlib import Path
from time import perf_counter
from typing import Literal

import numpy as np

from experiments.deck_belief_scores import (
    BASELINE,
    CALIBRATION_SAMPLES,
    REVEAL_COUNTS,
    ROOT_BANDS,
    SAMPLE_COUNTS,
    DeckStatistics,
    FeasibilityRoot,
    HeldOutDeck,
    calibration_scores,
    density_tables,
    feasibility_at_root,
    uniform_rows,
)
from experiments.tla_trophies import POOLS, ROOT, corpus_path, deck
from manabot.belief.deck_belief import (
    DeckBelief,
    DeckEvidence,
    ExactDeckDensity,
    Format,
    FormatCards,
    UniformDeckBelief,
    deck_counts,
    format_cards,
)
from manabot.belief.deck_data import (
    corpus_decks,
    reveal,
    reveal_at,
    validation_ids,
)
from manabot.belief.deck_eval import score_deck_arm
from manabot.belief.deck_gameplay import (
    PublicEventLog,
)
from manabot.belief.deck_hypothesis import (
    DeckBeliefTraining,
    LearnedDeckBelief,
)
from manabot.belief.deck_mixture import MixtureDeckBelief, fit_archetype_mixture
from manabot.belief.state import ViewerHistory
from manabot.infra.files import atomic_output
from manabot.pools import Pool, PoolCorpus
from manabot.sim.search.deck_worlds import closed_flat_mc_scores
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym.academy.card_faces import colors
from managym.bots import DEFAULT_MAX_PLAYOUT_STEPS
from managym.decision import Observation, PublicCommitment
from managym.disclosure import DecklistDisclosure
from managym.recording import GameEnd, GameInputs, GameRecord, PlayerSetup

DATA = ROOT / "experiments/data/deck_belief"
LIVE_DIR = DATA / "heuristic"
CHECKPOINT_NAME = "opponent-deck-hypothesizer.safetensors"
COLLECTION_SEED = 0
ROOT_WORLDS = 3
ROOT_ROLLOUTS = 4
ROOT_SEARCH_SEED = 7


def training_pools(corpus: PoolCorpus) -> tuple[list[Pool], list[Pool]]:
    train = [pool for pool in corpus.pools if pool.split == "train"]
    validation = validation_ids([pool.id for pool in train])
    return (
        [pool for pool in train if pool.id not in validation],
        [pool for pool in train if pool.id in validation],
    )


type EvidenceKey = tuple[frozenset[tuple[str, int]], frozenset[tuple[str, int]], int]


@dataclass(frozen=True, slots=True)
class ClosedGamePair:
    pool_ids: tuple[str, str]
    players: tuple[managym.PlayerConfig, managym.PlayerConfig]
    target_seats: tuple[Literal[0, 1], ...] = (0, 1)


@dataclass(slots=True)
class _HeldOutGame:
    pair: ClosedGamePair
    seed: int
    log: PublicEventLog
    cards: FormatCards
    decks: Mapping[str, managym.Deck]
    seen: tuple[set[EvidenceKey], set[EvidenceKey]] = field(
        default_factory=lambda: (set(), set())
    )
    rows: list[HeldOutDeck] = field(default_factory=list)
    roots: dict[int, FeasibilityRoot] = field(default_factory=dict)
    hidden_exile_skipped: int = 0

    def observe(self, env: managym.Env, obs: managym.Observation, action: int) -> None:
        viewer = obs.agent.player_index
        target = 1 - viewer
        if target in self.pair.target_seats:
            self.capture(env, obs)
        self.log.record_action(obs, action)

    def capture(self, env: managym.Env, obs: managym.Observation) -> None:
        viewer = obs.agent.player_index
        known = env.known_decklist(viewer)
        main, side = known.known_main, known.known_sideboard
        exile = sum(slot.count for slot in env.hidden_slot_classes(viewer))
        key = (frozenset(main.items()), frozenset(side.items()), exile)
        if key in self.seen[viewer]:
            return
        self.seen[viewer].add(key)
        if exile:
            self.hidden_exile_skipped += 1
        else:
            target_id = self.pair.pool_ids[known.opponent]
            full_deck = self.decks[target_id]
            evidence = DeckEvidence(
                self.cards.format_identity,
                sum(full_deck.main.values()),
                sum(full_deck.sideboard.values()),
                main,
                side,
                gameplay=self.log.snapshot(obs, viewer=viewer),
            )
            residual = dict(Counter(full_deck.main) - Counter(main))
            self.rows.append(HeldOutDeck(target_id, evidence, residual))
        band = bisect_right(ROOT_BANDS, sum(main.values())) - 1
        if band >= 0 and band not in self.roots:
            self.roots[band] = FeasibilityRoot(
                seed=self.seed,
                viewer_seat=viewer,
                hidden_exile=exile,
                snapshot=env.snapshot(),
            )


def snapshot_pairs(pools: Sequence[Pool]) -> list[ClosedGamePair]:
    """Use every target once, borrowing the first pool as the odd pool's viewer."""
    pairs: list[ClosedGamePair] = []
    for index in range(0, len(pools), 2):
        first = pools[index]
        has_partner = index + 1 < len(pools)
        second = pools[index + 1] if has_partner else pools[0]
        pairs.append(
            ClosedGamePair(
                (first.id, second.id),
                (deck(first).player(), deck(second).player()),
                (0, 1) if has_partner else (0,),
            )
        )
    return pairs


_ENGINE_ERRORS = (managym.AgentError, managym.ObservationCapacity)


def _play_closed_game(
    players: tuple[managym.PlayerConfig, managym.PlayerConfig],
    seed: int,
    *,
    max_steps: int = DEFAULT_MAX_PLAYOUT_STEPS,
    observe: Callable[[managym.Env, managym.Observation, int], None] | None = None,
) -> GameInputs | None:
    """Each heuristic owns one seat for one game. A capped game has no record."""
    env = managym.Env(seed=seed, skip_trivial=True)
    obs, _ = env.reset(
        managym.GameSetup(players, decklists="closed", mana_payment=("auto", "auto"))
    )
    seats = (managym.Heuristic(max_actions=64), managym.Heuristic(max_actions=64))
    actions = []
    for _ in range(max_steps):
        action = seats[obs.agent.player_index].select_action(obs)
        if observe is not None:
            observe(env, obs, action)
        actions.append(action)
        obs, _, done, truncated, _ = env.step(action)
        if done:
            return GameInputs(
                seed=seed,
                players=[
                    PlayerSetup.retain(player, "closed", mana_payment="auto")
                    for player in players
                ],
                actions=actions,
                end=GameEnd(status="complete", winner=env.winner_index()),
            )
        if truncated:
            break
    return None


def training_deck_counts(
    corpus: PoolCorpus, fmt: Format
) -> tuple[np.ndarray, tuple[str, ...]]:
    return deck_counts([example.main for example in corpus_decks(corpus, "train")], fmt)


def baselines(corpus: PoolCorpus) -> None:
    fmt = managym.format.Limited.of_boosters(["tla"])
    counts, keys = training_deck_counts(corpus, fmt)
    arms: dict[str, ExactDeckDensity] = {"Uniform": UniformDeckBelief(fmt)}
    for components in (1, 64):
        mixture = fit_archetype_mixture(counts, keys, components=components)
        arms[f"EM ({components})"] = MixtureDeckBelief(mixture, fmt)

    rng = np.random.default_rng(0)
    shuffles = [
        reveal(example.main, rng) for example in corpus_decks(corpus, "held_out")
    ]
    print(f"Held-out nats per draw ({len(counts):,} train, {len(shuffles):,} held out)")
    print(f"{'Known':>5}" + "".join(f"{name:>12}" for name in arms), flush=True)
    for known in REVEAL_COUNTS:
        reveals = [reveal_at(cards, known) for cards in shuffles]
        losses: list[str] = []
        for belief in arms.values():
            metrics = score_deck_arm(belief, reveals, samples=0)
            assert metrics.nats_per_draw is not None
            losses.append(f"{metrics.nats_per_draw:12.3f}")
        print(f"{known:5}" + "".join(losses), flush=True)

    game, obs = authored_root("closed")
    show_closed_root(game, obs, arms, seed=ROOT_SEARCH_SEED)


def play_and_record_closed_games(
    pools: Sequence[Pool],
    games_path: Path,
    *,
    num_games: int,
    seed: int = 0,
    max_steps: int = DEFAULT_MAX_PLAYOUT_STEPS,
    on_game: Callable[[int, int], None] | None = None,
) -> dict[str, int | float]:
    """Play closed-decklist games and write `GameRecord` JSONL lines in `self_play` format.

    Pairs train-split pools without replacement across epochs so distinct decks
    are covered before repeats.
    """
    games_path.parent.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(seed)

    # Build pair schedule covering distinct pools before repeats.
    pair_indices: list[tuple[int, int]] = []
    n_pools = len(pools)
    if n_pools < 2:
        raise ValueError("closed games need at least two pools")
    while len(pair_indices) < num_games:
        order = rng.permutation(n_pools)
        for i in range(0, n_pools - 1, 2):
            pair_indices.append((int(order[i]), int(order[i + 1])))
            if len(pair_indices) >= num_games:
                break

    started = perf_counter()
    completed = errors = capped = 0

    with games_path.open("w", encoding="utf-8") as handle:
        for index, (a, b) in enumerate(pair_indices):
            players = (deck(pools[a]).player(), deck(pools[b]).player())
            try:
                game = _play_closed_game(players, seed + index, max_steps=max_steps)
            except _ENGINE_ERRORS:
                errors += 1
                continue
            if game is None:
                capped += 1
                continue
            record = GameRecord(
                mode="scalar",
                operation="step",
                games=[game],
                skip_trivial=True,
                identities={},
                context={"policy": "heuristic"},
                seconds=0.0,
            )
            handle.write(record.model_dump_json(by_alias=True) + "\n")
            handle.flush()
            completed += 1
            if on_game is not None:
                on_game(index + 1, completed)

    return {
        "requested": num_games,
        "completed": completed,
        "errors": errors,
        "capped": capped,
        "seconds": perf_counter() - started,
    }


def collect_held_out_gameplay_rows(
    pools: Sequence[Pool],
    decks: Mapping[str, managym.Deck],
    cards: FormatCards,
    beliefs: Mapping[str, DeckBelief],
    *,
    seed: int = COLLECTION_SEED,
) -> tuple[list[HeldOutDeck], dict[str, object], dict[str, object]]:
    """Play sequestered held-out closed games recording full viewer-safe `DeckGameplayContext`."""
    name_to_idx = {name: i for i, name in enumerate(cards.names)}
    num_cards = len(cards.names)
    pairs = snapshot_pairs(pools)
    feasibility: dict[str, Counter[str]] = {name: Counter() for name in beliefs}
    started = perf_counter()
    inspection_seconds = 0.0
    rows: list[HeldOutDeck] = []
    errors = capped = completed = hidden_exile_skipped = 0
    pools_seen: set[str] = set()

    for idx, pair in enumerate(pairs):
        if idx % 64 == 0:
            print(f"  heuristic held-out game {idx}/{len(pairs)}", flush=True)
        state = _HeldOutGame(
            pair=pair,
            seed=seed + idx,
            log=PublicEventLog(name_to_idx=name_to_idx, num_cards=num_cards),
            cards=cards,
            decks=decks,
        )
        try:
            game = _play_closed_game(pair.players, state.seed, observe=state.observe)
        except _ENGINE_ERRORS:
            errors += 1
            continue
        if game is None:
            capped += 1
            continue
        completed += 1
        hidden_exile_skipped += state.hidden_exile_skipped
        rows.extend(state.rows)
        pools_seen.update(row.pool_id for row in state.rows)
        if state.roots:
            t_ins = perf_counter()
            for root in state.roots.values():
                feasibility_at_root(root, beliefs, feasibility)
            inspection_seconds += perf_counter() - t_ins

    return (
        rows,
        {
            "seconds": perf_counter() - started - inspection_seconds,
            "feasibility_seconds": inspection_seconds,
            "games": completed,
            "errors": errors,
            "capped": capped,
            "snapshots": len(rows),
            "hidden_exile": hidden_exile_skipped,
            "pools": len(pools_seen),
        },
        {name: dict(counts) for name, counts in feasibility.items()},
    )


def shuffle_gameplay_within_k(
    rows: Sequence[HeldOutDeck], *, seed: int = 99
) -> list[HeldOutDeck]:
    """Permute `DeckGameplayContext` across roots with identical known count K."""
    rng = np.random.default_rng(seed)
    by_k: dict[int, list[int]] = {}
    for i, row in enumerate(rows):
        by_k.setdefault(row.known, []).append(i)
    shuffled = list(rows)
    for idxs in by_k.values():
        if len(idxs) < 2:
            continue
        perm = rng.permutation(idxs)
        for dst, src in zip(idxs, perm, strict=True):
            shuffled[dst] = HeldOutDeck(
                rows[dst].pool_id,
                replace(rows[dst].evidence, gameplay=rows[src].evidence.gameplay),
                rows[dst].residual,
            )
    return shuffled


def run_live_benchmark(
    corpus: PoolCorpus,
    *,
    num_games: int,
    consolidation_steps: int,
    device: str,
    seed: int,
    out_dir: Path,
    eval_samples: int = CALIBRATION_SAMPLES,
    held_out_limit: int | None = None,
) -> dict[str, object]:
    """Play live closed games, train `OpponentDeckHypothesizer` strictly from `games/*.jsonl`, and score."""
    import torch

    from manabot.backends.torch.deck_hypothesis_fit import (
        create_deck_hypothesis_trainer,
        publish_checkpoint,
        step_from_games,
        train_steps,
    )

    out_dir.mkdir(parents=True, exist_ok=True)
    games_dir = out_dir / "games"
    games_path = games_dir / "live.jsonl"
    fmt = managym.format.Limited.of_boosters(["tla"])
    cards = format_cards(fmt)
    fit_pools, _val_pools = training_pools(corpus)
    held_pools = [p for p in corpus.pools if p.split == "held_out"]
    if held_out_limit is not None:
        held_pools = held_pools[:held_out_limit]
    held_decks = {p.id: deck(p) for p in held_pools}

    cfg = DeckBeliefTraining(
        format_kind="limited_boosters",
        format_sets=("tla",),
        max_games_buffer=max(4096, num_games),
        max_games_per_update=64,
        roots_per_seat=8,
        warmup_games=32,
        steps_per_update=8,
        batch_size=128,
        prefixes_per_row=2,
        trajectory_fraction=0.5,
        learning_rate=1e-3,
        weight_decay=1e-4,
    )
    trainer = create_deck_hypothesis_trainer(cfg, seed=seed, device=device, fmt=fmt)

    if games_path.is_file():
        print(f"Reusing existing recorded games at {games_path}", flush=True)
        play_stats: dict[str, int | float] = {"reused": 1}
        while True:
            metrics = step_from_games(trainer, games_dir)
            if metrics["deck_belief/games_ingested_step"] == 0:
                break
            if trainer.games_ingested % 512 < 64:
                print(
                    f"  ingested {trainer.games_ingested:,} games | steps={trainer.steps} | "
                    f"loss={metrics.get('deck_belief/loss', float('nan')):.4f}",
                    flush=True,
                )
    else:
        print(
            f"Playing {num_games:,} closed TLA games with the heuristic -> {games_path}",
            flush=True,
        )

        def _on_game(attempted: int, completed: int) -> None:
            if completed - trainer.games_ingested >= 64:
                metrics = step_from_games(trainer, games_dir)
                if completed % 256 < 64:
                    print(
                        f"  played {attempted}/{num_games} (completed={completed}) | "
                        f"ingested={trainer.games_ingested} | steps={trainer.steps} | "
                        f"loss={metrics.get('deck_belief/loss', float('nan')):.4f}",
                        flush=True,
                    )

        play_stats = play_and_record_closed_games(
            fit_pools,
            games_path,
            num_games=num_games,
            seed=seed,
            on_game=_on_game,
        )
        # Drain any remaining completed games in the journal.
        while True:
            metrics = step_from_games(trainer, games_dir)
            if metrics["deck_belief/games_ingested_step"] == 0:
                break

    print(
        f"Live stream ingested {trainer.games_ingested:,} games "
        f"({trainer.buffer.num_roots:,} trajectory roots, {trainer.steps} online steps). "
        f"Running {consolidation_steps} consolidation steps on {device}...",
        flush=True,
    )
    t_fit = perf_counter()
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
        trainer.optimizer, T_max=max(1, consolidation_steps), eta_min=1e-4
    )
    chunk = 250
    done_steps = 0
    while done_steps < consolidation_steps:
        take = min(chunk, consolidation_steps - done_steps)
        m = train_steps(trainer, steps=take)
        for _ in range(take):
            scheduler.step()
        done_steps += take
        print(
            f"  consolidation {done_steps:4d}/{consolidation_steps} | "
            f"loss={m.get('deck_belief/loss', float('nan')):.4f} | "
            f"{perf_counter() - t_fit:.1f}s",
            flush=True,
        )

    ckpt_path = publish_checkpoint(trainer, out_dir / CHECKPOINT_NAME)
    print(f"Saved live hypothesizer checkpoint to {ckpt_path}", flush=True)

    # 2. Build comparison arms: Full-Corpus EM (64), Same-Stream EM (64), Live Hypothesizer
    full_counts, keys = training_deck_counts(corpus, fmt)
    full_em = MixtureDeckBelief(fit_archetype_mixture(full_counts, keys), fmt)

    stream_decks = np.stack([d for g in trainer.buffer.games for d in g.seat_decks])
    stream_em = MixtureDeckBelief(fit_archetype_mixture(stream_decks, keys), fmt)

    learned_ctx = LearnedDeckBelief(trainer.model, fmt, use_gameplay=True)
    learned_counts = LearnedDeckBelief(trainer.model, fmt, use_gameplay=False)

    # 3. Evaluate on Uniform held-out reveals (873 pools)
    u_rows = uniform_rows(held_decks, cards)
    u_arms: dict[str, Sequence[DeckBelief]] = {
        BASELINE: [full_em],
        "Same-Stream EM (64)": [stream_em],
        "Hypothesizer (live)": [learned_counts],
    }
    print(f"\nScoring uniform surface ({len(u_rows):,} rows)...", flush=True)
    u_buckets, u_pooled = density_tables(u_arms, u_rows, perms=8, seed=0)

    # Calibration on K=0 and K=12 (200 held-out pools for crisp speed)
    stats = DeckStatistics.from_format(cards)
    u_calibration: dict[str, object] = {}
    for k in SAMPLE_COUNTS:
        sub = [r for r in u_rows if r.known == k][:200]
        u_calibration[str(k)] = {
            name: calibration_scores(arm[0], sub, cards, stats, samples=eval_samples)
            for name, arm in u_arms.items()
        }

    feas_beliefs: dict[str, DeckBelief] = {
        BASELINE: full_em,
        "Same-Stream EM (64)": stream_em,
        "Hypothesizer (live+context)": learned_ctx,
    }
    print("\nCollecting heuristic held-out closed games...", flush=True)
    g_rows, g_timing, g_feas = collect_held_out_gameplay_rows(
        held_pools,
        held_decks,
        cards,
        feas_beliefs,
    )

    g_arms: dict[str, Sequence[DeckBelief]] = {
        BASELINE: [full_em],
        "Same-Stream EM (64)": [stream_em],
        "Hypothesizer (live+context)": [learned_ctx],
        "Hypothesizer (counts-only)": [learned_counts],
    }
    g_buckets, g_pooled = density_tables(g_arms, g_rows, perms=4, seed=0)

    # Shuffled-context control: permute DeckGameplayContext within identical K.
    shuffled_rows = shuffle_gameplay_within_k(g_rows, seed=99)
    _, shuf_pooled = density_tables(
        {
            BASELINE: [full_em],
            "Hypothesizer (shuffled-context)": [learned_ctx],
        },
        shuffled_rows,
        perms=4,
        seed=0,
    )

    result: dict[str, object] = {
        "policy": "heuristic",
        "device": device,
        "seed": seed,
        "play_stats": play_stats,
        "games_ingested": trainer.games_ingested,
        "stream_deck_sightings": len(stream_decks),
        "unique_stream_decks": len({tuple(d.tolist()) for d in stream_decks}),
        "buffer_roots": trainer.buffer.num_roots,
        "total_steps": trainer.steps,
        "checkpoint": str(ckpt_path),
        "surfaces": {
            "uniform": {
                "buckets": u_buckets,
                "pooled": u_pooled,
                "calibration": u_calibration,
            },
            "heuristic": {
                "collection": g_timing,
                "feasibility": g_feas,
                "buckets": g_buckets,
                "pooled": g_pooled,
                "shuffled_context_pooled": shuf_pooled["arms"][
                    "Hypothesizer (shuffled-context)"
                ],
            },
        },
    }
    report_path = out_dir / "live_scores.json"
    write_report_json(report_path, result)
    print(f"\nWrote live benchmark results to {report_path}", flush=True)
    return result


def write_report_json(path: Path, result: object) -> None:
    with atomic_output(path) as output:
        output.write((json.dumps(result, indent=2, allow_nan=False) + "\n").encode())


def authored_root(
    decklists: DecklistDisclosure,
) -> tuple[managym.Env, managym.Observation]:
    game = managym.Env(seed=42)
    players = [
        managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
        for key in ("ur_lessons", "gw_allies")
    ]
    obs, _ = game.reset(
        managym.GameSetup(players, decklists=decklists, mana_payment=("auto", "auto"))
    )
    obs = keep_opening_hands(game, obs)
    for _ in range(3):
        play_land = next(
            index
            for index, offer in enumerate(obs.action_space.actions)
            if offer.action_type == managym.ActionEnum.PRIORITY_PLAY_LAND
        )
        obs = game.step(play_land)[0]
    return game, obs


def root_commitments(observation: Observation) -> tuple[PublicCommitment, ...]:
    assert observation.decision is not None
    return tuple(
        PublicCommitment.from_payload(offer["public_commitment"])
        for offer in observation.decision.offers
    )


def show_action_scores(
    commitments: Sequence[PublicCommitment], scores: Sequence[float]
) -> None:
    for commitment, score in zip(commitments, scores, strict=True):
        verb = commitment.kind.replace("_", " ").capitalize()
        action = f"{verb} {commitment.card}" if commitment.card else verb
        print(f"  {action}: {score:.3f}")


def show_closed_root(
    game: managym.Env,
    obs: managym.Observation,
    arms: Mapping[str, DeckBelief],
    *,
    seed: int,
) -> None:
    viewer = obs.agent.player_index
    observation = Observation.from_json(game.semantic_observation_json(viewer))
    history = ViewerHistory.from_observation(observation)
    commitments = root_commitments(observation)
    known = ", ".join(
        f"{count} {name}"
        for name, count in sorted(game.known_decklist(viewer).known_main.items())
    )
    print(f"\nClosed TLA root, turn {obs.turn.turn_number}, seat {viewer}")
    print(f"Known opponent main-deck cards: {known or 'none'}")

    definitions = {
        card["name"]: card
        for card in json.loads(managym.card_definitions_json())
        if not card["is_token"]
    }
    for arm, belief in arms.items():
        result = closed_flat_mc_scores(
            game, belief, history, decks=ROOT_WORLDS, rollouts=ROOT_ROLLOUTS, seed=seed
        )
        print(
            f"\n{arm} | ESS {result.ess:.2f} | {result.infeasible} infeasible | "
            f"{result.exhausted} exhausted | {result.simulations} rollouts, "
            f"{result.cap_hits} capped"
        )
        for index, sample in enumerate(result.batch.samples, start=1):
            lands = 0
            by_color: Counter[str] = Counter()
            for name, count in sample.deck.main.items():
                definition = definitions[name]
                if "Land" in definition["types"]["types"]:
                    lands += count
                else:
                    for color in colors(definition):
                        by_color[color] += count
            color_counts = " ".join(f"{color} {by_color[color]}" for color in "WUBRG")
            print(
                f"  Deck {index}: {lands} lands | nonland copies by color {color_counts}"
            )
        show_action_scores(commitments, result.scores)


def load_demo_hypothesizer(fmt: Format, checkpoint: Path | None) -> DeckBelief:
    from manabot.backends.torch.deck_hypothesis import (
        OpponentDeckHypothesizer,
        load_deck_hypothesizer,
    )

    path = LIVE_DIR / CHECKPOINT_NAME if checkpoint is None else checkpoint
    if path.is_file():
        return LearnedDeckBelief(load_deck_hypothesizer(path, fmt), fmt)
    return LearnedDeckBelief(OpponentDeckHypothesizer(fmt).eval(), fmt)


def demo(corpus: PoolCorpus, *, seed: int, checkpoint: Path | None = None) -> None:
    if not 0 <= seed < 2**64:
        raise ValueError("--seed must be an unsigned 64-bit integer")
    fmt = managym.format.Limited.of_boosters(["tla"])
    mixture = fit_archetype_mixture(*training_deck_counts(corpus, fmt))
    beliefs: dict[str, DeckBelief] = {
        "Uniform": UniformDeckBelief(fmt),
        BASELINE: MixtureDeckBelief(mixture, fmt),
        "Hypothesizer (live)": load_demo_hypothesizer(fmt, checkpoint),
    }

    game, obs = authored_root("closed")
    show_closed_root(game, obs, beliefs, seed=seed)

    open_game, open_obs = authored_root("open")
    viewer = open_obs.agent.player_index
    observation = Observation.from_json(open_game.semantic_observation_json(viewer))
    scores, simulations, caps = open_game.flat_mc_scores(
        ROOT_WORLDS, ROOT_ROLLOUTS, seed
    )
    print(f"\nOpen-decklist ceiling | {simulations} rollouts, {caps} capped")
    show_action_scores(root_commitments(observation), scores)


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser(
        "baselines", help="score the three deck priors and show a closed root"
    )
    live = commands.add_parser(
        "live",
        help="play closed games, train OpponentDeckHypothesizer from games/*.jsonl, and score",
    )
    live.add_argument("--games", type=int, default=4000)
    live.add_argument("--steps", type=int, default=2500)
    live.add_argument("--device", default="mps")
    live.add_argument("--seed", type=int, default=0)
    live.add_argument("--out", type=Path, default=LIVE_DIR)
    live.add_argument("--samples", type=int, default=CALIBRATION_SAMPLES)
    live.add_argument("--held-out-limit", type=int, default=None)

    demo_parser = commands.add_parser(
        "demo", help="compare closed deck beliefs with the open-decklist ceiling"
    )
    demo_parser.add_argument(
        "--seed",
        type=int,
        default=ROOT_SEARCH_SEED,
        help="deck sampling and rollout seed",
    )
    demo_parser.add_argument("--checkpoint", type=Path, default=None)

    args = parser.parse_args(argv)
    path = corpus_path()
    if not path.is_file():
        parser.error(
            f"the trophy corpus {path} is missing. Fetch it with "
            f"`uv run --extra artifacts python -m manabot.data fetch {POOLS}`."
        )
    corpus = PoolCorpus.read(path)
    if args.command == "live":
        run_live_benchmark(
            corpus,
            num_games=args.games,
            consolidation_steps=args.steps,
            device=args.device,
            seed=args.seed,
            out_dir=args.out,
            eval_samples=args.samples,
            held_out_limit=args.held_out_limit,
        )
    elif args.command == "demo":
        demo(corpus, seed=args.seed, checkpoint=args.checkpoint)
    else:
        baselines(corpus)


if __name__ == "__main__":
    main()
