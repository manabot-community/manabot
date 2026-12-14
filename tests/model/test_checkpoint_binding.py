"""Stored deck programs keep learned rows across engine token changes."""

import numpy as np
import pytest

from manabot.policy.binding import catalog_key, rebind_program_tokens
from manabot.semantic.learning import TOKEN_KINDS


def token_program(keys: list[int]) -> dict[str, np.ndarray]:
    """One card whose program reads each key's distinct embedding row in order."""
    rows = np.arange(1, len(keys) + 1, dtype=np.int64)
    return {
        "record_token_keys": np.array(keys, dtype=np.int64),
        "record_token_rows": rows,
        "tokens": rows[None, :],
        "lengths": np.array([len(keys)]),
    }


def test_new_token_name_text_starts_from_its_old_spelling() -> None:
    """A writer from before CR 111.4 names learned `Ally` only; its row seeds
    the running `Ally Token` text and still serves the live subtype `Ally`."""

    def program(names: list[str]) -> dict[str, np.ndarray]:
        return token_program([catalog_key(TOKEN_KINDS["text"], n) for n in names])

    def bind(learned: list[str]) -> np.ndarray:
        weights = np.arange(1 + len(learned), dtype=np.float32)[:, None] * [1.0, 2.0]
        old = program(learned)
        running = program(["Ally", "Ally Token", "Elf Warrior Token"])
        rows = rebind_program_tokens(len(weights), old, running, 4, {0: 0})
        table = rows.weights(weights)
        program_rows = running["tokens"][0, : running["lengths"][0]]
        assert program_rows[0] == 1  # The stored subtype still uses the live Ally row.
        np.testing.assert_array_equal(table[program_rows], weights[1:])
        return table

    # Historical writer: bare `Ally`, and `Elf Warrior` before its text rename.
    table = bind(["Ally", "Elf Warrior"])
    np.testing.assert_array_equal(table[1], [1.0, 2.0])
    np.testing.assert_array_equal(table[2], table[1])
    np.testing.assert_array_equal(table[3], [2.0, 4.0])
    # A writer that learned both spellings keeps both vectors.
    table = bind(["Ally", "Ally Token", "Elf Warrior Token"])
    np.testing.assert_array_equal(table[1:4], [[1.0, 2.0], [2.0, 4.0], [3.0, 6.0]])


