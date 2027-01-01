"""Validated learning rules and schedules shared by recipes and updates."""

import math
from typing import Literal

from pydantic import Field, model_validator

from manabot.infra.config import cuda_bf16_model_supported
from manabot.infra.schema import Strict
from manabot.policy.config import PolicyConfig
from manabot.policy.credit_clock import Clock

BatchClosure = Literal["exact-quota", "complete-games"]


def completed_transitions(completed: int | None) -> int:
    if completed is None or completed < 0:
        raise ValueError(
            "decision schedule requires completed transitions "
            "(nonnegative learner_transitions)"
        )
    return completed


class Schedule(Strict):
    initial: float = Field(ge=0)
    decay: float = Field(default=0, ge=0)
    power: float = Field(default=1, ge=0)

    def at(self, progress: float) -> float:
        return (
            self.initial
            * (1 + self.decay * min(1.0, max(0.0, progress))) ** -self.power
        )


class Learning(Strict):
    """PPO settings. Schedules read `update / horizon`, clamped at 1.

    Live self-play requires the horizon, so extending a run's target leaves
    earlier rates unchanged. Historical settings may omit the horizon.
    """

    horizon: int | None = Field(default=None, ge=1, strict=True)
    gradient: Literal["ppo"] = "ppo"
    gamma: float = Field(default=1, ge=0, le=1)
    policy_lambda: float = Field(default=0.95, ge=0, le=1)
    value_lambda: float = Field(default=1, ge=0, le=1)
    filter_kind: Literal["top_count", "quantile"] = "top_count"
    filter_scope: Literal["actor_critic", "actor"] = "actor_critic"
    retained_fraction: float = Field(default=0.5, gt=0, le=1)
    root_actor_weight: float = Field(default=1.0, ge=0)
    min_advantage: float = Field(default=0, ge=0)
    reference: Literal["uniform", "action_type_uniform"] = "uniform"
    learning_rate: Schedule = Schedule(initial=2.5e-4, decay=9)
    tau: Schedule = Schedule(initial=0.01, decay=9)
    collection_kl: float = Field(default=0.1, ge=0)
    clip: float = Field(default=0.1, gt=0)
    value_weight: float = Field(default=0.5, ge=0)
    max_grad_norm: float = Field(default=0.5, gt=0)
    epochs: int = Field(default=4, ge=1)
    minibatches: int = Field(default=4, ge=1)
    ema: float | None = Field(default=None, ge=0, lt=1)
    ema_warmup: bool = False


class LearnerDecisionSchedule(Strict):
    """Map completed learner decisions onto the method's reference curve.

    Position is sampled before collection/update, so a complete game batch uses
    one rate. A run started from pretrained weights begins at zero; a resumed
    run retains its absolute decision count. Passing the endpoint holds the
    final rate.
    """

    transitions: int = Field(ge=1, strict=True)
    reference_steps: int = Field(default=10_000, ge=2, strict=True)

    def at(self, completed: int | None) -> float:
        progress = min(1.0, completed_transitions(completed) / self.transitions)
        return 1 + progress * (self.reference_steps - 1)


DecayKind = Literal["linear", "cosine"]


def _decay_factor(kind: DecayKind, elapsed: int, length: int) -> float:
    """Fraction remaining since decay began, exactly zero after the horizon."""
    if elapsed >= length:
        return 0.0
    progress = elapsed / length
    if kind == "cosine":
        return 0.5 * (1 + math.cos(math.pi * progress))
    return 1 - progress


class Kickstart(Strict):
    """Decaying teacher distillation toward a frozen published checkpoint.

    Policy distillation adds `policy_weight * scale * KL(pi_teacher || pi_student)`
    (Schmitt et al., 2018); optional value distillation adds `value_weight * scale`
    times the critic loss against teacher value predictions. The scale decays
    monotonically from 1 to exact 0 over `fade_transitions` learner decisions.
    """

    policy_weight: float = Field(default=0.0, ge=0)
    value_weight: float = Field(default=0.0, ge=0)
    schedule: DecayKind = "linear"
    fade_transitions: int = Field(ge=1, strict=True)

    def scale(self, *, learner_transitions: int | None) -> float:
        completed = completed_transitions(learner_transitions)
        return _decay_factor(self.schedule, completed, self.fade_transitions)

    def weights(self, *, learner_transitions: int | None) -> tuple[float, float]:
        factor = self.scale(learner_transitions=learner_transitions)
        return (self.policy_weight * factor, self.value_weight * factor)


