"""Real decisions with a known small legal-offer support."""

from manabot.env.decision_settings import DecisionSettings
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.verify.text_observation import priority_root


def three_offers() -> PolicyRows:
    """Three legal offers and one padding slot. The first two offers share a type."""
    env = priority_root(("Mountain", "Forest"), ())
    rows = PolicySpace(DecisionSettings(max_actions=4)).encode(env)
    first, second, third = rows.action_metadata[0][:, 0]
    assert first == second != third
    return rows
