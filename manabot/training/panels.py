"""Etude report panels over the metrics a self-play learner logs.

Use `self_play_report()` for a training-only report, or include `PERF` and
`ML` alongside an experiment's evaluation panels. The Update time series
overlays parent and child phase times so runs that recorded only the parent
can still be compared.
"""

from etude.report import (
    Attempts,
    Counters,
    Elapsed,
    Flame,
    MetricPanel,
    Pace,
    Report,
    Series,
)

from manabot.training.deck_schedule import COHORTS

PERF: tuple[MetricPanel, ...] = (
    Pace(),
    Elapsed(),
    Attempts(),
    Flame(),
    Series(
        title="Update time",
        keys=(
            "time/collection/environment_step_and_encoding",
            "time/collection/environment_step_and_encoding/native_stepping",
            "time/collection/environment_step_and_encoding/observation_encoding",
            "time/collection/observation_preparation",
            "time/collection/policy_inference_and_action_selection",
            "time/collection/stream_bookkeeping",
            "time/collection/batch_assembly",
            "time/learning",
            "time/combat_probe",
            "time/progress_probe",
        ),
        unit="seconds",
    ),
    Series(title="Games played", keys=("coordinates/games",), unit="games"),
    Series(
        title="Idle stream steps",
        keys=("coordinates/idle_stream_steps",),
        unit="stream slots",
    ),
    Series(title="Process memory", keys=("coordinates/rss_bytes",), unit="bytes"),
    Series(title="Peak VRAM", keys=("coordinates/vram_peak_bytes",), unit="bytes"),
    Series(title="Host load", keys=("coordinates/host_load_1m",), unit="1-min load"),
)

MODULE_GROUPS = (
    ("Head and readout", ("score", "value_node", "value")),
    (
        "Board input",
        ("columns", "column_norm", "offered", "operand", "edge_norm", "norm"),
    ),
    (
        "Card programs",
        ("words", "number", "gru", "program_norm", "printed_norm", "text_norm"),
    ),
    ("Program layer", tuple(f"transformer_{i}" for i in range(6))),
    ("Board layer", tuple(f"blocks_{i}" for i in range(12))),
)

MODULE_NORMS: tuple[MetricPanel, ...] = tuple(
    Series(
        title=f"{group} {measure} norms",
        keys=tuple(f"numerical/module_{measure}_norm/{name}" for name in names),
        unit="L2",
        scale="log",
    )
    for group, names in MODULE_GROUPS
    for measure in ("parameter", "gradient")
)

ML: tuple[MetricPanel, ...] = (
    # Etude's live experiment card picks the first Series panel with data as its
    # headline chart, so lead with progress probes and losses rather than flat
    # schedule hyperparameters like learning_rate or tau.
    *(
        Series(
            title=title,
            keys=tuple(
                f"progress_probe/{cohort}/{opponent}/{statistic}"
                for cohort in (*COHORTS, "all")
            ),
        )
        for opponent, name in (
            ("heuristic", "heuristic"),
            ("stage_start", "stage start"),
        )
        for statistic, title in (
            ("score", f"Probe score against {name}"),
            ("se", f"Probe standard error against {name}"),
        )
    ),
    # Expected to stay at zero; a nonzero value is a numerical incident.
    Counters(
        title="Numerical stability",
        keys=(
            "numerical/nonfinite_count",
            "numerical/rejected_steps",
            "numerical/skipped_steps",
            "numerical/legal_underflow_count",
            "numerical/empty_actor_batch",
        ),
    ),
    Series(title="Losses", keys=("loss", "policy_loss", "value_loss")),
    Series(title="Policy entropy", keys=("entropy",), unit="nats"),
    Series(title="Policy logit z-loss", keys=("logit_z_loss",), scale="log"),
    Series(
        title="KL divergence",
        keys=(
            "collection_kl",
            "reference_kl",
            "reference_forward_kl",
            "teacher_policy_kl",
        ),
        scale="log",
    ),
    Series(
        title="Teacher distillation",
        keys=(
            "teacher_policy_weight",
            "teacher_value_weight",
            "teacher_value_loss",
        ),
    ),
    Series(
        title="Gradient norm",
        keys=("numerical/gradient_norm_before", "numerical/gradient_norm_after"),
        unit="L2",
    ),
    Series(
        title="Relative parameter change",
        keys=("numerical/parameter_relative_delta",),
        scale="log",
    ),
    Series(
        title="Max module relative parameter change",
        keys=("numerical/module_parameter_relative_delta_max",),
        scale="log",
    ),
    # Rows the update kept of those collected (Ataraxos-style filtering).
    Series(title="Retained rows", keys=("retained", "rows"), unit="rows"),
    Series(
        title="Main-1 pass with castable spell",
        keys=("cast_timing/main1/advantage_mean", "cast_timing/main1/retention_rate"),
    ),
    Series(title="Actor advantage magnitude", keys=("actor_advantage_abs_mean",)),
    Series(title="Clipped steps", keys=("numerical/clip_fraction",), unit="fraction"),
    Series(
        title="Behavior log-ratio",
        keys=(
            "numerical/behavior_log_ratio_abs_max",
            "numerical/behavior_log_ratio_abs_p99",
            "numerical/behavior_log_ratio_abs_mean",
            "numerical/behavior_log_ratio_selected_abs_max",
        ),
        unit="nats",
        scale="log",
    ),
    Series(
        title="Attack and block log-odds",
        keys=("combat/attack/gap", "combat/block/gap"),
        unit="log-odds",
    ),
    Series(
        title="Saturated combat decisions",
        keys=("combat/attack/saturated", "combat/block/saturated"),
        unit="fraction",
    ),
    # Absent without a deck schedule.
    *(
        Series(
            title=f"Cohort {metric.replace('_', ' ')}",
            keys=tuple(f"cohort/{cohort}/{metric}" for cohort in COHORTS),
        )
        for metric in ("value_loss", "policy_loss", "entropy", "collection_kl")
    ),
    # Schedule hyperparameters stay logged without hijacking the card headline chart.
    Series(title="Learning rate", keys=("learning_rate",)),
    Series(title="Policy damping", keys=("tau",)),
    *MODULE_NORMS,
)


def self_play_report(*, other_metrics: bool = False) -> Report:
    return Report(perf=PERF, ml=ML, other_metrics=other_metrics)
