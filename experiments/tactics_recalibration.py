"""MTG-680: 91-position TLA tactics recalibration, 38-basic shell ablation, and non-land-draw probe.

Run against current policy checkpoints on the admitted TLA tactics suite.
Torch runs on CPU and MLX on Metal, both in float32. The 16 retained
`tla_trophies_colab_500k_v2` checkpoints (`w64` and `w160l8`, seed 40902,
updates 0..2000) require v0.3.4 for the original v11 calibration.

1. `recalibrate`: score the cohort plus `random` and `heuristic`
   baselines on all 91 TLA positions against the current plan-free concealing
   villain, emitting calibration rank correlations and a policy x category heat
   matrix (`matrix.html`, `report.md`, `results.json`).
2. `shell-ablation`: replace hero's excess basic-land filler (37-39 basics)
   with real 17Lands TLA trophy spells (leaving 17 basics on top of hero's
   library, with filler spells parked on `library_bottom`) so only hero's
   disclosed pool of unseen cards changes, testing whether 38-basic shells
   explain the flat `w64` curve.
3. `non-land-probe`: substitute every legal TLA Limited card outside villain's
   deck into villain's unseen card on all 36 single-world TLA positions where
   villain holds a prelude-drawn card at the root (14 positions) or draws on a
   later turn before `win_by` (22 positions), measuring win breaks and trap
   reversals at the full 200k-node admission budget.
"""

from __future__ import annotations

import argparse
from collections import Counter, deque
from contextlib import ExitStack
from dataclasses import asdict, dataclass, replace
from functools import cache
from itertools import groupby
import json
from multiprocessing.connection import Connection, wait
from pathlib import Path
from statistics import StatisticsError, correlation
from time import perf_counter
from typing import Literal

from manabot.infra.files import atomic_json
from manabot.policy.input import input_columns
from manabot.policy.protocol import BackendName
from manabot.policy.rows import PolicyRow, PolicySpace
from manabot.sim.child import ChildProcess
from manabot.tactics.admission import SUITE_ROOT, Suite, SuitePosition, load_suite
from manabot.tactics.adversary import NODE_LIMIT, NodeLimit, Search, adversary
from manabot.tactics.calibration import (
    CalibrationCheckpoint,
    CalibrationResult,
    CheckpointScore,
    calibrate,
    group_agreement,
    read_cohort,
    write_calibration,
)
from manabot.tactics.choices import HERO, VILLAIN, ChoiceError
from manabot.tactics.matrix import (
    MatrixEntry,
    MatrixResult,
    MatrixRow,
    score_matrix,
    write_matrix,
)
from manabot.tactics.play import (
    OpeningMainSkipped,
    Play,
    build_position,
    build_worlds,
    commit,
    format_card_names,
    matchup,
    play_line,
    solved,
    suite_format,
)
from manabot.tactics.position import Position, remaining_cards
from manabot.tactics.proof import first_losing_step, tested_prefix
from manabot.tactics.run import aggregate, error_message
from manabot.tactics.validation import OPENING_SEED_LIMIT
import managym

ROOT = Path(__file__).resolve().parents[1]
TROPHY_CORPUS = ROOT / "experiments/regimes/tla-frontier-c5fba4-w64.json"
DEFAULT_OUT = ROOT / ".runs/mtg-680-recalibration"
TARGET_BASICS = 17
MIN_LIBRARY_BASICS = 11
HAND_ZONE = int(managym.ZoneEnum.HAND)
LIBRARY_ZONE = int(managym.ZoneEnum.LIBRARY)


# -- Realistic 17Lands TLA deck shell construction ----------------------------


@cache
def trophy_decks() -> tuple[dict[str, int], ...]:
    """The 134 checked-in real 17Lands TLA trophy decks (main decks only)."""
    data = json.loads(TROPHY_CORPUS.read_bytes())
    rules = suite_format(tla=True)
    decks = [
        dict(entry["decklist"])
        for entry in data["deck_source"]["decks"]
        if not rules.issues(entry["decklist"])
    ]
    if not decks:
        raise ValueError(f"no TLA-legal trophy decks found in {TROPHY_CORPUS}")
    return tuple(decks)


