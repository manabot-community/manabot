"""
Configuration models shared across training, simulation and runtime setup.
"""

import os
from pathlib import Path
from typing import Any

from pydantic import (
    AliasChoices,
    BaseModel,
    ConfigDict,
    Field,
    field_validator,
    model_validator,
)

from manabot.policy.config import PolicyConfig
from managym import (
    WORLD_SETUP,
    Deck,
    DeckImport,
    Decklist,
    ManaFloats,
    ManaPayment,
    PlayerConfig,
)
from managym.disclosure import DecklistDisclosure

__all__ = ["MatchConfig", "RewardConfig"]


def _default_deck() -> dict[str, int]:
    return {
        "Mountain": 12,
        "Forest": 12,
        "Llanowar Elves": 18,
        "Gray Ogre": 18,
    }


def _default_runs_dir() -> Path:
    runs_dir = os.getenv("MANABOT_RUNS_DIR")
    if runs_dir:
        return Path(runs_dir)
    return Path.cwd() / ".runs"


class BaseConfig(BaseModel):
    model_config = ConfigDict(extra="forbid")


class MatchConfig(BaseConfig):
    """Parameters passed to the match builder."""

    # `WORLD_SETUP` submits the decks to the installed world's admission;
    # `None` runs them as given. Every match runs on the world's one catalog.
    # Frozen regimes name this selector `content_pack` and may record an
    # authored setup's `pack_key` here; that label is kept so their identities
    # hold, and it runs like `None`.
    world: str | None = Field(
        default=None,
        validation_alias=AliasChoices("world", "content_pack"),
        exclude_if=lambda value: value is None,
    )
    # Private import provenance: each seat's admitted decklist, retained beside
    # (never instead of) that seat's deck. Viewer frames never carry it.
    hero_source: Decklist | None = Field(
        default=None, exclude_if=lambda value: value is None
    )
    villain_source: Decklist | None = Field(
        default=None, exclude_if=lambda value: value is None
    )
    hero: str = "gaea"
    villain: str = "urza"
    hero_deck: dict[str, int] = Field(default_factory=_default_deck)
    villain_deck: dict[str, int] = Field(default_factory=_default_deck)
    hero_sideboard: dict[str, int] = Field(default_factory=dict)
    villain_sideboard: dict[str, int] = Field(default_factory=dict)
    # Open decklists disclose each player's main deck and sideboard to the
    # opponent; closed disclose neither. One setting covers both players.
    # Omitted when open, so earlier configurations keep their identity.
    decklists: DecklistDisclosure = Field(
        default="open", exclude_if=lambda value: value == "open"
    )

    mana_payment: tuple[ManaPayment, ManaPayment] = Field(
        default=("manual", "manual"),
        exclude_if=lambda value: value == ("manual", "manual"),
    )
    mana_floats: tuple[ManaFloats, ManaFloats] = Field(
        default=("off", "off"), exclude_if=lambda value: value == ("off", "off")
    )

    @field_validator("world")
    @classmethod
    def validate_world(cls, value: str | None) -> str | None:
        if value is not None and value != WORLD_SETUP:
            import managym

            managym.authored_deck_keys(value)  # raises for an unknown setup
        return value

    @model_validator(mode="after")
    def validate_sources(self) -> "MatchConfig":
        """Each retained source must re-admit to its seat's deck in the installed world."""
        for source, main, sideboard in (
            (self.hero_source, self.hero_deck, self.hero_sideboard),
            (self.villain_source, self.villain_deck, self.villain_sideboard),
        ):
            if source is None:
                continue
            if self.world != WORLD_SETUP:
                raise ValueError("an imported decklist plays in the world")
            source.validate_deck(Deck(main, sideboard))
        return self

    @classmethod
    def from_players(
        cls,
        first: PlayerConfig,
        second: PlayerConfig,
        *,
        decklists: DecklistDisclosure,
        mana_floats: tuple[ManaFloats, ManaFloats] = ("off", "off"),
        mana_payment: tuple[ManaPayment, ManaPayment] = ("manual", "manual"),
    ) -> "MatchConfig":
        """Record a native root in seat order, rejecting asymmetric match settings."""
        if first.world != second.world:
            raise ValueError(
                f"players require the same world: seat 0 ({first.name}) has {first.world!r}, "
                f"seat 1 ({second.name}) has {second.world!r}"
            )
        return cls(
            hero=first.name,
            villain=second.name,
            hero_deck=first.decklist,
            villain_deck=second.decklist,
            hero_sideboard=first.sideboard,
            villain_sideboard=second.sideboard,
            world=first.world,
            decklists=decklists,
            mana_floats=mana_floats,
            mana_payment=mana_payment,
        )

    @classmethod
    def from_import(cls, hero: DeckImport, villain: DeckImport) -> "MatchConfig":
        """The playable setup of two admitted decklists, in the world."""
        return cls(
            world=WORLD_SETUP,
            hero_source=hero.decklist,
            villain_source=villain.decklist,
            hero_deck=hero.deck.main,
            villain_deck=villain.deck.main,
            hero_sideboard=hero.deck.sideboard,
            villain_sideboard=villain.deck.sideboard,
        )

    @field_validator("hero_sideboard", "villain_sideboard", mode="before")
    @classmethod
    def validate_sideboard_counts(cls, value: Any) -> Any:
        if not isinstance(value, dict) or any(
            not isinstance(name, str)
            or not name
            or type(count) is not int
            or count <= 0
            for name, count in value.items()
        ):
            raise ValueError("sideboard must map card names to positive integer counts")
        return value

    @classmethod
    def authored(
        cls,
        setup: str,
        hero_deck: str,
        villain_deck: str,
        *,
        hero: str = "gaea",
        villain: str = "urza",
        decklists: DecklistDisclosure = "open",
    ) -> "MatchConfig":
        """Resolve both complete setups of an authored setup (preset or `pack_key`)."""
        import managym

        first = managym.authored_deck_setup(setup, hero_deck)
        second = managym.authored_deck_setup(setup, villain_deck)
        return cls(
            hero=hero,
            villain=villain,
            hero_deck=first.decklist,
            villain_deck=second.decklist,
            hero_sideboard=first.sideboard,
            villain_sideboard=second.sideboard,
            decklists=decklists,
        )


