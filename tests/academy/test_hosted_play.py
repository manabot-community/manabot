"""Tests for hosted online play mode, multi-user isolation, and shared policy caching."""

from __future__ import annotations

from contextlib import closing
from copy import deepcopy
from dataclasses import replace
import hashlib
import json
from pathlib import Path
import sqlite3

from fastapi.testclient import TestClient
import pytest

import managym
from managym.academy import deck_pools, server, trace as trace_store
from managym.academy.attempts import RetainedAttempt
from managym.academy.deck_pools import DeckPool, NamedDeck, set_deck_pools
from managym.academy.opponent import build_policy_registry, set_policy_registry
from managym.academy.recording import Recording
from managym.policy import (
    PolicyDecision,
    PolicyDescriptor,
    PolicySession,
    PolicyView,
)
from scripts.refresh_academy_fixtures import frame_local_ids
from tests.academy.socket_messages import play_frame, send_offer, settled_message


class _StubRecommendedPolicy:
    """Fast deterministic stub registered as the hosted default opponent."""

    def __init__(self, name: str = "Manabot · Stub Best", *, recommended: bool = True):
        self._name = name
        self._recommended = recommended

    def describe(self) -> PolicyDescriptor:
        return PolicyDescriptor(
            name=self._name,
            provider="stub",
            runner="stub/1",
            artifacts={"actor": hashlib.sha256(self._name.encode()).hexdigest()},
            alias="manabot" if self._recommended else "other",
            recommended=self._recommended,
            summary="Stub strongest bot for hosted play tests.",
        )

    def admit(self, setup: object) -> None:
        return None

    def load(self, *, seat: int, seed: int) -> PolicySession:
        class _Session:
            def observe(self, view: PolicyView) -> None:
                return None

            def choose(self, view: PolicyView) -> PolicyDecision:
                return PolicyDecision(view.choices[0], view.binding)

            def close(self) -> None:
                return None

        return _Session()


def _sample_limited_pool() -> DeckPool:
    deck_a = managym.Deck({"Mountain": 20, "Raging Goblin": 20})
    deck_b = managym.Deck({"Island": 20, "Wind Drake": 20})
    deck_c = managym.Deck({"Mountain": 20, "Gray Ogre": 20})
    return DeckPool(
        id="held-out",
        label="TLA Trophies · Held-out",
        decks=(
            NamedDeck("TLA Trophy · R · aaa", deck_a),
            NamedDeck("TLA Trophy · U · bbb", deck_b),
            NamedDeck("TLA Trophy · R · ccc", deck_c),
        ),
        default_decklists="closed",
    )


def _train_pool() -> DeckPool:
    deck_a = managym.Deck({"Mountain": 20, "Gray Ogre": 20})
    return DeckPool(
        id="train",
        label="TLA Trophies · Train",
        decks=(NamedDeck("TLA Trophy · R · ddd", deck_a),),
        default_decklists="closed",
    )


