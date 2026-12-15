"""Ask Manabot what it would do at any position of an imported 17Lands / Arena game.

Reconstructs a live `managym.Env` from the stored GRE snapshot via
`arena_external.reconstruct_position`, scores the legal offers with a registered
policy (`managym.bots`), and projects the native `ExperienceFrame` so Academy
Replay can draw probabilities directly on the cards and action rail.
"""

from __future__ import annotations

from collections import OrderedDict
import hashlib
import json
from threading import Lock
from typing import Any

import managym
from managym.academy.analysis import (
    AgentLine,
    AnalysedDecision,
    AnalysisStop,
    LineEnd,
    LineStep,
    ask as ask_policy,
    read_decision,
    score,
)
from managym.academy.arena_external import (
    TurnFacts,
    UnsupportedCardsError,
    reconstruct_position,
)
from managym.academy.attempts import RetainedAttempt
from managym.academy.opponent import default_opponent_id, policy_registry
from managym.academy.trace import academy_actions
from managym.arena_card_table import ArenaCard, ArenaCardCatalog
from managym.enums import ActionSpaceEnum
from managym.experience import PROTOCOL_VERSION, ExperienceFrame
from managym.experience_projection import (
    decision_surface_view,
    enum_name,
    label_offers_in_context,
    offer_verb,
)
from managym.policy import PolicyDescriptor, PolicyRunner
from managym.recording import DecisionAnnotation
from managym.search import (
    SearchConfig,
    SearchError,
    descriptor_search_unavailable,
    search_decision,
)

ASK_CACHE_LIMIT = 256
MAX_ASK_LINE_STEPS = 80
MAX_COMPUTE_SECONDS = 10.0
DEFAULT_SEARCH_ROLLOUTS = 256
DEFAULT_SEARCH_DEPTH = 8
LINE_TURNS = 1

_CACHE_LOCK = Lock()
_ASK_CACHE: OrderedDict[tuple[str, str, str, bool, float], dict[str, Any]] = (
    OrderedDict()
)


def clear_ask_cache() -> None:
    with _CACHE_LOCK:
        _ASK_CACHE.clear()


def _resolve_policy_descriptor(policy_id: str | None) -> PolicyDescriptor:
    registry = policy_registry()
    key = policy_id
    if not key:
        key = default_opponent_id(registry)
    key = key.removeprefix("policy:")
    try:
        descriptor = registry.descriptor(key)
    except ValueError:
        available = [
            d
            for d in registry.descriptors()
            if d.incompatibility is None and d.base_policy is None
        ]
        if not available:
            raise ValueError("No policy is available to evaluate this position.")
        descriptor = available[0]
    if descriptor.incompatibility:
        raise ValueError(
            f"{descriptor.name} is unavailable: {descriptor.incompatibility}"
        )
    if descriptor.base_policy is not None:
        raise ValueError("Ask-a-Bot uses a base policy rather than search.")
    return descriptor


def ask_policies() -> dict[str, Any]:
    """Registered policies available for Ask-a-Bot, plus the recommended default."""
    registry = policy_registry()
    default_key = default_opponent_id(registry).removeprefix("policy:")
    default_id: str | None = None
    try:
        desc = registry.descriptor(default_key)
        if desc.incompatibility is None and desc.base_policy is None:
            default_id = desc.id
    except ValueError:
        default_id = None

    policies: list[dict[str, Any]] = []
    for descriptor in registry.descriptors():
        if descriptor.incompatibility is not None or descriptor.base_policy is not None:
            continue
        policies.append(
            {
                "id": descriptor.id,
                "name": descriptor.name,
                "provider": descriptor.provider,
                "recommended": descriptor.recommended,
                "summary": descriptor.summary,
                "supports_search": descriptor_search_unavailable(descriptor) is None,
            }
        )
    if default_id is None and policies:
        default_id = policies[0]["id"]
    return {
        "policies": policies,
        "default": default_id,
        "max_compute_seconds": MAX_COMPUTE_SECONDS,
    }


