"""Transfer a Limited EMA to Standard and compare at equal learner decisions.

The parent can play the Standard panels before training. Once all six runs
finish, their common grid checkpoint and individual time endpoints play the
same deals, including held-out Limited pools.
"""

from argparse import ArgumentParser
from collections import Counter
from collections.abc import Iterator, Sequence
from dataclasses import dataclass, field, replace
from decimal import Decimal
from functools import cache
from itertools import batched, chain, combinations, cycle, islice
from pathlib import Path
import re
from time import perf_counter
from typing import Literal, get_args

from etude import Resources
from etude.checkpoints import CheckpointRecord, CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Environment,
    Match,
    Player,
    Seating,
    checkpoint_player,
)
from etude.eval.result import Emit, Result, Tables
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track
from pydantic import Field

from manabot.data import ROOT, cache_directory
from manabot.env.decision_settings import DecisionSettings
from manabot.eval import tla_trophy_deals as trophies
from manabot.eval.agent_loader import recommended_eval_precision, select_device
from manabot.eval.batch_play import play_deals
from manabot.eval.pairing import PairingSpec
from manabot.experiment.setup import machine_setup
from manabot.infra.artifacts import StoredArtifact, fetch_artifact
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.rows import PolicySpace
from manabot.recipes import limited_pools, standard_corpus, tla_trophy
from manabot.recipes.standard_corpus import (
    ANCHOR_SETS,
    StandardDeck,
    StandardSplit,
    admit_standard_corpus,
    build_standard_training_roster,
    load_standard_corpus,
    standard_corpus_input,
)
from manabot.recipes.tla_trophy_cohort import LARGE
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
from manabot.training.learning import WsdSchedule
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import ML, PERF
import managym

Arm = Literal["warm-standard-pure", "warm-standard-mix", "cold-standard"]
Retention = Literal["TLA", "FDN", "DFT"]
ARMS: tuple[Arm, ...] = get_args(Arm)
RETENTION: tuple[Retention, ...] = get_args(Retention)
SPLITS: tuple[StandardSplit, ...] = get_args(StandardSplit)
SEEDS = (40901, 40902)
ACTIVE_SECONDS = 14_400.0
GRID = 50
DEALS = 64
REPLAY_ACTIONS = 512
DECISIONS_PER_UPDATE = tla_trophy.Config().decisions_per_update
PARENT_RUN = "big_scene_9set_jace_r2/jace-geometric-fast@40902"
PARENT_UPDATE = 2500
# ab5398067400 IterationSchedule sampled before each update. After u2500,
# 2500 of the 3999 intervals from iteration 1 to iteration 4000 have elapsed.
PARENT_TAU = 0.1 / (1 + PARENT_UPDATE / (4000 - 1) * (10_000 - 1)) ** 0.3
PARENT_FILE = f"out/policies/{PARENT_UPDATE:08d}-ema.safetensors"
PARENT_SHA256 = "d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca"
PARENT_BYTES = 168_156_896
GEO_FAST_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="jace-geometric-fast",
    seed=40902,
    role="policy",
    name=PARENT_FILE,
    at={"updates": PARENT_UPDATE},
    artifact=ArtifactRef(
        uri=f"r2://manabot/jobs/{PARENT_RUN}/{PARENT_FILE}",
        sha256=PARENT_SHA256,
        size_bytes=PARENT_BYTES,
    ),
)
PRECISION = recommended_eval_precision("mlx", tla_trophy.W384L12_P6)


class Config(tla_trophy.Config):
    arm: Arm
    use_pretrained: bool = True
    updates: int = Field(default=4000, ge=1)
    checkpoint_every: int = Field(default=GRID, ge=1)
    checkpoint_every_seconds: float = Field(default=3600, gt=0)
    max_training_seconds: float = Field(default=ACTIVE_SECONDS, gt=0)

    @property
    def mixed(self) -> bool:
        return self.arm == "warm-standard-mix"

    @property
    def load_parent(self) -> bool:
        return self.arm != "cold-standard" and self.use_pretrained


