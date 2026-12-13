"""Load playable deck populations for held-out checkpoint probes."""

from manabot.data import ROOT, fetch_data, load_manifest
from manabot.pools import POPULATIONS, corpus_relpath
from manabot.recipes.limited_pools import deck, read_playable_pools
import managym

FDN_POOLS = corpus_relpath("FDN")
TLA_POOLS = corpus_relpath("TLA")
_CORPORA = {p.lower(): corpus_relpath(p) for p in POPULATIONS}
LIMITED_POPULATIONS = ("tla-fdn", *_CORPORA)
PROBE_POPULATIONS = (*LIMITED_POPULATIONS, "elemental")


def deck_populations(population: str) -> list[tuple[managym.Deck, ...]]:
    if population == "elemental":
        pack = "elemental-world-v2"
        return [
            tuple(
                managym.authored_deck_setup(pack, key).deck
                for key in managym.authored_deck_keys(pack)
            )
        ]
    if population == "tla-fdn":
        paths = [TLA_POOLS, FDN_POOLS]
    else:
        paths = [_CORPORA[population.lower()]]
    manifest = load_manifest()
    fetch_data(paths, manifest=manifest)
    groups = [
        tuple(
            deck(pool)
            for pool in read_playable_pools(
                ROOT / path, manifest.files[path].sha256, "held_out"
            )
        )
        for path in paths
    ]
    if any(len(decks) < 2 for decks in groups):
        raise ValueError(
            "each selected held-out population requires two playable decks"
        )
    return groups
