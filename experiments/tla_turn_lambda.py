"""Read the trace-clock screen and confirmation runs.

Training requires the frozen v11 teacher and the original source revision.
"""

from pathlib import Path

from etude.checkpoints import CheckpointRecord
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Code,
    Environment,
    Seating,
    checkpoint_player,
)
from etude.eval.source import digest_files
from etude.jobs import (
    EvalJob,
    ExperimentState,
    TrainingRunSummary,
)
from etude.report import Curve, Matches, Report, Score

from manabot.eval.tla_control import comparable_time
from manabot.eval.tla_trophy_deals import (
    held_out_deal,
    play_batch,
    trophy_heuristic,
)
from manabot.experiment.setup import machine_setup
from manabot.recipes.tla_trophy_pools import ROOT, corpus_input
from manabot.training.panels import ML, PERF
from manabot.training.report import head_to_head

SCREEN_SEED = 40902
CONFIRM_SEEDS = (57201, 57202)
DEALS = 32


def seating_name(clock: str, seed: int | None, deal: int) -> str:
    return f"{clock} seed {seed} deal {deal + 1}"


def trained_checkpoints(run: TrainingRunSummary) -> list[CheckpointRecord]:
    # A continuation republishes its parent's last policy before its first update.
    start = (
        run.continues.value if run.continues and run.continues.clock == "updates" else 0
    )
    return [c for c in run.checkpoints if c.at.get("updates", 0) > start]


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    runs = [r for r in state.runs if r.checkpoints]
    if not runs:
        return []
    pools = corpus_input()
    env = Environment(
        name="tla-turn-lambda",
        files=digest_files(
            (
                Path(__file__),
                ROOT / "manabot/eval/tla_control.py",
                ROOT / "manabot/eval/tla_trophy_deals.py",
                ROOT / "manabot/eval/pairing.py",
                ROOT / "manabot/eval/batch_play.py",
                ROOT / "manabot/eval/behaviour.py",
                ROOT / "manabot/recipes/tla_trophy_pools.py",
            )
        ),
        config={"pools": pools.sha256, "heuristic_version": "native-v4"},
    )

    def match(
        name: str,
        held: CheckpointRecord,
        opponent: Code | CheckpointPlayer,
        clocks: tuple[str, ...],
        seed: int | None,
    ) -> EvalJob:
        return EvalJob(
            checkpoints=(),
            play_batch=play_batch,
            tournament=Benchmark(
                name=name,
                environment=env,
                seatings=tuple(
                    Seating(
                        name=seating_name(clock, seed, i),
                        players=(checkpoint_player(held.ref), opponent),
                        config=held_out_deal(i),
                        games=1,
                        seeds="one",
                        tags=(clock,),
                    )
                    for clock in clocks
                    for i in range(DEALS)
                ),
            ),
            inputs=(pools,),
            setup=machine_setup(" --extra artifacts --extra evaluation"),
            extras=("artifacts", "evaluation"),
            max_hours=2,
            max_attempts=3,
        )

    jobs = []
    for run in runs:
        trained = trained_checkpoints(run)
        milestones = [
            c
            for c in trained
            if c.at["updates"] in (100, 150, 300, 400) or c == run.final
        ]
        for candidate in milestones:
            jobs.append(
                match(
                    f"{run.name}-u{int(candidate.at['updates'])}-native-v4",
                    candidate,
                    trophy_heuristic("native-v4"),
                    ("heuristic",),
                    run.seed,
                )
            )
        controls = [r for r in runs if r.launch == "control" and r.seed == run.seed]
        control_checkpoints = [
            ckpt for r in controls for ckpt in trained_checkpoints(r)
        ]
        if run.launch == "control" or not control_checkpoints:
            continue
        by_time = sorted(
            (c for c in control_checkpoints if c.at.get("training_seconds", 0) > 0),
            key=lambda c: c.at["training_seconds"],
        )
        for candidate in milestones:
            update = int(candidate.at["updates"])
            seconds = candidate.at.get("training_seconds")
            same_update = next(
                (c for c in control_checkpoints if c.at.get("updates") == update), None
            )
            if same_update is None:
                continue
            nearest = None
            if seconds and by_time:
                matched_time = same_update.at.get("training_seconds")
                if matched_time and comparable_time(seconds, matched_time):
                    nearest = same_update
                elif (
                    by_time[0].at["training_seconds"]
                    <= seconds
                    <= by_time[-1].at["training_seconds"]
                ):
                    closest = min(
                        by_time, key=lambda c: abs(c.at["training_seconds"] - seconds)
                    )
                    if comparable_time(seconds, closest.at["training_seconds"]):
                        nearest = closest
            # When both clocks select the same checkpoint, one set of games serves both.
            for opponent in control_checkpoints:
                clocks = tuple(
                    clock
                    for clock, target in (
                        ("equal-updates", same_update),
                        ("equal-time", nearest),
                    )
                    if opponent == target
                )
                if clocks:
                    label = f"{run.name}-u{update}-vs-control-u{int(opponent.at['updates'])}"
                    jobs.append(
                        match(
                            label,
                            candidate,
                            checkpoint_player(opponent.ref),
                            clocks,
                            run.seed,
                        )
                    )
    return jobs


def report() -> Report:
    def comparison(title: str, clock: str, seeds: tuple[int, ...]) -> Curve:
        return head_to_head(
            title,
            [
                seating_name(clock, seed, deal)
                for seed in seeds
                for deal in range(DEALS)
            ],
        )

    seeds = (SCREEN_SEED, *CONFIRM_SEEDS)
    return Report(
        clock="updates",
        score=Score(table="plays", value="score", reference=0.5),
        evals=(
            Curve(
                title="TLA held-out score against native-v4",
                matches=Matches(tag="heuristic"),
            ),
            comparison(
                "Head-to-head against control at equal updates", "equal-updates", seeds
            ),
            comparison(
                "Head-to-head against control at matched training time",
                "equal-time",
                seeds,
            ),
            *(
                comparison(
                    f"Confirmation seed {seed} against control at equal updates",
                    "equal-updates",
                    (seed,),
                )
                for seed in CONFIRM_SEEDS
            ),
        )
        + tuple(
            Curve(
                title=title,
                matches=Matches(tag="heuristic"),
                score=Score(table="behaviour", value=taken, per=offered, range=(0, 1)),
            )
            for title, taken, offered in (
                (
                    "Own main-phase casts made in Main 1",
                    "main1_casts",
                    "main_phase_casts",
                ),
                (
                    "Cast when cast and pass were legal in Main 1",
                    "main1_casts",
                    "main1_offers",
                ),
                (
                    "Cast when cast and pass were legal in Main 2",
                    "main2_casts",
                    "main2_offers",
                ),
                (
                    "Cast when cast and pass were legal on the opponent’s turn",
                    "opponent_turn_casts",
                    "opponent_turn_offers",
                ),
            )
        ),
        ml=ML,
        perf=PERF,
    )