@pytest.fixture
def hosted_env(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setenv("ACADEMY_MODE", "hosted")
    monkeypatch.setattr(trace_store, "TRACES_DIR", tmp_path)
    prev_games = dict(server.LIVE_GAMES)
    server.LIVE_GAMES.clear()
    registry = build_policy_registry(
        policies={
            "manabot": _StubRecommendedPolicy("Manabot · Best", recommended=True),
            "other": _StubRecommendedPolicy("Other Bot", recommended=False),
        },
        discover=False,
    )
    set_policy_registry(registry)
    set_deck_pools([_sample_limited_pool(), _train_pool()])
    try:
        yield TestClient(server.app), registry
    finally:
        for game_id in list(server.LIVE_GAMES):
            server.evict_game(game_id, "test_cleanup")
        server.LIVE_GAMES.update(prev_games)
        set_policy_registry(None)
        set_deck_pools(None)


def test_hosted_sample_excludes_training_splits(hosted_env) -> None:
    client, _ = hosted_env
    set_deck_pools(
        [
            _sample_limited_pool(),
            _train_pool(),
            DeckPool(id="tdm-train", label="Train", decks=_train_pool().decks),
        ]
    )
    for pool_id in ("train", "tdm-train"):
        assert client.get(f"/api/deck-pools/{pool_id}/sample").status_code == 404

    response = client.get("/api/deck-pools/held-out/sample?colors=U")
    assert response.status_code == 200
    sample = response.json()
    assert sample["name"] == "TLA Trophy · U · bbb"
    assert sample["source"] == "20 Island\n20 Wind Drake\n"
    assert sample["sideboard"] == []
    assert sample["main"][1]["is_creature"]
    assert sample["main"][1]["mana_value"] == 3


def test_hosted_mode_gates_local_and_global_endpoints(hosted_env) -> None:
    client, _ = hosted_env

    assert client.get("/healthz").status_code == 200
    assert client.get("/healthz").text == "ok"

    mode = client.get("/api/mode")
    assert mode.status_code == 200
    assert mode.json()["mode"] == "hosted"

    # Global history listing is disabled so players cannot see or hijack others' games.
    assert client.get("/api/traces").status_code == 403
    assert client.get("/api/pitfight/catalog").status_code == 403
    assert client.post("/api/pitfight/validate", json={}).status_code == 403
    assert client.post("/api/watch/setups/abc", json={}).status_code == 403
    assert client.post("/api/watch/fake/step", json={"revision": 0}).status_code == 403
    assert client.post("/api/watch/import", json={}).status_code == 403
    assert (
        client.post("/api/watch/import/arena-log", json={"log": ""}).status_code == 403
    )
    assert (
        client.post(
            "/api/decklists/inspect", json={"source": "20 Mountain\n4 Lightning Bolt\n"}
        ).status_code
        == 200
    )
    assert client.get("/api/coverage").status_code == 200
    assert (
        client.post("/api/ask/17lands", json={"url": "https://17lands.com"}).status_code
        == 403
    )
    assert (
        client.post("/api/traces/fake/ask", json={"position": "after:0"}).status_code
        == 403
    )
    assert (
        client.post(
            "/api/traces/fake/ask/line", json={"position": "after:0"}
        ).status_code
        == 403
    )
    # Unknown or unfinished games cannot be analysed in hosted mode.
    assert (
        client.post("/api/traces/fake/analyses", json={"policy": "manabot"}).status_code
        == 404
    )

    opponents = client.get("/api/opponents").json()
    assert len(opponents["opponents"]) == 1
    assert opponents["opponents"][0]["recommended"] is True
    assert opponents["builtins"] == []
    assert opponents["watch_players"] == []

    pools = client.get("/api/deck-pools").json()["pools"]
    assert [pool["key"] for pool in pools] == ["pool:held-out"]
    assert pools[0]["default_decklists"] == "open"


def test_hosted_play_enforces_random_limited_decks_and_default_bot(hosted_env) -> None:
    client, registry = hosted_env
    best_id = registry.descriptor("manabot").id

    with client.websocket_connect("/ws/play") as ws:
        # Even if a client asks for random bot + closed decklists + named decks,
        # hosted mode forces the held-out limited pool, open decklists, and default bot.
        ws.send_json(
            {
                "type": "new_game",
                "config": {
                    "villain_type": "random",
                    "hero_deck": "interactive",
                    "villain_deck": "interactive",
                    "decklists": "closed",
                    "human_seat": 0,
                },
            }
        )
        msg = settled_message(ws)
        assert msg["type"] in ("observation", "game_over")
        game_id = msg["game"]
        assert msg["opponent"]["sha256"] == best_id
        assert msg["setup"]["decklists"] == "open"
        assert msg["setup"]["hosted_mode"] == "neural"
        assert msg["setup"]["mana_floats"] == "usable"
        game = server.LIVE_GAMES[game_id].game
        assert game.trace.config.to_rust().mana_floats == ("usable", "off")
        assert msg["mirror"] is None
        assert msg["setup"]["hero_deck_pool"] == "pool:held-out"
        assert msg["setup"]["villain_deck_pool"] == "pool:held-out"

        # Custom deck import + mirror match works in hosted mode too.
        ws.send_json(
            {
                "type": "new_game",
                "config": {
                    "deck_import": {
                        "hero": {
                            "source": "20 Mountain\n20 Raging Goblin\n",
                            "filename": "burn.txt",
                            "name": "Red Mirror",
                        }
                    },
                    "villain_deck": "mirror",
                    "human_seat": 0,
                },
            }
        )
        mirror_msg = settled_message(ws)
        assert mirror_msg["type"] in ("observation", "game_over")
        assert mirror_msg["opponent"]["sha256"] == best_id

        # Train pools are rejected in hosted mode.
        ws.send_json(
            {
                "type": "new_game",
                "config": {"hero_deck": "pool:train", "villain_deck": "pool:held-out"},
            }
        )
        train_err = ws.receive_json()
        assert train_err["type"] == "error"

        # Disallowed hosted options are rejected cleanly.
        ws.send_json(
            {
                "type": "new_game",
                "config": {"mirror": {"rollouts": 16, "worlds": 2, "depth": 2}},
            }
        )
        err = ws.receive_json()
        assert err["type"] == "error"
        assert "hosted_unsupported" in err["message"]

        ws.send_json({"type": "show_analysis", "shown": True})
        err2 = ws.receive_json()
        assert err2["type"] == "error"
        assert "analysis_disabled_in_hosted_mode" in err2["message"]

        # Rematch / deal new decks still works cleanly in hosted mode.
        ws.send_json(
            {
                "type": "rematch",
                "game": game_id,
                "intent": "rematch",
                "config": {
                    "hero_deck": "pool:held-out",
                    "villain_deck": "pool:held-out",
                    "seed": None,
                },
            }
        )
        rematch = settled_message(ws)
        assert rematch["type"] in ("observation", "game_over")
        assert rematch["game"] != game_id
        assert rematch["opponent"]["sha256"] == best_id
        assert rematch["setup"]["decklists"] == "open"

    # The player who knows their own game UUID can still open its Replay recording.
    # Unfinished games withhold analysis in hosted mode until completed.
    rec = client.get(f"/api/traces/{game_id}/recording")
    assert rec.status_code == 200
    assert rec.json()["hosted_mode"] == "neural"
    assert rec.json()["decklists"] == "open"
    pol = client.get(f"/api/traces/{game_id}/analyses/policies")
    assert pol.status_code == 200
    assert pol.json()["policies"] == []
    unfinished_analysis = client.post(
        f"/api/traces/{game_id}/analyses", json={"policy": best_id}
    )
    assert unfinished_analysis.status_code == 403

    # Once completed, hosted mode unlocks post-game review for the default bot only.
    import sqlite3

    with sqlite3.connect(trace_store.TRACES_DIR / "play.sqlite") as conn:
        conn.execute(
            "UPDATE attempts SET status = 'completed', ending_reason = 'game_over' WHERE id = ?",
            (game_id,),
        )
    pol_done = client.get(f"/api/traces/{game_id}/analyses/policies")
    assert pol_done.status_code == 200
    assert [p["sha256"] for p in pol_done.json()["policies"]] == [best_id]
    assert pol_done.json()["default"] == best_id
    other_id = registry.descriptor("other").id
    assert (
        client.post(
            f"/api/traces/{game_id}/analyses", json={"policy": other_id}
        ).status_code
        == 403
    )


def _start(ws, **config):
    ws.send_json({"type": "new_game", "config": config})
    return settled_message(ws)


def test_hosted_priority_tap_funds_a_spell(hosted_env) -> None:
    client, _ = hosted_env
    with client.websocket_connect("/ws/play") as ws:
        message = _start(
            ws,
            human_seat=0,
            mana_floats="off",
            mana_payment="auto",
            deck_import={
                "hero": {"source": "4 Island\n4 Consider\n", "filename": "islands.txt"}
            },
            villain_deck="pool:held-out?colors=U",
        )
        # Any seven cards from this library include both an Island and Consider.
        for label in (
            "Keep hand",
            "Play Island",
            "Tap Island for {U}",
            "Cast Consider",
        ):
            frame = play_frame(message)
            if label == "Cast Consider":
                assert frame["projection"]["agent"]["mana"][1] == 1
            offer = next(o for o in frame["offers"] if o["label"] == label)
            send_offer(ws, message, offer["id"])
            message = settled_message(ws)
        after = play_frame(message)
        assert not any(after["projection"]["agent"]["mana"])
        assert after["action_space"] != "PAY_OR_NOT"


def test_hosted_tracker_shows_open_list_but_review_export_waits_for_game_over(
    hosted_env,
) -> None:
    client, _ = hosted_env
    with client.websocket_connect("/ws/play") as ws:
        # A short library ends the game naturally with the person on the draw.
        message = _start(
            ws,
            human_seat=1,
            villain_deck="pool:held-out?colors=U",
            deck_import={
                "hero": {
                    "name": "Lands",
                    "filename": "private.txt",
                    "source": "5 Plains\n4 Forest\nSideboard\n2 Mountain\n",
                }
            },
        )
        assert message["setup"]["decklists"] == "open"
        game = server.LIVE_GAMES[message["game"]].game
        assert game.trace.config.to_rust().mana_floats == ("off", "usable")
        view = play_frame(message)["projection"]
        opponent = view["opponent"]
        assert not opponent["hand"]
        assert {
            view["definition_names"][key]: count
            for key, count in opponent["main_counts"].items()
        } == {"Island": 20, "Wind Drake": 20}
        url = f"/api/traces/{message['game']}/decklists"
        active = client.get(url)
        assert active.status_code == 403
        assert active.json() == {"detail": "decklists_require_completed_game"}

        for _ in range(30):
            frame = play_frame(message)
            if frame["status"] == "game_over":
                break
            send_offer(ws, message, frame["offers"][0]["id"])
            message = settled_message(ws)
        assert play_frame(message)["status"] == "game_over"

    completed = client.get(url)
    assert completed.status_code == 200
    assert completed.json()["seats"] == [
        {
            "name": "TLA Trophy · U · bbb",
            "main": [
                {"count": 20, "name": "Island"},
                {"count": 20, "name": "Wind Drake"},
            ],
            "sideboard": [],
            "source": "20 Island\n20 Wind Drake\n",
        },
        {
            "name": "Lands",
            "main": [{"count": 4, "name": "Forest"}, {"count": 5, "name": "Plains"}],
            "sideboard": [{"count": 2, "name": "Mountain"}],
            "source": "4 Forest\n5 Plains\nSideboard\n2 Mountain\n",
        },
    ]


def test_hosted_play_on_requires_a_completed_game(hosted_env) -> None:
    client, _ = hosted_env
    with client.websocket_connect("/ws/play") as ws:
        active = _start(ws, human_seat=0)["game"]
        for trace_id in (active, "missing"):
            reply = _start(ws, played_from={"trace_id": trace_id, "event": 0})
            assert reply["type"] == "error"
            assert "played_from_unavailable" in reply["message"]
        assert list(server.LIVE_GAMES) == [active]


def test_sample_review_and_hosted_play_on(hosted_env, monkeypatch) -> None:
    client, registry = hosted_env
    monkeypatch.setenv("ACADEMY_HOSTED_MAX_GAMES", "1")
    sample = client.get("/api/sample-review").json()
    trace_id = sample["trace_id"]
    assert trace_id and not server.LIVE_GAMES
    recording = client.get(f"/api/traces/{trace_id}/recording").json()
    assert recording["status"] == "completed"
    assert recording["starting_human_seat"] == 1 and recording["winner"] == 0
    bot, human = recording["players"]
    assert bot["kind"] == "bot" and bot["deck"] == "TLA Trophy · UR · 10aa3ce6"
    assert human["kind"] == "human" and human["deck"] == "TLA Trophy · BRG · 8d284f07"
    assert human["name"] == "You" and human["player_id"] == "human:local"
    choices = [p for p in recording["positions"] if p["kind"] == "choice"]
    decision = next(p for p in choices if p["event"] == 71)
    assert (
        decision["label"]
        == "Activate Omashu City: {4}, {T}, Sacrifice this: Draw a card"
    )
    assert decision["event"] > 0
    position = client.get(f"/api/traces/{trace_id}/positions/{decision['key']}").json()
    source = {"trace_id": trace_id, "event": decision["event"]}
    with client.websocket_connect("/ws/play") as ws:
        reply = _start(
            ws, played_from=source, decklists="open", villain_type="passive", seed=42
        )
        assert reply["type"] == "observation", reply.get("message")
        assert reply["game"] != trace_id
        assert reply["opponent"]["sha256"] == registry.descriptor("manabot").id
        assert reply["setup"]["decklists"] == recording["decklists"] == "closed"
        assert reply["setup"]["mana_floats"] == "off"
        assert reply["setup"]["villain_deck"] == "pool:held-out"
        assert "deck_import" not in reply["setup"]
        # The frozen sample and the live game can use different catalog IDs.
        frame = frame_local_ids(reply["recovery"]["frame"])
        recorded = frame_local_ids(position["decision"]["frame"])
        assert frame["offers"] == recorded["offers"]
        assert frame["projection"] == recorded["projection"]
        with client.websocket_connect("/ws/play") as second:
            assert "server_busy" in _start(second, played_from=source)["message"]

    monkeypatch.setenv("ACADEMY_MODE", "full")
    assert client.get("/api/sample-review").json() == sample


def test_review_upgrades_source_only_activation_on_verified_replay() -> None:
    sample = server._load_sample_review().recording
    original = sample.payload["events"][71]
    event = deepcopy(original)
    old = "Activate ability: Omashu City"
    event["actions"][event["action"]]["description"] = event["action_description"] = old
    offer = event["decision"]["frame"]["offers"][event["action"]]
    offer["label"] = offer["confirm_label"] = old
    trace = {**sample.payload, "events": list(sample.payload["events"])}
    trace["events"][71] = event
    attempt = RetainedAttempt(trace, json.dumps({"content_digest": "another-catalog"}))
    recording = Recording("old", trace, attempt)
    assert (
        recording.metadata(recording.by_key["choice:71"])["label"]
        == original["action_description"]
    )
    assert offer["label"] == old


def test_sample_review_replays_human_game_without_history_or_policy(
    hosted_env, monkeypatch
) -> None:
    client, _ = hosted_env
    monkeypatch.setattr(server, "policy_registry", lambda: pytest.fail("live policy"))
    trace_id = client.get("/api/sample-review").json()["trace_id"]
    path = f"/api/traces/{trace_id}"
    recording = client.get(f"{path}/recording").json()
    assert recording["status"] == "completed" and not recording["resumable"]
    assert recording["revision"] == 155
    latest = client.get(f"{path}/positions/latest").json()
    assert latest["views_stopped"] is None and latest["can_reveal"]
    numbers = client.get(f"{path}/numbers").json()["numbers"]
    assert numbers["complete"] and numbers["turns"] == 19
    assert len(client.get(f"{path}/decklists").json()["seats"]) == 2
    policies = client.get(f"{path}/analyses/policies").json()
    assert policies["policies"] == [] and policies["default"] is None
    [analysis] = client.get(f"{path}/analyses").json()["analyses"]
    assert analysis["status"] == "complete" and analysis["seat"] == 1
    # The production opponent and local analyser can have different CPU runners.
    policy = analysis["policy"]
    opponent = recording["opponent_checkpoint"]["policy"]
    assert policy["artifacts"]["actor"] == opponent["artifacts"]["actor"]
    assert policy["config"]["hosted_id"] == "w256l12-p6.2026-12-15@u3556-ema"
    assert policy["config"] == opponent["config"]
    decisions = analysis["decisions"]
    assert len(decisions) == analysis["total"] == 45
    assert [d["event"] for d in decisions] == policies["events"]
    line_path = f"{path}/analyses/{analysis['id']}/line"
    for decision in decisions:
        event = decision["event"]
        line = client.post(line_path, json={"event": event}).json()
        probabilities = decision["annotation"]["probabilities"]
        assert decision["annotation"]["value"] is not None
        assert len(decision["after"]) == len(probabilities)
        assert line["event"] == event and line["steps"]
        assert line["offer"] == probabilities.index(max(probabilities))
    assert client.post(line_path, json={"event": -1}).status_code == 404
    assert (
        client.post(f"{path}/analyses/other/line", json={"event": 0}).status_code == 404
    )
    response = client.post(
        f"{path}/analyses", json={"policy": analysis["policy"]["id"]}
    )
    assert response.status_code == 403
    assert not (trace_store.TRACES_DIR / "play.sqlite").exists()
    assert not server.LIVE_GAMES

    monkeypatch.setenv("ACADEMY_MODE", "ask")
    assert client.get("/api/sample-review").json() == {"trace_id": None}
    assert client.get(f"{path}/recording").status_code == 404


def test_hosted_play_enforces_active_game_cap(
    hosted_env, monkeypatch: pytest.MonkeyPatch
) -> None:
    client, _ = hosted_env
    monkeypatch.setenv("ACADEMY_HOSTED_MAX_GAMES", "1")

    with client.websocket_connect("/ws/play") as ws1:
        msg = _start(ws1)
        assert msg["type"] in ("observation", "game_over")

        with client.websocket_connect("/ws/play") as ws2:
            err = _start(ws2)
            assert err["type"] == "error"
            assert "server_busy" in err["message"]


def test_hosted_policy_shares_cached_evaluator_across_sessions(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from manabot.env.decision_settings import DecisionSettings
    from manabot.sim.policy_provider import (
        BaselineSession,
        HostedPolicy,
        clear_hosted_evaluator_cache,
    )
    from tests.fixtures.tiny_policy import save_tiny_policy

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "cpu")
    monkeypatch.setenv("MANABOT_CACHE_DIR", str(tmp_path))
    clear_hosted_evaluator_cache()
    try:
        ckpt_path = tmp_path / "policy.safetensors"
        save_tiny_policy(ckpt_path, DecisionSettings(), width=16)
        data = ckpt_path.read_bytes()
        sha = hashlib.sha256(data).hexdigest()
        cache_file = tmp_path / "sha256" / f"{sha}.safetensors"
        cache_file.parent.mkdir(parents=True, exist_ok=True)
        cache_file.write_bytes(data)

        policy = HostedPolicy(
            entry={
                "id": "stub-hosted",
                "name": "Manabot · Stub",
                "url": "https://policies.manabot.gg/unused.safetensors",
                "sha256": sha,
                "size_bytes": len(data),
            },
            is_default=True,
        )
        s1 = policy.load(seat=0, seed=1)
        s2 = policy.load(seat=1, seed=2)
        assert isinstance(s1, BaselineSession)
        assert isinstance(s2, BaselineSession)
        assert s1.evaluator is not None
        assert s1.evaluator is s2.evaluator
        assert s1._eval_lock is not None
        assert s1._eval_lock is s2._eval_lock
        assert s1._rng is not s2._rng

        # Closing s1 leaves s2's shared evaluator intact and usable.
        s1.close()
        assert s1.evaluator is None
        assert s2.evaluator is not None

        env = managym.Env(seed=7, skip_trivial=True)
        env.reset(
            [
                managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
                for key in ("ur_lessons", "gw_allies")
            ]
        )
        row = s2.observation_layout().encode(env)
        logits, values = s2.evaluate(row)
        assert logits.shape[0] == 1
        assert values.shape == (1,)
        s2.close()
    finally:
        clear_hosted_evaluator_cache()


@pytest.mark.parametrize("bad", ["hard", "", None, True, {"worlds": 32}])
def test_hosted_opponent_rejects_unknown_modes(hosted_env, bad) -> None:
    client, _ = hosted_env
    with client.websocket_connect("/ws/play") as ws:
        reply = _start(ws, hosted_mode=bad)
        assert reply["type"] == "error"
        assert "hosted_unsupported" in reply["message"]
        assert not server.LIVE_GAMES


def test_hosted_resume_refuses_unknown_saved_config(hosted_env, tmp_path: Path) -> None:
    client, _ = hosted_env
    with client.websocket_connect("/ws/play") as ws:
        game_id = _start(ws)["game"]
    server.evict_game(game_id, "test_eviction")
    stored = "SELECT status, revision, trace_json FROM attempts WHERE id=?"
    with closing(sqlite3.connect(tmp_path / "play.sqlite", autocommit=True)) as db:
        db.execute(
            "UPDATE attempts SET trace_json=json_set(trace_json, "
            "'$.config.future_setting', true) WHERE id=?",
            (game_id,),
        )
        before = db.execute(stored, (game_id,)).fetchone()

        with client.websocket_connect("/ws/play") as ws:
            ws.send_json({"type": "resume", "game": game_id})
            reply = settled_message(ws)
            assert reply["type"] == "error"
            assert reply["message"].startswith("game_config_unsupported: ")
            assert "Start a new game." in reply["message"]
            assert game_id not in server.LIVE_GAMES
            assert _start(ws)["type"] == "observation"

        assert db.execute(stored, (game_id,)).fetchone() == before


def test_hosted_search_records_preset_and_rematch_overrides(hosted_env) -> None:
    from tests.academy.test_played_analysis import RecommendedFactory

    client, _ = hosted_env
    factory = RecommendedFactory()
    registry = build_policy_registry(policies={"reader": factory}, discover=False)
    set_policy_registry(registry)
    with client.websocket_connect("/ws/play") as ws:
        reply = _start(
            ws,
            hosted_mode="neural_search",
            human_seat=1,
            opponent_sha256="other",
            villain_sims=2000,
            decklists="closed",
        )
        assert reply["type"] == "observation", reply
        assert not reply["mirror_retry"]
        assert reply["setup"]["hosted_mode"] == "neural_search"
        assert reply["opponent"]["base_sha256"] == registry.descriptor("reader").id
        trace = trace_store.load_trace(reply["game"])
        spec = trace["config"]["mirror"]
        assert (spec["worlds"], spec["depth"], spec["decision_seconds"]) == (4, 1, 2)
        first = trace["events"][0]["bot_decision"]
        assert first["mirror"]["worlds"] == 4
        assert first["mirror"]["rollouts"] == 8
        assert first["mirror"]["prior"] == pytest.approx([1 / 3, 2 / 3])
        assert factory.sessions[0].batch_sizes[:2] == [4, 4]
        index = client.get(f"/api/traces/{reply['game']}/recording").json()
        assert index["decklists"] == "open"
        assert index["hosted_mode"] == "neural_search"
        assert index["hosted_fallbacks"] == {"neural": 0, "pass_or_first": 0}
        for config, expected in [
            ({}, "neural_search"),
            ({"hosted_mode": "neural"}, "neural"),
            ({"mirror": {"worlds": 100}}, None),
        ]:
            ws.send_json(
                {
                    "type": "rematch",
                    "game": reply["game"],
                    "intent": "rematch",
                    "config": config,
                }
            )
            result = settled_message(ws)
            if expected is None:
                assert result["type"] == "error"
                assert "hosted_unsupported" in result["message"]
            else:
                assert result["setup"]["hosted_mode"] == expected
                assert bool(result["mirror"]) == (expected == "neural_search")


@pytest.mark.parametrize(
    "late,expected", [("evaluate", "neural"), ("choose", "pass_or_first")]
)
def test_hosted_deadline_keeps_only_completed_work(
    hosted_env, monkeypatch, late, expected
) -> None:
    from dataclasses import replace
    from threading import Event

    from managym.academy import hosted
    from tests.academy.test_played_analysis import ReadingSession, RecommendedFactory

    client, _ = hosted_env
    factory = RecommendedFactory()
    set_policy_registry(
        build_policy_registry(policies={"reader": factory}, discover=False)
    )
    monkeypatch.setattr(
        hosted, "HOSTED_SEARCH", replace(hosted.HOSTED_SEARCH, decision_seconds=0.5)
    )
    release = Event()
    original = getattr(ReadingSession, late)

    def stalled(session, arg):
        assert release.wait(5), "the live decision waited for overdue work"
        return original(session, arg)

    monkeypatch.setattr(ReadingSession, late, stalled)
    with client.websocket_connect("/ws/play") as ws:
        try:
            reply = _start(ws, hosted_mode="neural_search", human_seat=1)
            assert reply["type"] == "observation", reply
            assert not reply["mirror_retry"]
            opponent = server.LIVE_GAMES[reply["game"]].game.villain_policy
            pending = opponent._pending
            assert pending is not None and not pending.done()
            trace = trace_store.load_trace(reply["game"])
            counts = {"neural": 0, "pass_or_first": 0}
            counts[expected] = 1
            assert trace["hosted_fallbacks"] == counts
            decision = trace["events"][0]["bot_decision"]
            assert decision["action"] == 0
            assert decision["value"] == (0.25 if expected == "neural" else None)
            assert factory.sessions[0].calls == (1 if expected == "neural" else 0)
        finally:
            release.set()

        # A timed-out worker must finish without storing an exception traceback
        # containing the cloned game and its rollout buffers on the Future.
        assert pending.result(timeout=5) is None


def test_hosted_sealed_deal_and_admission(
    hosted_env, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client, registry = hosted_env

    def cached(body):
        raw = json.dumps(body).encode()
        digest = hashlib.sha256(raw).hexdigest()
        (tmp_path / digest).write_bytes(raw)
        return {"url": "unused", "sha256": digest}

    draft = cached(
        {
            "pools": [
                {
                    "split": "held_out",
                    "human_build": {"Mountain": 20, "Gray Ogre": 20},
                    "cards": {"Gray Ogre": 20},
                }
            ]
        }
    )
    inventory = {
        "Island": 5,
        "Opt": 3,
        "Wind Drake": 20,
        "Gray Ogre": 50,
        "Unknown Card": 2,
    }
    sealed = cached(
        {
            "event_type": "Sealed",
            "split": "held_out",
            "sets": {"TLA": {"pools": [{"cards": inventory}]}},
        }
    )
    pools = deck_pools._load_hosted_index_pools(
        {
            "deck_pools": [{**draft, "hosted": True, "set_code": "TLA"}],
            "sealed_pools": sealed,
        },
        tmp_path,
    )
    set_deck_pools([*pools, replace(_train_pool(), sealed=(inventory,))])
    with monkeypatch.context() as local:
        local.setenv("ACADEMY_MODE", "full")
        assert client.get("/api/deck-pools/held-out/sealed").status_code == 404
    assert client.get("/api/deck-pools").json()["pools"][0]["sealed_count"] == 1
    assert client.get("/api/deck-pools/train/sealed").status_code == 404
    response = client.get("/api/deck-pools/held-out/sealed")
    assert response.headers["cache-control"] == "no-store"
    deal = response.json()
    assert deal["main"] == []
    assert deal["dropped_copies"] == 2
    assert {row["name"]: row["count"] for row in deal["sideboard"]} == {
        "Opt": 3,
        "Wind Drake": 20,
        "Gray Ogre": 50,
    }
    assert pools[0].sealed[0] == inventory
    with client.websocket_connect("/ws/play") as ws:
        ws.send_json(
            {
                "type": "new_game",
                "config": {
                    "deck_import": {
                        "hero": {
                            "name": deal["name"],
                            "filename": "sealed.txt",
                            "source": "17 Island\n3 Opt\n20 Wind Drake\nSideboard\n50 Gray Ogre\n",
                        }
                    },
                    "villain_deck": "pool:held-out",
                    "decklists": "open",
                },
            }
        )
        msg = settled_message(ws)
        assert msg["type"] == "observation", msg
        assert msg["opponent"]["sha256"] == registry.descriptor("manabot").id
        assert msg["setup"]["decklists"] == "open"
        assert msg["setup"]["villain_deck_pool"] == "pool:held-out"


def test_hosted_timeout_holds_the_only_inference_slot(hosted_env, monkeypatch) -> None:
    from dataclasses import replace
    from threading import Event

    from managym.academy import hosted
    from tests.academy.test_played_analysis import ReadingSession, RecommendedFactory

    client, _ = hosted_env
    factory = RecommendedFactory()
    set_policy_registry(
        build_policy_registry(policies={"reader": factory}, discover=False)
    )
    monkeypatch.setattr(
        hosted, "HOSTED_SEARCH", replace(hosted.HOSTED_SEARCH, decision_seconds=0.5)
    )
    release = Event()
    entrants = []
    original = ReadingSession.choose

    def stalled(session, view):
        entrants.append(session)
        assert release.wait(5), "the live decision waited for overdue work"
        return original(session, view)

    monkeypatch.setattr(ReadingSession, "choose", stalled)
    with (
        client.websocket_connect("/ws/play") as first,
        client.websocket_connect("/ws/play") as second,
    ):
        try:
            reply = _start(first, human_seat=1)
            opponent = server.LIVE_GAMES[reply["game"]].game.villain_policy
            pending = opponent._pending
            assert pending is not None and not pending.done()
            reply = _start(second, human_seat=1)
            assert reply["type"] == "observation", reply
            assert trace_store.load_trace(reply["game"])["hosted_fallbacks"] == {
                "pass_or_first": 1,
                "neural": 0,
            }
            assert len(entrants) == 1 and entrants[0] is factory.sessions[0]
        finally:
            release.set()
        assert pending.result(timeout=5) is None
