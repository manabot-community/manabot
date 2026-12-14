"""Learning decisions need paired outcome evidence, not policy drift."""

from collections import defaultdict
from contextlib import closing
from pathlib import Path
import time
from unittest.mock import patch

import numpy as np
import pytest
import torch

from manabot.backends import resolve
from manabot.backends.torch.checkpoint import save_policy
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.runtime import scoped
from manabot.policy.rows import PolicySpace
from manabot.recipes.baseline import BaselineConfig, settings, train
from manabot.verify.choice_corpus import choice_setup, collect_choices
from manabot.verify.learning_regression import (
    BaselineReport,
    ChoiceScore,
    LearningEvidence,
    PairedDeal,
    PolicySnapshot,
    aggregate_reports,
    family_changes,
    inspect_policy,
    learning_evidence,
    report_recipe,
    score_choices,
)
import managym


def cohort(gain: float) -> list[PairedDeal]:
    return [
        PairedDeal(deal=i, initial=0.5, final=0.5 + gain, legs=[gain] * 4)
        for i in range(24)
    ]


def test_paired_learning_decision_and_no_update_control() -> None:
    assert (
        learning_evidence([cohort(0), cohort(0), cohort(0)]).verdict == "inconclusive"
    )
    assert (
        learning_evidence([cohort(0.125), cohort(0.25), cohort(0.125)]).verdict
        == "learning"
    )
    assert learning_evidence([cohort(-0.25)] * 3).verdict == "regression"
    assert learning_evidence([cohort(0.01)] * 3).verdict == "inconclusive"
    assert learning_evidence([cohort(0.25)[:2]]).verdict == "inconclusive"
    assert learning_evidence([]).verdict == "error"
    # Many positions or games cannot disguise disagreement between training seeds.
    assert (
        learning_evidence([cohort(0.25), cohort(0.25), cohort(-0.25)]).verdict
        == "inconclusive"
    )
    with pytest.raises(ValueError, match="same unique deal"):
        learning_evidence([cohort(0.25), cohort(0.25)[1:]])


def test_probability_drift_is_descriptive_and_corpus_must_match() -> None:
    before = PolicySnapshot(
        updates=0,
        checkpoint_sha256="a",
        maximum_invariance_error=0,
        choices=[
            ChoiceScore(case="a", family=2, log_odds=0, value=0),
            ChoiceScore(case="b", family=2, log_odds=0, value=0),
        ],
    )
    after = before.model_copy(deep=True)
    after.updates = 100
    after.choices[0].log_odds = 10
    after.choices[1].log_odds = -10
    (change,) = family_changes(before, after)
    assert change.mean_absolute_log_odds_change == 10
    assert change.std_log_odds_change == 10
    assert learning_evidence([cohort(0)]).verdict == "inconclusive"
    after.choices.reverse()
    with pytest.raises(ValueError, match="corpus changed"):
        family_changes(before, after)


def test_aggregate_rejects_missing_seeds(tmp_path: Path) -> None:
    report = BaselineReport(
        seed=1,
        regime_digest="a",
        world="w6",
        steps=256,
        software="passed",
        learning=LearningEvidence(
            verdict="learning", seeds=1, deals=24, reason="fixture"
        ),
        paired=cohort(0.25),
    )
    path = tmp_path / "seed.json"
    path.write_text(report.model_dump_json())
    evidence = aggregate_reports([path], tmp_path / "out", expected_seeds=(1, 2, 3))
    assert evidence.verdict == "error"


def test_complete_cohort_keeps_no_update_inconclusive(tmp_path: Path) -> None:
    paths = []
    for seed in (1, 2, 3):
        report = BaselineReport(
            seed=seed,
            regime_digest="a",
            source="b",
            corpus_sha256="c",
            world="w6",
            steps=256,
            software="passed",
            learning=learning_evidence([cohort(0)]),
            paired=cohort(0),
        )
        path = tmp_path / f"{seed}.json"
        path.write_text(report.model_dump_json())
        paths.append(path)
    assert (
        aggregate_reports(paths, tmp_path / "out", expected_seeds=(1, 2, 3)).verdict
        == "inconclusive"
    )
    paths[-1].unlink()
    assert (
        aggregate_reports(paths, tmp_path / "missing", expected_seeds=(1, 2, 3)).verdict
        == "error"
    )


