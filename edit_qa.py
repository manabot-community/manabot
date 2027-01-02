from pathlib import Path
p=Path("scripts/judge_qa_census.py")
s=p.read_text().replace('Audit the closed-catalog Cranial Insertion questions against the judge Q&A ledger.', 'Mine catalogued Cranial Insertion questions and audit the judge Q&A ledger.').replace('    from .external_census', '    from .card_tests import CARD_ROOT, card_sets\n    from .external_census').replace('    from external_census', '    from card_tests import CARD_ROOT, card_sets\n    from external_census')
s=s.replace('    @property\n    def url(self) -> str:\n        if self.anchor', '''    @property
    def names(self) -> set[str]:
        return {name_key(card) for card in self.cards} - BASIC_NAMES

    @property
    def url(self) -> str:
        if self.anchor''')
s=s[:s.index('def in_scope')] + '''def catalog_names(root: Path) -> dict[str, str]:
    """Extend XMage's face names with the archive's inset and combined links."""
    names = catalog_faces(root)
    cards = root / CARD_ROOT
    for code in card_sets(cards):
        for row in json.loads((cards / "data" / f"{code}.json").read_text("utf-8")):
            front, key = row["name"], row["key"]
            if name_key(front) not in BASIC_NAMES:
                names[name_key(front)] = key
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
    return names


def required(question: Question, catalog: dict[str, str]) -> bool:
    names = question.names
    return question.column.id in FOUNDATIONS_COLUMNS or (
        names <= catalog.keys() and (
            question.column.id in QUIZ_COLUMNS
            or any(catalog[name].partition(".")[0] in SETS for name in names)
        )
    )


def candidate(question: Question, catalog: dict[str, str]) -> bool:
    if required(question, catalog):
        return True
    names = question.names
    return bool(question.anchor and names and names <= catalog.keys())


''' + s[s.index('def ignored_witnesses'):]
a=s.index("def check(")
b=s.index("    rows: dict",a)
c=s.index("        if url not in anchors",b)
s=s[:a]+'''def ledger() -> dict[str, dict]:
'''+s[b:s.index("    stale =",b)]+s[s.index("    for number,",b):c]+'''    return rows


'''+s[a:b]+'''    rows = ledger()
    stale = []
    anchors = {question.url for question in scanned if question.anchor}
    for url, row in rows.items():
'''+s[c:]
s=s.replace('    missing = candidates.keys() - rows.keys()', '''    mandatory = {url for url, q in candidates.items() if required(q, faces)}
    missing = mandatory - rows.keys()''').replace('statuses = Counter(row["status"] for row in covered)','statuses = Counter(rows[url]["status"] for url in mandatory & rows.keys())').replace('print(f"in-scope mined: {len(candidates)} ({by_status(statuses)})")','''print(f"required: {len(mandatory)} ({by_status(statuses)})")
    unmined = len(candidates) - len(covered)
    print(f"candidates: {len(candidates)}, rows {len(covered)} ({unmined} unmined)")''')
s=s.replace('dest="command", required=True','dest="command"').replace('    commands.add_parser("mine")','''    mine = commands.add_parser("mine")
    mine.add_argument("--unmined", action="store_true")
    mine.add_argument("--set", action="append", default=[], type=str.lower)
    mine.add_argument("--card", action="append", default=[], type=name_key)''').replace("faces = catalog_faces(ROOT)", "faces = catalog_names(ROOT)").replace("if in_scope(question, faces)", "if candidate(question, faces)")
s=s.replace('            for question in candidates.values():','''            mined = ledger() if args.unmined else {}
            cards = {faces.get(name, name) for name in args.card}
            for url, question in candidates.items():
                if url in mined:
                    continue
                linked = {faces.get(name, name) for name in question.names}
                if cards and cards.isdisjoint(linked):
                    continue
                if args.set and not any(key.partition(".")[0] in args.set for key in linked):
                    continue''')
p.write_text(s)