def build_shell_deck(position: Position) -> tuple[dict[str, int], Counter[str]]:
    """Replace hero's excess basic filler with non-overlapping 17Lands TLA spells.

    Keeps the total deck size unchanged and leaves at least `TARGET_BASICS`
    basic lands in hero's deck (and at least `MIN_LIBRARY_BASICS` remaining
    basics in hero's library after setup). Excludes every card already in
    `position.decks.hero` so parking filler copies on `library_bottom` never
    collides with setup cards.
    """
    basics = set(managym.format.Limited.basic_cards())
    rem = remaining_cards(position.decks.hero, position.setup.hero)
    (basic,) = [name for name, count in rem.items() if count > 0]
    existing = set(position.decks.hero)
    setup_nonbasics = existing - {basic}
    current_basics = sum(
        count for name, count in position.decks.hero.items() if name in basics
    )
    target_replace = min(
        max(0, current_basics - TARGET_BASICS),
        max(0, rem[basic] - MIN_LIBRARY_BASICS),
    )

    ranked = sorted(
        trophy_decks(),
        key=lambda deck: (
            sum(1 for card in setup_nonbasics if card in deck),
            deck.get(basic, 0),
        ),
        reverse=True,
    )
    filler: Counter[str] = Counter()
    needed = target_replace
    for deck in ranked:
        if needed <= 0:
            break
        for name in sorted(deck):
            if needed <= 0:
                break
            if name in basics or name in existing or name in filler:
                continue
            take = min(deck[name], needed)
            filler[name] += take
            needed -= take

    if needed > 0:
        raise ValueError(
            f"{position.key}: could not fill {target_replace} TLA shell cards "
            f"(short by {needed})"
        )
    new_hero = Counter(position.decks.hero)
    new_hero[basic] -= target_replace
    new_hero.update(filler)
    rules = suite_format(tla=True)
    if issues := rules.issues(dict(new_hero)):
        raise ValueError(f"{position.key}: invalid shell hero deck: {issues}")
    return dict(new_hero), filler


def split_hero_pool(row: PolicyRow) -> tuple[Counter[int], dict[str, object]]:
    """Separate the disclosed pool, renumbering the remaining graph in native order."""
    schema = dict(input_columns(row.card_frames))
    packed = row.batch
    pool: Counter[int] = Counter()
    nodes = []
    indices: dict[int, int] = {}
    for index, node in enumerate(row.nodes):
        kind = node["kind"], node["value"]
        values = packed.values[node["value_start"] : node["value_end"]]
        fields = dict(zip((field[0] for field in schema[kind]), values, strict=True))
        # The native pool follows the last real zone in the one-based Object layout.
        if (
            fields.get("zone") == int(managym.ZoneEnum.COMMAND) + 2
            and fields["viewer_owns"]
        ):
            pool[int(node["definition"])] += int(node["count"])
            continue
        indices[index] = len(nodes)
        programs = packed.node_programs[node["program_start"] : node["program_end"]]
        nodes.append(
            (
                kind,
                node["definition"],
                node["count"],
                values.tobytes(),
                programs.tobytes(),
            )
        )

    edges = row.edges.copy()
    for field in ("source", "target"):
        edges[field] = [indices[index] for index in edges[field]]
    return pool, {
        "nodes": nodes,
        "edges": edges.tobytes(),
        "tokens": packed.tokens.tobytes(),
        "offsets": packed.program_offsets.tobytes(),
        "actions": row.action_metadata.tobytes(),
        "turn": indices[row.turn],
        "holder": indices[row.holder],
        "viewer": row.viewer,
    }


def assert_decklist_only_diff(original: Play, shell: Play, key: str) -> None:
    """Only the identities and multiplicities in hero's remaining deck can change."""
    for frames in (False, True):
        space = PolicySpace(card_frames=frames)
        before, board = split_hero_pool(space.encode(original.env).inputs[0])
        after, modified = split_hero_pool(space.encode(shell.env).inputs[0])
        if before == after or before.total() != after.total():
            raise ValueError(f"{key}: expected a different hero pool of equal size")
        if changed := [field for field in board if board[field] != modified[field]]:
            raise ValueError(
                f"{key}: shell changed policy input outside hero pool: {changed}"
            )