class RuntimeConfig(BaseConfig):
    """Configuration for experiment tracking and runtime setup."""

    name: str = "manabot"
    seed: int = 1
    torch_deterministic: bool = True
    device: str = "cpu"
    runs_dir: Path = Field(default_factory=_default_runs_dir)
    log_level: str = "INFO"


# Compound-decision policies (a learned ragged decoder over native compound
# offers) were removed; their checkpoints and regimes run only from the source
# that trained them.
COMPOUND_DECISIONS_REMOVED = (
    "compound-decision policies are no longer executable; reproduce them at "
    "commit ba3cd58de25bcc5d0b32e0fa3c546ee3d27be52b"
)
# Smallest hidden width measured in the full-game precision panel.
BF16_MIN_HIDDEN_DIM = 160
ATTENTION_HEAD_ALIGNMENT = 8


def aligned_training_head_width(width: int, heads: int) -> bool:
    return (width // heads) % ATTENTION_HEAD_ALIGNMENT == 0


def cuda_bf16_model_supported(model: PolicyConfig) -> bool:
    """Check the measured CUDA width floor and attention-head alignment."""
    width, heads = model.width, model.heads
    return width >= BF16_MIN_HIDDEN_DIM and aligned_training_head_width(width, heads)


def validate_training_head_width(width: int, heads: int) -> None:
    if not aligned_training_head_width(width, heads):
        raise ValueError(
            f"training attention head width must be divisible by {ATTENTION_HEAD_ALIGNMENT} "
            f"(width={width}, heads={heads})"
        )


class RewardConfig(BaseConfig):
    trivial: bool = False
    managym: bool = False
    win_reward: float = 1.0
    lose_reward: float = -1.0
    land_play_reward: float = 0.0
    creature_play_reward: float = 0.0
    opponent_life_loss_reward: float = 0.0
    # Potential-based shaping (Ng, Harada & Russell 1999): adds
    # gamma * Phi(s') - Phi(s) to every hero step reward, with Phi(terminal)
    # treated as 0 so the potential telescopes out over an episode. Phi is a
    # hero-perspective board-state potential:
    #   Phi(s) = potential_land_weight * (hero bf lands - villain bf lands)
    #          + potential_creature_weight * (hero bf creatures - villain bf creatures)
    #          + potential_life_weight * (hero life - villain life) / 20
    # potential_gamma must match the training discount (train.gamma) for
    # policy invariance to hold.
    potential_enabled: bool = False
    potential_gamma: float = 0.99
    potential_land_weight: float = 0.03
    potential_creature_weight: float = 0.06
    potential_life_weight: float = 0.2


class SimulationConfig(BaseConfig):
    """Hyperparameters for model simulation."""

    hero: str = "random"
    villain: str = "default"
    num_games: int = 100
    num_threads: int = 4
    max_steps: int = 2000
    match: MatchConfig = Field(default_factory=MatchConfig)
    reward: RewardConfig = Field(default_factory=RewardConfig)
