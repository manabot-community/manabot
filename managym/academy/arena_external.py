"""Translate reconstructed MTG Arena GRE states into live managym positions.

Each GRE GameStateMessage carries a viewer-safe snapshot of the board. Tracking
per-turn facts across consecutive states (lands played, summoning entry,
attacks, spells cast, draws, life deltas, mulligans) lets us hand any supported
position to `managym._managym._build_external_position` under closed decklists
and recover a live `managym.Env` + `Observation` ready for policy evaluation.
"""

from __future__ import annotations

from collections import Counter, defaultdict
from dataclasses import dataclass
import json
from typing import Any

import managym
from managym._managym import _build_external_position
from managym.arena_card_table import ArenaCard, ArenaCardCatalog
from managym.arena_log_reader import ArenaLogGame

from .arena_watch import (
    counter_and_attachment_records,
    hand_visible_to,
    number,
    visible_to,
    zone_counts,
)

# Map GRE step/phase names to ExternalPosition's FORGE_STEPS names.
GRE_PHASE_MAP: dict[str, str] = {
    "Untap": "UNTAP",
    "Upkeep": "UPKEEP",
    "Draw": "DRAW",
    "Main1": "MAIN1",
    "BeginCombat": "COMBAT_BEGIN",
    "DeclareAttack": "COMBAT_DECLARE_ATTACKERS",
    "DeclareBlock": "COMBAT_DECLARE_BLOCKERS",
    "FirstStrikeDamage": "COMBAT_FIRST_STRIKE_DAMAGE",
    "CombatDamage": "COMBAT_DAMAGE",
    "EndCombat": "COMBAT_END",
    "Main2": "MAIN2",
    "End": "END_OF_TURN",
    "Cleanup": "CLEANUP",
}

COMBAT_PHASES = frozenset(
    {
        "COMBAT_BEGIN",
        "COMBAT_DECLARE_ATTACKERS",
        "COMBAT_DECLARE_BLOCKERS",
        "COMBAT_FIRST_STRIKE_DAMAGE",
        "COMBAT_DAMAGE",
        "COMBAT_END",
    }
)

GRE_COLOR_BITS: dict[str, int] = {
    "CardColor_White": 1,
    "CardColor_Blue": 2,
    "CardColor_Black": 4,
    "CardColor_Red": 8,
    "CardColor_Green": 16,
}

VALID_TOKEN_TYPES = frozenset(
    {
        "Artifact",
        "Battle",
        "Creature",
        "Enchantment",
        "Instant",
        "Kindred",
        "Land",
        "Planeswalker",
        "Sorcery",
    }
)

# Counter names recognized by managym's CounterKind::ALL.
KNOWN_COUNTER_NAMES = frozenset(
    {
        "+1/+1",
        "-1/-1",
        "level",
        "loyalty",
        "charge",
        "stun",
        "shield",
        "lore",
        "time",
        "oil",
        "finality",
        "energy",
        "void",
    }
)

BASIC_LANDS = ("Plains", "Island", "Swamp", "Mountain", "Forest")