def prepare_shell_variants(suite: Suite) -> Suite:
    """Verify every world's policy input and replay the win on the first world."""
    variants: list[SuitePosition] = []
    for entry in suite.positions:
        orig = entry.position
        originals = build_worlds(orig, entry.seed, matchup(orig))
        new_hero, filler = build_shell_deck(orig)
        shell_pos = orig.model_copy(
            update={"decks": orig.decks.model_copy(update={"hero": new_hero})}
        )
        bottom = tuple((HERO, card) for card in sorted(filler.elements()))
        setup = matchup(shell_pos)

        # Prefer the exact admitted seed. Only an opening skip permits a redeal.
        candidate_seeds = [entry.seed] + [
            s for s in range(OPENING_SEED_LIMIT) if s != entry.seed
        ]
        for seed in candidate_seeds:
            try:
                worlds = build_worlds(shell_pos, seed, setup, bottom=bottom)
            except OpeningMainSkipped:
                continue
            for original, shell in zip(originals, worlds, strict=True):
                assert_decklist_only_diff(original, shell, orig.key)
            win_end = play_line(worlds[0].fork(), shell_pos, shell_pos.win)
            if not solved(win_end, shell_pos):
                raise ValueError(
                    f"{orig.key}: authored win line failed under realistic TLA shell"
                )
            variants.append(SuitePosition(shell_pos, seed, entry.band, bottom))
            break
        else:
            raise ValueError(
                f"{orig.key}: no eligible deal seed found for realistic TLA shell"
            )
    return Suite(f"tla-shell:{suite.identity}", tuple(variants), suite.subset)


# -- Single-world non-land-draw probe -----------------------------------------


ProbeKind = Literal["root_hand", "later_draw"]
ProbeOutcome = Literal[
    "still_wins",
    "win_broken_no_trap_wins",
    "trap_favored",
    "node_limit",
    "error",
]


@dataclass(frozen=True)
class NonLandProbeJob:
    position_key: str
    kind: ProbeKind
    seed: int
    card: str
    node_limit: int


@dataclass(frozen=True)
class NonLandProbeRow:
    position_key: str
    category: str
    kind: ProbeKind
    card: str
    outcome: ProbeOutcome
    nodes: int
    winning_trap: int | None = None
    error: str | None = None


def classify_single_world_targets(
    suite: Suite,
) -> tuple[list[tuple[SuitePosition, ProbeKind]], int]:
    """Identify every single-world TLA position where villain holds or draws unseen cards."""
    targets: list[tuple[SuitePosition, ProbeKind]] = []
    no_draw = 0
    for entry in suite.positions:
        pos = entry.position
        if pos.villain_hidden_cards is not None:
            continue
        root = build_position(pos, entry.seed, matchup(pos))
        v_hand = root.obs.opponent.zone_counts[HAND_ZONE]
        turn = root.obs.turn.turn_number
        if v_hand > 0:
            targets.append((entry, "root_hand"))
        elif pos.win_by > turn:
            targets.append((entry, "later_draw"))
        else:
            no_draw += 1
    return targets, no_draw


