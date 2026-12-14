"""Unequal two-seat games for hand-calculated credit and packing checks."""

import numpy as np

from manabot.env.match import Match
from manabot.policy.rows import PackedInputs, PolicyRows, PolicySpace, ReadFailure
from manabot.training.rollout.collection import Collector
import managym
from managym import SlotLoad
from managym._managym import _policy_input
from tests.fixtures.input_nodes import replace_packed


class ScriptedGames:
    """Two unequal games; native seat swaps leave the visible sequence fixed.

    Stream 0: A,A,B,A,B; stream 1: B,A,B. B wins. Reset can
    start a draw game. Buffers deliberately contain unrelated native rewards.
    """

    skip_trivial = True

    def __init__(
        self,
        collector: Collector,
        *,
        swapped: bool = False,
        draw: bool = False,
        truncated: bool = False,
    ) -> None:
        self.buffers = collector._buffers
        self.steps = [0, 0]
        self.sequences = [(0, 0, 1, 0, 1), (1, 0, 1)]
        self.positions = [0, 0]
        self.episodes = [0, 0]
        self.swapped = int(swapped)
        self.draw = draw
        self.truncated = truncated
        env = managym.Env(seed=0)
        env.reset(Match().to_rust())
        self.openings = {}
        for seat in (0, 1):
            assert env.current_agent_index() == seat
            for count in (1, 2):
                self.openings[seat, count] = _policy_input(env, count)
            env.step(0)

    def read_policy_rows(
        self, space: PolicySpace, slots: np.ndarray
    ) -> tuple[PolicyRows, dict[int, ReadFailure]]:
        # A native opening has two offers. Mark each position with a distinct
        # visible turn so the learner can look up independent per-row logits.
        acting = self.current_agent_indices()
        batch = PackedInputs.from_inputs(
            [
                self.openings[acting[i], 1 if self.positions[i] == 1 else 2]
                for i in slots
            ]
        )
        values = batch.values.copy()
        for index, slot in enumerate(slots):
            row = batch.row(index)
            turn = row.nodes[row.turn]
            values[turn["value_start"]] = (
                20 * self.episodes[slot] + 10 * slot + self.positions[slot]
            )
        marked = replace_packed(batch, values=values)
        return PolicyRows(
            tuple(marked.row(i) for i in range(len(slots))), space.settings.max_actions
        ), {}

    def load_slots_into_buffers(self, requests: list[SlotLoad]) -> None:
        for request in requests:
            self.positions[request.slot] = 0
            self.episodes[request.slot] += 1

    def _acting_player_clocks(self, slots: list[int]) -> list[list[int]]:
        return [[1, 0, 1] for _ in slots]

    def current_agent_indices(self) -> list[int]:
        return [
            (seats[pos] ^ self.swapped) if pos < len(seats) else -1
            for seats, pos in zip(self.sequences, self.positions, strict=True)
        ]

    def step_into_buffers(self, actions: list[int], active: list[bool]) -> None:
        self.buffers["terminated"].fill(0)
        self.buffers["truncated"].fill(0)
        self.buffers["rewards"].fill(37)  # never a source of learner credit
        for row, enabled in enumerate(active):
            if not enabled:
                continue
            assert 0 <= actions[row] < (1 if self.positions[row] == 1 else 2)
            self.steps[row] += 1
            self.positions[row] += 1
            if self.positions[row] == len(self.sequences[row]):
                self.buffers["truncated" if self.truncated else "terminated"][row] = 1

    def get_last_info(self) -> list[dict[str, int]]:
        return [
            {} if self.draw or e >= 1 else {"winner_index": 1 ^ self.swapped}
            for e in self.episodes
        ]