@pytest.mark.parametrize("card_frames", [False, True])
def test_saved_policy_scores_the_combined_mass_of_equal_copies(
    tmp_path: Path, card_frames: bool
) -> None:
    space = PolicySpace(card_frames=card_frames)
    cases, _, findings = collect_choices(
        tmp_path, 4002, time.perf_counter() + 60, closest=True, space=space
    )
    assert not findings
    grouped = next(
        case for case in cases if any(len(group) > 1 for group in case.groups)
    )
    other = next(
        case for case in cases if len(case.signatures) != len(grouped.signatures)
    )
    path = tmp_path / "policy.safetensors"
    backend = resolve("torch")
    with scoped(1, "float32", "cpu"), torch.random.fork_rng(devices=[]):
        torch.manual_seed(15)
        agent = Policy(16, 2, depth=1, card_frames=card_frames).eval()
        save_policy(agent, space, path, player_configs=choice_setup(space))
        # Repeat a case across the 32-row chunk boundary without another game.
        corpus = (cases * 2)[:33]
        assert len(corpus) == 33
        distinct: set[int] = set()
        for case in cases:
            prepared = agent.prepare(case.rows, inference=True)
            distinct.update(prepared.programs.card_definitions)
        assert len(distinct) < managym.CARD_DEFINITION_COUNT
        with patch.object(
            Policy,
            "encode_card_rules",
            autospec=True,
            side_effect=Policy.encode_card_rules,
        ) as encode:
            snapshot = inspect_policy(path, corpus, 0, space=space, backend=backend)
        encoded: dict[Policy, list[int]] = defaultdict(list)
        for call in encode.call_args_list:
            policy, definitions = call.args
            encoded[policy].extend(definitions)
        assert len(encoded) == 2
        for definitions in encoded.values():
            assert len(definitions) == len(set(definitions))
            assert set(definitions) == distinct

        logits, values = agent.evaluate(agent.prepare(grouped.rows))
        changed, _ = backend.load_policy(path)
        assert isinstance(changed, Policy)
        with torch.no_grad():
            changed.value[-1].bias.add_(1)
        with (
            closing(agent.open_inference()) as first,
            closing(changed.open_inference()) as second,
            pytest.raises(ValueError, match="invariance error"),
        ):
            score_choices(first, second, [other, grouped])
        with pytest.raises(ValueError, match="card frames"):
            inspect_policy(
                path,
                [grouped],
                0,
                space=PolicySpace(card_frames=not card_frames),
                backend=backend,
            )
    left, right = grouped.groups
    expected = np.logaddexp.reduce(logits[0, left]) - np.logaddexp.reduce(
        logits[0, right]
    )
    assert [score.case for score in snapshot.choices] == [case.name for case in corpus]
    score = next(score for score in snapshot.choices if score.case == grouped.name)
    assert score.log_odds == pytest.approx(expected, abs=1e-6)
    assert score.value == pytest.approx(values[0], abs=1e-6)
    assert snapshot.maximum_invariance_error < 1e-4


def test_recipe_report_preserves_paired_deals_and_policy_inspection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:

    config = BaselineConfig(updates=1, device="cpu")
    out = tmp_path / "track" / "baseline" / "baseline-seed-197" / "out"
    monkeypatch.setenv("ETUDE_OUT", str(out))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "baseline")
    monkeypatch.setenv("ETUDE_RUN", "baseline-seed-197")
    monkeypatch.setenv("ETUDE_SEED", "197")
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track"))
    train(config)
    threads = torch.get_num_threads()
    report = report_recipe(
        out,
        settings(config),
        seed=197,
        updates=1,
        deals=(1_915_100_000, 1_915_100_001),
        backend=resolve("torch"),
    )
    assert torch.get_num_threads() == threads
    assert report.software == "passed", report.error
    assert report.learning.verdict == "inconclusive"
    assert len(report.paired) == 2
    assert all(len(deal.legs) == 4 for deal in report.paired)
    assert [policy.updates for policy in report.policies] == [0, 1]
    assert sum(item.retained for item in report.exposure) > 0
    assert (out / "learning.json").exists()