def run_single_non_land_pair(
    entry: SuitePosition, kind: ProbeKind, card: str, *, node_limit: int = NODE_LIMIT
) -> NonLandProbeRow:
    """Substitute `card` for villain's unseen basic draw and test win vs traps."""
    pos = entry.position
    rem = remaining_cards(pos.decks.villain, pos.setup.villain)
    (basic,) = [name for name, count in rem.items() if count > 0]
    widened_v = {**pos.decks.villain, basic: pos.decks.villain[basic] - 1, card: 1}
    widened = pos.model_copy(
        update={"decks": pos.decks.model_copy(update={"villain": widened_v})}
    )
    setup = matchup(widened)
    edit = managym.GameStateEdit

    try:
        # Park candidate on library_bottom during prelude so prelude never breaks
        # on villain instant priority stops (fixing the 592 unmeasured pairs).
        candidate_seeds = [entry.seed] + [
            s for s in range(OPENING_SEED_LIMIT) if s != entry.seed
        ]
        root: Play | None = None
        chosen_seed: int | None = None
        for seed in candidate_seeds:
            try:
                root = build_position(widened, seed, setup, bottom=((VILLAIN, card),))
                chosen_seed = seed
                break
            except OpeningMainSkipped:
                continue
        if root is None or chosen_seed is None:
            return NonLandProbeRow(
                pos.key, pos.category, kind, card, "error", 0, error="no eligible seed"
            )

        if kind == "root_hand":
            # Villain drew a basic during prelude; swap 1 hand basic for `card`.
            swap_edits = [
                edit.move_card(VILLAIN, basic, to="library_bottom", zone="hand"),
                edit.move_card(VILLAIN, card, to="hand", zone="library"),
            ]
            try:
                obs = root.env.edit_game_state(swap_edits)
                root = replace(root, obs=obs)
            except Exception as exc:
                if "suspended choices" not in str(exc) or not widened.prelude:
                    raise
                pre_pos = widened.model_copy(update={"prelude": widened.prelude[:-1]})
                pre_root = build_position(
                    pre_pos, chosen_seed, setup, bottom=((VILLAIN, card),)
                )
                obs = pre_root.env.edit_game_state(swap_edits)
                replayed = play_line(
                    replace(pre_root, obs=obs), widened, widened.prelude[-1:]
                )
                root = replace(replayed, line=())
        else:
            # Villain hand is empty at root; place `card` on top of villain's library
            # by moving all remaining basics from library -> hand -> library_bottom.
            lib_count = root.obs.opponent.zone_counts[LIBRARY_ZONE]
            if root.obs.opponent.zone_counts[HAND_ZONE] != 0:
                raise ValueError("later_draw position unexpectedly has villain hand")
            obs = root.env.edit_game_state(
                [edit.move_card(VILLAIN, basic, to="hand", zone="library")]
                * (lib_count - 1)
                + [edit.clear_hand(VILLAIN)]
            )
            root = replace(root, obs=obs)

        search = Search(node_limit)
        # Replay hero's tested win window; check whether hero still forces a win.
        try:
            ref = play_line(root.fork(), widened, widened.win)
            window = tested_prefix(ref.line, widened.tactic_steps)
            win_lost = first_losing_step(root, window, widened, search) is not None
        except ChoiceError:
            # If villain gained a priority stop or legal change that broke replay
            # of the full reference tail, test hero's tested prefix step by step.
            play = root.fork()
            win_lost = False
            hero_done = 0
            for choice in widened.win:
                if hero_done >= widened.tactic_steps:
                    break
                if play.obs.agent.player_index != HERO:
                    # Let adversary check from current state
                    if not adversary(play, widened, search).won:
                        win_lost = True
                    break
                from manabot.tactics.choices import resolve_choice

                play = commit(play, resolve_choice(play.obs, choice))
                hero_done += 1
                if not adversary(play, widened, search).won:
                    win_lost = True
                    break
        if not win_lost:
            return NonLandProbeRow(
                pos.key, pos.category, kind, card, "still_wins", search.nodes
            )

        # Win broke: test whether any authored trap now forces a win!
        for i, trap in enumerate(widened.traps):
            try:
                trapped = play_line(root.fork(), widened, trap)
            except ChoiceError:
                continue
            if adversary(trapped, widened, search).won:
                return NonLandProbeRow(
                    pos.key,
                    pos.category,
                    kind,
                    card,
                    "trap_favored",
                    search.nodes,
                    winning_trap=i,
                )
        return NonLandProbeRow(
            pos.key,
            pos.category,
            kind,
            card,
            "win_broken_no_trap_wins",
            search.nodes,
        )
    except NodeLimit:
        return NonLandProbeRow(
            pos.key, pos.category, kind, card, "node_limit", node_limit
        )
    except Exception as error:
        return NonLandProbeRow(
            pos.key, pos.category, kind, card, "error", 0, error=error_message(error)
        )


