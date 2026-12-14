"""Load synchronous host forwards for registered checkpoint seats."""

from etude.checkpoints import CheckpointRef

from manabot.backends.inference import (
    EVAL_DEVICES as EVAL_DEVICES,
    EvalTarget as EvalTarget,
    bf16_supported as bf16_supported,
    clear_backend_cache as clear_backend_cache,
    cuda_total_memory_bytes as cuda_total_memory_bytes,
    device_available as device_available,
    load_evaluator,
    mlx_available as mlx_available,
    recommended_eval_precision as recommended_eval_precision,
    resolve_eval_precision as resolve_eval_precision,
    select_device as select_device,
    validate_eval_precision as validate_eval_precision,
)
from manabot.infra.profiler import ForwardMetrics, Profiler
from manabot.policy.inference import Evaluator
from manabot.sim.registration import EvalPrecision


def peak_cuda_reserved_bytes(device: EvalTarget) -> int | None:
    if device != "cuda":
        return None
    from manabot.backends.torch.runtime import vram_peak_bytes

    return vram_peak_bytes(device)


def load_with_precision(
    checkpoint: CheckpointRef,
    precision: EvalPrecision,
    *,
    device: EvalTarget | None = None,
    profiler: Profiler | None = None,
    metrics: ForwardMetrics | None = None,
) -> Evaluator:
    return load_evaluator(
        checkpoint.path,
        precision,
        device=select_device(device),
        profiler=profiler,
        metrics=metrics,
    )
