"""Distill a search improvement from per-world scores, not from its acting policy."""

from collections import defaultdict, deque
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass
from math import ceil, sqrt
from statistics import fmean, stdev
from typing import Literal

import numpy as np
from pydantic import BaseModel, ConfigDict, Field
import torch
from torch import Tensor

from manabot.backends.torch import rl
from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.compile import eager_forward
from manabot.backends.torch.learner import Learner, check_objective, execution_spans
from manabot.backends.torch.policy import Policy
from manabot.policy.prepare import reference_distribution
from manabot.policy.rows import PackedInputs, PolicyRow, PolicyRows
from managym.search import FloatArray, regularized_update

TargetShaping = Literal["mirror", "argmax"]


class SearchTargetLearning(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=True, allow_inf_nan=False)

    target_beta: float = Field(default=0.05, gt=0)
    target_shaping: TargetShaping = "mirror"
    min_q_gain: float | None = Field(default=0.02, ge=0)
    freeze_trunk: bool = False
    # Keep distillation pure mirror descent (alpha=0); acting alpha stays on SearchTeacher
    # and learner `tau` handles exploration without a compounding uniform magnet.
    target_alpha: float = Field(default=0.0, ge=0)
    # Anchor the critic on completed-game outcomes rather than shallow search values.
    outcome_blend: float = Field(default=1.0, ge=0, le=1)
    value_coef: float = Field(default=0.5, ge=0)
    logit_z_loss: float = Field(default=1e-4, ge=0)
    tau: float = Field(default=0.01, ge=0)
    epochs: int = Field(default=2, ge=1)


@dataclass(frozen=True)
class SearchScores:
    """Evidence for a label, with one score per world and retained offer."""

    prior: FloatArray  # full legal support before pruning
    actions: list[int]  # original offer indices, one per score column
    values: FloatArray
    raw_value: float


@dataclass(frozen=True)
class SearchTarget(SearchScores):
    observation: PolicyRow
    played_action: int
    decision_index: int  # zero-based position in the live game's action trace
    outcome: int | None = None


@dataclass(frozen=True)
class AnchorTarget:
    prior: FloatArray
    observation: PolicyRow
    outcome: int | None = None


@dataclass(frozen=True)
class SearchLabel[T: SearchScores]:
    """One split-half assessment shared by the gate, diagnostics and learner."""

    target: T
    q: FloatArray
    policy: FloatArray
    override: bool
    agreement: bool
    reproducible: bool
    top_gain: float | None
    gain: float
    value: float
    retained: bool


@dataclass(frozen=True)
class ReplayTarget:
    observation: PolicyRow
    actions: list[int]
    q: FloatArray
    value: float | None


@dataclass(frozen=True)
class SearchAuxBatch:
    targets: Sequence[ReplayTarget]
    learning: SearchTargetLearning
    weight: float


type SearchAuxSampler = Callable[[int], SearchAuxBatch | None]


class SearchTargetBuffer:
    """FIFO of retained decisions, aged on the shared search and RL update clock."""

    def __init__(
        self,
        learning: SearchTargetLearning,
        *,
        weight: float,
        capacity: int,
        max_age_updates: int,
    ) -> None:
        self.learning = learning
        self.weight = weight
        self.max_age_updates = max_age_updates
        self._rows: deque[tuple[int, ReplayTarget]] = deque(maxlen=capacity)

    def size(self, update: int) -> int:
        while self._rows and update - self._rows[0][0] > self.max_age_updates:
            self._rows.popleft()
        return len(self._rows)

    def push(
        self, retained: Sequence[SearchLabel[SearchTarget]], *, update: int
    ) -> None:
        # A live row shares native storage with the entire wave of games.
        for label in retained:
            target = label.target
            row = target.observation
            if len(row.batch.inputs) > 1:
                row = PackedInputs.from_tables(
                    {
                        name: b"".join(parts)
                        for name, parts in row.table_segments().items()
                    }
                ).row(0)
            value = _critic_target(target.outcome, self.learning, label.value)
            self._rows.append(
                (update, ReplayTarget(row, target.actions, label.q, value))
            )

    def sample(
        self, count: int, *, update: int, rng: np.random.Generator
    ) -> SearchAuxBatch | None:
        size = self.size(update)
        if not size:
            return None
        indices = rng.choice(size, size=min(count, size), replace=False)
        return SearchAuxBatch(
            [self._rows[int(i)][1] for i in indices], self.learning, self.weight
        )


