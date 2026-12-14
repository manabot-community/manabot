"""Canonical play callbacks for search runs that attribute lift to decisions."""

from etude.eval.records import Match
from etude.eval.result import Result
from etude.spec import Input

from manabot.eval.pairing import PairingSpec
from manabot.eval.search_benchmark import SearchDeal, play_search_match, search_pairing
from manabot.recipes.limited_pools import corpus_input, corpus_path


def fdn_input() -> Input:
    return corpus_input("FDN")


def fdn_pairing(deal: SearchDeal) -> PairingSpec:
    return search_pairing(deal, corpus=fdn_input(), path=corpus_path("FDN"))


def require_full_offers(result: Result) -> Result:
    if any(
        row["root_truncated"] or row["truncated_decisions"]
        for row in result.tables["search_decisions"]
    ):
        raise ValueError(
            "search attribution requires every native offer at roots and rollout steps"
        )
    return result


def play_tla(match: Match[SearchDeal]) -> Result:
    return require_full_offers(play_search_match(match))


def play_fdn(match: Match[SearchDeal]) -> Result:
    return require_full_offers(play_search_match(match, pairing=fdn_pairing))
