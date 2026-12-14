"""Admit rollout rows once and prepare bounded host batches for either learner."""

from __future__ import annotations

from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
from typing import TYPE_CHECKING, Protocol

import numpy as np
from numpy.typing import NDArray

from manabot.policy.rows import PolicyRows

if TYPE_CHECKING:
    from manabot.policy.prepare import Prepared
    from manabot.training.rollout.actions import ActionRows
    from manabot.training.rollout.collection import RolloutBatch


class RowPolicy(Protocol):
    def check_observation(self, rows: PolicyRows) -> None: ...
    def prepare(
        self,
        rows: PolicyRows,
        *,
        inference: bool = False,
        allow_empty_actions: bool = False,
    ) -> Prepared[np.ndarray]: ...
    def prepare_admitted(self, rows: PolicyRows) -> Prepared[np.ndarray]: ...


class AdmittedRows:
    """Only rows validated for this policy may be prepared for a learner.

    Rows may change before admission and must remain immutable across epochs.
    """

    def __init__(self, agent: RowPolicy, batch: RolloutBatch) -> None:
        self.agent = agent
        self.batch = batch
        self._admitted = np.zeros(batch.actions.size, dtype=bool)

    def admit_rows(self, indexes: NDArray[np.int64], chunk_rows: int) -> None:
        pending = np.unique(indexes[~self._admitted[indexes]])
        for start in range(0, len(pending), chunk_rows):
            chunk = pending[start : start + chunk_rows]
            self.agent.check_observation(self.batch.observation_selection.select(chunk))
            self._admitted[chunk] = True

    def prepare_rows(
        self, indexes: NDArray[np.int64]
    ) -> tuple[Prepared[np.ndarray], ActionRows]:
        if not self._admitted[indexes].all():
            raise ValueError("rollout rows were not admitted")
        rows = self.batch.observations(indexes)
        return self.agent.prepare_admitted(rows.observation), rows

    @contextmanager
    def prefetch_minibatches(
        self, order: NDArray[np.int64], size: int
    ) -> Iterator[Iterator[tuple[NDArray[np.int64], Prepared[np.ndarray], ActionRows]]]:
        """Prepare learner rows one batch ahead, independent of autograd mode.

        Only immutable host input is read on the worker. Transfers and all
        model/optimizer work stay on the caller's device stream. At most two
        host minibatches are live; exiting joins the worker even on failure.
        """
        if size < 1:
            raise ValueError("minibatch size must be positive")
        with ThreadPoolExecutor(
            max_workers=1, thread_name_prefix="ppo-prepare"
        ) as worker:

            def batches() -> Iterator[
                tuple[NDArray[np.int64], Prepared[np.ndarray], ActionRows]
            ]:
                if not len(order):
                    return
                pending = worker.submit(self.prepare_rows, order[:size])
                for start in range(0, len(order), size):
                    stop = start + size
                    ready = pending
                    if stop < len(order):
                        pending = worker.submit(
                            self.prepare_rows, order[stop : stop + size]
                        )
                    prepared, rows = ready.result()
                    yield order[start:stop], prepared, rows
                    del ready, prepared, rows

            with closing(batches()) as prepared_batches:
                yield prepared_batches

    def bootstrap_inputs(self, size: int) -> Iterator[Prepared[np.ndarray]]:
        if size < 1:
            raise ValueError("bootstrap rows must be positive")
        count = len(self.batch.next_done)
        for start in range(0, count, size):
            indexes = slice(start, start + size)
            chunk = self.batch.next_obs.select(indexes)
            yield self.agent.prepare(chunk, inference=True, allow_empty_actions=True)
