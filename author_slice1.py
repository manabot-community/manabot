import gzip, json, re

BULK = "/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"

def sel(zones, whose=None, **pred):
    d = {"select": "Each", "clause": {"zones": zones}}
    if whose:
        d["clause"]["whose"] = whose
    d["clause"].update(pred)
    return d

def count(of):
    return {"value": "Objects", "of": of}

def cmp(left, op, right):
    return {"if": "Compare", "left": left, "op": op, "right": right}

def matching(who=None, another=False, **pred):
    m = {}
    if who:
        m["whose"] = {"controlled_by": who}
    m["predicate"] = pred
    if another:
        m["another"] = True
    return {"Matching": m}

def trig(condition, program, intervening=None):
    t = {"condition": condition}
    if intervening:
        t["intervening_if"] = intervening
    t["program"] = program
    return {"Triggered": t}

def etb(program, subject="This", intervening=None):
    return trig({"when": "EntersTheBattlefield", "subject": subject}, program, intervening)

def target(spec, effects, lo=1, hi=1):
    return {"effect": "TargetClause", "requirement": {"spec": spec, "min": lo, "max": hi}, "effects": effects}

def select(frm, effects, max_, predicate=None, if_declined=None, **extra):
    d = {"effect": "SelectCards", "from": frm}
    if predicate:
        d["predicate"] = predicate
    d.update(extra)
    d["max"] = max_
    d["effects"] = effects
    if if_declined:
        d["if_declined"] = if_declined
    return d

draw = lambda n: {"effect": "DrawCards", "count": n}
bottom = {"effect": "Move", "library_end": "Bottom", "what": "Selected", "to": "Library"}
you = {"controlled_by": "You"}
opp = {"controlled_by": "Opponent"}
creature_types = ["Creature", "Planeswalker", "Battle"]
ward1 = {"Ward": {"Mana": "{1}"}}