class WsdSchedule(Strict):
    """Warmup-Stable-Decay learning rate after warmup: a plateau, then decay.

    Decay starts after the declared number of completed learner decisions.
    Omit both decay fields for an indefinite plateau. DampedPolicyLearning
    applies warmup separately.
    """

    peak_lr: float = Field(gt=0, allow_inf_nan=False)
    final_lr: float = Field(ge=0, allow_inf_nan=False)
    decay_kind: DecayKind = "cosine"
    decay_start_transitions: int | None = Field(default=None, ge=0, strict=True)
    decay_transitions: int | None = Field(default=None, ge=1, strict=True)

    @model_validator(mode="after")
    def valid_decay(self) -> "WsdSchedule":
        if self.final_lr > self.peak_lr:
            raise ValueError("final_lr exceeds peak_lr")
        if (self.decay_start_transitions is None) != (self.decay_transitions is None):
            raise ValueError(
                "set decay_start_transitions and decay_transitions together"
            )
        return self

    def at(self, *, learner_transitions: int | None) -> float:
        if self.decay_start_transitions is not None:
            assert self.decay_transitions is not None
            elapsed = (
                completed_transitions(learner_transitions)
                - self.decay_start_transitions
            )
            length = self.decay_transitions
        else:
            return self.peak_lr
        if elapsed <= 0:
            return self.peak_lr
        remaining = _decay_factor(self.decay_kind, elapsed, length)
        return self.final_lr + (self.peak_lr - self.final_lr) * remaining


class ExplorationReset(Strict):
    """Warm-start exploration reset: head shrink-and-perturb, EMA reset, and temporary tau/KL modulation."""

    policy_head_shrink: float = Field(default=1.0, gt=0.0, le=1.0, allow_inf_nan=False)
    policy_head_perturb: float = Field(default=0.0, ge=0.0, le=1.0, allow_inf_nan=False)
    value_head_shrink: float = Field(default=1.0, gt=0.0, le=1.0, allow_inf_nan=False)
    value_head_perturb: float = Field(default=0.0, ge=0.0, le=1.0, allow_inf_nan=False)
    reset_ema: bool = False
    window_transitions: int = Field(default=0, ge=0, strict=True)
    tau_boost: float = Field(default=1.0, ge=1.0, allow_inf_nan=False)
    collection_kl_scale: float = Field(default=1.0, gt=0.0, le=1.0, allow_inf_nan=False)
    decay_kind: DecayKind = "cosine"

    def applies_head_reset(self) -> bool:
        return (
            self.policy_head_shrink < 1.0
            or self.policy_head_perturb > 0.0
            or self.value_head_shrink < 1.0
            or self.value_head_perturb > 0.0
        )

    def _window_fraction(self, *, learner_transitions: int | None) -> float:
        if self.window_transitions <= 0:
            return 0.0
        completed = completed_transitions(learner_transitions)
        return _decay_factor(self.decay_kind, completed, self.window_transitions)

    def tau_multiplier(self, *, learner_transitions: int | None) -> float:
        remaining = self._window_fraction(learner_transitions=learner_transitions)
        return 1.0 + (self.tau_boost - 1.0) * remaining

    def collection_kl_multiplier(self, *, learner_transitions: int | None) -> float:
        remaining = self._window_fraction(learner_transitions=learner_transitions)
        return 1.0 - (1.0 - self.collection_kl_scale) * remaining