def search_policy(
    prior: FloatArray,
    actions: list[int],
    q: FloatArray,
    *,
    alpha: float,
    beta: float,
    shaping: TargetShaping = "mirror",
) -> FloatArray:
    """Return probabilities in score-column order.

    A uniform magnet on the original legal support or on the retained support
    differs by a constant in the objective, so only retained columns are needed.
    """
    base = prior[actions]
    if shaping == "argmax":
        # The zero-temperature limit of pure mirror descent preserves ties.
        base[q != q.max()] = 0
        return base / base.sum()
    base /= base.sum()
    return regularized_update(
        base, q, np.full_like(base, 1 / len(base)), alpha=alpha, beta=beta
    )


def distillation_policy(
    prior: FloatArray,
    actions: list[int],
    q: FloatArray,
    *,
    alpha: float = 0.0,
    beta: float,
    shaping: TargetShaping = "mirror",
) -> FloatArray:
    """Redistribute only the prior mass for which the teacher has scores."""
    policy = prior.copy()
    policy[actions] = prior[actions].sum() * search_policy(
        prior, actions, q, alpha=alpha, beta=beta, shaping=shaping
    )
    return policy


def held_out_q_gain(
    prior: FloatArray,
    actions: list[int],
    fit: FloatArray,
    judge: FloatArray,
    *,
    alpha: float,
    beta: float,
) -> float:
    """Compare the fitted policy to the restricted prior on disjoint judge worlds."""
    base = prior[actions]
    base /= base.sum()
    policy = search_policy(prior, actions, fit.mean(axis=0), alpha=alpha, beta=beta)
    return float((policy - base) @ judge.mean(axis=0))


def paired_game_gain(
    differences: Sequence[float], game_seeds: Sequence[int]
) -> tuple[float, float | None]:
    """Weight each sampled game equally and estimate SE across game means."""
    by_game = defaultdict(list)
    for gain, seed in zip(differences, game_seeds, strict=True):
        by_game[seed].append(gain)
    means = [fmean(values) for values in by_game.values()]
    return fmean(means), stdev(means) / sqrt(len(means)) if len(means) > 1 else None


def assess_target[T: SearchScores](
    target: T, learning: SearchTargetLearning
) -> SearchLabel[T]:
    """Choose on one half and score on the other, in both directions."""
    prior, actions = target.prior, target.actions
    q = target.values.mean(0)
    fit, judge = (half.mean(0) for half in np.array_split(target.values, 2))
    policy, fit_policy, judge_policy = (
        distillation_policy(
            prior,
            actions,
            scores,
            alpha=learning.target_alpha,
            beta=learning.target_beta,
            shaping=learning.target_shaping,
        )
        for scores in (q, fit, judge)
    )
    raw_top, label_top = int(prior.argmax()), int(policy.argmax())
    fit_top, judge_top = int(fit_policy.argmax()), int(judge_policy.argmax())
    top_gain = None
    if all(action in actions for action in (raw_top, fit_top, judge_top)):
        raw_col, fit_col, judge_col = map(actions.index, (raw_top, fit_top, judge_top))
        top_gain = float(
            (judge[fit_col] - judge[raw_col] + fit[judge_col] - fit[raw_col]) / 2
        )
    # Condition both policies on the scored actions for the held-out value.
    base = prior[actions]
    value = float(
        (fit_policy[actions] @ judge + judge_policy[actions] @ fit) / (2 * base.sum())
    )
    reproducible = fit_top == judge_top == label_top != raw_top
    threshold = learning.min_q_gain
    return SearchLabel(
        target=target,
        q=q,
        retained=threshold is None
        or (reproducible and top_gain is not None and top_gain > threshold),
        policy=policy,
        override=label_top != raw_top,
        agreement=fit_top == judge_top,
        reproducible=reproducible,
        top_gain=top_gain,
        gain=value - float(base @ (fit + judge) / (2 * base.sum())),
        value=value,
    )