@pytest.mark.parametrize("learned_successor", [False, True])
@pytest.mark.parametrize(
    ("kind", "predecessors", "after"),
    [
        (
            "variant",
            ("ObjectSelector::You", "ObjectSelector::TriggeringPlayer"),
            "ObjectSelector::Players",
        ),
        (
            "variant",
            ("ObjectSelector::TriggeringPlayer",),
            "ObjectSelector::Players",
        ),
        ("variant", ("Effect::DealDamageToPlayer",), "Effect::DealDamage"),
        ("structure", ("/Effect::DealDamageToPlayer",), "/Effect::DealDamage"),
        ("variant", ("Effect::GivePlayerCounters",), "Effect::PutCounters"),
        ("structure", ("/Effect::GivePlayerCounters",), "/Effect::PutCounters"),
        ("variant", ("PlayWindow::ThisTurn",), "PlayDuration::ThisTurn"),
        ("text", ("cascade mana value limit",), "spell mana value limit"),
        ("variant", ("EffectValue::CardsInHand",), "PlayerQuantity::CardsInHand"),
        ("variant", ("EffectValue::SpellsCastThisTurn",), "EffectValue::TurnHistory"),
        ("variant", ("StaticAbility::Flashback",), "PlayKeyword::Flashback"),
        ("variant", ("StaticAbility::Disturb",), "PlayKeyword::Disturb"),
        ("variant", ("StaticAbility::Mayhem",), "PlayKeyword::Mayhem"),
        (
            "variant",
            ("StaticAbility::PlayersCantGainLife",),
            "Modification::CantGainLife",
        ),
        (
            "variant",
            ("StaticAbility::CantLoseAndOpponentsCantWin",),
            "Modification::CantLoseAndOpponentsCantWin",
        ),
        ("variant", ("ProhibitedAction::CastSource",), "StaticAbility::CastOnlyIf"),
        (
            "variant",
            ("ProhibitedAction::CastOrActivateNonmana",),
            "Modification::CantCastOrActivateNonmana",
        ),
        (
            "variant",
            ("Effect::OpponentsCastOnlyFromHand",),
            "Modification::CastOnlyFromHand",
        ),
        (
            "variant",
            (
                "StaticAbility::OpponentsCastOnlyFromHand",
                "Effect::OpponentsCastOnlyFromHand",
            ),
            "Modification::CastOnlyFromHand",
        ),
    ],
)
def test_program_rename_preserves_learned_vectors(
    kind: str, predecessors: tuple[str, ...], after: str, learned_successor: bool
) -> None:
    # Store predecessors in reverse priority so writer order cannot choose the live row.
    learned = [catalog_key(TOKEN_KINDS[kind], name) for name in reversed(predecessors)]
    live_key = catalog_key(TOKEN_KINDS[kind], after)
    if learned_successor:
        learned.append(live_key)
    writer = token_program(learned)
    running = token_program([live_key])
    weights = np.arange(2 * (len(learned) + 1), dtype=np.float32).reshape(-1, 2)
    rows = rebind_program_tokens(len(weights), writer, running, 2, {0: 0})

    assert rows.sources[1] == len(learned)
    np.testing.assert_array_equal(
        rows.weights(weights)[running["tokens"][0]], weights[1:]
    )


@pytest.mark.parametrize("learned_this", [False, True])
def test_program_keeps_exact_source_separate_from_this(learned_this: bool) -> None:
    exact_source = catalog_key(TOKEN_KINDS["variant"], "ObjectSelector::ExactSource")
    this = catalog_key(TOKEN_KINDS["variant"], "ObjectSelector::This")
    writer = token_program([exact_source, this] if learned_this else [exact_source])
    running = token_program([this])
    weights = np.arange(
        2 * (len(writer["record_token_keys"]) + 1), dtype=np.float32
    ).reshape(-1, 2)
    rows = rebind_program_tokens(len(weights), writer, running, 2, {0: 0})

    np.testing.assert_array_equal(rows.sources, [0, 2 if learned_this else -1, 1])
    np.testing.assert_array_equal(
        rows.weights(weights)[running["tokens"][0]], weights[1:]
    )


def test_program_keeps_each_retired_discard_and_offset_vector() -> None:
    # /EventBinding::Discard, offset, EventBinding::Discard in the TLA writer.
    writer = token_program([5219941014, 9927844101, 14209698619])
    running = token_program([])
    weights = np.arange(8, dtype=np.float32).reshape(-1, 2)
    rows = rebind_program_tokens(len(weights), writer, running, 1, {0: 0})
    table = rows.weights(weights)

    np.testing.assert_array_equal(table[running["tokens"][0]], weights[1:])


def test_program_keeps_retired_cost_vectors_and_adds_a_new_modifier_row() -> None:
    writer = token_program(
        [
            catalog_key(TOKEN_KINDS[kind], spelling)
            for kind, spelling in [
                ("variant", "StaticAbility::SpellsCostLess"),
                ("structure", "/StaticAbility::SpellsCostLess"),
                ("field", "cost_reduction_per"),
            ]
        ]
    )
    running = token_program(
        [catalog_key(TOKEN_KINDS["variant"], "StaticAbility::CostModification")]
    )
    weights = np.arange(8, dtype=np.float32).reshape(-1, 2)
    rows = rebind_program_tokens(len(weights), writer, running, 2, {0: 0})

    table = rows.weights(weights)
    np.testing.assert_array_equal(table[running["tokens"][0]], weights[1:])
