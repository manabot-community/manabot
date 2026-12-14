import numpy as np
import pytest

from manabot.training.deck_schedule import active_group_weights
from manabot.training.guild_curriculum import (
    ARMS,
    build_2x2_curriculum,
    guild_labels,
    order_guilds,
)


def _profile(pips: tuple[float, ...], curve: float = 0) -> list[float]:
    return [*pips, 0.4, 0.3, 0.3, curve, 0, 0, 0, 0]


def _guild(name: str, curve: float = 0) -> list[float]:
    return _profile(tuple(0.5 if color in name else 0 for color in "WUBRG"), curve)


def test_guild_labels_use_wubrg_ties_and_local_natural_counts() -> None:
    assert guild_labels(
        np.array(
            [
                _profile((0.4, 0.3, 0.3, 0, 0)),
                _guild("GW"),
                _guild("GW"),
                _guild("UR"),
                _profile((1, 0, 0, 0, 0)),
                _profile((0, 0, 0, 0, 0)),
                _profile((0.2,) * 5),
            ]
        )
    ) == ("UW", "GW", "GW", "UR", "GW", "GW", "UW")


def test_guild_order_uses_equal_set_shares_and_macro_single_link() -> None:
    profiles = {
        "large": np.array([_guild("BR", 0.075)] * 8 + [_guild("UW"), _guild("GW")]),
        "small": np.array([_guild("UW"), _guild("GW", 0.45)]),
        "other": np.array([_guild("UW"), _guild("GW")]),
    }
    # BR dominates the large set but not the equal-set mix. GW shares W with
    # UW, but its curve is further away than BR in the scaled coordinates.
    labels = {name: guild_labels(rows) for name, rows in profiles.items()}
    assert order_guilds(profiles, labels) == ("GW", "UW", "BR")
    profiles["large"] = np.array([_guild("BR", 0.075)] * 8 + [_guild("UW")] * 2)
    labels["large"] = guild_labels(profiles["large"])
    profiles["small"][1, 8] = 0.9
    assert order_guilds(profiles, labels) == ("UW", "BR", "GW")


def test_guild_order_follows_nearest_active_guild_not_the_start() -> None:
    profiles = {
        "set": np.array(
            [
                _guild("UW"),
                _guild("UW"),
                _guild("UW"),
                _guild("BU"),
                _guild("BR"),
                _guild("GW", 0.12),
            ]
        )
    }
    labels = {"set": guild_labels(profiles["set"])}
    assert order_guilds(profiles, labels) == ("UW", "BU", "BR", "GW")


@pytest.fixture
def profiles() -> dict[str, np.ndarray]:
    pairs = ("UW", "BU", "BR", "GR", "GW", "WB", "UR", "BG", "RW", "GU")
    return {
        name: np.array([_guild(guild) for guild in pairs] + [_guild("UW")] * extra)
        for extra, name in enumerate(("FDN", "VOW", "FRA", "TLA"), start=1)
    }


def weights(plan, learner_transitions):
    values = active_group_weights(
        plan.schedule, learner_transitions=learner_transitions
    )
    return {
        (group.population, group.depth): share
        for group, share in zip(plan.groups, values, strict=True)
        if share > 0
    }


def assert_factorial(sets, guilds, both, **clock):
    set_weights = weights(sets, **clock)
    guild_weights = weights(guilds, **clock)
    expected = {
        (population, depth): share * 4 * guild_share
        for (population, _), share in set_weights.items()
        for (name, depth), guild_share in guild_weights.items()
        if name == population
    }
    assert weights(both, **clock) == pytest.approx(expected)


def test_piecewise_smoke_samples_the_full_experiment_schedule(profiles) -> None:
    from experiments import curriculum_2x2

    job = next(
        job for job in curriculum_2x2.training_jobs() if job.name == "expand-piecewise"
    )
    assert job.smoke is not None
    full = curriculum_2x2.curriculum(job.config, profiles)
    smoke = curriculum_2x2.curriculum(job.smoke, profiles)
    assert smoke.groups == full.groups
    for completed in (0, 100, 101, 110, 205, 310):
        assert weights(smoke, completed * 2) == pytest.approx(
            weights(full, completed * 256 * 64)
        )


