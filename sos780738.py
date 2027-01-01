from __future__ import annotations
from functools import cache
from collections.abc import Mapping,Sequence
import json,re
import numpy as np
import managym
from manabot.sim.heuristic import HeuristicPlayer
STATS_NAMES = list(range(13))
CARD_FEATURE_DIM = 21
_COLOR_ORDER = ("W", "U", "B", "R", "G", "C")
_COLOR_INDEX = {c: i for i, c in enumerate(_COLOR_ORDER)}
_BASIC_NAMES = frozenset({"Plains", "Island", "Swamp", "Mountain", "Forest"})
def _extract_mana_sources(definition: Mapping[str, object]) -> np.ndarray:
    """Return 6D WUBRGC mana-source indicator vector for one card definition."""
    sources = np.zeros(6, dtype=np.float32)
    for ability in definition.get("mana_abilities") or ():
        if not isinstance(ability, Mapping):
            continue
        mana = ability.get("mana")
        if isinstance(mana, Mapping):
            vec = mana.get("mana")
            if isinstance(vec, Sequence) and len(vec) >= 6:
                for i in range(6):
                    if vec[i] > 0:
                        sources[i] = 1.0
    text = str(definition.get("text_box") or "")
    lower = text.lower()
    outputs = re.findall(r"\badd ([^.;\n]+)", lower)
    for output in outputs:
        for symbol in re.findall(r"\{([WUBRGC])\}", output.upper()):
            sources[_COLOR_INDEX[symbol]] = 1.0
        if (
            "mana of any color" in output
            or "mana of any one color" in output
            or "mana of any combination" in output
        ):
            sources[:5] = 1.0
    if "search your library for a basic land" in lower or (
        "search your library for up to two basic land" in lower
    ):
        sources[:5] = 1.0
    return sources


@cache
def catalog_card_features() -> np.ndarray:
    """21D per-card heuristic features `[catalog_defs, 21]` for every definition."""
    definitions = json.loads(managym.card_definitions_json())
    table = np.zeros((len(definitions), CARD_FEATURE_DIM), dtype=np.float32)
    pip_index = {"White": 0, "Blue": 1, "Black": 2, "Red": 3, "Green": 4}
    for row, definition in zip(table, definitions, strict=True):
        types = definition["types"].get("types", ())
        is_land = "Land" in types
        row[5] = 1.0 if is_land else 0.0
        row[6] = 1.0 if "Creature" in types else 0.0
        row[7] = 1.0 if ("Instant" in types or "Sorcery" in types) else 0.0
        if not is_land:
            cost = definition.get("mana_cost") or {}
            bucket = min(5, max(1, cost.get("mana_value", 0))) - 1
            row[8 + bucket] = 1.0
            if cost:
                row[:5] = cost["cost"][:5]
                for pair in cost.get("hybrid", ()):
                    for color in pair:
                        if color in pip_index:
                            row[pip_index[color]] += 0.5
                for color in cost.get("monocolored_hybrid") or ():
                    if color in pip_index:
                        row[pip_index[color]] += 0.5
            if not row[:5].any():
                for color in definition.get("color_override") or ():
                    if color in pip_index:
                        row[pip_index[color]] = 1.0
        sources = _extract_mana_sources(definition)
        row[len(STATS_NAMES) : len(STATS_NAMES) + 6] = sources
        is_basic = "basic" in (definition.get("supertypes") or ())
        row[len(STATS_NAMES) + 6] = 1.0 if is_basic else 0.0
        row[len(STATS_NAMES) + 7] = 1.0 if sources[:5].sum() >= 2.0 else 0.0
    table.flags.writeable = False
    return table
@cache
def _world_name_to_def_map() -> dict[str, int]:
    world_pool = managym.content_pool(managym.WORLD_SETUP)["definitions"]
    return {
        row["registry_name"]: int(row["card_def_id"])
        for row in world_pool
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }


def build_sealed_auto_deck(
    set_code: str, seed: int
) -> managym.PlayerConfig:
    """Build a legal 40-card 2-color Limited deck from a sealed pool (zero human data)."""
    collation = managym.format.BoosterCollation.of_set(set_code.lower())
    pool = collation.open_sealed(seed)
    pool_cards = dict(pool.cards)
    basics = ("Plains", "Island", "Swamp", "Mountain", "Forest")
    defs = catalog_card_features()
    name_to_def = _world_name_to_def_map()

    # Score each of the 5 colors by playable spell count in the sealed pool.
    color_counts = np.zeros(5, dtype=np.float32)
    for name, count in pool_cards.items():
        if name in basics or name not in name_to_def:
            continue
        row = defs[name_to_def[name]]
        if row[5] > 0:  # land
            continue
        pips = row[:5]
        if pips.sum() > 0:
            color_counts += (pips > 0).astype(np.float32) * count
    top2 = np.argsort(-color_counts, kind="stable")[:2]
    chosen_colors = {int(top2[0]), int(top2[1])}

    main: dict[str, int] = {}
    chosen_pips = np.zeros(5, dtype=np.float32)
    on_color_spells: list[tuple[int, str, int]] = []
    other_spells: list[tuple[int, str, int]] = []
    for name, count in sorted(pool_cards.items()):
        if name in basics or name not in name_to_def:
            continue
        row = defs[name_to_def[name]]
        pips = row[:5]
        req = {i for i in range(5) if pips[i] > 0}
        is_land = row[5] > 0
        if is_land:
            continue
        if req <= chosen_colors:
            on_color_spells.append((0 if req else 1, name, count))
        else:
            other_spells.append((len(req - chosen_colors), name, count))

    on_color_spells.sort()
    other_spells.sort()
    spell_total = 0
    for _, name, count in (*on_color_spells, *other_spells):
        if spell_total >= 23:
            break
        take = min(count, 23 - spell_total)
        main[name] = take
        spell_total += take
        chosen_pips += defs[name_to_def[name]][:5] * take

    lands_needed = 40 - spell_total
    c0, c1 = int(top2[0]), int(top2[1])
    p0, p1 = float(chosen_pips[c0]), float(chosen_pips[c1])
    total_p = max(1e-6, p0 + p1)
    n0 = max(1, min(lands_needed - 1, round(lands_needed * p0 / total_p)))
    n1 = lands_needed - n0
    main[basics[c0]] = n0
    main[basics[c1]] = n1
    side = {
        name: cnt - main.get(name, 0)
        for name, cnt in pool_cards.items()
        if cnt > main.get(name, 0)
    }
    return managym.Deck(main, side).player()
heuristic = HeuristicPlayer(max_actions=64)
players = [build_sealed_auto_deck("SOS", seed) for seed in [780738,780739]]
env = managym.Env(seed=780738, skip_trivial=True)
obs, _ = env.reset(players)
for step in range(1000):
    idx = heuristic.act(env,obs)
    if 18 <= step <= 22:
        print(step, idx, [a.description or str(a.action_type) for a in obs.action_space.actions])
    if step == 20:
        print("Board", [p.characteristics.name for p in obs.agent_permanents])
        print([(c.id, c.characteristics.name, str(c.zone)) for c in obs.agent_cards if "Graveyard" in str(c.zone) or "Hand" in str(c.zone)])
        print([a.focus for a in obs.action_space.actions])
        assert not any("Tome Blast" in (a.description or "") and "flashback" in a.description for a in obs.action_space.actions)
    obs, _, term, trunc, _ = env.step(idx)
    if term or trunc:
        print("steps",step+1,"term",term,"trunc",trunc)
        assert step > 21 and term and not trunc
        break
else:
    raise AssertionError("did not finish")