def non_land_probe_worker(connection: Connection, subset: str) -> None:
    """Worker scoring `(position_key, kind, card, node_limit)` non-land-draw probe jobs."""
    suite = load_suite(SUITE_ROOT, subset)  # type: ignore[arg-type]
    by_key = {entry.position.key: entry for entry in suite.positions}
    while True:
        try:
            key, kind, card, node_limit = connection.recv()
        except EOFError:
            return
        connection.send(
            run_single_non_land_pair(by_key[key], kind, card, node_limit=node_limit)
        )


def run_non_land_probe(
    suite: Suite,
    *,
    workers: int,
    node_limit: int = NODE_LIMIT,
    max_positions: int | None = None,
    max_cards: int | None = None,
) -> dict[str, object]:
    """Run the non-land-draw probe across all 36 single-world draw-capable TLA positions."""
    t0 = perf_counter()
    targets, no_draw = classify_single_world_targets(suite)
    if max_positions is not None:
        # Interleave root_hand and later_draw so small smoke runs cover both paths.
        by_type = [
            [t for t in targets if t[1] == "root_hand"],
            [t for t in targets if t[1] == "later_draw"],
        ]
        selected: list[tuple[SuitePosition, ProbeKind]] = []
        while len(selected) < max_positions and any(by_type):
            for bucket in by_type:
                if bucket and len(selected) < max_positions:
                    selected.append(bucket.pop(0))
        targets = selected
    tla_cards = sorted(format_card_names(tla=True))

    jobs: list[tuple[str, ProbeKind, str, int]] = []
    for entry, kind in targets:
        candidates = [c for c in tla_cards if c not in entry.position.decks.villain]
        if max_cards is not None:
            candidates = candidates[:max_cards]
        for card in candidates:
            jobs.append((entry.position.key, kind, card, node_limit))

    rows: dict[int, NonLandProbeRow] = {}
    queue = deque(range(len(jobs)))
    running: dict[Connection, int] = {}

    def dispatch(connection: Connection) -> None:
        if not queue:
            return
        index = queue.popleft()
        try:
            connection.send(jobs[index])
        except OSError:
            queue.appendleft(index)
            return
        running[connection] = index

    with ExitStack() as stack:
        for _ in range(min(workers, max(1, len(jobs)))):
            child = ChildProcess(
                "experiments.tactics_recalibration:non_land_probe_worker",
                (suite.subset,),
            )
            stack.callback(child.close)
            dispatch(child.connection)
        while running:
            for connection in wait(list(running)):
                index = running.pop(connection)
                try:
                    rows[index] = connection.recv()
                except (EOFError, OSError):
                    key, kind, card, _ = jobs[index]
                    rows[index] = NonLandProbeRow(
                        key,
                        key.split("/")[0],
                        kind,
                        card,
                        "error",
                        0,
                        error="probe worker exited before reporting",
                    )
                    continue
                dispatch(connection)

    ordered = [rows[i] for i in range(len(jobs))]
    by_kind: dict[str, Counter[str]] = {
        "root_hand": Counter(),
        "later_draw": Counter(),
    }
    by_position: dict[str, dict[str, object]] = {}
    trap_reversals: list[dict[str, object]] = []
    node_limits: list[dict[str, object]] = []
    errors: list[dict[str, object]] = []

    for row in ordered:
        by_kind[row.kind][row.outcome] += 1
        bucket = by_position.setdefault(
            row.position_key,
            {
                "category": row.category,
                "kind": row.kind,
                "counts": Counter(),
                "win_broken_cards": [],
                "trap_favored": [],
            },
        )
        bucket["counts"][row.outcome] += 1  # type: ignore[index]
        if row.outcome == "win_broken_no_trap_wins":
            bucket["win_broken_cards"].append(row.card)  # type: ignore[attr-defined]
        elif row.outcome == "trap_favored":
            rec = asdict(row)
            bucket["trap_favored"].append(rec)  # type: ignore[attr-defined]
            trap_reversals.append(rec)
        elif row.outcome == "node_limit":
            node_limits.append(asdict(row))
        elif row.outcome == "error":
            errors.append(asdict(row))

    for bucket in by_position.values():
        bucket["counts"] = dict(bucket["counts"])  # type: ignore[arg-type]

    return {
        "suite_identity": suite.identity,
        "subset": suite.subset,
        "node_limit": node_limit,
        "elapsed_seconds": round(perf_counter() - t0, 2),
        "single_world_positions": {
            "root_hand": sum(1 for _, k in targets if k == "root_hand"),
            "later_draw": sum(1 for _, k in targets if k == "later_draw"),
            "no_draw_skipped": no_draw,
        },
        "total_pairs": len(ordered),
        "summary_by_kind": {k: dict(v) for k, v in by_kind.items()},
        "trap_reversals": trap_reversals,
        "node_limits": node_limits,
        "errors": errors,
        "positions": by_position,
    }