def build_settings(config: Config, *, pretrained: Path | None = None) -> SelfPlay:
    if config.load_parent != (pretrained is not None):
        raise ValueError("only warm starts require the parent EMA")
    admission = admit_standard_corpus(load_standard_corpus())
    source, schedule = build_standard_training_roster(admission, mixed=config.mixed)
    base = tla_trophy.settings(
        config,
        policy=tla_trophy.W384L12_P6,
        schedule_transitions=LARGE.updates * DECISIONS_PER_UPDATE,
        deck_source=source,
        deck_schedule=schedule,
    )
    warm = config.arm != "cold-standard"
    learning = base.learning.model_copy(
        update={
            "warmup_transitions": 25 * DECISIONS_PER_UPDATE,
            "wsd_schedule": WsdSchedule(peak_lr=1e-4, final_lr=1e-5),
            "tau_scale": PARENT_TAU if warm else 0.1,
            "tau_power": 0.0 if warm else 0.3,
        }
    )
    return base.model_copy(
        update={
            "learning": learning,
            "pretrained": pretrained,
            "checkpoint_every_seconds": config.checkpoint_every_seconds,
            "checkpoint_learner": False,
        }
    )


def train(config: Config) -> None:
    from manabot.backends.torch.runtime import admit_execution

    admit_execution(config.device)
    with track(clocks=CLOCKS, config=config) as run:
        settings = build_settings(
            config, pretrained=run.input("pretrained") if config.load_parent else None
        )
        self_play(
            settings,
            run,
            updates=config.updates,
            max_training_seconds=config.max_training_seconds,
        )


def training_jobs(revision: str | None = None) -> list[TrainingJob[Config]]:
    jobs = []
    for arm in ARMS:
        config = Config(arm=arm, use_pretrained=arm != "cold-standard")
        inputs = [standard_corpus_input()]
        if config.mixed:
            inputs.extend(limited_pools.corpus_input(pop) for pop in ANCHOR_SETS)
        if config.load_parent:
            # Hosted workers use run/key. Local smoke verifies inputs even when
            # the one-update config skips loading these weights.
            inputs.append(
                Input(
                    name="pretrained",
                    run=PARENT_RUN,
                    key=PARENT_FILE,
                    sha256=PARENT_SHA256,
                    size_bytes=PARENT_BYTES,
                    uri=(cache_directory() / PARENT_SHA256).resolve().as_uri(),
                )
            )
        jobs.append(
            TrainingJob(
                name=arm,
                train=train,
                config=config,
                seeds=SEEDS,
                smoke=tla_trophy.smoke_config(Config, arm=arm, use_pretrained=False),
                inputs=tuple(inputs),
                repo=str(ROOT),
                revision=revision,
                setup=machine_setup(" --extra artifacts"),
                extras=("artifacts",),
                environment=tuple(
                    Variable(name=k, value=str(config.threads))
                    for k in ("OMP_NUM_THREADS", "MKL_NUM_THREADS")
                ),
                resources=Resources(vram_gb=20, ram_gb=16, vcpus=4),
                max_hours=5.0,
                max_usd=Decimal("3.00"),
                max_attempts=6,
            )
        )
    return jobs


class StandardDeal(StrictModel):
    first: str
    second: str
    seed: int
    precision: EvalPrecision = PRECISION


class UnseenLimitedDeal(trophies.Deal):
    population: Retention


Deal = StandardDeal | UnseenLimitedDeal


@cache
def _field() -> dict[str, StandardDeck]:
    # The frozen corpus is ordered by numeric deck ID. Only the first
    # playable appearance of a component counts in a scored panel.
    representatives: dict[str, StandardDeck] = {}
    for deck in admit_standard_corpus(load_standard_corpus()).admitted:
        representatives.setdefault(deck.cluster_id, deck)
    return {deck.deck_id: deck for deck in representatives.values()}