class DampedPolicyLearning(Strict):
    """Unnormalized clipped policy update with reverse-KL regularization.

    The rule defaults to one epoch and unnormalized advantages.
    Setting `epochs > 1` repeats passes over the admitted rollout under the same
    collection-policy KL and clipping guards.
    """

    gradient: Literal["damped_policy"]
    policy_lambda: float = Field(default=0.5, ge=0, le=1)
    value_lambda: float = Field(default=0.8, ge=0, le=1)
    snapshot_value_lambda: float | None = Field(default=None, ge=0, le=1)
    policy_lambda_clock: Clock = "decision"
    value_lambda_clock: Clock = "decision"
    selection_lambda: float | None = Field(default=None, ge=0, le=1)
    selection_lambda_clock: Clock | None = None
    advantage_scale: float = Field(default=1.0, gt=0, allow_inf_nan=False)
    filter_kind: Literal["quantile", "top_count"] = "quantile"
    filter_scope: Literal["actor_critic", "actor"] = "actor_critic"
    snapshot_critic_scope: Literal["filtered", "all"] = "filtered"
    filter_stratify: Literal["none", "action_type"] = "none"
    advantage_quantile: float = Field(default=0.75, ge=0, le=1)
    root_actor_weight: float = Field(default=1.0, ge=0)
    min_advantage: float = Field(default=0.01, ge=0)
    reference: Literal["uniform", "action_type_uniform"] = "action_type_uniform"
    clip: float = Field(default=0.2, gt=0, lt=1)
    collection_kl: float = Field(default=0.1, ge=0)
    reference_forward_kl: float = Field(default=0, ge=0)
    # Optional penalty on the legal policy log-partition. WDL logits are excluded.
    logit_z_loss: float = Field(default=1e-4, ge=0, allow_inf_nan=False)
    kickstart: Kickstart | None = None
    adamw_weight_decay: float | None = Field(default=None, ge=0, allow_inf_nan=False)
    learning_rate_scale: float = Field(default=0.5, gt=0)
    learning_rate_power: float = Field(default=1.1, ge=0)
    learning_rate_min: float = Field(default=5e-6, gt=0)
    learning_rate_max: float = Field(default=1e-4, gt=0)
    warmup_transitions: int = Field(default=0, ge=0, strict=True)
    # Replaces the learning rate only: the four `learning_rate_*` power-law
    # fields are then unused, and tau keeps its schedule.
    wsd_schedule: WsdSchedule | None = None
    tau_scale: float = Field(default=0.05, ge=0)
    tau_power: float = Field(default=0.3, ge=0)
    max_grad_norm: float = Field(default=0.267, gt=0)
    separate_critic_clip: bool = False
    max_log_ratio: float | None = Field(default=None, gt=0)
    minibatch_rows: int | None = Field(default=None, ge=1, strict=True)
    epochs: int = Field(default=1, ge=1)
    ema: float | None = Field(default=0.99, ge=0, lt=1)
    ema_warmup: bool = True
    decision_schedule: LearnerDecisionSchedule | None = None
    exploration_reset: ExplorationReset | None = None

    @model_validator(mode="after")
    def valid_selection_trace(self) -> "DampedPolicyLearning":
        if (self.selection_lambda is None) != (self.selection_lambda_clock is None):
            raise ValueError("set selection_lambda and selection_lambda_clock together")
        return self

    @model_validator(mode="after")
    def valid_learning_rate_bounds(self) -> "DampedPolicyLearning":
        if self.learning_rate_min > self.learning_rate_max:
            raise ValueError("learning rate minimum exceeds maximum")
        wsd = self.wsd_schedule
        if wsd is not None and wsd.decay_start_transitions is not None:
            if wsd.decay_start_transitions < self.warmup_transitions:
                raise ValueError(
                    "decay_start_transitions must be at least warmup_transitions"
                )
        return self

    def without_warmup(self) -> "DampedPolicyLearning":
        """ExIt warms the shared Adam inside its first generation."""
        return self.model_copy(update={"warmup_transitions": 0})

    def rates(
        self, iteration: int, *, learner_transitions: int | None = None
    ) -> tuple[float, float]:
        """Rates at the start of an update, including skipped optimizer work.

        `iteration` is the one-based collection/update iteration. A decision
        schedule reads `learner_transitions`, the decisions learned before it.
        With neither schedule, the power laws use the raw one-based update.
        Warmup scales only the learning rate, after clamping or WSD lookup.
        """
        if iteration < 1:
            raise ValueError("Damped policy iteration must be positive")
        if self.decision_schedule is not None:
            position = self.decision_schedule.at(learner_transitions)
        else:
            position = iteration
        if self.wsd_schedule is not None:
            rate = self.wsd_schedule.at(learner_transitions=learner_transitions)
        else:
            rate = self.learning_rate_scale / position**self.learning_rate_power
            rate = min(self.learning_rate_max, max(self.learning_rate_min, rate))
        if self.warmup_transitions:
            completed = completed_transitions(learner_transitions)
            if completed < self.warmup_transitions:
                rate *= completed / self.warmup_transitions
        tau = self.tau_scale / position**self.tau_power
        if self.exploration_reset is not None:
            tau *= self.exploration_reset.tau_multiplier(
                learner_transitions=learner_transitions
            )
        return rate, tau

    def effective_collection_kl(self, *, learner_transitions: int | None) -> float:
        if self.exploration_reset is None:
            return self.collection_kl
        return self.collection_kl * self.exploration_reset.collection_kl_multiplier(
            learner_transitions=learner_transitions
        )


# float32 is exact single precision. tf32 lets CUDA matmul and cuDNN use TF32
# tensor cores; bf16 autocasts policy forwards to bfloat16 on CUDA or MPS
# (manabot.backends.torch.learner).
Precision = Literal["float32", "tf32", "bf16"]
TrainingDevice = Literal["cpu", "mps", "cuda"]


def recommended_training_precision(
    device: TrainingDevice,
    model: PolicyConfig,
) -> Precision:
    """Use bf16 for compatible CUDA models and float32 on CPU and MPS."""
    if device not in ("cpu", "mps", "cuda"):
        raise ValueError(f"unsupported training device: {device!r}")
    if device == "cuda" and cuda_bf16_model_supported(model):
        return "bf16"
    return "float32"


def ema_decay(
    learning: Learning | DampedPolicyLearning, completed_updates: int
) -> float:
    """Decay for the next EMA blend; warmup ramps from 0.1 over the EMA's own age."""
    if learning.ema is None:
        raise ValueError("EMA decay requires an EMA rate")
    if learning.ema_warmup:
        return min(learning.ema, (1 + completed_updates) / (10 + completed_updates))
    return learning.ema
