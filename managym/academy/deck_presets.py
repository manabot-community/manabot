"""Editable Constructed starters for Academy's deck import panel."""

from dataclasses import dataclass


@dataclass(frozen=True)
class DeckPreset:
    id: str
    name: str
    colors: tuple[str, ...]
    description: str
    source: str
    format: str = "constructed"
    main_count: int = 60
    sideboard_count: int = 0


DECK_PRESETS = (
    DeckPreset(
        id="mono-red-burn",
        name="Mono-Red Burn",
        colors=("R",),
        description="Attack early, then aim burn spells at your opponent to finish the game.",
        source="""4 Monastery Swiftspear
4 Ghitu Lavarunner
4 Fanatical Firebrand
4 Viashino Pyromancer
2 Slickshot Show-Off
4 Lightning Bolt
4 Shock
4 Burst Lightning
4 Boltwave
4 Lightning Strike
2 Fireblast
20 Mountain
""",
    ),
    DeckPreset(
        id="mono-green-stompy",
        name="Mono-Green Stompy",
        colors=("G",),
        description="Use Llanowar Elves to play big creatures early and push through blockers with Rancor.",
        source="""4 Llanowar Elves
4 Pelt Collector
4 Frenzied Baloth
4 Scavenging Ooze
4 Thrashing Brontodon
3 Questing Beast
3 Colossal Rattlewurm
4 Rancor
4 Giant Growth
4 Bite Down
22 Forest
""",
    ),
    DeckPreset(
        id="azorius-tempo",
        name="Azorius Tempo",
        colors=("W", "U"),
        description="Build a flock around Empyrean Eagle and keep mana open to protect it.",
        source="""4 Healer's Hawk
4 Spectral Sailor
4 Spyglass Siren
4 Faerie Mastermind
4 Empyrean Eagle
3 Inspiring Overseer
4 Swords to Plowshares
4 Mana Leak
3 Unsummon
3 Spell Pierce
4 Hallowed Fountain
4 Tranquil Cove
9 Island
6 Plains
""",
    ),
    DeckPreset(
        id="golgari-midrange",
        name="Golgari Midrange",
        colors=("B", "G"),
        description="Trade creatures and removal, then use Eternal Witness to get your best cards back.",
        source="""4 Llanowar Elves
4 Deep-Cavern Bat
4 Scavenging Ooze
3 Glissa Sunslayer
3 Eternal Witness
3 Ravenous Chupacabra
3 Sheoldred, the Apocalypse
4 Thoughtseize
4 Go for the Throat
2 Hero's Downfall
2 Phyrexian Arena
4 Overgrown Tomb
4 Jungle Hollow
8 Swamp
8 Forest
""",
    ),
    DeckPreset(
        id="izzet-spells",
        name="Izzet Spells",
        colors=("U", "R"),
        description="Chain cheap spells to grow Sprite Dragon and make tokens with Young Pyromancer.",
        source="""4 Monastery Swiftspear
4 Sprite Dragon
4 Young Pyromancer
2 Balmor, Battlemage Captain
4 Opt
4 Consider
4 Preordain
4 Lightning Bolt
4 Burst Lightning
3 Spell Pierce
2 Unsummon
4 Steam Vents
3 Swiftwater Cliffs
8 Island
6 Mountain
""",
    ),
    DeckPreset(
        id="dimir-control",
        name="Dimir Control",
        colors=("U", "B"),
        description="Counter threats and clear the board, then cast Torrential Gearhulk on the opponent's turn.",
        source="""3 Torrential Gearhulk
2 Hullbreaker Horror
4 Consider
4 Counterspell
3 Mana Leak
2 Negate
4 Cut Down
4 Go for the Throat
2 Hero's Downfall
3 Deadly Cover-Up
3 Fact or Fiction
4 Watery Grave
4 Dismal Backwater
10 Island
8 Swamp
""",
    ),
)