# key -> (scryfall_id, extra fields, extra back-face fields)
CARDS = {
    "ala.knight_of_the_white_orchid": ("642c6354-4dab-45c9-a1a6-57bd16f16e30", {
        "keywords": ["first_strike"],
        "abilities": [etb(
            [{"effect": "May", "effects": [select(
                {"Zone": "Library"},
                [{"effect": "Move", "what": "Selected", "to": "Battlefield"}, "ShuffleLibrary"],
                1, {"subtype": "Plains"}, ["ShuffleLibrary"])]}],
            intervening=cmp(count(sel(["Battlefield"], opp, card_type="Land")), "Gt",
                            count(sel(["Battlefield"], you, card_type="Land"))))],
    }, None),
    "dom.wizards_lightning": ("59bf371a-164c-4db8-9207-197c2e7c3c10", {
        "spell_effects": [{"effect": "DealDamage", "amount": 3, "what": {
            "select": "Target", "players": "AnyPlayer", "zones": ["Battlefield"], "card_types_any": creature_types}}],
        "statics": [{"static": "CostModification", "subject": "This",
                     "condition": cmp(count(sel(["Battlefield"], you, subtype="Wizard")), "Ge", 1),
                     "change": {"Reduce": {"amount": {"Generic": 2}}}}],
    }, None),
    "frf.temporal_trespass": ("a08b7a1e-b404-41ea-875f-b3468501cb4b", {
        "mana_assists": ["Delve"],
        "spell_effects": [{"effect": "TakeExtraTurn"}, {"effect": "Move", "what": "This", "to": "Exile"}],
    }, None),
    "jou.eidolon_of_the_great_revel": ("a6c10816-e825-452a-90b0-80eb9f20bd6d", {
        "abilities": [trig({"when": "Casts", "who": "AnyPlayer", "predicate": {"max_mana_value": 3}},
                           [{"effect": "DealDamage", "amount": 2, "what": {"Players": "TriggeringPlayer"}}])],
    }, None),
    "khm.reidane_god_of_the_worthy": ("3606519e-5677-4c21-a34e-be195b6669fa", {
        "keywords": ["flying", "vigilance"],
        "statics": [{"static": "CostModification", "subject": {"subject": "Spells",
                     "predicate": {"min_mana_value": 4, "none_of": [{"card_type": "Creature"}]}, "origin": "Any"},
                     "who": "Opponent", "change": {"Increase": {"Mana": "{2}"}}}],
        "replacement_effects": [{"replace": "EntersTapped", "on": matching("Opponent", card_type="Land", supertype="snow")}],
        "modal_back": True,
    }, {
        "abilities": [trig(
            {"when": "BecomesTargeted", "subject": matching("You", another=True), "players": "You"},
            [{"effect": "CounterUnlessPays", "what": "Triggering", "cost": {"Mana": "{1}"}}])],
        "replacement_effects": [{"replace": "ModifyDamage",
            "source": {"Matching": {"whose": opp}},
            "recipient": {"Matching": {"players": "You", "whose": you, "permanents": {}}},
            "transform": {"Prevent": 1}}],
    }),
    "ktk.stubborn_denial": ("6f8626c4-306f-4e9d-8840-2bb73fe87e87", {
        "spell_effects": [target({"zones": ["Stack"], "none_of": [{"card_type": "Creature"}]}, [
            {"effect": "If", "condition": cmp(count(sel(["Battlefield"], you, card_type="Creature", min_power=4)), "Ge", 1),
             "then": [{"effect": "Counter", "what": "Target"}],
             "otherwise": [{"effect": "CounterUnlessPays", "what": "Target", "cost": {"Mana": "{1}"}}]}])],
    }, None),
    "mat.coppercoat_vanguard": ("d786f05d-78a2-41b6-a185-111e8c1b216b", {
        "statics": [{"static": "Continuous", "scope": matching("You", another=True, subtype="Human"),
                     "modifications": [{"ModifyPt": {"power": 1, "toughness": 0}}, {"GrantStatic": ward1}]}],
    }, None),
    "mid.lunarch_veteran": ("d2704743-2e23-40b9-a367-c73d2db45afc", {
        "abilities": [etb([{"effect": "GainLife", "amount": 1}],
                          subject=matching("You", another=True, card_type="Creature"))],
        "statics": [{"static": "PlayPermission", "from": {"ThisCard": "Graveyard"}, "who": "You", "keyword": "Disturb",
                     "terms": {"face": "TransformedBack", "cost": {"Mana": "{1}{W}"}}}],
    }, {
        "keywords": ["flying"],
        "abilities": [trig({"when": "LeavesTheBattlefield", "subject": matching("You", another=True, card_type="Creature")},
                           [{"effect": "GainLife", "amount": 1}])],
        "replacement_effects": [{"replace": "GraveyardInstead", "what": "This", "to": "Exile"}],
    }),
    "mom.knight_errant_of_eos": ("ab2ad652-2406-491a-9f22-23e974f943d7", {
        "mana_assists": ["Convoke"],
        "abilities": [etb([select(
            {"LibraryTop": 6},
            [{"effect": "Reveal", "what": "Selected"}, {"effect": "Move", "what": "Selected", "to": "Hand"}, "ShuffleLibrary"],
            2, {"card_type": "Creature"}, ["ShuffleLibrary"],
            max_mana_value=count({"PaidToward": "Convoke"}))])],
    }, None),
    "mom.volcanic_spite": ("69490262-afc2-4692-8fac-b771a972c8f8", {
        "spell_effects": [
            {"effect": "DealDamage", "amount": 3, "what": {"select": "Target", "zones": ["Battlefield"], "card_types_any": creature_types}},
            select({"Zone": "Hand"}, [bottom, {"effect": "If", "condition": "Moved", "then": [draw(1)]}], 1, min=0)],
    }, None),
    "neo.greasefang_okiba_boss": ("56a0d43b-4d38-40a7-be6c-8324ab3bf773", {
        "abilities": [trig({"when": "BeginningOf", "step": "Combat", "whose": "You"}, [target(
            {"zones": ["Graveyard"], "whose": {"owned_by": "You"}, "subtype": "Vehicle"}, [
                {"effect": "Move", "what": "Target", "to": "Battlefield"},
                {"effect": "ApplyContinuous", "affected": "Moved", "modification": {"AddKeywords": ["haste"]}, "duration": "Indefinite"},
                {"effect": "CreateDelayedTrigger", "event": {"Whenever": {"when": "BeginningOf", "step": "End", "whose": "You"}},
                 "frequency": "Once", "expiry": "Never", "remember": "Moved",
                 "program": [{"effect": "Move", "what": "Remembered", "to": "Hand"}]}])])],
    }, None),
    "neo.moon_circuit_hacker": ("c6e466d1-943d-41e6-a47d-c9d951ca4262", {
        "activated_abilities": [{"costs": [{"cost": "ReturnToHand", "predicate": {"card_type": "Creature"}}],
            "zone": "Hand", "ninjutsu": True, "mana_cost": "{U}",
            "effects": [{"effect": "Move", "what": "This", "to": "Battlefield", "tapped": True, "attacking": True}]}],
        "abilities": [trig({"when": "DealsCombatDamage", "subject": "This", "to": "AnyPlayer", "per": "Object"},
            [{"effect": "May", "effects": [draw(1), {"effect": "If",
                "condition": {"Not": {"if": "SourceMatches", "entered_this_turn": True}},
                "then": [{"effect": "Discard", "count": 1}]}]}])],
    }, None),
    "ori.faerie_miscreant": ("1c487f1a-a51d-449c-827d-c7b9381acb34", {
        "keywords": ["flying"],
        "abilities": [etb([draw(1)], intervening=cmp(count({
            "select": "Each", "clause": {"zones": ["Battlefield"], "whose": you, "card_type": "Creature",
                                         "named": "Faerie Miscreant"}, "except": "This"}), "Ge", 1))],
    }, None),
    "soi.thalias_lieutenant": ("fe162594-2332-4816-a9e1-57eb19b12651", {
        "abilities": [
            etb([{"effect": "PutCounters", "on": {"select": "Each", "clause": {"zones": ["Battlefield"], "whose": you, "subtype": "Human"}, "except": "This"},
                  "kind": "plus_one_plus_one", "amount": 1}]),
            etb([{"effect": "PutCounters", "on": "This", "kind": "plus_one_plus_one", "amount": 1}],
                subject=matching("You", another=True, subtype="Human"))],
    }, None),
    "znr.valakut_awakening": ("228e551e-023a-4c9a-8f32-58dae6ffdf7f", {
        "spell_effects": [select({"Zone": "Hand"},
            [bottom, draw({"value": "Arithmetic", "op": "Add", "left": count("Moved"), "right": 1})],
            {"value": "Player", "who": "You", "quantity": "CardsInHand"}, if_declined=[draw(1)], min=0)],
        "modal_back": True,
    }, {
        "mana_abilities": [{"mana": "{R}"}],
        "replacement_effects": [{"replace": "EntersTapped", "on": "This"}],
    }),
}