def search_target_quality(
    targets: Sequence[SearchScores],
    *,
    alpha: float = 0.0,
    target_beta: float,
    entropy_betas: tuple[float, ...],
    shaping: TargetShaping = "mirror",
) -> dict[str, float | int]:
    """Score a standalone probe without collecting training observations."""
    learning = SearchTargetLearning(
        target_alpha=alpha, target_beta=target_beta, target_shaping=shaping
    )
    return label_quality(
        [assess_target(t, learning) for t in targets], alpha, entropy_betas
    )


def label_quality[T: SearchScores](
    labels: Sequence[SearchLabel[T]], alpha: float, entropy_betas: tuple[float, ...]
) -> dict[str, float | int]:
    agreements = overrides = override_agreements = reproducible_overrides = 0
    gap_se = []
    discarded_mass = []
    kl = value_delta = gain = top_gain = 0.0
    top_comparisons = 0
    entropy = dict.fromkeys(entropy_betas, 0.0)
    for label in labels:
        target = label.target
        prior, actions, values = target.prior, target.actions, target.values
        q, policy = label.q, label.policy
        agreements += label.agreement
        overrides += label.override
        override_agreements += label.override and label.agreement
        reproducible_overrides += label.reproducible
        gain += label.gain
        value_delta += abs(label.value - target.raw_value)
        if label.top_gain is not None:
            top_gain += label.top_gain
            top_comparisons += 1

        # Both columns see the same worlds. Pair before estimating noise so
        # shared world difficulty cancels instead of inflating the gap SE.
        top, second = np.argsort(-q, kind="stable")[:2]
        gap = values[:, top] - values[:, second]
        gap_se.append(gap.std(ddof=1) / np.sqrt(len(gap)))
        discarded_mass.append(1 - prior[actions].sum())
        support = policy > 0
        kl += float(
            policy[support] @ (np.log(policy[support]) - np.log(prior[support]))
        )
        for temp in entropy:
            p = distillation_policy(prior, actions, q, alpha=alpha, beta=temp)
            p = p[p > 0]
            entropy[temp] -= float(p @ np.log(p))

    n = len(labels)
    return {
        "split_half_agreement": agreements / n,
        "override_roots": overrides,
        "override_rate": overrides / n,
        **(
            {"override_split_half_agreement": override_agreements / overrides}
            if overrides
            else {}
        ),
        "reproducible_overrides": reproducible_overrides,
        "median_top_two_gap_se": float(np.median(gap_se)),
        "mean_top_two_gap_se": float(np.mean(gap_se)),
        "mean_discarded_prior_mass": float(np.mean(discarded_mass)),
        "max_discarded_prior_mass": float(max(discarded_mass)),
        "held_out_q_gain": gain / n,
        **(
            {"held_out_top_q_gain": top_gain / top_comparisons}
            if top_comparisons
            else {}
        ),
        "kl_search_to_raw": kl / n,
        "abs_value_delta": value_delta / n,
        **{f"entropy_beta_{temp:g}": total / n for temp, total in entropy.items()},
    }


def search_target_loss(
    logits: Tensor,
    value: Tensor,
    valid: Tensor,
    policy_target: Tensor,
    value_target: Tensor | None,
    reference: Tensor | None,
    learning: SearchTargetLearning,
    *,
    tau_mask: Tensor | None = None,
) -> tuple[Tensor, Tensor, Tensor]:
    """Return loss, cross-entropy and MSE over the minibatch (all float32)."""
    logs, partition = rl.policy_logs_and_partition(logits.float(), valid)
    rl.require_finite("nonfinite_search_critic", value=value)
    cross_entropy = -(policy_target * logs.masked_fill(~valid, 0)).sum(-1).mean()
    loss = cross_entropy + learning.logit_z_loss * partition.square().mean()
    if reference is not None:
        kl = rl.reverse_kl(logs, rl.reference_logs(reference, valid), valid)
        if tau_mask is not None:
            # Self-KL anchor rows hold unsearched priors steady without a uniform pull.
            kl = kl * tau_mask.to(dtype=kl.dtype)
        loss = loss + learning.tau * kl.mean()
    # Leave the critic disconnected, not just multiplied by zero. Adam can
    # move parameters with zero gradients via momentum from earlier RL steps.
    if value_target is None:
        value_loss = logits.new_zeros((), dtype=torch.float32)
    else:
        value_loss = (value.float() - value_target).square().mean()
        loss = loss + learning.value_coef * value_loss
    return loss, cross_entropy, value_loss


