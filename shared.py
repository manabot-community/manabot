from pathlib import Path
p=Path('scripts/external_census.py')
s=p.read_text()
s=s[:s.index('def catalog_faces(')]+'''def catalog_cards(root: Path) -> Iterator[dict]:
    cards = root / CARD_ROOT
    for card_set in card_sets(cards):
        yield from json.loads((cards / "data" / f"{card_set}.json").read_text("utf-8"))


def face_names(row: dict) -> Iterator[str]:
    front = name_key(row["key"].partition(".")[2])
    if front not in BASICS:
        yield front
    if back := row.get("back_face"):
        yield name_key(back["name"])


def catalog_faces(root: Path) -> dict[str, str]:
    """Map each normalized non-basic face name to its set-qualified catalog key."""
    return {name: row["key"] for row in catalog_cards(root) for name in face_names(row)}


'''+s[s.index('def git('):]
p.write_text(s)
p=Path('scripts/judge_qa_census.py')
s=p.read_text().replace('    from .card_tests import CARD_ROOT, card_sets\n','').replace('    from card_tests import CARD_ROOT, card_sets\n','').replace('BASICS, catalog_faces, name_key','BASICS, catalog_cards, face_names, name_key')
a=s.index('    names = catalog_faces(root)')
b=s.index('    return names',a)
s=s[:a]+'''    names = {}
    for row in catalog_cards(root):
        front, key = row["name"], row["key"]
        for face in face_names(row):
            names[face] = key
        if (printed := name_key(front)) not in BASIC_NAMES:
            names[printed] = key
        if back := row.get("back_face"):
            names[name_key(f"{front} // {back['name']}")] = key
        if inset := row.get("inset"):
            if "Split" in inset:
                for half in inset["Split"].values():
                    names[name_key(half["name"])] = key
            else:
                (spell,) = inset.values()
                names[name_key(spell["name"])] = key
                names[name_key(f"{front} // {spell['name']}")] = key
'''+s[b:]
s=s.replace('from html import unescape','from functools import cached_property\nfrom html import unescape').replace('    @property\n    def names(self) -> set[str]:\n        return {name_key(card) for card in self.cards} - BASIC_NAMES','    @cached_property\n    def names(self) -> frozenset[str]:\n        return frozenset(name_key(card) for card in self.cards) - BASIC_NAMES')
s=s.replace('if args.set and not any(\n                    key.partition(".")[0] in args.set for key in linked\n                )','if args.set and not any(\n                    name in faces and faces[name].partition(".")[0] in args.set for name in question.names\n                )')
p.write_text(s)
p=Path('tests/infra/test_judge_qa_census.py')
s=p.read_text().replace('tmp_path / census.CARD_ROOT / "data"','tmp_path / "managym/cards/data"').replace('census, "catalog_faces"', 'census, "catalog_names"')
p.write_text(s)
