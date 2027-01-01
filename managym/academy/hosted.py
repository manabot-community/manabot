"""One hosted decision clock, including contention for the shared evaluator."""

from concurrent.futures import Future, ThreadPoolExecutor, wait
from threading import BoundedSemaphore
from time import perf_counter
from typing import Literal

import managym
from managym.bots import BotDecision, choose_bot, passive_policy
from managym.policy import PolicyRunner
from managym.search import SearchConfig, SearchError, _search_decision_stages

HostedMode = Literal["neural", "neural_search"]
HOSTED_SEARCH = SearchConfig(worlds=4, depth=1, decision_seconds=2)

# Run one hosted Play job at a time, including native rollout preparation.
# A late forward keeps its slot until it returns, so timeouts cannot pile up work.
_WORKER = ThreadPoolExecutor(max_workers=1, thread_name_prefix="hosted-play")
_SLOT = BoundedSemaphore(1)
_ROLLOUT_BATCH_SIZE = 4


class HostedOpponent:
    """Only the worker touches a busy session, even after a move times out."""

    def __init__(self, runner: PolicyRunner, seed: int) -> None:
        self.runner = runner
        self.seat = runner.seat
        self.search = runner.search
        self.seed = seed
        self.calls = 0
        self.last_decision: BotDecision | None = None
        self.fallback: Literal["neural", "pass_or_first"] | None = None
        self._pending: Future[BotDecision | None] | None = None
        self._observations: list[managym.Observation] = []

    def observe(self, obs: managym.Observation) -> None:
        # Keep the session's observe/choose/close order without holding up
        # authority commits while a late forward drains.
        if self._pending is not None and not self._pending.done():
            self._observations.append(obs)
            return
        self._pending = None
        self._flush()
        self.runner.observe(obs)

    def _flush(self) -> None:
        observations, self._observations = self._observations, []
        for obs in observations:
            self.runner.observe(obs)

    def close(self) -> None:
        def finish(_: object) -> None:
            try:
                self._flush()
            finally:
                self.runner.close()

        pending, self._pending = self._pending, None
        if pending is None:
            finish(None)
        else:
            pending.add_done_callback(finish)

    def __call__(self, env: managym.Env, obs: managym.Observation) -> int:
        started = perf_counter()
        deadline = started + HOSTED_SEARCH.decision_seconds
        self.fallback = None
        self.last_decision = None
        root: Future[BotDecision] = Future()
        job = self._submit(env, obs, started, deadline, root)
        if job is not None:
            done, _ = wait([job], timeout=max(0, deadline - perf_counter()))
            if done:
                self._pending = None
                self.last_decision = job.result()
            else:
                job.cancel()
        if self.last_decision is None:
            if root.done():
                self.last_decision = root.result()
                self.fallback = "neural"
            else:
                self.last_decision = choose_bot(passive_policy, env, obs)
                self.fallback = "pass_or_first"
        self.calls += 1
        return self.last_decision.action

    def _submit(
        self,
        env: managym.Env,
        obs: managym.Observation,
        started: float,
        deadline: float,
        root: Future[BotDecision],
    ) -> Future[BotDecision | None] | None:
        if self._pending is not None:
            _, busy = wait([self._pending], timeout=max(0, deadline - perf_counter()))
            if busy:
                return None
            self._pending = None
        if not _SLOT.acquire(timeout=max(0, deadline - perf_counter())):
            return None
        try:
            self._flush()
            seed = (self.seed * 1_000_003 + self.calls + 1) % 2**63
            self._pending = _WORKER.submit(
                self._propose, env.clone_env(), obs, seed, started, deadline, root
            )
        except BaseException:
            _SLOT.release()
            raise
        self._pending.add_done_callback(lambda _: _SLOT.release())
        return self._pending

    def _propose(
        self,
        env: managym.Env,
        obs: managym.Observation,
        seed: int,
        started: float,
        deadline: float,
        root: Future[BotDecision],
    ) -> BotDecision | None:
        if perf_counter() >= deadline:
            return None
        try:
            neural = self.runner._propose(env, obs, search=None)
            if perf_counter() >= deadline:
                return None
            if self.search is None:
                return neural
            root.set_result(neural)
            return next(
                _search_decision_stages(
                    self.runner,
                    env,
                    obs,
                    self.search,
                    seed=seed,
                    probe_worlds=4,
                    threads=2,
                    started=started,
                    deadline=min(deadline, started + self.search.decision_seconds),
                    neural=neural,
                    max_branches=_ROLLOUT_BATCH_SIZE,
                )
            )
        except SearchError as exc:
            if exc.reason != "mirror_deadline_exceeded":
                raise
            # Expected expiry must leave no traceback holding the rollout.
            return None