def test_all_arms_are_factorial_at_every_decision_and_share_the_tail(profiles) -> None:
    flat, sets, guilds, both = (
        build_2x2_curriculum(arm, profiles, transitions=600) for arm in ARMS
    )
    assert [len(plan.groups) for plan in (flat, sets, guilds, both)] == [4, 4, 16, 13]
    assert flat.guild_order[0] == "UW"
    assert {plan.guild_order for plan in (flat, sets, guilds, both)} == {
        flat.guild_order
    }

    assert weights(both, 100) == {("FDN", 1): 1}
    assert weights(both, 101) == pytest.approx(
        {
            ("FDN", 1): 0.855,
            ("VOW", 1): 0.045,
            ("FDN", 3): 0.095,
            ("VOW", 3): 0.005,
        }
    )
    assert weights(both, 110) == {("FDN", 3): 0.5, ("VOW", 3): 0.5}
    assert weights(both, 200) == weights(both, 110)
    assert weights(both, 210) == {(s, 6): 1 / 3 for s in ("FDN", "VOW", "FRA")}
    assert weights(both, 300) == weights(both, 210)
    for update in range(1, 601):
        assert_factorial(sets, guilds, both, learner_transitions=update)
    for plan in (flat, sets, guilds, both):
        assert plan.schedule.same_group_prob == 1.0
        assert weights(plan, 310) == weights(flat, 600)
        assert tuple(group for group in plan.groups if group.depth == 10) == flat.groups
        for group in plan.groups:
            active = set(plan.guild_order[: group.depth])
            assert group.members == tuple(
                i
                for i, label in enumerate(guild_labels(profiles[group.population]))
                if label in active
            )


def test_guild_curriculum_rejects_an_empty_stage_cell() -> None:
    profiles = {name: np.array([_guild("UW")] * 3) for name in ("FDN", "VOW", "FRA")}
    profiles["TLA"] = np.array([_guild("BR")])
    with pytest.raises(ValueError, match="empty curriculum group TLA-k1"):
        build_2x2_curriculum("expand-archetype", profiles, transitions=600)


@pytest.mark.filterwarnings("error::DeprecationWarning")
@pytest.mark.parametrize("window", [None, 0, 3, 17, 200])
def test_decision_arms_match_at_each_blend_knot(profiles, window) -> None:
    horizon = 1205
    flat, sets, guilds, both = (
        build_2x2_curriculum(
            arm, profiles, transitions=horizon, blend_transitions=window
        )
        for arm in ARMS
    )
    blend = horizon // 60 if window is None else window
    steps = min(10, blend)
    knots = [i * blend // steps for i in range(steps)] + [blend]
    for stage in (1, 2, 3):
        edge = stage * horizon // 6
        for offset in knots:
            assert_factorial(sets, guilds, both, learner_transitions=edge + offset)
    assert weights(both, learner_transitions=horizon // 2 + blend) == weights(
        flat, learner_transitions=0
    )
    if window is None:
        # Two decisions per interval. The first interpolated point is halfway
        # from zero to VOW-k3's 0.005 share at the first knot.
        assert weights(both, learner_transitions=201)[("VOW", 3)] == pytest.approx(
            0.0025
        )


@pytest.mark.parametrize(
    "args",
    [
        {"transitions": 5},
        {"transitions": 6, "blend_transitions": -1},
        {"transitions": 17, "blend_transitions": 3},
    ],
)
def test_curriculum_requires_one_horizon_and_a_blend_that_fits(profiles, args) -> None:
    with pytest.raises(ValueError):
        build_2x2_curriculum("expand-piecewise", profiles, **args)
