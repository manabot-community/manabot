"""Chromatic Sphere payment root through Krark-Clan Ironworks sacrifices.

Setup precedes the recorded root; every later choice is an ordinary action.
"""

from manabot.verify.text_observation import keep_opening_hands
import managym

DECK: dict[str, int] = {
    "Mox Opal": 8,
    "Krark-Clan Ironworks": 8,
    "Myr Retriever": 8,
    "Scrap Trawler": 8,
    "Chromatic Sphere": 8,
    "Swamp": 20,
}
BOARD = ("Mox Opal", "Krark-Clan Ironworks", "Myr Retriever", "Scrap Trawler")
SACRIFICES = ("Myr Retriever", "Mox Opal", "Scrap Trawler", "Krark-Clan Ironworks")


def root() -> tuple[managym.Env, managym.Observation]:
    env = managym.Env(seed=7)
    env.reset(
        managym.GameSetup(
            [
                managym.PlayerConfig("Hero", DECK),
                managym.PlayerConfig("Villain", {"Swamp": 40}),
            ],
            mana_payment=("manual", "auto"),
        )
    )
    actor = env.current_agent_index()
    assert actor is not None
    keep_opening_hands(env, env.observation_for_player(actor))
    for seat in range(2):
        env.scenario_clear_hand(seat)
    env.scenario_force_card_in_hand(0, "Chromatic Sphere")
    for name in BOARD:
        env.scenario_force_battlefield(0, name, ready=True)
    return env, env.scenario_refresh()


def choose(obs: managym.Observation, chosen: int) -> int:
    """Cast, activate Ironworks, or sacrifice the next intended piece."""
    actions = obs.action_space.actions
    for index, action in enumerate(actions):
        text = action.description or ""
        if action.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL:
            return index
        if action.action_type == managym.ActionEnum.SELECT_CARD and (
            SACRIFICES[chosen] in text
        ):
            return index
        if "Krark-Clan Ironworks" in text and action.action_type not in (
            managym.ActionEnum.SELECT_CARD,
        ):
            return index
    return 0