def _graph_spans(
    learner: Learner[Policy],
    observations: Sequence[PolicyRow],
) -> list[tuple[int, int]]:
    """Split a minibatch that exceeds the learner's forward budgets."""
    count = len(observations)
    return execution_spans(
        count,
        learner.execution_rows or count,
        (
            np.array([row.node_count for row in observations]),
            learner.execution_nodes,
        ),
        (
            np.array([row.edge_count for row in observations]),
            learner.execution_edges,
        ),
    )


@contextmanager
def frozen_trunk(agent: Policy, *, enabled: bool) -> Iterator[None]:
    """Exclude shared parameters from the ExIt graph, preserving any RL gradients."""
    if not enabled:
        yield
        return
    heads = {
        p
        for head in (agent.score, agent.value_node, agent.value)
        for p in head.parameters()
    }
    trunk = [p for p in agent.parameters() if p.requires_grad and p not in heads]
    try:
        for param in trunk:
            param.requires_grad_(False)
        yield
    finally:
        for param in trunk:
            param.requires_grad_(True)


def _critic_target(
    outcome: int | None,
    learning: SearchTargetLearning,
    search_value: float | None = None,
) -> float | None:
    if not learning.value_coef:
        return None
    if outcome is None:
        raise ValueError("distillation targets require a completed game")
    if search_value is None:
        return outcome
    return outcome + (1 - learning.outcome_blend) * (search_value - outcome)


@torch.no_grad()
def _replay_policy(
    logits: Tensor, legal: Tensor, q: Tensor, learning: SearchTargetLearning
) -> Tensor:
    """Mirror the current policy on scored offers, preserving all other mass."""
    logits = rl.masked_policy_logits(logits.float(), legal)
    prior = logits.softmax(-1)
    scored = ~torch.isneginf(q)
    mass = prior.masked_fill(~scored, 0).sum(-1, keepdim=True)
    if learning.target_shaping == "argmax":
        improved = logits.masked_fill(q != q.amax(-1, keepdim=True), -torch.inf)
    else:
        # Normalizers of the prior and uniform reference cancel in softmax.
        beta = learning.target_beta
        improved = (beta * logits + q) / (beta + learning.target_alpha)
    return torch.where(scored, mass * improved.softmax(-1), prior)


def _chunk_loss(
    learner: Learner[Policy],
    observations: Sequence[PolicyRow],
    learning: SearchTargetLearning,
    value: np.ndarray | None,
    *,
    policy: np.ndarray | None = None,
    q: np.ndarray | None = None,
    tau_mask: np.ndarray | None = None,
) -> tuple[Tensor, Tensor, Tensor]:
    agent, device = learner.agent, learner.device
    host_rows = PolicyRows(
        tuple(observations), agent.observation_space.settings.max_actions
    )
    prepared = on_device(agent.prepare(host_rows), device)
    reference = (
        torch.from_numpy(reference_distribution(host_rows, "action_type_uniform")).to(
            device
        )
        if learning.tau
        else None
    )
    with (
        eager_forward() if len(observations) == 1 else nullcontext(),
        learner.forward_precision(),
    ):
        logits, scores = agent.forward_distribution(prepared)
    if q is not None:
        target = _replay_policy(
            logits, prepared.legal, torch.from_numpy(q).to(device), learning
        )
    else:
        assert policy is not None
        target = torch.from_numpy(policy).to(device)
    return search_target_loss(
        logits,
        scores[:, 0],
        prepared.legal,
        target,
        torch.from_numpy(value).to(device) if value is not None else None,
        reference,
        learning,
        tau_mask=torch.from_numpy(tau_mask).to(device)
        if tau_mask is not None
        else None,
    )


