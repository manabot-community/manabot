"""Record and replay complete games with immutable policy fixtures."""

import argparse
import json
from pathlib import Path
import subprocess

import numpy as np
from pydantic import BaseModel
import torch

from manabot.backends.inference import load_evaluator
from manabot.infra.files import atomic_json
from manabot.infra.identity import canonical_sha256, file_sha256
import managym
from managym.search import policy_probabilities

ROOT = Path(__file__).resolve().parents[1]
PILOT = ROOT / "tests/fixtures/pinned_pilot/v04/pilot.safetensors"
RECORD = 'uv run python scripts/pinned_pilot.py record --reason "<why>"'


class Decision(BaseModel):
    offers: str
    action: int
    probabilities: list[float]
    value: float


class Game(BaseModel):
    seed: int
    decks: tuple[dict[str, int], dict[str, int]]
    decisions: list[Decision]
    winner: int | None


class Recording(BaseModel):
    checkpoint_sha256: str
    revision: str
    reason: str
    game: Game


def play(
    path: Path,
    seed: int,
    decks: tuple[dict[str, int], dict[str, int]],
    replay: Game | None = None,
) -> Game:
    """Follow the recorded indices only while their ordered legal offers match."""
    try:
        pilot = load_evaluator(path, device="cpu")
    except ValueError as exc:
        raise ValueError(f"the loader refused {path.name}: {exc}") from exc
    space = pilot.policy.observation_space
    env = managym.Env(seed=seed)
    obs, _ = env.reset(
        [managym.PlayerConfig(str(i), deck) for i, deck in enumerate(decks)]
    )
    rng = np.random.default_rng(seed)
    decisions: list[Decision] = []
    while True:
        index = len(decisions)
        action_space = json.loads(obs.toJSON())["action_space"]
        for offer in action_space["actions"]:
            offer.pop("description", None)
        offers = canonical_sha256(
            [obs.agent.player_index, obs.action_space.focus, action_space]
        )
        rows = space.encode(env)
        logits, values = pilot.forward(pilot.prepare(rows))
        (probs,) = policy_probabilities(logits, [env.action_count()])
        if replay is not None:
            if (
                index >= len(replay.decisions)
                or offers != replay.decisions[index].offers
            ):
                raise AssertionError(
                    f"decision {index}: the legal actions changed. {RECORD}"
                )
            action = replay.decisions[index].action
        else:
            action = int(rng.choice(len(probs), p=probs))
        decisions.append(
            Decision(
                offers=offers,
                action=action,
                probabilities=probs.tolist(),
                value=float(values[0]),
            )
        )
        obs, _, terminated, truncated, _ = env.step(action)
        if truncated:
            raise AssertionError(f"game truncated at decision {index}")
        if terminated:
            break
    return Game(
        seed=seed,
        decks=decks,
        decisions=decisions,
        winner=env.winner_index(),
    )


def verify(path: Path, recording: Recording) -> None:
    if file_sha256(path) != recording.checkpoint_sha256:
        raise AssertionError(f"checkpoint bytes differ for {path}")
    expected = recording.game
    current = play(path, expected.seed, expected.decks, expected)
    if (
        len(current.decisions) != len(expected.decisions)
        or current.winner != expected.winner
    ):
        raise AssertionError(
            f"game ended differently after {len(current.decisions)} decisions. {RECORD}"
        )
    for index, (old, new) in enumerate(
        zip(expected.decisions, current.decisions, strict=True)
    ):
        before, after = np.asarray(old.probabilities), np.asarray(new.probabilities)
        rank_before = np.count_nonzero(before > before[old.action])
        rank_after = np.count_nonzero(after > after[old.action])
        if (
            not np.allclose(before, after, atol=1e-5, rtol=0)
            or not np.isclose(old.value, new.value, atol=1e-5, rtol=0)
            or rank_before != rank_after
        ):
            raise AssertionError(
                f"the game replays; policy changed at decision {index} "
                f"(maximum probability difference {np.max(np.abs(before - after)):.3g}, "
                f"value {old.value:.6g} -> {new.value:.6g}, "
                f"chosen-action rank {rank_before + 1} -> {rank_after + 1}). {RECORD}"
            )


def record(reason: str) -> None:
    if not reason.strip():
        raise ValueError("recording a change requires a nonempty reason")
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    target = PILOT.with_name("game.json")
    previous = Recording.model_validate_json(target.read_bytes())
    digest = file_sha256(PILOT)
    if digest != previous.checkpoint_sha256:
        raise ValueError("record cannot replace the pinned weights")
    recording = Recording(
        checkpoint_sha256=digest,
        revision=revision,
        reason=reason,
        game=play(PILOT, previous.game.seed, previous.game.decks),
    )
    atomic_json(target, recording.model_dump(mode="json"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("record").add_argument("--reason", required=True)
    arguments = parser.parse_args()
    torch.set_num_threads(1)
    record(arguments.reason)