# -- Paired comparison summaries ----------------------------------------------


def summarize_shell_comparison(
    authored: CalibrationResult, shell: CalibrationResult
) -> dict[str, object]:
    """Compare authored 38-basic vs realistic 17Lands TLA shell per checkpoint and group."""
    paired_rows: list[dict[str, object]] = []
    for a_row, s_row in zip(authored.checkpoints, shell.checkpoints, strict=True):
        assert a_row.checkpoint.label == s_row.checkpoint.label
        gained: list[str] = []
        lost: list[str] = []
        action_flips = 0
        for a_pos, s_pos in zip(
            a_row.score.positions, s_row.score.positions, strict=True
        ):
            assert a_pos.position == s_pos.position
            a_ok = bool(a_pos.solved)
            s_ok = bool(s_pos.solved)
            if not a_ok and s_ok:
                gained.append(a_pos.position)
            elif a_ok and not s_ok:
                lost.append(a_pos.position)
            if a_pos.deals and s_pos.deals:
                a_act = a_pos.deals[0].line[0] if a_pos.deals[0].line else None
                s_act = s_pos.deals[0].line[0] if s_pos.deals[0].line else None
                a_first = (
                    (
                        a_act.action_type,
                        a_act.subjects,
                        a_act.description,
                        a_act.declared,
                        a_act.mode,
                    )
                    if a_act is not None
                    else None
                )
                s_first = (
                    (
                        s_act.action_type,
                        s_act.subjects,
                        s_act.description,
                        s_act.declared,
                        s_act.mode,
                    )
                    if s_act is not None
                    else None
                )
                if a_first != s_first:
                    action_flips += 1
        a_rate = a_row.solve_rate or 0.0
        s_rate = s_row.solve_rate or 0.0
        paired_rows.append(
            {
                "label": a_row.checkpoint.label,
                "group": a_row.checkpoint.group,
                "update": a_row.checkpoint.update,
                "held_out_win_rate": a_row.checkpoint.held_out_win_rate,
                "authored_solved": a_row.score.overall.solved
                if a_row.score.overall
                else 0,
                "shell_solved": s_row.score.overall.solved
                if s_row.score.overall
                else 0,
                "positions": len(a_row.score.positions),
                "authored_rate": a_rate,
                "shell_rate": s_rate,
                "delta_pp": round((s_rate - a_rate) * 100.0, 2),
                "gained_count": len(gained),
                "lost_count": len(lost),
                "root_action_flips": action_flips,
                "gained": gained,
                "lost": lost,
            }
        )

    def sub_rho(result: CalibrationResult, predicate) -> dict[str, float | None]:
        out: dict[str, float | None] = {}
        for name, grp in groupby(result.checkpoints, key=lambda r: r.checkpoint.group):
            items = list(grp)
            rates = []
            held = []
            for item in items:
                subset_rows = [p for p in item.score.positions if predicate(p)]
                agg = aggregate(subset_rows)
                rates.append(agg.rate if agg is not None else 0.0)
                held.append(item.checkpoint.held_out_win_rate)
            try:
                out[name] = correlation(rates, held, method="ranked")
            except StatisticsError:
                out[name] = None
        return out

    return {
        "authored_groups": [asdict(g) for g in authored.groups],
        "shell_groups": [asdict(g) for g in shell.groups],
        "authored_public81_rho": sub_rho(
            authored, lambda p: p.category != "playing_around"
        ),
        "shell_public81_rho": sub_rho(shell, lambda p: p.category != "playing_around"),
        "authored_playing_around10_rho": sub_rho(
            authored, lambda p: p.category == "playing_around"
        ),
        "shell_playing_around10_rho": sub_rho(
            shell, lambda p: p.category == "playing_around"
        ),
        "checkpoints": paired_rows,
    }


