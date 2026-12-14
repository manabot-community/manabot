"""The shared Limited registry: manifest identity, formats and split readers."""

from hashlib import sha256
from pathlib import Path

from etude.spec import Input
import pytest

from experiments import deck_schedule_eval
from manabot.data import load_manifest
from manabot.eval import probe_decks
from manabot.pools import (
    POPULATIONS,
    Pool,
    PoolCorpus,
    PoolProvenance,
    corpus_relpath,
    held_out_ids,
)
from manabot.recipes import limited_pools, tla_trophy_pools
import managym
from scripts.cards.seventeen_lands import trophy_corpus_paths


def test_every_population_is_pinned_by_the_manifest() -> None:
    manifest = load_manifest()
    inputs = [limited_pools.corpus_input(p, manifest=manifest) for p in POPULATIONS]
    paths = {
        path
        for path in manifest.files
        if Path(path).match("experiments/data/*/pools-v*/corpus.json")
    }
    paths.remove("experiments/data/mtg282/pools-v2/corpus.json")  # TLA pilot
    assert paths == {corpus_relpath(p) for p in POPULATIONS}
    for p in POPULATIONS:
        assert corpus_relpath(p) == trophy_corpus_paths(p.lower()).pools
    assert {i.uri for i in inputs} == {
        (limited_pools.ROOT / path).as_uri() for path in paths
    }
    assert len({i.sha256 for i in inputs}) == len(POPULATIONS)
    assert len({i.name for i in inputs}) == len(POPULATIONS)


def test_frozen_tla_helpers_use_the_staged_input(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("ETUDE_INPUTS_DIR", str(tmp_path))
    assert tla_trophy_pools.POOLS == corpus_relpath("TLA")
    assert tla_trophy_pools.corpus_input() == limited_pools.corpus_input("TLA")
    assert tla_trophy_pools.corpus_path() == tmp_path / "pools.json"
    with pytest.raises(FileNotFoundError):
        tla_trophy_pools.playable("train")


def test_probe_populations_use_the_pinned_held_out_splits(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    manifest = load_manifest()
    monkeypatch.setattr(probe_decks, "load_manifest", lambda: manifest)
    monkeypatch.setattr(probe_decks, "fetch_data", lambda paths, **kwargs: None)
    reads = []
    pools = [
        Pool(id=name, cards={}, human_build={name: 40}, split="held_out")
        for name in ("Island", "Forest")
    ]

    def read(path: Path, digest: str, split: str) -> list[Pool]:
        relative = path.relative_to(probe_decks.ROOT).as_posix()
        assert manifest.files[relative].sha256 == digest
        assert split == "held_out"
        reads.append(relative)
        return pools

    monkeypatch.setattr(probe_decks, "read_playable_pools", read)
    for p in POPULATIONS:
        assert len(probe_decks.deck_populations(p.lower())[0]) == 2
    assert reads == [corpus_relpath(p) for p in POPULATIONS]
    assert len(probe_decks.deck_populations("tla-fdn")) == 2
    assert reads[-2:] == [corpus_relpath("TLA"), corpus_relpath("FDN")]
    pools.pop()
    with pytest.raises(ValueError, match="two playable decks"):
        probe_decks.deck_populations("HOB")


def test_probe_clis_accept_every_set(tmp_path: Path) -> None:
    from scripts import credit_assignment_probe, run_value_lens

    args = ["--checkpoint", __file__, "--out-dir", str(tmp_path), "--population"]
    for p in POPULATIONS:
        code = p.lower()
        assert (
            credit_assignment_probe.arguments(["filter-replay", *args, code]).population
            == code
        )
        assert run_value_lens.arguments(["capture", *args, code]).population == code


def test_scheduled_populations_keep_their_frozen_inputs() -> None:
    for population in deck_schedule_eval.POPULATIONS:
        assert limited_pools.corpus_input(
            population
        ) == deck_schedule_eval.corpus_input(population)
        assert limited_pools.corpus_path(population) == deck_schedule_eval.corpus_path(
            population
        )


@pytest.mark.parametrize("population", POPULATIONS)
def test_every_format_admits_basics(population: limited_pools.Population) -> None:
    fmt = limited_pools.limited_format(population)
    assert fmt.issues({"Island": 40}, pool=managym.CardPool({})) == []


@pytest.mark.parametrize(
    ("population", "bonus"),
    [
        ("MSH", "Anthem of Champions"),
        ("SPM", "Beast Within"),
    ],
)
def test_formats_use_their_own_bonus_sheet(
    population: limited_pools.Population, bonus: str
) -> None:
    fmt = limited_pools.limited_format(population)
    pool = managym.CardPool({bonus: 1})
    assert fmt.issues({bonus: 1, "Island": 39}, pool=pool) == []


def test_spm_excludes_msh_only_bonus_cards() -> None:
    fmt = limited_pools.limited_format("SPM")
    pool = managym.CardPool({"Anthem of Champions": 1})
    with pytest.raises(ValueError, match="Anthem of Champions: not legal"):
        fmt.issues({"Anthem of Champions": 1, "Island": 39}, pool=pool)


def test_readers_keep_split_positions_and_filter_unsupported_pools(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    ids = ("a", "b", "c", "d")
    held_out = held_out_ids(ids, 2)
    unsupported = sorted(held_out)[0]
    corpus = PoolCorpus(
        provenance=PoolProvenance(
            source_corpus_sha256="a" * 64,
            source_dump_sha256="b" * 64,
            url="https://example.invalid",
            attribution="test",
            license="test",
            held_out_count=2,
            basic_lands=("Island",),
            human_build_indexes={i: 0 for i in ids},
        ),
        pools=tuple(
            Pool(
                id=i,
                cards={"Not A Card" if i == unsupported else "Llanowar Elves": 2},
                human_build={"Island": 40},
                split="held_out" if i in held_out else "train",
            )
            for i in ids
        ),
    )
    payload = corpus.model_dump_json().encode()
    (tmp_path / "hob_pools.json").write_bytes(payload)
    monkeypatch.setenv("ETUDE_INPUTS_DIR", str(tmp_path))

    def pinned(digest: str) -> None:
        fixture = Input(
            name="hob_pools.json",
            key=f"sha256/{digest}",
            sha256=digest,
            size_bytes=len(payload),
            uri=(tmp_path / "hob_pools.json").as_uri(),
        )
        monkeypatch.setattr(limited_pools, "corpus_input", lambda _: fixture)

    pinned(sha256(payload).hexdigest())
    whole = limited_pools.read_population_pools("HOB", "held_out")
    assert [p.id for p in whole] == [i for i in ids if i in held_out]
    playable = limited_pools.playable_population_pools("HOB", "held_out")
    assert [p.id for p in playable] == [p.id for p in whole if p.id != unsupported]
    pinned("0" * 64)
    with pytest.raises(ValueError, match="SHA-256 mismatch"):
        limited_pools.read_population_pools("HOB", "train")
