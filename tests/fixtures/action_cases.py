from manabot.verify.text_observation import keep_opening_hands
import managym


def initial(
    *, authored: bool = True, seed: int = 111, deck: dict[str, int] | None = None
) -> managym.Env:
    # Step constructed positions one window at a time, including sole offers.
    env = managym.Env(seed=seed, skip_trivial=False)
    configs = (
        [
            managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
            for key in ("ur_lessons", "gw_allies")
        ]
        if authored
        else [
            managym.PlayerConfig(
                str(i), deck or {"Island": 36, "Crossroads of Destiny": 4}
            )
            for i in range(2)
        ]
    )
    raw, _ = env.reset(configs)
    keep_opening_hands(env, raw)
    for seat in range(2):
        env.scenario_clear_hand(seat)
    return env


def reach(env: managym.Env, kind: int) -> managym.Observation:
    raw = env.scenario_refresh()
    for _ in range(100):
        if int(raw.action_space.action_space_type) == kind:
            return raw
        actions = raw.action_space.actions
        index = next(
            (i for i, a in enumerate(actions) if int(a.action_type) == 1), None
        )
        if index is None:
            index = next(
                (i for i, a in enumerate(actions) if int(a.action_type) == 2), 0
            )
        raw, _, done, _, _ = env.step(index)
        assert not done
    raise AssertionError(f"did not reach decision {kind}")