def calibration_from_matrix(
    suite: Suite,
    cohort: tuple[CalibrationCheckpoint, ...],
    matrix: MatrixResult,
) -> CalibrationResult:
    """Extract a `CalibrationResult` from the checkpoint rows of a scored `MatrixResult`."""
    by_label = {row.label: row.score for row in matrix.rows}
    scored = tuple(CheckpointScore(cp, by_label[cp.label]) for cp in cohort)
    groups = tuple(
        group_agreement(name, tuple(grp))
        for name, grp in groupby(scored, key=lambda r: r.checkpoint.group)
    )
    return CalibrationResult(suite.identity, scored, groups)


# -- CLI ----------------------------------------------------------------------


def run_recalibrate(
    suite: Suite,
    cohort_path: Path,
    out: Path,
    *,
    workers: int,
    backend: BackendName,
) -> tuple[MatrixResult, CalibrationResult]:
    t0 = perf_counter()
    cohort = read_cohort(cohort_path)
    entries = (
        MatrixEntry("random", "random", group="baseline"),
        MatrixEntry("heuristic", "heuristic", group="baseline"),
        *(
            MatrixEntry(row.label, cohort_path.parent / row.checkpoint, group=row.group)
            for row in cohort
        ),
    )
    matrix = score_matrix(suite, entries, workers=workers, backend=backend)
    write_matrix(out / "matrix-38basic", matrix)
    calibration = calibration_from_matrix(suite, cohort, matrix)
    write_calibration(out / "calibration-38basic", calibration)
    elapsed = perf_counter() - t0
    atomic_json(
        out / "recalibrate_meta.json",
        {
            "suite_identity": suite.identity,
            "subset": suite.subset,
            "positions": len(suite.positions),
            "workers": workers,
            "backend": backend,
            "elapsed_seconds": round(elapsed, 2),
        },
    )
    return matrix, calibration