@dataclass(frozen=True)
class TurnFacts:
    """Per-turn and opening facts derived by walking the GRE state stream."""

    mulligan_count: int = 0
    starting_seat: int = 0  # 0-based
    lands_played: tuple[int, int] = (0, 0)
    spells_cast: tuple[int, int] = (0, 0)
    cards_drawn: tuple[int, int] = (0, 0)
    life_gained: tuple[int, int] = (0, 0)
    life_lost: tuple[int, int] = (0, 0)
    entered_this_turn: tuple[int, ...] = ()
    attacked_this_turn: tuple[int, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "mulligan_count": self.mulligan_count,
            "starting_seat": self.starting_seat,
            "lands_played": list(self.lands_played),
            "spells_cast": list(self.spells_cast),
            "cards_drawn": list(self.cards_drawn),
            "life_gained": list(self.life_gained),
            "life_lost": list(self.life_lost),
            "entered_this_turn": list(self.entered_this_turn),
            "attacked_this_turn": list(self.attacked_this_turn),
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> TurnFacts:
        return cls(
            mulligan_count=int(data.get("mulligan_count", 0)),
            starting_seat=int(data.get("starting_seat", 0)),
            lands_played=(int(data["lands_played"][0]), int(data["lands_played"][1])),
            spells_cast=(int(data["spells_cast"][0]), int(data["spells_cast"][1])),
            cards_drawn=(int(data["cards_drawn"][0]), int(data["cards_drawn"][1])),
            life_gained=(int(data["life_gained"][0]), int(data["life_gained"][1])),
            life_lost=(int(data["life_lost"][0]), int(data["life_lost"][1])),
            entered_this_turn=tuple(int(i) for i in data.get("entered_this_turn", ())),
            attacked_this_turn=tuple(
                int(i) for i in data.get("attacked_this_turn", ())
            ),
        )


@dataclass(frozen=True)
class ReconstructedPosition:
    env: managym.Env
    setup: managym.GameSetup
    observation: managym.Observation
    method: str
    public_ids: dict[str, dict[int, int]]
    opaque_stack_ids: tuple[int, ...]
    truncated: bool


@dataclass(frozen=True)
class UnsupportedCardsError(Exception):
    cards: tuple[str, ...]

    def __str__(self) -> str:
        listed = ", ".join(self.cards[:8])
        extra = f" (+{len(self.cards) - 8} more)" if len(self.cards) > 8 else ""
        return f"Unsupported cards in this position: {listed}{extra}"


def engine_card_name(name: str) -> str:
    """Resolve Arena/Scryfall display names to the engine's catalog name."""
    if not name or name.startswith("Card #"):
        return name
    if not managym.unsupported_cards([name]):
        return name
    if " // " in name:
        front = name.split(" // ", 1)[0].strip()
        if front and not managym.unsupported_cards([front]):
            return front
    return name


def _gre_step_name(message: dict[str, Any]) -> str | None:
    turn = message.get("turnInfo") or {}
    phase = str(turn.get("phase") or "").removeprefix("Phase_")
    step = str(turn.get("step") or "").removeprefix("Step_")
    if step and step in GRE_PHASE_MAP:
        return GRE_PHASE_MAP[step]
    if phase and phase in GRE_PHASE_MAP:
        return GRE_PHASE_MAP[phase]
    return None


def compute_turn_facts(game: ArenaLogGame) -> list[TurnFacts]:
    """Walk GRE states in order to derive per-turn counts and mulligan state."""
    viewer = game.viewer
    starting_seat = viewer - 1
    for st in game.states:
        active = (st.message.get("turnInfo") or {}).get("activePlayer")
        if active in (1, 2):
            starting_seat = active - 1
            break

    facts: list[TurnFacts] = []
    current_turn = 0
    lands_played = [0, 0]
    spells_cast = [0, 0]
    cards_drawn = [0, 0]
    life_gained = [0, 0]
    life_lost = [0, 0]
    entered: set[int] = set()
    attacked: set[int] = set()

    prev_bf: set[int] = set()
    prev_stack: set[int] = set()
    prev_life: dict[int, int] = {1: 20, 2: 20}
    prev_hand_ids: set[int] = set()
    prev_hand_sizes: dict[int, int] = {1: 0, 2: 0}
    mulligans = 0
    saw_opening_hand = False

    for st in game.states:
        msg = st.message
        turn = msg.get("turnInfo") or {}
        turn_no = int(turn.get("turnNumber") or 0)
        objects = {obj["instanceId"]: obj for obj in msg.get("gameObjects", ())}
        zones = msg.get("zones", ())

        if turn_no != current_turn:
            current_turn = turn_no
            lands_played = [0, 0]
            spells_cast = [0, 0]
            cards_drawn = [0, 0]
            life_gained = [0, 0]
            life_lost = [0, 0]
            entered = set()
            attacked = set()

        # Life deltas
        for p in msg.get("players", ()):
            seat = p.get("systemSeatNumber")
            if seat in (1, 2) and "lifeTotal" in p:
                new_life = int(p["lifeTotal"])
                delta = new_life - prev_life[seat]
                if turn_no > 0:
                    if delta > 0:
                        life_gained[seat - 1] += delta
                    elif delta < 0:
                        life_lost[seat - 1] += -delta
                prev_life[seat] = new_life

        # Track battlefield entries, attacks, stack casts, hand sizes & mulligans
        cur_bf: set[int] = set()
        cur_stack: set[int] = set()
        cur_hand_ids: set[int] = set()
        cur_hand_sizes = {1: prev_hand_sizes[1], 2: prev_hand_sizes[2]}

        for z in zones:
            ztype = z.get("type", "").removeprefix("ZoneType_")
            ids = list(z.get("objectInstanceIds", ()))
            if ztype == "Battlefield":
                cur_bf.update(ids)
            elif ztype == "Stack":
                cur_stack.update(ids)
            elif ztype == "Hand":
                owner = z.get("ownerSeatId")
                if owner in (1, 2):
                    cur_hand_sizes[owner] = int(z.get("objectCount", len(ids)))
                    if owner == viewer:
                        cur_hand_ids.update(ids)

        if turn_no == 0:
            if len(cur_hand_ids) == 7:
                if saw_opening_hand and prev_hand_ids and cur_hand_ids != prev_hand_ids:
                    # A completely fresh 7-card opening hand means the viewer mulliganed.
                    if not (cur_hand_ids & prev_hand_ids):
                        mulligans += 1
                saw_opening_hand = True
        else:
            for inst in cur_bf - prev_bf:
                obj = objects.get(inst)
                if not obj:
                    continue
                entered.add(inst)
                ctrl = obj.get("controllerSeatId") or obj.get("ownerSeatId")
                if (
                    ctrl in (1, 2)
                    and "CardType_Land" in obj.get("cardTypes", ())
                    and obj.get("type") != "GameObjectType_Token"
                ):
                    lands_played[ctrl - 1] += 1
            for inst in cur_bf:
                obj = objects.get(inst)
                if obj and obj.get("attackState") == "AttackState_Attacking":
                    attacked.add(inst)
            for inst in cur_stack - prev_stack:
                obj = objects.get(inst)
                if obj and obj.get("type") == "GameObjectType_Card":
                    ctrl = obj.get("controllerSeatId") or obj.get("ownerSeatId")
                    if ctrl in (1, 2):
                        spells_cast[ctrl - 1] += 1
            for seat in (1, 2):
                diff = cur_hand_sizes[seat] - prev_hand_sizes[seat]
                if diff > 0:
                    cards_drawn[seat - 1] += diff

        prev_bf = cur_bf
        prev_stack = cur_stack
        if cur_hand_ids:
            prev_hand_ids = cur_hand_ids
        prev_hand_sizes = cur_hand_sizes

        facts.append(
            TurnFacts(
                mulligan_count=mulligans,
                starting_seat=starting_seat,
                lands_played=(lands_played[0], lands_played[1]),
                spells_cast=(spells_cast[0], spells_cast[1]),
                cards_drawn=(cards_drawn[0], cards_drawn[1]),
                life_gained=(life_gained[0], life_gained[1]),
                life_lost=(life_lost[0], life_lost[1]),
                entered_this_turn=tuple(sorted(entered)),
                attacked_this_turn=tuple(sorted(attacked)),
            )
        )
    return facts


def decision_hint(message: dict[str, Any], viewer_seat: int) -> str | None:
    """Quick, engine-free label of whether this GRE state looks like a viewer decision."""
    turn = message.get("turnInfo") or {}
    turn_no = int(turn.get("turnNumber") or 0)
    active = turn.get("activePlayer")
    zones = message.get("zones") or ()
    objects = {obj["instanceId"]: obj for obj in message.get("gameObjects", ())}

    if turn_no == 0:
        bf_count = sum(
            len(z.get("objectInstanceIds", ()))
            for z in zones
            if z.get("type") == "ZoneType_Battlefield"
        )
        viewer_hand = sum(
            len(z.get("objectInstanceIds", ()))
            for z in zones
            if z.get("type") == "ZoneType_Hand" and z.get("ownerSeatId") == viewer_seat
        )
        if bf_count == 0 and viewer_hand == 7:
            return "mulligan"
        return None

    step = _gre_step_name(message)
    if step is None:
        return None
    if step == "COMBAT_DECLARE_ATTACKERS" and active == viewer_seat:
        has_attacking = any(
            obj.get("attackState") == "AttackState_Attacking"
            for obj in objects.values()
        )
        if not has_attacking:
            return "attackers"
    if step == "COMBAT_DECLARE_BLOCKERS" and active != viewer_seat:
        has_attacking = any(
            obj.get("attackState") == "AttackState_Attacking"
            for obj in objects.values()
        )
        has_blocking = any(
            obj.get("blockInfo", {}).get("attackerIds") for obj in objects.values()
        )
        if has_attacking and not has_blocking:
            return "blockers"
    if step in ("MAIN1", "MAIN2") and active == viewer_seat:
        return "priority"
    has_stack = any(
        z.get("type") == "ZoneType_Stack" and z.get("objectInstanceIds") for z in zones
    )
    if has_stack:
        return "stack"
    return None


def _target_specs(message: dict[str, Any]) -> dict[int, list[int]]:
    """Extract persistent TargetSpec annotations keyed by affectorId (stack instance)."""
    targets: dict[int, list[int]] = defaultdict(list)
    for row in message.get("persistentAnnotations", ()):
        if "AnnotationType_TargetSpec" not in row.get("type", ()):
            continue
        affector = row.get("affectorId")
        if type(affector) is int:
            for tid in row.get("affectedIds", ()):
                if type(tid) is int:
                    targets[affector].append(tid)
    return targets


def _color_mask(obj: dict[str, Any]) -> int:
    mask = 0
    for color in obj.get("color", ()):
        mask |= GRE_COLOR_BITS.get(color, 0)
    return mask


def _token_types_and_name(obj: dict[str, Any], printed: ArenaCard) -> tuple[str, str]:
    raw_types = [
        t.removeprefix("CardType_")
        for t in obj.get("cardTypes", ())
        if t.removeprefix("CardType_") in VALID_TOKEN_TYPES
    ]
    subtypes = [s.removeprefix("SubType_") for s in obj.get("subtypes", ())]
    if not raw_types:
        raw_types = ["Creature"] if number(obj, "power") is not None else ["Artifact"]
    type_line = " ".join(raw_types)
    if subtypes:
        type_line = f"{type_line} - {' '.join(subtypes)}"
    name = (
        " ".join(subtypes)
        if subtypes
        else (printed.name.removesuffix(" Token") if printed.name else raw_types[0])
    )
    return type_line, name


def _filter_counters(raw: dict[str, int]) -> dict[str, int]:
    out: dict[str, int] = {}
    for key, value in raw.items():
        if value <= 0:
            continue
        if key in ("+1/+1", "-1/-1"):
            out[key] = value
        elif key.lower() in KNOWN_COUNTER_NAMES:
            out[key.lower()] = value
    return out


def _build_external_payload(
    message: dict[str, Any],
    viewer_seat: int,
    cards: ArenaCardCatalog,
    facts: TurnFacts,
    viewer_deck: tuple[str, ...],
    *,
    method: str,
    include_stack_spells: bool = True,
    decklists: str = "closed",
) -> tuple[dict[str, Any], managym.GameSetup]:
    """Construct `(ExternalDecision dict, GameSetup)` for one GRE state."""
    viewer = viewer_seat - 1
    zones = message.get("zones") or []
    turn = message.get("turnInfo") or {}
    turn_no = int(turn.get("turnNumber") or 0)
    active_raw = turn.get("activePlayer")
    active = (active_raw - 1) if active_raw in (1, 2) else None
    step = _gre_step_name(message)
    if step == "COMBAT_FIRST_STRIKE_DAMAGE":
        step = "COMBAT_DAMAGE"

    objects = {obj["instanceId"]: obj for obj in message.get("gameObjects", ())}
    counters_map, attached_map = counter_and_attachment_records(message)
    target_specs = _target_specs(message)
    entered_set = set(facts.entered_this_turn)
    attacked_set = set(facts.attacked_this_turn)

    life_by_seat = {0: 20, 1: 20}
    for player in message.get("players", ()):
        seat_num = player.get("systemSeatNumber")
        if seat_num in (1, 2) and "lifeTotal" in player:
            life_by_seat[seat_num - 1] = int(player["lifeTotal"])

    zcounts = {0: zone_counts(zones, 1), 1: zone_counts(zones, 2)}

    wire_cards: list[dict[str, Any]] = []
    card_ids_present: set[int] = set()
    visible_non_tokens: list[Counter[str]] = [Counter(), Counter()]
    unsupported: set[str] = set()
    stack_raw_ids: list[int] = []

    zone_name_map = {
        "Hand": "Hand",
        "Battlefield": "Battlefield",
        "Graveyard": "Graveyard",
        "Exile": "Exile",
        "Stack": "Stack",
        "Command": "Command",
    }

    for zone in zones:
        raw_zname = zone.get("type", "").removeprefix("ZoneType_")
        if raw_zname not in zone_name_map:
            continue
        zname = zone_name_map[raw_zname]
        zone_owner = zone.get("ownerSeatId")
        ids = list(zone.get("objectInstanceIds", ()))
        if zname == "Stack":
            stack_raw_ids = ids
        for inst in ids:
            obj = objects.get(inst)
            if not obj:
                continue
            obj_type = obj.get("type")
            if obj_type in ("GameObjectType_Ability", "GameObjectType_TriggerHolder"):
                continue
            owner_raw = obj.get("ownerSeatId") or zone_owner
            ctrl_raw = obj.get("controllerSeatId") or owner_raw
            if owner_raw not in (1, 2) or ctrl_raw not in (1, 2):
                continue
            owner = owner_raw - 1
            controller = ctrl_raw - 1

            # ExternalPosition forbids opponent hand cards in `position.cards`.
            if zname == "Hand" and owner != viewer:
                continue
            if zname == "Hand" and not hand_visible_to(obj, owner_raw, viewer_seat):
                continue
            if zname != "Hand" and not visible_to(obj, viewer_seat):
                continue
            if zname == "Exile" and obj.get("visibility") in (
                "Visibility_Hidden",
                "Visibility_Private",
            ):
                continue
            if zname == "Stack" and not include_stack_spells:
                continue

            is_token = obj_type == "GameObjectType_Token"
            printed = cards.identify(obj)
            if is_token:
                type_line, name = _token_types_and_name(obj, printed)
            else:
                name = engine_card_name(printed.name)
                if (
                    not name
                    or name.startswith("Card #")
                    or managym.unsupported_cards([name])
                ):
                    unsupported.add(name or f"Card #{obj.get('grpId', 0)}")
                raw_types = [
                    t.removeprefix("CardType_") for t in obj.get("cardTypes", ())
                ]
                subtypes = [s.removeprefix("SubType_") for s in obj.get("subtypes", ())]
                type_line = " ".join(raw_types)
                if subtypes:
                    type_line = f"{type_line} - {' '.join(subtypes)}"
                if not type_line and printed.type_line:
                    type_line = printed.type_line.replace("—", "-")
                visible_non_tokens[owner][name] += 1

            marks = _filter_counters(counters_map.get(inst, {}))
            if (loyalty := number(obj, "loyalty")) is not None and loyalty > 0:
                marks["loyalty"] = loyalty

            card_entry: dict[str, Any] = {
                "id": inst,
                "name": name,
                "owner": owner,
                "controller": controller,
                "zone": zname,
                "token": is_token,
                "face_down": False,
                "tapped": bool(obj.get("isTapped"))
                if zname == "Battlefield"
                else False,
                "summoning_sick": (
                    bool(obj.get("hasSummoningSickness"))
                    if zname == "Battlefield"
                    else False
                ),
                "damage": (number(obj, "damage") or 0) if zname == "Battlefield" else 0,
                "counters": marks,
                "attached_to": None,
                "power": number(obj, "power") if zname == "Battlefield" else None,
                "toughness": number(obj, "toughness")
                if zname == "Battlefield"
                else None,
                "color_mask": _color_mask(obj),
                "types": type_line or "Creature",
                "keywords": [],
                "entered_this_turn": inst in entered_set
                if zname == "Battlefield"
                else False,
                "attacked_this_turn": inst in attacked_set
                if zname == "Battlefield"
                else False,
                "dealt_damage_this_turn": False,
                "dealt_combat_damage_this_turn": False,
            }
            wire_cards.append(card_entry)
            card_ids_present.add(inst)

    # Check viewer deck cards for unsupported names too (only for cards not yet seen,
    # we can still check them cleanly; if unsupported in unseen library, replace with
    # basic land in closed decklist? Wait: check visible cards strictly first!).
    if unsupported:
        raise UnsupportedCardsError(tuple(sorted(unsupported)))

    # Wire attachments (only to targets present on battlefield/graveyard).
    bf_or_gy_ids = {
        c["id"] for c in wire_cards if c["zone"] in ("Battlefield", "Graveyard")
    }
    for card in wire_cards:
        if card["zone"] != "Battlefield":
            continue
        host = attached_map.get(card["id"])
        if host is not None and host in bf_or_gy_ids:
            card["attached_to"] = {"kind": "card", "id": host}

    # Build stack items (ExternalPosition expects top-first; GRE ZoneType_Stack is bottom-first).
    wire_stack: list[dict[str, Any]] = []
    for inst in reversed(stack_raw_ids):
        obj = objects.get(inst)
        if not obj:
            continue
        ctrl_raw = obj.get("controllerSeatId") or obj.get("ownerSeatId")
        if ctrl_raw not in (1, 2):
            continue
        ctrl = ctrl_raw - 1
        obj_type = obj.get("type")
        if obj_type == "GameObjectType_Card":
            if inst not in card_ids_present:
                continue
            target_refs = []
            for tid in target_specs.get(inst, ()):
                if tid in card_ids_present:
                    target_refs.append({"kind": "card", "id": tid})
                elif tid in (1, 2):
                    target_refs.append({"kind": "player", "id": tid - 1})
            wire_stack.append(
                {
                    "id": inst,
                    "kind": "spell",
                    "controller": ctrl,
                    "source": {"kind": "card", "id": inst},
                    "announced": {
                        "target_groups": [target_refs] if target_refs else [],
                        "kicked": False,
                        "x": None,
                        "modes": [],
                    },
                    "ability": None,
                }
            )
        else:
            parent = obj.get("parentId")
            source_ref = (
                {"kind": "card", "id": parent}
                if type(parent) is int and parent in card_ids_present
                else None
            )
            wire_stack.append(
                {
                    "id": inst,
                    "kind": "trigger",
                    "controller": ctrl,
                    "source": source_ref,
                    "announced": {
                        "target_groups": [],
                        "kicked": False,
                        "x": None,
                        "modes": [],
                    },
                    "ability": None,
                }
            )

    # Build combat rows if we are in a combat phase.
    wire_combat: list[dict[str, Any]] = []
    if step in COMBAT_PHASES and method != "declareAttackers":
        bf_ids = {c["id"] for c in wire_cards if c["zone"] == "Battlefield"}
        blockers_by_attacker: dict[int, list[int]] = defaultdict(list)
        for inst in bf_ids:
            obj = objects.get(inst, {})
            for att_id in obj.get("blockInfo", {}).get("attackerIds", ()):
                if att_id in bf_ids:
                    blockers_by_attacker[att_id].append(inst)
        for inst in bf_ids:
            obj = objects.get(inst, {})
            if obj.get("attackState") != "AttackState_Attacking":
                continue
            target_id = obj.get("attackInfo", {}).get("targetId")
            if type(target_id) is int and target_id in bf_ids:
                defender = {"kind": "card", "id": target_id}
            else:
                defending_seat = (
                    (target_id - 1)
                    if target_id in (1, 2)
                    else (1 - (active if active is not None else viewer))
                )
                defender = {"kind": "player", "id": defending_seat}
            blockers = [
                {"kind": "card", "id": bid}
                for bid in blockers_by_attacker.get(inst, ())
            ]
            wire_combat.append(
                {
                    "attacker": {"kind": "card", "id": inst},
                    "defender": defender,
                    "blockers": blockers,
                    "blocked": bool(blockers)
                    or obj.get("blockState") == "BlockState_Blocked",
                }
            )

    # Seat counts & closed-decklist rosters.
    viewer_hand_len = sum(
        1 for c in wire_cards if c["zone"] == "Hand" and c["owner"] == viewer
    )
    opp = 1 - viewer
    opp_hand_size = int(zcounts[opp].get("HAND", 0))
    lib_sizes = {
        0: int(zcounts[0].get("LIBRARY", 0)),
        1: int(zcounts[1].get("LIBRARY", 0)),
    }

    wire_seats = []
    for s in (0, 1):
        wire_seats.append(
            {
                "id": s,
                "life": life_by_seat[s],
                "poison": 0,
                "hand_size": viewer_hand_len if s == viewer else opp_hand_size,
                "library_size": lib_sizes[s],
                "lands_played": facts.lands_played[s],
                "mana_pool": [],
                "cards_drawn": facts.cards_drawn[s],
                "spells_cast": facts.spells_cast[s],
                "life_gained": facts.life_gained[s],
                "life_lost": facts.life_lost[s],
            }
        )

    # Build supported deck rosters matching exact `visible + library + hidden`.
    decks: list[dict[str, int]] = [{}, {}]
    for s in (0, 1):
        visible = visible_non_tokens[s]
        needed_unseen = lib_sizes[s] + (0 if s == viewer else opp_hand_size)
        roster = Counter(visible)
        pad_land = next(
            (land for land in BASIC_LANDS if roster.get(land, 0) > 0), "Plains"
        )
        if s == viewer and viewer_deck:
            # Fill unseen library slots from the viewer's real Maindeck first.
            deck_counts = Counter(
                engine_card_name(name)
                for name in viewer_deck
                if name and not managym.unsupported_cards([engine_card_name(name)])
            )
            unseen_pool: list[str] = []
            for card_name, total in sorted(deck_counts.items()):
                leftover = max(0, total - visible.get(card_name, 0))
                unseen_pool.extend([card_name] * leftover)
            if len(unseen_pool) >= needed_unseen:
                unseen_pool = unseen_pool[:needed_unseen]
            else:
                unseen_pool.extend([pad_land] * (needed_unseen - len(unseen_pool)))
            roster.update(unseen_pool)
        else:
            if needed_unseen > 0:
                roster[pad_land] += needed_unseen
        decks[s] = dict(roster)

    setup = managym.GameSetup(
        [
            managym.PlayerConfig("Seat 1", decks[0]),
            managym.PlayerConfig("Seat 2", decks[1]),
        ],
        decklists=decklists,
        mana_payment=("auto", "auto"),
    )

    is_opening = method == "mulliganKeepHand"
    options: list[dict[str, Any]] = []
    min_val = 0
    max_val = 1
    if is_opening:
        min_val = facts.mulligan_count
        max_val = facts.mulligan_count
        options = [
            {
                "kind": "first_player",
                "source": None,
                "target": {"kind": "player", "id": facts.starting_seat},
                "name": None,
                "target_groups": [],
            }
        ]
    elif method in ("declareAttackers", "declareBlockers"):
        min_val = 0
        max_val = 0

    decision_payload: dict[str, Any] = {
        "type": "decision",
        "method": method,
        "position": {
            "viewer": viewer,
            "turn": 0 if is_opening else max(1, turn_no),
            "phase": None if is_opening else step,
            "active_player": None
            if is_opening
            else (active if active is not None else viewer),
            "priority_player": None
            if is_opening
            else (viewer if method == "chooseSpellAbilityToPlay" else active),
            "seats": wire_seats,
            "cards": wire_cards,
            "stack": wire_stack,
            "resolving": None,
            "combat": wire_combat,
        },
        "options": options,
        "min": min_val,
        "max": max_val,
        "trigger_confirmation": None,
    }
    return decision_payload, setup


def reconstruct_position(
    message: dict[str, Any],
    viewer_seat: int,
    cards: ArenaCardCatalog,
    facts: TurnFacts,
    viewer_deck: tuple[str, ...] = (),
    *,
    seed: int = 42,
    decklists: str = "closed",
) -> ReconstructedPosition:
    """Rebuild a live `managym.Env` + `Observation` at this GRE state."""
    turn = message.get("turnInfo") or {}
    turn_no = int(turn.get("turnNumber") or 0)
    active_raw = turn.get("activePlayer")
    step = _gre_step_name(message)

    methods: list[str] = []
    if turn_no == 0:
        methods = ["mulliganKeepHand"]
    elif step == "COMBAT_DECLARE_ATTACKERS" and active_raw == viewer_seat:
        has_attacking = any(
            obj.get("attackState") == "AttackState_Attacking"
            for obj in message.get("gameObjects", ())
        )
        methods = (
            ["declareAttackers", "chooseSpellAbilityToPlay"]
            if not has_attacking
            else ["chooseSpellAbilityToPlay"]
        )
    elif step == "COMBAT_DECLARE_BLOCKERS" and active_raw != viewer_seat:
        has_attacking = any(
            obj.get("attackState") == "AttackState_Attacking"
            for obj in message.get("gameObjects", ())
        )
        has_blocking = any(
            obj.get("blockInfo", {}).get("attackerIds")
            for obj in message.get("gameObjects", ())
        )
        methods = (
            ["declareBlockers", "chooseSpellAbilityToPlay"]
            if has_attacking and not has_blocking
            else ["chooseSpellAbilityToPlay"]
        )
    elif step is not None:
        methods = ["chooseSpellAbilityToPlay"]
    else:
        raise managym.AgentError("Position has no playable Magic phase or step.")

    last_error: Exception | None = None
    for method in methods:
        payload, setup = _build_external_payload(
            message,
            viewer_seat,
            cards,
            facts,
            viewer_deck,
            method=method,
            decklists=decklists,
        )
        try:
            env, public_ids, loss = _build_external_position(
                json.dumps(payload), setup, seed=seed
            )
            obs = env.decision_observation()
            return ReconstructedPosition(
                env=env,
                setup=setup,
                observation=obs,
                method=method,
                public_ids=public_ids,
                opaque_stack_ids=tuple(loss.opaque_stack_ids),
                truncated=bool(loss.truncated),
            )
        except managym.AgentError as exc:
            last_error = exc
            continue
    assert last_error is not None
    raise last_error
