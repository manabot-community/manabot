"""One shared opening for compact and audited search measurements."""

from cProfile import Profile
from pathlib import Path

from manabot.backends.torch.checkpoint import BACKEND
from manabot.infra.identity import file_sha256
from manabot.sim.search.local_update import LocalUpdateTeacher
from manabot.sim.search.local_update_receipt import LocalSearchConfig
from scripts.bench_local_update import (
    _bench_match,
    _initialized_checkpoint,
    compare_arm,
    measure_network,
    opening_position,
    profile_costs,
)


@BACKEND.runtime.scoped(1, "float32", "cpu")
def test_benchmark_profiles_root_and_frontiers_without_changing_evidence(
    tmp_path: Path,
) -> None:
    match = _bench_match()
    checkpoint = _initialized_checkpoint(tmp_path / "initialized.safetensors", match)
    teacher = LocalUpdateTeacher(
        checkpoint,
        file_sha256(checkpoint),
        LocalSearchConfig(depth=2, worlds=1, decision_seconds=30),
        backend=BACKEND,
    )
    engine, history = opening_position(match, 42)
    with measure_network(teacher.agent) as network:
        compact = teacher.search(engine, history, seed=17)
    assert network.calls == 1 + teacher.config.depth
    teacher.config = teacher.config.model_copy(update={"rollout_evidence": "full"})
    with Profile() as profile:
        full = teacher.search(engine, history, seed=17)
    costs = profile_costs(profile)
    assert costs["model/encode_nodes"].calls == network.calls
    assert costs["model/readout"].calls == network.calls
    compare_arm(compact, full)
    assert network.calls == 1 + teacher.config.depth
