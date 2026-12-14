"""Warm starts load published policy weights with a fresh optimizer."""

from dataclasses import replace
from pathlib import Path

import pytest
import torch

from manabot.backends.torch.checkpoint import load_policy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.training.loops.self_play import CLOCKS, create, self_play
from tests.fixtures.training_records import recording


def test_pretrained_weights_start_with_fresh_optimizer_and_counts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = gray_ogre_self_play(horizon=1)
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "parent"))
    with recording(
        experiment="test",
        run="pretrained",
        clocks=CLOCKS,
        directory=tmp_path / "track",
    ) as run:
        published = self_play(settings, run, updates=1)
    learner, _ = create(settings.model_copy(update={"pretrained": published}), seed=198)
    saved = load_policy(published)[0].state_dict()
    for name, value in learner.agent.state_dict().items():
        torch.testing.assert_close(value, saved[name], rtol=0, atol=0)
    assert not learner.optimizer.state
    changed = settings.model_copy(
        update={
            "policy": replace(settings.policy, depth=settings.policy.depth + 1),
            "pretrained": published,
        }
    )
    with pytest.raises(ValueError, match="differ from the requested fork.*depth"):
        create(changed, seed=198)
