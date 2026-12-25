"""Closed-loop Learning-Progress (LP) deck-group allocator.

Supports two closed-loop LP signals over deck groups:
- `online-loss`: per-group `|EMA_fast(L_k) - EMA_slow(L_k)|` from on-device
  `CohortSums` with zero extra forward passes.
- `lagged-probe`: periodic fixed-deal CRN micro-probe against a lagged EMA
  snapshot (`u - lag_updates`), weighting groups by `|winrate_k - 0.5|`.

Both map scores through scale-invariant tempered softmax mixed with a uniform
exploration floor and projected onto a per-cell cap.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from contextlib import ExitStack
import math
from typing import TYPE_CHECKING, Literal

import numpy as np
from pydantic import BaseModel, ConfigDict, Field, model_validator

from manabot.infra.config import MatchConfig
from manabot.infra.identity import StrictModel, canonical_sha256
from manabot.infra.profiler import Profiler
from manabot.training.decks import UniformDecks
from manabot.training.progress_probe import (
    Forward,
    ProbeLeg,
    deal_statistics,
    play_probe_legs,
)

if TYPE_CHECKING:
    from manabot.backends.torch.collection import CollectionSession
    from manabot.backends.torch.policy import Policy

LP_CELLS_TABLE = "lp_cells"


class LpAllocatorConfig(StrictModel):
    """Closed-loop Learning-Progress curriculum settings."""

    mode: Literal["online-loss", "lagged-probe"]
    loss_metric: Literal["value_loss", "total_loss"] = "value_loss"
    ema_fast: float = Field(default=0.10, gt=0.0, le=1.0, allow_inf_nan=False)
    ema_slow: float = Field(default=0.02, gt=0.0, le=1.0, allow_inf_nan=False)
    min_rows_per_update: int = Field(default=32, ge=1, strict=True)
    warmup_updates: int = Field(default=10, ge=0, strict=True)
    temperature: float = Field(default=1.0, gt=0.0, allow_inf_nan=False)
    uniform_floor: float = Field(default=0.20, ge=0.0, le=1.0, allow_inf_nan=False)
    max_cell_multiplier: float = Field(default=4.0, ge=1.0, allow_inf_nan=False)
    # Exploration floor weights aligned with `deck_schedule.groups`; uniform if omitted.
    floor_weights: tuple[float, ...] = Field(
        default=(), exclude_if=lambda weights: not weights
    )
    # Lagged-self CRN probe parameters (used when mode == "lagged-probe").
    probe_every: int = Field(default=50, ge=1, strict=True)
    lag_updates: int = Field(default=100, ge=1, strict=True)
    deals_per_group: int = Field(default=1, ge=1, strict=True)
    probe_ema_alpha: float = Field(default=0.50, gt=0.0, le=1.0, allow_inf_nan=False)
    table_every: int = Field(default=25, ge=1, strict=True)

    @model_validator(mode="after")
    def valid_lp_config(self) -> LpAllocatorConfig:
        if self.mode == "online-loss" and self.ema_fast <= self.ema_slow:
            raise ValueError("online-loss LP requires ema_fast > ema_slow")
        if self.floor_weights:
            if any(
                not math.isfinite(weight) or weight < 0.0
                for weight in self.floor_weights
            ):
                raise ValueError("floor_weights must be finite and nonnegative")
            if sum(self.floor_weights) <= 0.0:
                raise ValueError("floor_weights must have positive sum")
        return self


class LpAllocatorState(BaseModel):
    """Serializable allocator state persisted inside `Counts` for exact resume."""

    model_config = ConfigDict(extra="forbid")

    weights: list[float]
    scores: list[float]
    ema_fast: list[float]
    ema_slow: list[float]
    observations: list[int]
    probe_winrates: list[float]
    last_probe_update: int = 0


def cap_simplex(weights: np.ndarray, max_weight: float) -> np.ndarray:
    """Project a nonnegative probability vector onto `{w >= 0, sum(w)=1, w <= cap}`."""
    total = float(weights.sum())
    if total <= 0.0 or not math.isfinite(total):
        return np.full(len(weights), 1.0 / len(weights), dtype=np.float64)
    probs = weights.astype(np.float64, copy=True) / total
    cap = max(max_weight, 1.0 / len(probs))
    if cap >= 1.0 - 1e-12:
        return probs
    capped = np.zeros(len(probs), dtype=bool)
    for _ in range(len(probs)):
        over = (~capped) & (probs > cap)
        if not over.any():
            break
        capped |= over
        probs[capped] = cap
        remaining = 1.0 - float(capped.sum()) * cap
        free = ~capped
        if not free.any() or remaining <= 0.0:
            break
        free_sum = float(probs[free].sum())
        if free_sum > 0.0:
            probs[free] *= remaining / free_sum
        else:
            probs[free] = remaining / int(free.sum())
    probs /= float(probs.sum())
    return probs


def scores_to_weights(
    scores: np.ndarray,
    floor_weights: np.ndarray,
    *,
    temperature: float,
    uniform_floor: float,
    max_cell_multiplier: float,
) -> np.ndarray:
    """Map nonnegative LP scores to capped simplex weights with a uniform floor."""
    count = len(scores)
    floor = floor_weights.astype(np.float64, copy=True)
    floor /= float(floor.sum())
    std = float(scores.std())
    if std > 1e-12:
        z = np.clip((scores - float(scores.mean())) / std, -4.0, 4.0)
        logits = z / temperature
        logits -= float(logits.max())
        lp_probs = np.exp(logits)
        lp_probs /= float(lp_probs.sum())
    else:
        lp_probs = floor.copy()
    mixed = (1.0 - uniform_floor) * lp_probs + uniform_floor * floor
    cap = min(1.0, max_cell_multiplier / count)
    return cap_simplex(mixed, cap)


class LpAllocator:
    """Stateful closed-loop LP allocator over named deck groups."""

    def __init__(
        self,
        config: LpAllocatorConfig,
        groups: Sequence[str],
        *,
        initial_weights: Sequence[float],
        group_families: Sequence[int] = (),
        state: LpAllocatorState | None = None,
    ) -> None:
        self.config = config
        self.groups = tuple(groups)
        self.group_families = tuple(group_families)
        count = len(self.groups)
        if count < 2:
            raise ValueError("LP allocator requires at least two deck groups")
        if len(initial_weights) != count:
            raise ValueError("initial_weights must align with deck groups")
        if config.floor_weights and len(config.floor_weights) != count:
            raise ValueError("floor_weights must align with deck groups")
        floor = (
            np.asarray(config.floor_weights, dtype=np.float64)
            if config.floor_weights
            else np.full(count, 1.0 / count, dtype=np.float64)
        )
        self._floor = floor / float(floor.sum())
        init = np.asarray(initial_weights, dtype=np.float64)
        self._initial = init / float(init.sum())
        if state is not None:
            if len(state.weights) != count:
                raise ValueError("restored LP allocator state does not match groups")
            self._weights = np.asarray(state.weights, dtype=np.float64)
            self._scores = np.asarray(state.scores, dtype=np.float64)
            self._ema_fast = np.asarray(state.ema_fast, dtype=np.float64)
            self._ema_slow = np.asarray(state.ema_slow, dtype=np.float64)
            self._observations = np.asarray(state.observations, dtype=np.int64)
            self._probe_winrates = np.asarray(state.probe_winrates, dtype=np.float64)
            self._last_probe_update = state.last_probe_update
        else:
            self._weights = self._initial.copy()
            self._scores = np.zeros(count, dtype=np.float64)
            self._ema_fast = np.zeros(count, dtype=np.float64)
            self._ema_slow = np.zeros(count, dtype=np.float64)
            self._observations = np.zeros(count, dtype=np.int64)
            self._probe_winrates = np.full(count, 0.5, dtype=np.float64)
            self._last_probe_update = 0

    def weights(self) -> tuple[float, ...]:
        return tuple(float(w) for w in self._weights)

    def state(self) -> LpAllocatorState:
        return LpAllocatorState(
            weights=[float(x) for x in self._weights],
            scores=[float(x) for x in self._scores],
            ema_fast=[float(x) for x in self._ema_fast],
            ema_slow=[float(x) for x in self._ema_slow],
            observations=[int(x) for x in self._observations],
            probe_winrates=[float(x) for x in self._probe_winrates],
            last_probe_update=self._last_probe_update,
        )

    def _recompute_weights(self) -> None:
        self._weights = scores_to_weights(
            self._scores,
            self._floor,
            temperature=self.config.temperature,
            uniform_floor=self.config.uniform_floor,
            max_cell_multiplier=self.config.max_cell_multiplier,
        )

    def update_from_groups(
        self,
        group_metrics: Mapping[int, Mapping[str, float | int]],
        *,
        update: int,
    ) -> dict[str, float | int]:
        """Update online-loss EMAs from per-group `CohortSums` readouts."""
        updated = 0
        for group, metrics in group_metrics.items():
            rows = int(metrics.get("rows", 0))
            if rows <= 0 or not 0 <= group < len(self.groups):
                continue
            value_loss = metrics.get("value_loss")
            if value_loss is None:
                continue
            loss = float(value_loss)
            if self.config.loss_metric == "total_loss":
                policy_loss = metrics.get("policy_loss")
                if policy_loss is not None:
                    loss += abs(float(policy_loss))
            if not math.isfinite(loss):
                continue
            updated += 1
            if self._observations[group] == 0:
                self._ema_fast[group] = loss
                self._ema_slow[group] = loss
            else:
                scale = min(1.0, rows / self.config.min_rows_per_update)
                af = self.config.ema_fast * scale
                aslow = self.config.ema_slow * scale
                self._ema_fast[group] = (1.0 - af) * self._ema_fast[group] + af * loss
                self._ema_slow[group] = (1.0 - aslow) * self._ema_slow[
                    group
                ] + aslow * loss
            self._observations[group] += 1
            self._scores[group] = abs(self._ema_fast[group] - self._ema_slow[group])
        if self.config.mode == "online-loss" and update >= self.config.warmup_updates:
            self._recompute_weights()
        return self.summary_metrics(active_groups_updated=updated)

    def update_from_probe(
        self,
        winrates: Mapping[int, float],
        *,
        update: int,
    ) -> dict[str, float | int]:
        """Update LP scores from lagged-self CRN probe winrates."""
        alpha = self.config.probe_ema_alpha
        updated = 0
        for group, winrate in winrates.items():
            if not 0 <= group < len(self.groups) or not math.isfinite(winrate):
                continue
            updated += 1
            delta = abs(float(winrate) - 0.5)
            self._probe_winrates[group] = float(winrate)
            if self._last_probe_update == 0:
                self._scores[group] = delta
            else:
                self._scores[group] = (1.0 - alpha) * self._scores[
                    group
                ] + alpha * delta
        self._last_probe_update = update
        if self.config.mode == "lagged-probe":
            self._recompute_weights()
        return self.summary_metrics(active_groups_updated=updated)

    def summary_metrics(
        self, *, active_groups_updated: int = 0
    ) -> dict[str, float | int]:
        weights = self._weights
        positive = weights[weights > 0.0]
        entropy = float(-(positive * np.log(positive)).sum())
        max_entropy = math.log(len(weights))
        effective = float(1.0 / np.square(weights).sum())
        metrics: dict[str, float | int] = {
            "lp/weight_entropy": entropy,
            "lp/weight_entropy_ratio": entropy / max_entropy if max_entropy else 1.0,
            "lp/effective_cells": effective,
            "lp/max_weight": float(weights.max()),
            "lp/min_weight": float(weights.min()),
            "lp/mean_score": float(self._scores.mean()),
            "lp/max_score": float(self._scores.max()),
            "lp/std_score": float(self._scores.std()),
            "lp/active_groups_updated": active_groups_updated,
        }
        # Aggregate weight per set/prefix and macro-archetype suffix when structured as SET-GUILD-ARCH.
        by_prefix: dict[str, float] = {}
        by_suffix: dict[str, float] = {}
        for name, weight in zip(self.groups, weights.tolist(), strict=True):
            parts = name.split("-")
            if len(parts) == 3:
                by_prefix[parts[0]] = by_prefix.get(parts[0], 0.0) + weight
                by_suffix[parts[2]] = by_suffix.get(parts[2], 0.0) + weight
        for prefix, total in by_prefix.items():
            metrics[f"lp/set_weight/{prefix}"] = total
        for suffix, total in by_suffix.items():
            metrics[f"lp/archetype_weight/{suffix}"] = total
        return metrics

    def cell_rows(
        self,
        group_metrics: Mapping[int, Mapping[str, float | int]] | None = None,
    ) -> list[dict[str, str | int | float]]:
        rows: list[dict[str, str | int | float]] = []
        for index, name in enumerate(self.groups):
            entry: dict[str, str | int | float] = {
                "group": name,
                "weight": float(self._weights[index]),
                "lp_score": float(self._scores[index]),
                "ema_fast": float(self._ema_fast[index]),
                "ema_slow": float(self._ema_slow[index]),
                "observations": int(self._observations[index]),
                "probe_winrate": float(self._probe_winrates[index]),
            }
            if group_metrics and index in group_metrics:
                metrics = group_metrics[index]
                entry["rows"] = int(metrics.get("rows", 0))
                if "value_loss" in metrics:
                    entry["value_loss"] = float(metrics["value_loss"])
                if "entropy" in metrics:
                    entry["entropy"] = float(metrics["entropy"])
            rows.append(entry)
        return rows


def _probe_seed(*key: object) -> int:
    digest = canonical_sha256({"probe": "lp-lagged-crn-v1", "key": list(key)})
    return int(digest[:15], 16)


def group_probe_legs(
    source: UniformDecks,
    *,
    group_families: Sequence[int] = (),
    same_family_prob: float = 0.0,
    deals_per_group: int = 1,
) -> tuple[list[ProbeLeg], list[tuple[int, int]]]:
    """Fixed CRN deals per group, pairing seat 1 from the same family when enabled."""
    players = source.players()
    ends = np.cumsum(source.group_sizes).tolist()
    ranges = [
        range(end - size, end)
        for end, size in zip(ends, source.group_sizes, strict=True)
    ]
    family_members: dict[int, list[int]] = {}
    if group_families and same_family_prob > 0.0:
        for group, family in enumerate(group_families):
            family_members.setdefault(family, []).extend(ranges[group])
    legs: list[ProbeLeg] = []
    slices: list[tuple[int, int]] = []
    for group, members in enumerate(ranges):
        start = len(legs)
        rng = np.random.default_rng(_probe_seed("group", group))
        member_list = list(members)
        if group_families and same_family_prob > 0.0:
            opp_pool = family_members[group_families[group]]
        else:
            opp_pool = member_list
        for deal in range(deals_per_group):
            first = int(member_list[int(rng.integers(len(member_list)))])
            second = int(opp_pool[int(rng.integers(len(opp_pool)))])
            closed = source.decklists == "closed" or (
                source.decklists == "mixed" and deal % 2 == 1
            )
            disclosure: Literal["closed", "open"] = "closed" if closed else "open"
            setups = (
                MatchConfig.from_players(
                    players[first], players[second], decklists=disclosure
                ),
                MatchConfig.from_players(
                    players[second], players[first], decklists=disclosure
                ),
            )
            game_seed = _probe_seed("deal", group, deal)
            for leg in range(4):
                seat_seeds = (
                    _probe_seed("seat", group, deal, leg // 2, 0),
                    _probe_seed("seat", group, deal, leg // 2, 1),
                )
                legs.append(ProbeLeg(setups[leg // 2], game_seed, leg % 2, seat_seeds))
        slices.append((start, len(legs)))
    return legs, slices


def run_lagged_lp_probe(
    candidate: Policy,
    lagged: Policy,
    numerics: CollectionSession,
    *,
    source: UniformDecks,
    group_families: Sequence[int] = (),
    same_family_prob: float = 0.0,
    deals_per_group: int = 1,
    slots: int,
    workers: int,
    execution_rows: int | None,
) -> tuple[dict[int, float], dict[str, int | float]]:
    """Play fixed CRN deals per group against a lagged EMA policy."""
    legs, slices = group_probe_legs(
        source,
        group_families=group_families,
        same_family_prob=same_family_prob,
        deals_per_group=deals_per_group,
    )
    space = candidate.observation_space
    with ExitStack() as scopes:
        forwards: list[Forward] = []
        for agent in (candidate, lagged):
            scope = scopes.enter_context(numerics.scope(agent))
            forwards.append(
                lambda observation, scope=scope: (
                    scope.sample(
                        observation, Profiler(), execution_rows=execution_rows
                    ).log_probabilities
                )
            )
        scores = play_probe_legs(
            space,
            legs,
            forwards[0],
            forwards[1],
            slots=slots,
            workers=workers,
        )
    winrates: dict[int, float] = {}
    valid_games = 0
    invalid_games = 0
    for group, (start, stop) in enumerate(slices):
        stats = deal_statistics(scores[start:stop])
        valid_games += int(stats["games"])
        invalid_games += int(stats["invalid_games"])
        if "score" in stats:
            winrates[group] = float(stats["score"])
    overall = deal_statistics(scores)
    summary: dict[str, int | float] = {
        "lp/probe_games": valid_games,
        "lp/probe_invalid_games": invalid_games,
        "lp/probe_groups_scored": len(winrates),
    }
    if "score" in overall:
        summary["lp/probe_mean_winrate"] = float(overall["score"])
    return winrates, summary
