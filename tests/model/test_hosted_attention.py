"""Keep the hosted incident's card-rules attention on bounded CPU inputs."""

import json
from pathlib import Path

import torch
from torch.nn import functional as F

from manabot.backends.torch.policy import Policy
from manabot.backends.torch.runtime import scoped
from manabot.policy.rows import PolicySpace
import managym
from managym.decision import DecisionFrame

DECKS = Path(__file__).parents[1] / "fixtures" / "hosted-oom-decks.json"


def test_open_tla_deal_bounds_cpu_card_rules_attention(monkeypatch) -> None:
    # Replay the two recorded keeps. On reconnect the first live decision
    # was the bot's first main phase, with an empty card-rules cache.
    players = [
        managym.PlayerConfig(**player, world=managym.WORLD_SETUP)
        for player in json.loads(DECKS.read_text())
    ]
    env = managym.Env(seed=0x1882A535, decision_memory=True)
    env.reset(managym.GameSetup(players, decklists="open"))
    for seat in (0, 1):
        frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
        assert frame.actor == seat
        keep = next(offer for offer in frame.offers if offer["label"] == "Keep hand")
        env.step(keep["id"])
    frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
    assert frame.actor == 0
    assert len(frame.offers) == 3

    rows = PolicySpace(complete_offers=True).encode(env)
    lengths = []
    original_attention = F.scaled_dot_product_attention

    def check_attention(q, k, v, *args, **kwargs):
        # Fail before dispatch if Torch could pad every program to the longest.
        assert not q.is_nested, "CPU attention must receive one program at a time"
        assert q.ndim == 4 and q.shape[0] == 1
        lengths.append(q.shape[-2])
        return original_attention(q, k, v, *args, **kwargs)

    monkeypatch.setattr(F, "scaled_dot_product_attention", check_attention)
    with scoped(1, "float32", "cpu"):
        policy = Policy(32, 4, depth=1, program_depth=1).eval()
        logits, values = policy.open_inference().predict_rows(rows)
    assert max(lengths) >= 800
    assert torch.isfinite(logits[0, : len(frame.offers)]).all()
    assert torch.isfinite(values).all()