def run_shell_ablation(
    suite: Suite,
    cohort_path: Path,
    out: Path,
    *,
    workers: int,
    backend: BackendName,
    authored: CalibrationResult | None = None,
) -> dict[str, object]:
    t0 = perf_counter()
    shell = prepare_shell_variants(suite)
    shell_cal = calibrate(shell, cohort_path, workers=workers, backend=backend)
    write_calibration(out / "calibration-tla-shell", shell_cal)
    shell_matrix = MatrixResult(
        suite_identity=shell.identity,
        subset=suite.subset,
        categories=tuple(sorted({e.position.category for e in suite.positions})),
        rows=tuple(
            MatrixRow(r.checkpoint.label, r.checkpoint.group, r.score)
            for r in shell_cal.checkpoints
        ),
    )
    write_matrix(out / "matrix-tla-shell", shell_matrix)

    payload: dict[str, object] = {
        "suite_identity": suite.identity,
        "elapsed_seconds": round(perf_counter() - t0, 2),
        "positions": len(shell.positions),
        "verdict": shell_cal.verdict,
        "seed_changes": [
            {
                "position": entry.position.key,
                "authored_seed": entry.seed,
                "shell_seed": variant.seed,
            }
            for entry, variant in zip(suite.positions, shell.positions, strict=True)
            if variant.seed != entry.seed
        ],
        "shell_groups": [asdict(g) for g in shell_cal.groups],
    }
    if authored is not None and "incomplete" not in (
        authored.verdict,
        shell_cal.verdict,
    ):
        payload["comparison"] = summarize_shell_comparison(authored, shell_cal)
    atomic_json(out / "shell_ablation.json", payload)
    return payload


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    for name in ("recalibrate", "shell-ablation", "all"):
        p = sub.add_parser(name)
        p.add_argument("--checkpoints", type=Path, required=True)
        p.add_argument("--out", type=Path, default=DEFAULT_OUT)
        p.add_argument("--workers", type=int, default=4)
        p.add_argument("--backend", choices=("torch", "mlx"), default="torch")

    probe_p = sub.add_parser("non-land-probe")
    probe_p.add_argument("--out", type=Path, default=DEFAULT_OUT)
    probe_p.add_argument("--workers", type=int, default=4)
    probe_p.add_argument("--node-limit", type=int, default=NODE_LIMIT)
    probe_p.add_argument("--max-positions", type=int, default=None)
    probe_p.add_argument("--max-cards", type=int, default=None)

    smoke_p = sub.add_parser(
        "smoke",
        help="Verify shell invariance across all 91 TLA positions and smoke-test the non-land probe (no checkpoints scored)",
    )
    smoke_p.add_argument("--workers", type=int, default=2)

    args = parser.parse_args(argv)
    suite = load_suite(SUITE_ROOT, "tla")

    if args.command == "smoke":
        t0 = perf_counter()
        shell = prepare_shell_variants(suite)
        seed_changes = sum(
            entry.seed != variant.seed
            for entry, variant in zip(suite.positions, shell.positions, strict=True)
        )
        probe = run_non_land_probe(
            suite, workers=args.workers, max_positions=2, max_cards=4
        )
        print(
            json.dumps(
                {
                    "suite_identity": suite.identity,
                    "tla_positions": len(suite.positions),
                    "shell_variants_verified": len(shell.positions),
                    "shell_seed_changes": seed_changes,
                    "probe_smoke": {
                        "total_pairs": probe["total_pairs"],
                        "summary_by_kind": probe["summary_by_kind"],
                        "errors": probe["errors"],
                    },
                    "elapsed_seconds": round(perf_counter() - t0, 2),
                },
                indent=2,
            )
        )
        return 1 if probe["errors"] else 0

    if args.command == "recalibrate":
        _, cal = run_recalibrate(
            suite,
            args.checkpoints,
            args.out,
            workers=args.workers,
            backend=args.backend,
        )
        print(json.dumps([asdict(g) for g in cal.groups], indent=2))
        return 0 if cal.verdict != "incomplete" else 1

    if args.command == "shell-ablation":
        summary = run_shell_ablation(
            suite,
            args.checkpoints,
            args.out,
            workers=args.workers,
            backend=args.backend,
        )
        print(json.dumps(summary, indent=2))
        return int(summary["verdict"] == "incomplete")

    if args.command == "non-land-probe":
        result = run_non_land_probe(
            suite,
            workers=args.workers,
            node_limit=args.node_limit,
            max_positions=args.max_positions,
            max_cards=args.max_cards,
        )
        args.out.mkdir(parents=True, exist_ok=True)
        atomic_json(args.out / "non_land_probe.json", result)
        print(
            json.dumps(
                {
                    k: result[k]
                    for k in (
                        "elapsed_seconds",
                        "single_world_positions",
                        "total_pairs",
                        "summary_by_kind",
                    )
                },
                indent=2,
            )
        )
        return 1 if result["errors"] else 0

    if args.command == "all":
        _, cal = run_recalibrate(
            suite,
            args.checkpoints,
            args.out,
            workers=args.workers,
            backend=args.backend,
        )
        shell_summary = run_shell_ablation(
            suite,
            args.checkpoints,
            args.out,
            workers=args.workers,
            backend=args.backend,
            authored=cal,
        )
        probe_result = run_non_land_probe(suite, workers=args.workers)
        atomic_json(args.out / "non_land_probe.json", probe_result)
        atomic_json(
            args.out / "summary.json",
            {
                "suite_identity": suite.identity,
                "recalibration_groups": [asdict(g) for g in cal.groups],
                "shell_ablation": shell_summary,
                "non_land_probe": {
                    k: probe_result[k]
                    for k in (
                        "elapsed_seconds",
                        "single_world_positions",
                        "total_pairs",
                        "summary_by_kind",
                        "trap_reversals",
                        "node_limits",
                        "errors",
                    )
                },
            },
        )
        return int(
            "incomplete" in (cal.verdict, shell_summary["verdict"])
            or bool(probe_result["errors"])
        )

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