def _pairs[T](field: Sequence[T]) -> Iterator[tuple[T, T]]:
    """Circle tournament, one appearance per component per round (one bye if odd)."""
    ring: list[T | None] = list(field)
    if len(ring) % 2:
        ring.append(None)
    for _ in range(len(ring) - 1):
        for i in range(len(ring) // 2):
            a, b = ring[i], ring[-1 - i]
            if a is not None and b is not None:
                yield a, b
        ring.insert(1, ring.pop())


def standard_deals(split: StandardSplit) -> tuple[StandardDeal, ...]:
    field = _field().values()
    group = [d for d in field if d.split == split]
    pairs = list(islice(_pairs(group), DEALS))
    if split == "held_out_archetype":
        # All unseen pairs first, then cycle each side against the training field.
        train = [d for d in field if d.split == "train"]
        cross = zip(cycle(group), cycle(train), strict=False)
        pairs.extend(islice(cross, DEALS - len(pairs)))
    if len(pairs) != DEALS:
        raise ValueError(f"too few playable {split} pairs")
    return tuple(
        StandardDeal(first=a.deck_id, second=b.deck_id, seed=97000 + i)
        for i, (a, b) in enumerate(pairs)
    )


@cache
def _held_out(population: Retention) -> tuple[tuple[limited_pools.Pool, ...], str]:
    source = limited_pools.corpus_input(population)
    pools = limited_pools.read_playable_pools(
        limited_pools.corpus_path(population), source.sha256, "held_out"
    )
    return pools, source.sha256


def retention_deals(population: Retention) -> tuple[UnseenLimitedDeal, ...]:
    # DFT has 100 held-out pools. Rotate opponents after the first 50 pairs.
    pools, _ = _held_out(population)
    indices = range(min(2 * DEALS, len(pools)))
    deals = tuple(
        UnseenLimitedDeal(
            population=population,
            first=a,
            second=b,
            seed=98000 + i,
            precision=PRECISION,
        )
        for i, (a, b) in enumerate(islice(_pairs(indices), DEALS))
    )
    if len(deals) != DEALS:
        raise ValueError(f"too few held-out {population} pairs")
    return deals


def pairing_spec(match: Match[Deal]) -> PairingSpec:
    deal = match.config
    if isinstance(deal, UnseenLimitedDeal):
        return trophies.filtered_pool_pairing(
            deal,
            *_held_out(deal.population),
            arena=f"standard-retention-{deal.population}",
        )
    field = _field()
    a, b = field[deal.first], field[deal.second]
    return PairingSpec(
        matchup=DeckMatchup(
            population_sha256=standard_corpus_input().sha256,
            entries=(a.deck_id, b.deck_id),
            lists=(managym.Deck(a.main), managym.Deck(b.main)),
            decklists="closed",
        ),
        deal=deal.seed,
        matchup_mode="cross",
        game_seconds=120,
        arena=f"standard-{a.split}",
        precision=deal.precision,
    )


def play_batch(matches: Sequence[Match[Deal]], emit: Emit[Deal]) -> None:
    def label(match: Match[Deal], result: Tables | Result | Exception) -> None:
        if isinstance(match.config, StandardDeal) and isinstance(result, Result):
            field = _field()
            plays = []
            for row in result.tables["plays"]:
                deck = field[str(row["deck"])]
                plays.append(
                    {
                        **row,
                        "macro": deck.macro,
                        "archetype": deck.archetype,
                        "split": deck.split,
                    }
                )
            result = replace(result, tables={**result.tables, "plays": plays})
        emit(match, result)

    play_deals(matches, label, pairing_spec)


def _checkpoints(
    state: ExperimentState,
) -> dict[tuple[str, int], dict[int, CheckpointRecord]]:
    records = {}
    for run in state.runs:
        if run.launch not in ARMS or run.seed not in SEEDS:
            continue
        key = (run.launch, run.seed)
        if key in records:
            raise ValueError(f"ambiguous training runs for {key}")
        records[key] = {
            int(c.at["updates"]): c for c in run.checkpoints if c.role == "policy"
        }
    return records


@dataclass(frozen=True)
class Comparison:
    name: str
    players: tuple[Player, Player]
    tags: tuple[str, ...]
    panels: tuple[StandardSplit | Retention, ...] = (*SPLITS, *RETENTION)


def _readings[T](matched: T, endpoint: T) -> Iterator[tuple[T, tuple[str, ...]]]:
    """Play a checkpoint or pair once when both clocks select it."""
    if matched == endpoint:
        yield matched, ("matched", "endpoint")
    else:
        yield matched, ("matched",)
        yield endpoint, ("endpoint",)


def _comparisons(state: ExperimentState) -> Iterator[Comparison]:
    native = trophies.trophy_heuristic("native-v4")
    parent = CheckpointPlayer(name="geo-fast-u2500", checkpoint=GEO_FAST_U2500)
    runs = _checkpoints(state)
    if runs and all(max(line, default=0) == 1 for line in runs.values()):
        for (arm, seed), line in runs.items():
            yield Comparison(
                f"{arm}-{seed}",
                (checkpoint_player(line[1]), native),
                ("smoke",),
                ("train",),
            )
        return
    yield Comparison("zero-shot", (parent, native), ("baseline",), SPLITS)
    if len(runs) != len(ARMS) * len(SEEDS) or not all(runs.values()):
        return
    endpoints = {key: max(line) for key, line in runs.items()}
    for key, last in endpoints.items():
        if runs[key][last].at["training_seconds"] < ACTIVE_SECONDS:
            return
    common = set.intersection(*(set(line) for line in runs.values()))
    update = max(u for u in common if u > 0 and u % GRID == 0)
    for (arm, seed), line in runs.items():
        for u, labels in _readings(update, endpoints[arm, seed]):
            for name, opponent in (("parent", parent), ("native", native)):
                yield Comparison(
                    f"{arm}-{seed}-u{u}-{name}",
                    (checkpoint_player(line[u]), opponent),
                    tuple(f"{clock}-{name}" for clock in labels),
                )
    for a, b in combinations(ARMS, 2):
        for seed in SEEDS:
            left, right = runs[a, seed], runs[b, seed]
            final = endpoints[a, seed], endpoints[b, seed]
            for (u, v), labels in _readings((update, update), final):
                yield Comparison(
                    f"{a}-{b}-{seed}-u{u}-u{v}",
                    (checkpoint_player(left[u]), checkpoint_player(right[v])),
                    tuple(f"{clock}-h2h-{a}-{b}" for clock in labels),
                    ("train",),
                )


def _seatings(
    panel: StandardSplit | Retention,
    deals: Sequence[Deal],
    comparisons: Sequence[Comparison],
) -> Iterator[Seating]:
    for i, deal in enumerate(deals):
        tags = set()
        if isinstance(deal, StandardDeal):
            for entry in (deal.first, deal.second):
                deck = _field()[entry]
                tags.add("arch:" + re.sub(r"[^a-z0-9]+", "-", deck.archetype.lower()))
                tags.add("macro:" + deck.macro)
        deck_tags = sorted(tags)
        for comparison in comparisons:
            yield Seating(
                name=f"{panel}-{comparison.name}-deal-{i}",
                players=comparison.players,
                config=deal,
                games=1,
                seeds="one",
                tags=(*deck_tags, *(f"{panel}-{tag}" for tag in comparison.tags)),
            )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    from experiments.standard_warm_start import play_batch as canonical_play_batch

    comparisons = list(_comparisons(state))
    smoke = comparisons[0].tags == ("smoke",)
    files = source_bundle_sha256(
        [
            *trophies.scoring_sources(),
            Path(standard_corpus.__file__).resolve(),
            Path(__file__).resolve(),
        ]
    )
    jobs = []
    for panel in (*SPLITS, *RETENTION):
        selected = [c for c in comparisons if panel in c.panels]
        if not selected:
            continue
        deals: Sequence[Deal]
        if panel in SPLITS:
            source = standard_corpus_input()
            deals = standard_deals(panel)
            if smoke:
                deals = (deals[0].model_copy(update={"precision": "float32"}),)
        else:
            source = limited_pools.corpus_input(panel)
            deals = retention_deals(panel)
        name = f"standard-{panel}"
        jobs.append(
            EvalJob(
                play_batch=canonical_play_batch,
                workers=1,
                inputs=(source,),
                tournament=Benchmark(
                    name=name,
                    seatings=tuple(_seatings(panel, deals, selected)),
                    environment=Environment(
                        name=name,
                        files=files,
                        config={
                            "corpus": source.sha256,
                            "card_digest": managym.world_identity()["card_digest"],
                            "heuristic": "native-v4",
                        },
                    ),
                ),
                setup=machine_setup(
                    " --extra artifacts --extra evaluation --extra mlx"
                ),
                extras=("artifacts", "evaluation", "mlx"),
                max_hours=2,
                max_attempts=1,
            )
        )
    return jobs


def report() -> Report:
    curves = []
    for clock in ("matched", "endpoint"):
        for a, b in combinations(ARMS, 2):
            curves.append(
                Curve(
                    title=f"{a} vs {b} ({clock})",
                    matches=Matches(tag=f"train-{clock}-h2h-{a}-{b}"),
                )
            )
        for panel in (*SPLITS, *RETENTION):
            for anchor in ("parent", "native"):
                curves.append(
                    Curve(
                        title=f"{panel} vs {anchor} ({clock})",
                        matches=Matches(tag=f"{panel}-{clock}-{anchor}"),
                        filter={"split": panel} if panel in SPLITS else {},
                    )
                )
    for panel in SPLITS:
        curves.append(
            Curve(
                title=f"Frozen parent vs native-v4 ({panel})",
                matches=Matches(tag=f"{panel}-baseline"),
                filter={"split": panel},
            )
        )
        for column in ("macro", "archetype"):
            curves.append(
                Curve(
                    title=f"{panel} vs parent by {column} (matched)",
                    split=column,
                    matches=Matches(tag=f"{panel}-matched-parent"),
                    filter={"split": panel},
                )
            )
    return Report(
        title="Does Limited pretraining transfer to Standard?",
        summary="Compare two warm starts and a cold control at equal learner decisions, then check Limited retention.",
        tier="experiment",
        verdict="open",
        tags=("standard", "transfer", "self-play"),
        revisit=("Standard card coverage", "Limited retention"),
        score=Score(table="plays", value="score", reference=0.5, unit="games"),
        clock="updates",
        evals=tuple(curves),
        perf=PERF,
        ml=ML,
        body=markdown_file(
            Path(__file__).with_name("reports") / "standard_warm_start.md"
        ),
    )


@dataclass
class AuditGame:
    seed: int
    decks: tuple[StandardDeck, StandardDeck]
    env: managym.Env = field(init=False)
    actions: list[tuple[int, int]] = field(default_factory=list)

    def __post_init__(self) -> None:
        self.env = self.start()

    def start(self) -> managym.Env:
        env = managym.Env(seed=self.seed)
        env.reset(
            managym.GameSetup(
                [
                    managym.PlayerConfig(d.deck_id, d.main, world=managym.WORLD_SETUP)
                    for d in self.decks
                ],
                decklists="closed",
            )
        )
        return env

    def play(self, action: int) -> None:
        self.actions.append((action, self.env.action_count()))
        _, _, _, truncated, _ = self.env.step(action)
        if truncated or len(self.actions) >= 40_000:
            raise RuntimeError(f"unfinished audit game at seed {self.seed}")

    def replay(self) -> list[tuple[str, int]]:
        """Check the same choices with wide, strict offers, including clipped tails."""
        replay = self.start()
        decisions = []
        wide = PolicySpace(
            DecisionSettings(max_actions=REPLAY_ACTIONS, action_overflow="error")
        )
        for action, offered in self.actions:
            row = wide.encode(replay).inputs[0]
            if row.action_count != offered:
                raise ValueError(f"legal offers changed on replay at seed {self.seed}")
            decisions.append((self.decks[row.viewer].archetype, row.action_count))
            replay.step(action)
        if (
            not replay.is_game_over()
            or replay.winner_index() != self.env.winner_index()
        ):
            raise ValueError(f"replay diverged at seed {self.seed}")
        return decisions


def _audit_games(deals: int, decks: Sequence[StandardDeck]) -> Iterator[AuditGame]:
    # Cover each admitted label before spending extra deals on high-branching shells.
    groups: dict[str, list[StandardDeck]] = {}
    for deck in decks:
        groups.setdefault(deck.archetype, []).append(deck)
    if deals * 2 < len(groups):
        raise ValueError(
            f"need at least {(len(groups) + 1) // 2} deals for all archetypes"
        )
    by_label = {label: cycle(group) for label, group in groups.items()}
    stress = (
        "Jund Sacrifice",
        "4/5C Control",
        "Orzhov Amalia",
        "Dimir Control",
        "UW Control",
    )
    order = chain(sorted(groups), cycle(name for name in stress if name in groups))
    draws = (next(by_label[name]) for name in order)
    for i in range(deals):
        a, b = next(draws), next(draws)
        yield AuditGame(99000 + i, (a, b))
        yield AuditGame(99000 + i, (b, a))


def cached_parent() -> Path:
    return fetch_artifact(
        StoredArtifact(
            uri=GEO_FAST_U2500.artifact.uri, sha256=PARENT_SHA256, bytes=PARENT_BYTES
        ),
        cache_directory(),
    )


def _audit_admission(out: Path) -> tuple[StandardDeck, ...]:
    corpus = load_standard_corpus()
    main = admit_standard_corpus(corpus)
    full = admit_standard_corpus(corpus, include_sideboard=True)
    weights = Counter()
    for deck in main.admitted:
        weights[deck.archetype] += deck.weight
    atomic_json(
        out / "admission.json",
        {
            "card_digest": managym.world_identity()["card_digest"],
            "corpus_sha256": standard_corpus_input().sha256,
            "admitted_weights": dict(weights),
            "decks": [
                {
                    "id": d.deck_id,
                    "archetype": d.archetype,
                    "weight": d.weight,
                    "main_issues": [
                        (x.code, x.card_name) for x in main.rejected.get(d.deck_id, ())
                    ],
                    "combined_issues": [
                        (x.code, x.card_name) for x in full.rejected.get(d.deck_id, ())
                    ],
                }
                for d in corpus.decks
            ],
        },
    )
    print(
        f"Of {len(corpus.decks)} decks, {len(main.admitted)} main and {len(full.admitted)} with sideboards admitted."
    )
    return main.admitted


def audit(deals: int, out: Path) -> None:
    from manabot.eval.agents import (
        checked_logits,
        local_checkpoint_ref,
        policy_cache,
        sample_action,
    )

    decks = _audit_admission(out)
    device = select_device()
    precision = recommended_eval_precision(device, tla_trophy.W384L12_P6)
    parent = policy_cache(device, capacity=1).forward(
        local_checkpoint_ref(cached_parent()), precision
    )
    space = parent.inputs.space
    strict = replace(
        space, settings=space.settings.model_copy(update={"action_overflow": "error"})
    )
    counts = {name: Counter() for name in {d.archetype for d in decks}}
    receipts = []
    started = perf_counter()
    for batch in batched(_audit_games(deals, decks), 32):
        active = list(batch)
        while active:
            rows = []
            for game in active:
                try:
                    rows.append(strict.encode(game.env))
                except managym.ObservationCapacity:
                    # Match the production prefix for play. Replay counts all offers.
                    rows.append(space.encode(game.env))
            prepared = parent.prepare(space.concatenate(rows))
            logits = checked_logits(parent(prepared), prepared)
            for i, game in enumerate(active):
                seed = (game.seed << 32) + len(game.actions)
                game.play(sample_action(logits[i], prepared.legal[i], seed))
            active = [game for game in active if not game.env.is_game_over()]
        for game in batch:
            decisions = game.replay()
            for name, n in decisions:
                row = counts[name]
                row["decisions"] += 1
                row["overflow"] += int(n > space.settings.max_actions)
                row["peak"] = max(row["peak"], n)
            receipts.append(
                {
                    "seed": game.seed,
                    "decks": [d.deck_id for d in game.decks],
                    "decisions": len(decisions),
                    "winner": game.env.winner_index(),
                    "peak": max(n for _, n in decisions),
                }
            )
    atomic_json(
        out / "audit.json",
        {
            "checkpoint": GEO_FAST_U2500.artifact.model_dump(mode="json"),
            "device": device,
            "precision": precision,
            "seconds": perf_counter() - started,
            "max_actions": space.settings.max_actions,
            "replay_max_actions": REPLAY_ACTIONS,
            "replayed_games": len(receipts),
            "games": receipts,
            "archetypes": {
                name: {**row, "overflow_rate": row["overflow"] / row["decisions"]}
                for name, row in counts.items()
            },
        },
    )
    print(
        f"Replayed {len(receipts)} games. Peak {max(r['peak'] for r in receipts)} legal actions. Results in {out}"
    )


if __name__ == "__main__":
    parser = ArgumentParser(
        description="Audit Standard admission and neural decisions."
    )
    parser.add_argument("command", choices=["audit"])
    parser.add_argument("--deals", type=int, default=32)
    parser.add_argument("--out", type=Path, default=Path(".runs/standard_warm_start"))
    args = parser.parse_args()
    audit(args.deals, args.out)