def build_experience_frame(
    env: managym.Env,
    obs: managym.Observation,
    *,
    viewer: int,
    match_id: str,
    revision: int,
) -> dict[str, Any]:
    """Project a reconstructed `managym.Env` into Academy's schema-valid ExperienceFrame."""
    actions = academy_actions(obs, viewer)
    action_space = enum_name(ActionSpaceEnum, int(obs.action_space.action_space_type))
    subjects = json.loads(env.decision_offer_subjects_json(viewer))
    active_decision = env.decision(viewer=viewer)
    decision_offers = active_decision.offers if active_decision is not None else []
    offers = [
        {
            "id": offer_id,
            **({"subjects": subjects[offer_id]} if subjects[offer_id] else {}),
            **(
                {
                    "aliases": [
                        alias.model_dump(mode="json")
                        for alias in decision_offers[offer_id].aliases
                    ]
                }
                if offer_id < len(decision_offers) and decision_offers[offer_id].aliases
                else {}
            ),
            "actor": viewer,
            "verb": (
                "special"
                if offer_id < len(decision_offers)
                and decision_offers[offer_id].verb == "pay_life_to_add_mana"
                else offer_verb(str(action.get("type", "")))
            ),
            "source": next(
                (
                    subject["object"]["subject"]
                    for subject in subjects[offer_id]
                    if subject["role"] == "source"
                ),
                None,
            ),
            "label": action["description"],
            "help": None,
            "confirm_label": action["description"],
            "action_type": action.get("type", ""),
            "focus": list(action.get("focus", [])),
        }
        for offer_id, action in enumerate(actions)
    ]
    prompt: dict[str, Any] = {
        "id": revision + 1,
        "actor": viewer,
        "kind": action_space.lower(),
        "title": "Your priority" if action_space == "PRIORITY" else "Choose an action",
        "instruction": "Choose an action",
    }
    projection = decision_surface_view(env, viewer)
    context = projection.get("decision_context")
    if context is not None:
        label_offers_in_context(offers, context)
        prompt = {
            **prompt,
            "instruction": context["instruction"],
            "title": context["stage"].replace("_", " ").capitalize(),
        }
    frame_without_hash: dict[str, Any] = {
        "protocol": PROTOCOL_VERSION,
        "match_id": match_id,
        "revision": revision,
        "content_hash": str(env.content_pack_manifest()["content_digest"]),
        "asset_manifest_hash": "",
        "status": "game_over" if obs.game_over else "ready",
        "prompt": prompt,
        "projection": projection,
        "offers": offers,
        "winner": env.winner_index() if obs.game_over else None,
        "action_space": action_space,
        "stops": {"my": [], "opponent": [], "stop_on_stack": False, "auto_pass": False},
        "deck_names": None,
        "asset_pack": None,
        "log": None,
        "auto_passed": None,
    }
    frame_without_hash["frame_hash"] = hashlib.sha256(
        json.dumps(frame_without_hash, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    return ExperienceFrame.model_validate(frame_without_hash).model_dump(mode="json")


def _extract_ask_snapshot(
    attempt: RetainedAttempt, position_key: str
) -> tuple[dict[str, Any], int, ArenaCardCatalog, TurnFacts, tuple[str, ...], int]:
    arena_ask = attempt.trace.get("arena_ask")
    if not isinstance(arena_ask, dict):
        raise ValueError("This recording has no Arena GRE states for Ask-a-Bot.")
    states: dict[str, Any] = arena_ask.get("states") or {}
    entry = states.get(position_key)
    if not isinstance(entry, dict):
        raise ValueError(f"Position {position_key!r} has no saved GRE state.")
    message = entry["message"]
    facts = TurnFacts.from_dict(entry["facts"])
    event_index = int(entry.get("event_index", 0))
    viewer_seat = int(arena_ask.get("viewer_seat", 1))
    viewer_deck = tuple(arena_ask.get("viewer_deck") or ())
    raw_cards = arena_ask.get("cards") or {}
    imported = {int(k): ArenaCard.model_validate(v) for k, v in raw_cards.items()}
    catalog = ArenaCardCatalog(imported if imported else None)
    return message, viewer_seat, catalog, facts, viewer_deck, event_index


def ask_position(
    trace_id: str,
    attempt: RetainedAttempt,
    position_key: str,
    *,
    policy_id: str | None = None,
    search: bool = False,
    budget_seconds: float = MAX_COMPUTE_SECONDS,
    seed: int = 42,
) -> dict[str, Any]:
    """Reconstruct `position_key` from an Arena/17Lands trace and evaluate it."""
    descriptor = _resolve_policy_descriptor(policy_id)
    clamped_budget = max(0.5, min(MAX_COMPUTE_SECONDS, float(budget_seconds)))
    cache_key = (
        trace_id,
        position_key,
        descriptor.id,
        bool(search),
        round(clamped_budget, 1) if search else 0.0,
    )
    with _CACHE_LOCK:
        cached = _ASK_CACHE.get(cache_key)
        if cached is not None:
            _ASK_CACHE.move_to_end(cache_key)
            return cached

    policy_meta = {
        "id": descriptor.id,
        "name": descriptor.name,
        "provider": descriptor.provider,
        "supports_search": descriptor_search_unavailable(descriptor) is None,
    }
    try:
        message, viewer_seat, catalog, facts, viewer_deck, event_index = (
            _extract_ask_snapshot(attempt, position_key)
        )
    except ValueError as exc:
        return {
            "status": "unavailable",
            "reason": str(exc),
            "policy": policy_meta,
        }

    viewer = viewer_seat - 1
    use_search = bool(search) and descriptor_search_unavailable(descriptor) is None
    try:
        rec = reconstruct_position(
            message,
            viewer_seat,
            catalog,
            facts,
            viewer_deck,
            seed=seed,
            decklists="open" if use_search else "closed",
        )
    except UnsupportedCardsError as exc:
        result = {
            "status": "unsupported_cards",
            "reason": str(exc),
            "unsupported_cards": list(exc.cards),
            "policy": policy_meta,
        }
        _store_cache(cache_key, result)
        return result
    except managym.AgentError as exc:
        result = {
            "status": "not_reconstructible",
            "reason": str(exc),
            "policy": policy_meta,
        }
        _store_cache(cache_key, result)
        return result

    frame = build_experience_frame(
        rec.env,
        rec.observation,
        viewer=viewer,
        match_id=trace_id,
        revision=event_index,
    )
    registry = policy_registry()
    runner = registry.load(descriptor.id, rec.setup, seat=viewer, seed=seed)
    search_summary: dict[str, Any] | None = None
    prior_probs: list[float] | None = None
    search_scores: list[float | None] | None = None
    try:
        if use_search and len(frame["offers"]) > 1:
            spec = SearchConfig(
                rollouts=DEFAULT_SEARCH_ROLLOUTS,
                depth=DEFAULT_SEARCH_DEPTH,
                decision_seconds=clamped_budget,
            )
            try:
                searched = search_decision(
                    runner, rec.env, rec.observation, spec, seed=seed
                )
            except SearchError as exc:
                return {
                    "status": "policy_error",
                    "reason": str(exc),
                    "policy": policy_meta,
                }
            annotation = DecisionAnnotation(
                probabilities=list(searched.probabilities),
                value=searched.value,
            )
            semantic = searched.value_semantic
            search_scores = list(searched.search_scores)
            after = [
                score(q, semantic) if q is not None else None for q in search_scores
            ]
            if searched.mirror is not None:
                prior_probs = list(searched.mirror.prior)
                search_summary = {
                    "rollouts": searched.mirror.rollouts,
                    "worlds": searched.mirror.worlds,
                    "depth": searched.mirror.depth,
                    "seconds": round(searched.mirror.seconds, 3),
                    "budget_seconds": clamped_budget,
                    "searched_actions": list(searched.mirror.searched_actions),
                    "note": (
                        "Search samples unseen opponent cards from observed cards "
                        "plus basic lands within the 10s compute budget."
                    ),
                }
        else:
            try:
                annotation, semantic, after = read_decision(
                    rec.env, rec.observation, event_index, viewer, runner, seed=seed
                )
            except AnalysisStop as exc:
                # Scripted policies (e.g. Heuristic) return an action without a
                # probability distribution; present their chosen action as 100%.
                if "no probabilities" not in str(exc):
                    return {
                        "status": "policy_error",
                        "reason": str(exc),
                        "policy": policy_meta,
                    }
                chosen = runner(rec.env, rec.observation)
                count = len(rec.observation.action_space.actions)
                probs_vec = [1.0 if i == chosen else 0.0 for i in range(count)]
                annotation = DecisionAnnotation(probabilities=probs_vec, value=None)
                semantic = None
                after = [None] * count
    finally:
        runner.close()

    probs = annotation.probabilities or []
    offers = frame["offers"]
    best_idx = max(range(len(probs)), key=lambda i: probs[i]) if probs else None
    options = [
        {
            "index": i,
            "offer_id": offers[i]["id"],
            "label": offers[i]["label"],
            "verb": offers[i]["verb"],
            "probability": probs[i] if i < len(probs) else None,
            "prior_probability": (
                prior_probs[i]
                if prior_probs is not None and i < len(prior_probs)
                else None
            ),
            "after_score": after[i] if i < len(after) else None,
            "is_top": i == best_idx,
        }
        for i in range(len(offers))
    ]
    options.sort(
        key=lambda row: row["probability"] if row["probability"] is not None else -1.0,
        reverse=True,
    )
    win_chance = (
        score(annotation.value, semantic) if annotation.value is not None else None
    )
    decision = AnalysedDecision(
        event=event_index,
        played=-1,
        annotation=annotation,
        semantic=semantic,
        after=after,
    ).model_dump(mode="json")

    result = {
        "status": "ok",
        "position": position_key,
        "method": rec.method,
        "trivial": len(offers) <= 1,
        "policy": policy_meta,
        "win_chance": win_chance,
        "value": annotation.value,
        "semantic": semantic,
        "decision": decision,
        "frame": frame,
        "options": options,
        "search": search_summary,
        "opaque_stack_count": len(rec.opaque_stack_ids),
    }
    _store_cache(cache_key, result)
    return result


def _store_cache(key: tuple[str, str, str, bool, float], value: dict[str, Any]) -> None:
    with _CACHE_LOCK:
        _ASK_CACHE[key] = value
        _ASK_CACHE.move_to_end(key)
        while len(_ASK_CACHE) > ASK_CACHE_LIMIT:
            _ASK_CACHE.popitem(last=False)


def ask_line(
    attempt: RetainedAttempt,
    position_key: str,
    *,
    policy_id: str | None = None,
    seed: int = 42,
) -> dict[str, Any]:
    """Play out Manabot's top choice from this 17Lands position to the next turn's end."""
    descriptor = _resolve_policy_descriptor(policy_id)
    message, viewer_seat, catalog, facts, viewer_deck, event_index = (
        _extract_ask_snapshot(attempt, position_key)
    )
    viewer = viewer_seat - 1
    rec = reconstruct_position(
        message, viewer_seat, catalog, facts, viewer_deck, seed=seed
    )
    env = rec.env
    obs = rec.observation
    registry = policy_registry()
    hero_runner = registry.load(descriptor.id, rec.setup, seat=viewer, seed=seed)
    opp_runner = registry.load(descriptor.id, rec.setup, seat=1 - viewer, seed=seed + 1)
    try:
        if not ask_policy(hero_runner, env, obs, event_index):
            raise ValueError("Board exceeded policy capacity here.")
        first_decision = hero_runner.last_decision
        probs = first_decision.probabilities if first_decision else None
        if probs:
            first_offer = max(range(len(probs)), key=lambda i: probs[i])
        elif first_decision is not None:
            first_offer = int(first_decision.action)
        else:
            raise ValueError("Policy produced no decision here.")

        start_turn = obs.turn.turn_number
        steps: list[LineStep] = []
        end: LineEnd = "limit"
        winner: int | None = None

        for step_num in range(MAX_ASK_LINE_STEPS):
            if obs.game_over:
                end = "game_over"
                winner = env.winner_index()
                break
            acting = int(obs.agent.player_index)
            actions = academy_actions(obs, acting)
            if step_num == 0:
                chosen = first_offer
            else:
                runner: PolicyRunner = hero_runner if acting == viewer else opp_runner
                if not ask_policy(runner, env, obs, event_index + step_num):
                    end = "capacity"
                    break
                dec = runner.last_decision
                ps = dec.probabilities if dec else None
                chosen = (
                    max(range(len(ps)), key=lambda i: ps[i])
                    if ps
                    else (int(dec.action) if dec is not None else 0)
                )
            label = (
                actions[chosen]["description"]
                if chosen < len(actions)
                else f"Action {chosen}"
            )
            obs, _, terminated, truncated, _ = env.step(chosen)
            steps.append(
                LineStep(
                    actor="agent" if acting == viewer else "opponent",
                    description=label,
                    projection=decision_surface_view(env, viewer),
                )
            )
            if terminated or truncated or obs.game_over:
                end = "game_over"
                winner = env.winner_index()
                break
            if obs.turn.turn_number > start_turn + LINE_TURNS:
                end = "turn"
                break

        return AgentLine(
            event=event_index,
            offer=first_offer,
            steps=steps,
            end=end,
            winner=winner,
        ).model_dump(mode="json")
    finally:
        hero_runner.close()
        opp_runner.close()