wanted = {v[0] for v in CARDS.values()}
printed = {}
with gzip.open(BULK, "rt") as f:
    for line in f:
        line = line.strip().rstrip(",")
        if line.startswith("{") and any(i in line for i in wanted):
            c = json.loads(line)
            if c["id"] in wanted:
                printed[c["id"]] = c

COLORS = {"W": "White", "U": "Blue", "B": "Black", "R": "Red", "G": "Green"}

def face(c, extra, colors=None):
    d = {"name": c["name"]}
    if c.get("mana_cost"):
        d["mana_cost"] = c["mana_cost"]
    if colors:
        d["color_override"] = [COLORS[x] for x in colors]
    left, _, right = c["type_line"].partition(" — ")
    words = left.split()
    supers = [w for w in words if w in ("Legendary", "Snow", "Basic")]
    if supers:
        d["supertypes"] = supers
    d["types"] = [w for w in words if w not in supers]
    if right:
        d["subtypes"] = right.split()
    for k in ("power", "toughness"):
        if k in c:
            d[k] = int(c[k])
    d.update(extra)
    d["text_box"] = c.get("oracle_text", "")
    return d

for key, (sid, extra, back) in CARDS.items():
    c = printed[sid]
    faces = c.get("card_faces", [c])
    d = {"key": key, "scryfall_id": sid, **face(faces[0], extra)}
    if back is not None:
        indicator = faces[1].get("color_indicator")
        d["back_face"] = face(faces[1], back, indicator)
    path = f"managym/cards/data/{key.split('.')[0]}.json"
    text = open(path).read()
    assert f'"{key}"' not in text, key
    blob = "  " + json.dumps(d, indent=2, ensure_ascii=False).replace("\n", "\n  ")
    after = [m for m in re.finditer(r'^  \{\s*"key": "([^"]+)"', text, re.M) if m.group(1) > key]
    if after:
        at = after[0].start()
        text = text[:at] + blob + ",\n" + text[at:]
    else:
        at = text.rstrip().rfind("]")
        text = text[:at].rstrip() + ",\n" + blob + "\n]\n"
    json.loads(text)
    open(path, "w").write(text)
    print("ok", key)
