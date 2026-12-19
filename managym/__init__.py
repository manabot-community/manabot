"""The rules engine and native public API.

The engine types are implemented by PyO3 and described in ``__init__.pyi``;
shared decision/protocol adapters live beside this module.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, field
import sys
from typing import Literal, overload

from managym.disclosure import DecklistSampling

from . import _managym
from ._managym import *  # noqa: F403 — expose the native API described by the stub.
from ._managym import __version__ as __version__, format

# PyO3 submodules are attributes, not importable modules; registering the
# native ``format`` lets ``import managym.format`` and ``from managym.format
# import Limited`` resolve to the same object as ``managym.format``.
sys.modules[f"{__name__}.format"] = format

ManaPayment = Literal["auto", "manual"]
ManaFloats = Literal["off", "usable", "all"]


def _seat_modes(
    players: Sequence[_managym.PlayerConfig],
    field: str,
    value: Sequence[str] | None,
    names: tuple[str, ...],
) -> tuple[str, str]:
    """One mode per native seat; omitted values copy a wrapped setup or default
    to the first name."""
    if value is None:
        value = (
            getattr(players, field)
            if isinstance(players, GameSetup)
            else (names[0],) * 2
        )
    if (
        not isinstance(value, (tuple, list))
        or len(value) != 2
        or not all(mode in names for mode in value)
    ):
        raise ValueError(f"{field} must contain two seat modes ({', '.join(names)})")
    return (value[0], value[1])


@dataclass(frozen=True, init=False)
class GameSetup(Sequence[_managym.PlayerConfig]):
    """Read-only seats, decklist disclosure and per-seat mana tap offers.

    Native reset resolves mixed 50/50 from the reset seed, independently of
    deck and shuffle draws. Iterating exposes seats, not a complete game setup.
    """

    players: tuple[_managym.PlayerConfig, ...]
    decklists: DecklistSampling
    mana_floats: tuple[ManaFloats, ManaFloats]
    mana_payment: tuple[ManaPayment, ManaPayment]
    minimum_deck_size: int
    _closed_graveyard_order: bool = field(init=False, repr=False)

    def __init__(
        self,
        players: Sequence[_managym.PlayerConfig],
        *,
        decklists: DecklistSampling | None = None,
        mana_floats: tuple[ManaFloats, ManaFloats] | None = None,
        mana_payment: tuple[ManaPayment, ManaPayment] | None = None,
        minimum_deck_size: int | None = None,
    ) -> None:
        object.__setattr__(
            self,
            "_closed_graveyard_order",
            players._closed_graveyard_order
            if isinstance(players, GameSetup)
            else False,
        )
        if minimum_deck_size is None:
            minimum_deck_size = (
                players.minimum_deck_size if isinstance(players, GameSetup) else 60
            )
        if not 1 <= minimum_deck_size <= 0xFFFF:
            raise ValueError("minimum_deck_size must fit in 1..=65535")
        object.__setattr__(self, "minimum_deck_size", minimum_deck_size)
        if decklists is None:
            decklists = players.decklists if isinstance(players, GameSetup) else "open"
        if decklists not in ("open", "closed", "mixed"):
            raise ValueError("decklists must be open, closed or mixed")
        object.__setattr__(
            self,
            "mana_payment",
            _seat_modes(players, "mana_payment", mana_payment, ("manual", "auto")),
        )
        object.__setattr__(
            self,
            "mana_floats",
            _seat_modes(players, "mana_floats", mana_floats, ("off", "usable", "all")),
        )
        object.__setattr__(self, "players", tuple(players))
        object.__setattr__(self, "decklists", decklists)

    @classmethod
    def _from_recording(
        cls,
        players: Sequence[_managym.PlayerConfig],
        *,
        decklists: DecklistSampling,
        mana_floats: tuple[ManaFloats, ManaFloats],
        mana_payment: tuple[ManaPayment, ManaPayment],
        closed_graveyard_order: bool,
        minimum_deck_size: int = 60,
    ) -> GameSetup:
        setup = cls(
            players,
            decklists=decklists,
            mana_floats=mana_floats,
            mana_payment=mana_payment,
            minimum_deck_size=minimum_deck_size,
        )
        object.__setattr__(setup, "_closed_graveyard_order", closed_graveyard_order)
        return setup

    def __len__(self) -> int:
        return len(self.players)

    @overload
    def __getitem__(self, index: int) -> _managym.PlayerConfig: ...

    @overload
    def __getitem__(self, index: slice) -> "GameSetup": ...

    def __getitem__(self, index: int | slice) -> _managym.PlayerConfig | "GameSetup":
        if isinstance(index, slice):
            payments = self.mana_payment[: len(self.players)][index]
            seats = self.mana_floats[: len(self.players)][index]
            return GameSetup._from_recording(
                self.players[index],
                decklists=self.decklists,
                mana_payment=(payments + ("manual", "manual"))[:2],
                mana_floats=(seats + ("off", "off"))[:2],
                minimum_deck_size=self.minimum_deck_size,
                closed_graveyard_order=self._closed_graveyard_order,
            )
        return self.players[index]