def accumulate_search_aux_loss(learner: Learner[Policy], batch: SearchAuxBatch) -> None:
    """Add the weighted replay mean to an already accumulated RL gradient."""
    learning = batch.learning
    observations = [t.observation for t in batch.targets]
    capacity = learner.agent.observation_space.settings.max_actions
    q = np.full((len(observations), capacity), -np.inf, dtype=np.float32)
    for row, target in enumerate(batch.targets):
        q[row, target.actions] = target.q
    value = (
        np.array([t.value for t in batch.targets], dtype=np.float32)
        if learning.value_coef
        else None
    )
    try:
        with frozen_trunk(learner.agent, enabled=learning.freeze_trunk):
            for start, stop in _graph_spans(learner, observations):
                loss, _, _ = _chunk_loss(
                    learner,
                    observations[start:stop],
                    learning,
                    value[start:stop] if value is not None else None,
                    q=q[start:stop],
                )
                contribution = loss * (
                    batch.weight * (stop - start) / len(batch.targets)
                )
                check_objective(contribution)
                learner.accumulate(contribution, first=False)
    except rl.NumericalError:
        learner.optimizer.zero_grad(set_to_none=True)
        raise


def update_search_target_iteration(
    learner: Learner[Policy],
    labels: Sequence[SearchLabel[SearchTarget]],
    learning: SearchTargetLearning,
    rng: np.random.Generator,
    *,
    anchors: Sequence[AnchorTarget | SearchTarget] = (),
    learning_rate: float,
    max_grad_norm: float,
    minibatch_rows: int,
    warmup_steps: int = 0,
) -> dict[str, float | int]:
    """Step Adam over shuffled search labels and self-KL anchors."""
    observations = [label.target.observation for label in labels] + [
        a.observation for a in anchors
    ]
    count = len(observations)
    capacity = learner.agent.observation_space.settings.max_actions
    policy = np.zeros((count, capacity), dtype=np.float32)
    value = np.empty(count, dtype=np.float32) if learning.value_coef else None
    for row, label in enumerate(labels):
        policy[row, : len(label.policy)] = label.policy
        if value is not None:
            value[row] = _critic_target(label.target.outcome, learning, label.value)
    for row, anchor in enumerate(anchors, start=len(labels)):
        policy[row, : len(anchor.prior)] = anchor.prior
        if value is not None:
            value[row] = _critic_target(anchor.outcome, learning)
    totals = np.zeros(4, dtype=np.float64)
    steps = 0
    ramp = min(warmup_steps, learning.epochs * ceil(count / minibatch_rows))
    device = learner.device
    with frozen_trunk(learner.agent, enabled=learning.freeze_trunk):
        for _ in range(learning.epochs):
            order = rng.permutation(count)
            for start in range(0, count, minibatch_rows):
                indices = order[start : start + minibatch_rows]
                batch = [observations[row] for row in indices]
                spans = _graph_spans(learner, batch)
                split = len(spans) > 1
                sums = torch.zeros(3, device=device)
                for chunk, (first, last) in enumerate(spans):
                    chunk_rows = indices[first:last]
                    loss, ce, mse = _chunk_loss(
                        learner,
                        batch[first:last],
                        learning,
                        value[chunk_rows] if value is not None else None,
                        policy=policy[chunk_rows],
                        tau_mask=chunk_rows < len(labels)
                        if anchors and learning.tau
                        else None,
                    )
                    # Every term is a row mean, so row shares sum to the minibatch's.
                    if split:
                        share = len(chunk_rows) / len(indices)
                        loss, ce, mse = loss * share, ce * share, mse * share
                        learner.accumulate(loss, first=chunk == 0)
                    sums += torch.stack([loss.detach(), ce.detach(), mse.detach()])
                steps += 1
                rate = learning_rate * steps / ramp if steps < ramp else learning_rate
                norm = learner.step(
                    loss, max_grad_norm, learning_rate=rate, accumulated=split
                )
                totals += [*sums.tolist(), norm.item()]
    return {
        **dict(
            zip(
                ("loss", "policy_ce", "value_mse", "gradient_norm"),
                totals / steps,
                strict=True,
            )
        ),
        "optimizer_steps": steps,
        "optimizer_exposures": count * learning.epochs,
        "learning_rate": rate,
    }
