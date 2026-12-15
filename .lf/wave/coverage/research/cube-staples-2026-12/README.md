# Cube staples, June 14, 2025 through December 14, 2026

The [paper target](../../targets/cube-staples.tsv) contains **1,711 Oracle IDs**.
Only 964 appear on a closing mainboard. Replaying the full window adds 747
more, including cards that entered and left between the two boundaries.

## History

Slots count copies before filtering. All other counts are distinct eligible
Oracle IDs. Removed means seen during the window and absent at close in that
source. Closing plus removed gives the full window. Exclusive means seen in
only that source across the entire window.

| Source | Slots open → close | Opening | Closing | Removed | Full window | Exclusive |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Samp's Arena Cube](snapshots/samp.json) | 450 → 540 | 430 | 510 | 400 | 910 | 191 |
| [Gaelaria](snapshots/gaelaria.json) | 543 → 541 | 505 | 507 | 618 | 1,125 | 242 |
| [LSVCube](snapshots/lsv.json) | 508 → 515 | 506 | 513 | 214 | 727 | 35 |
| [MTGO Vintage](snapshots/mtgo-vintage.json) | 540 → 540 | 540 | 540 | 282 | 822 | 54 |
| [Arena Powered](snapshots/arena-powered.json) | 0 → 540 | 0 | 540 | 348 | 888 | 113 |

### Overlap

Each cell counts paper IDs shared at any time, even in different editions.
The diagonal gives each source's full window.

| Source | Samp | Gaelaria | LSV | MTGO | Powered |
| --- | ---: | ---: | ---: | ---: | ---: |
| Samp | 910 | 625 | 426 | 495 | 515 |
| Gaelaria | 625 | 1,125 | 561 | 628 | 619 |
| LSV | 426 | 561 | 727 | 616 | 596 |
| MTGO | 495 | 628 | 616 | 822 | 622 |
| Powered | 515 | 619 | 596 | 622 | 888 |

Exactly one source contributes 635 IDs, two contribute 307, three contribute
194, four contribute 234 and all five share 341. Weighting by source count
gives 4,472 memberships, matching the five full-window totals.

### Evidence and limits

[The ledger](ledger.jsonl) joins dated mainboard evidence to [Scryfall
identities](identities.jsonl). Each ID needs a paper printing released by
December 14, 2026. Reprints share an ID. Distinct rebalanced IDs are checked
independently. Each CubeCobra slot counts once, including explicit basics.
Maybeboards and separate basic pools are outside scope. The target takes
the highest simultaneous copy count in any one source. Eleven cards peaked
at five copies when LSVCube added the same batch five times on March 18,
2026 and removed four copies of each within the hour. A removal date in
`last_seen` marks the boundary when the card left.

[Source records](sources.json) list the exact discrepancies and variant
exclusions. The snapshots above contain retrieval receipts and event IDs.

- Sam Pratt's `samp` (v623) and `LSVCube` (v108) have continuous logs through
  the opening boundary. Reversing 65 and 82 slot-changing events respectively
  recovers their opening boards. LSV's PowerLSV, LSVCubeInit and LSVRetro
  are separate cubes.
- Gaelaria (`sealed`, v4869) has 2,926 archived events. The April 8, 2026
  logs between v3064 and v3071 include one extra write. Replay skips the
  unmatched Legion Extruder addition. Other events establish its membership.
- The 12 regular MTGO lists start with April 23, 2025 in force at opening.
  June 30 and December 15 use preview dates. The June update and August
  outgoing list supersede a stale July capture. October's swaps agree with
  August despite a repeated outgoing list. Later lists and swaps also differ,
  including Knight of the Reliquary in August 2026. The two 510-card No Holds
  Barred events are separate variants.
- Arena Powered launched October 28, 2025. The eight editions follow event
  dates because March 31 repeats the 3.0 label. February, September and
  October 2026 list 539, 533 and 534 slots respectively. June's outgoing
  list also supplies two cards for the prior edition.
- For both official series, retain published slots and conflicting change
  evidence. The Arena mirror can corroborate a prior slot but cannot add a
  new identity alone. This yields up to 541 MTGO and 542 Arena evidence slots
  in a single edition. Actual simultaneous membership is uncertain in those
  editions. Unannounced changes between captures can escape the archive.

[Four excluded entries](excluded.jsonl) comprise Gaelaria's Nicolas Labarre
Bio token and Dread Return art card, plus LSV's digital-only Gleemox and
"Name Sticker" Goblin. [One unresolved Gaelaria printing](unresolved.jsonl),
`4a8bdef0-c50c-4a30-81bc-507a8289a81b2`, entered and left on November 1,
2025. It has no match in the pinned bulk and contributes no ID.

## Replay and assignment

Run from the repository root. `verify` compares the target and all three
inventories byte for byte. `build` rewrites them. See the [capture guide](../../../../../managym/cards/tests/cards/README.md#cube-staples-union)
for bulk verification and refresh.

```sh
uv run --no-project python scripts/cards/cube_staples.py verify
uv run --no-project python scripts/cards/cube_staples.py build
uv run --no-project python scripts/cards/cube_staples.py report
uv run python scripts/cards/coverage.py report --set cube-staples --missing
```

The last command uses the live engine catalog. The dated report below reads
printing shards identical to `origin/main` at `2b1b66295`. Of 1,051 missing
IDs, 97 already belong to Elemental or Crucible. No missing IDs first belong
to VOW or Standard. All 511 December Gaelaria IDs remain measurable in
[its own list](../../targets/gaelaria.tsv) after assignment. The remaining
954 cards follow source count and group size, preserving [reviewed
cohorts](../../review.jsonl). Groups marked `derived/` are provisional.

## Coverage as of `9b134b64319f559326b614ea01b5bdc7ab525a1a`

660 admitted and 1051 missing.

| coverage_owner | Cards |
| --- | ---: |
| main | 660 |
| elemental | 66 |
| crucible | 31 |
| cube-staples | 954 |

### Implementation order for cube-staples

More sources first, then larger groups. Derived groups use layout or card type.

| Sources | Cohort | Count | Cards |
| ---: | --- | ---: | --- |
| 5 | lands | 25 | Arena of Glory, Bloodstained Mire, Commercial District, Elegant Parlor, Flooded Strand, Hedge Maze, Indatha Triome, Jetmir's Garden, Ketria Triome, Lush Portico, Meticulous Archive, Polluted Delta, Raffine's Tower, Raucous Theater, Raugrin Triome, Restless Vinestalk, Savai Triome, Shadowy Backstreet, Spara's Headquarters, Thundering Falls, Windswept Heath, Wooded Foothills, Xander's Lounge, Zagoth Triome, Ziatora's Proving Ground |
| 5 | forms-loyalty | 24 | Abhorrent Oculus, Currency Converter, Deep-Cavern Bat, Displacer Kitten, Enduring Curiosity, Enduring Innocence, Fable of the Mirror-Breaker // Reflection of Kiki-Jiki, Glimmer Lens, Grist, the Hunger Tide, Jace, Vryn's Prodigy // Jace, Telepath Unbound, Kaito, Bane of Nightmares, Keen-Eyed Curator, Lion Sash, Phelia, Exuberant Shepherd, Portable Hole, Screaming Nemesis, Skyclave Apparition, Sunfall, Tamiyo, Collector of Tales, Tamiyo, Inquisitive Student // Tamiyo, Seasoned Scholar, Teferi, Hero of Dominaria, Teferi, Time Raveler, Woodfall Primus, Wrenn and Six |
| 5 | cast-copy | 22 | Chain Lightning, Crabomination, Echo of Eons, Elite Spellbinder, Esika's Chariot, Faithless Looting, Fire Covenant, Kappa Cannoneer, Lutri, the Spellchaser, Memory Lapse, Mine Collapse, Once Upon a Time, Overlord of the Balemurk, Pyrokinesis, Remand, Six, Springheart Nantuko, Stern Scolding, Tear Asunder, Thundertrap Trainer, Treasure Cruise, Uro, Titan of Nature's Wrath |
| 5 | combat-history | 19 | Agatha's Soul Cauldron, Barrowgoyf, Fear of Missing Out, Glorybringer, Gut, True Soul Zealot, Ignoble Hierarch, Laelia, the Blade Reforged, Malcolm, Alluring Scoundrel, Mishra's Bauble, Nadu, Winged Wisdom, Noble Hierarch, Ocelot Pride, Oliphaunt, Omnath, Locus of Creation, Pyrogoyf, Scythecat Cub, Time Warp, Troll of Khazad-dûm, Unholy Heat |
| 5 | derived/creature | 19 | Carnage Interpreter, Caustic Bronco, Eagles of the North, Fallen Shinobi, Generous Ent, Golos, Tireless Pilgrim, Intrepid Adversary, Leovold, Emissary of Trest, Magda, Brazen Outlaw, Monastery Mentor, Nethergoyf, Phyrexian Metamorph, Questing Beast, Robber of the Rich, Serra Paragon, Sylvan Caryatid, Territorial Kavu, Tidehollow Sculler, Vaultborn Tyrant |
| 5 | permanent-engines | 16 | Baleful Strix, Demonic Tutor, Dragon's Rage Channeler, Flame Slash, Flametongue Kavu, Ivora, Insatiable Heir, Legion Extruder, Luminarch Aspirant, Mana Leak, Preacher of the Schism, Seasoned Pyromancer, Sentinel of the Nameless City, Staff of the Storyteller, Third Path Iconoclast, Thraben Inspector, Titania, Protector of Argoth |
| 5 | selection | 16 | Endurance, Fiery Confluence, Floodpits Drowner, Generous Plunderer, Giver of Runes, Grief, Inquisition of Kozilek, Inti, Seneschal of the Sun, Malevolent Rumble, Oust, Pest Infestation, Stoneforge Mystic, Subtlety, Thoughtseize, Unexpectedly Absent, Urza's Bauble |
| 5 | payment | 15 | Aether Spellbomb, Arwen, Mortal Queen, Birds of Paradise, Bone Shards, Boseiju, Who Endures, Deathrite Shaman, Delighted Halfling, Elvish Mystic, Grim Lavamancer, Lórien Revealed, Mox Opal, Psychic Frog, Pyrite Spellbomb, Sylvan Safekeeper, Toxic Deluge |
| 5 | derived/artifact | 6 | Coalition Relic, Memory Jar, Nettlecyst, Nexus of Becoming, Palantír of Orthanc, Talisman of Dominance |
| 5 | derived/instant | 6 | Cut Down, Galvanic Discharge, Lose Focus, Mana Tithe, Miscalculation, No More Lies |
| 5 | derived/planeswalker | 5 | Karn, Scion of Urza, Liliana of the Veil, Narset, Parter of Veils, Nissa, Who Shakes the World, Saheeli, Sublime Artificer |
| 5 | derived/land | 3 | Otawara, Soaring City, Shifting Woodland, Underground Mortuary |
| 5 | derived/enchantment | 2 | Exploration, Touch the Spirit Realm |
| 5 | derived/sorcery | 2 | Damn, Unearth |
| 5 | derived/transform | 1 | Etali, Primal Conqueror // Etali, Primal Sickness |
| 4 | derived/creature | 22 | Amped Raptor, Anje's Ravager, Baloth Prime, Blightsteel Colossus, Bonehoard Dracosaur, Cankerbloom, Chrome Host Seedshark, Duelist of the Mind, Forensic Gadgeteer, Goblin Rabblemaster, Grave Titan, Guardian Scalelord, Haywire Mite, Hero of Bladehold, Kari Zev, Skyship Raider, Okoye, Mighty and Adored, Phyrexian Revoker, Raffine, Scheming Seer, Rofellos, Llanowar Emissary, Scrapwork Mutt, Sowing Mycospawn, Thieving Skydiver |
| 4 | payment | 22 | Avacyn's Pilgrim, Black Lotus, Broadside Bombardiers, Gaea's Cradle, Griselbrand, Guide of Souls, Jacked Rabbit, Lion's Eye Diamond, Lotus Petal, Mox Emerald, Mox Jet, Mox Pearl, Mox Ruby, Mox Sapphire, Natural Order, Orcish Lumberjack, Recurring Nightmare, Relic of Sauron, Tinker, Tolarian Academy, Wight of the Reliquary, Zuran Orb |
| 4 | selection | 16 | Archon of Cruelty, Candelabra of Tawnos, Doomsday, Enlightened Tutor, Flame of Anor, Frantic Search, Grindstone, Hymn to Tourach, Mana Crypt, Manifold Key, Mystical Tutor, Oath of Druids, Time Spiral, Timetwister, Torsten, Founder of Benalia, Wheel of Fortune |
| 4 | combat-history | 14 | Coveted Jewel, Dress Down, Emrakul, the Aeons Torn, Fastbond, Forth Eorlingas!, Lightning Greaves, Mana Drain, Occult Epiphany, Orcish Bowmasters, Palace Jailer, Skullclamp, The One Ring, Time Walk, Worldspine Wurm |
| 4 | forms-loyalty | 12 | Dack Fayden, Hexdrinker, Hullbreacher, Jace, Wielder of Mysteries, Minsc & Boo, Timeless Heroes, Mox Diamond, Oko, Thief of Crowns, Parallax Wave, Portal to Phyrexia, Sorin of House Markov // Sorin, Ravenous Neonate, Thassa's Oracle, Urza's Saga |
| 4 | derived/land | 11 | Blackcleave Cliffs, Blooming Marsh, Botanical Sanctum, Concealed Courtyard, Copperline Gorge, Darkslick Shores, Fiery Islet, Inspiring Vantage, Razorverge Thicket, Seachrome Coast, Spirebluff Canal |
| 4 | cast-copy | 10 | Bloodbraid Challenger, Detective's Phoenix, Forsaken Miner, Fractured Identity, Ghost Vacuum, Overlord of the Mistmoors, Sneak Attack, Tendrils of Agony, Through the Breach, Yawgmoth's Will |
| 4 | lands | 8 | Badlands, Bayou, Mishra's Workshop, Plateau, Savannah, Scrubland, Underground Sea, Wasteland |
| 4 | derived/artifact | 5 | Kaldra Compleat, Pentad Prism, Talisman of Conviction, Talisman of Creativity, Talisman of Progress |
| 4 | derived/sorcery | 5 | Damnation, Pillage the Bog, Upheaval, Vindicate, Wrath of God |
| 4 | permanent-engines | 3 | Chainsaw, Esper Sentinel, Stitcher's Supplier |
| 4 | derived/instant | 2 | Fireblast, Get Lost |
| 4 | derived/meld | 1 | The Mightstone and Weakstone |
| 4 | derived/modal_dfc | 1 | Witch Enchanter // Witch-Blessed Meadow |
| 4 | derived/planeswalker | 1 | Nissa, Ascended Animist |
| 4 | derived/split | 1 | Life // Death |
| 3 | derived/creature | 41 | Aragorn, King of Gondor, Archfiend of the Dross, Blade Splicer, Blazing Rootwalla, Chatterfang, Squirrel General, Courser of Kruphix, Elvish Reclaimer, Emrakul, the Promised End, Evolved Sleeper, Gau, Feral Youth, Harvester of Misery, Hired Claw, Knight of the Reliquary, Kogla, the Titan Ape, Memnarch, the Warden, Metamorphosis Fanatic, Nishoba Brawler, Nurturing Pixie, Ophiomancer, Overlord of the Boilerbilges, Party Thrasher, Rabbit Battery, Rampaging Raptor, Ramunap Excavator, Samwise the Stouthearted, Sandstorm Salvager, Satya, Aetherflux Genius, Satyr Wayfinder, Sauron, Dino Devotee, Securitron Squadron, Soul-Scar Mage, Spellseeker, Splitskin Doll, Syr Ginger, the Meal Ender, Trinket Mage, Triplicate Titan, Trumpeting Carnosaur, Ursine Monstrosity, Usher of the Fallen, Witherbloom Apprentice, Zealous Conscripts |
| 3 | derived/sorcery | 9 | Chain of Smog, Exhume, Firebolt, Gitaxian Probe, Hard Evidence, Nature's Lore, Night's Whisper, Persist, Sevinne's Reclamation |
| 3 | derived/artifact | 7 | Batterskull, Crucible of Worlds, Lavaspur Boots, Mind Stone, Sword of the Meek, Talisman of Curiosity, Thopter Foundry |
| 3 | derived/instant | 7 | Baleful Mastery, Brainsurge, Corpse Dance, Into the Flood Maw, Lethal Scheme, March of Otherworldly Light, Murderous Cut |
| 3 | derived/land | 7 | Blazemire Verge, Field of the Dead, Shelldock Isle, Sunken Ruins, Thornspire Verge, Urborg, Tomb of Yawgmoth, Yavimaya, Cradle of Growth |
| 3 | combat-history | 6 | Alpha Deathclaw, Cabal Ritual, Shallow Grave, Summon: Yojimbo, The Fantasticar, The Meathook Massacre |
| 3 | payment | 5 | Basalt Monolith, Chthonian Nightmare, Goblin Engineer, Survival of the Fittest, Utopia Sprawl |
| 3 | selection | 4 | Birthing Ritual, Paradoxical Outcome, Sensei's Divining Top, Thought Scour |
| 3 | cast-copy | 3 | Batroc the Leaper, Headliner Scarlett, Kitsa, Otterball Elite |
| 3 | derived/transform | 3 | Graveyard Trespasser // Graveyard Glutton, Kumano Faces Kakkazan // Etching of Kumano, Outland Liberator // Frenzied Trapbreaker |
| 3 | permanent-engines | 3 | Auriok Salvagers, Ledger Shredder, Novice Inspector |
| 3 | derived/enchantment | 2 | Fire Nation Occupation, Up the Beanstalk |
| 3 | derived/adventure | 1 | Embereth Shieldbreaker // Battle Display |
| 3 | derived/saga | 1 | Summon: Kujata |
| 3 | forms-loyalty | 1 | Summon: Good King Mog XII |
| 3 | lands | 1 | Restless Cottage |
| 2 | derived/creature | 61 | Aftermath Analyst, Anger, Anointed Peacekeeper, Basim Ibn Ishaq, Basking Rootwalla, Beza, the Bounding Spring, Blade of the Oni, Blood Artist, Bloodbraid Elf, Bomat Courier, Breya's Apprentice, Caldaia Guardian, Cavalier of Thorns, Clarion Spirit, Council of Reeds, Doctor Doom, Unrivaled, Elas il-Kor, Sadistic Pilgrim, Emberwilde Captain, Emry, Lurker of the Loch, Ginger, Queen of Sweets, Gingerbrute, Gisa, the Hellraiser, Glissa Sunslayer, Glyph Elemental, Hazoret the Fervent, Hostile Investigator, Kitesail Freebooter, Korvold, Fae-Cursed King, Lazav, Wearer of Faces, Master of Death, Migloz, Maze Crusher, Misery's Shadow, Murktide Regent, Nissa, Resurgent Animist, Otharri, Suns' Glory, Outcaster Trailblazer, Overlord of the Floodpits, Overlord of the Hauntwoods, Priest of Fell Rites, Qasali Pridemage, Rottenmouth Viper, Scrapshooter, Sedgemoor Witch, Selfless Spirit, Sicarian Infiltrator, Souls of the Lost, Spirited Companion, Squee, Goblin Nabob, Sungold Sentinel, Tenacious Underdog, Timeless Dragon, Titan of Industry, Toby, Beastie Befriender, Tolsimir, Friend to Wolves, Ulamog, the Ceaseless Hunger, Ulamog, the Infinite Gyre, Vampire Hexmage, Voldaren Thrillseeker, Voq, Torchbearer, Woe Strider, Yuffie, Materia Hunter |
| 2 | derived/instant | 17 | Archmage's Charm, Delayed Blast Fireball, Force Spike, Getaway Glamer, Ghostfire Slice, Go for the Throat, Lightning Helix, Make Disappear, Mental Note, Mutagenic Growth, Rain of Filth, Repulsive Mutation, Tainted Pact, Tarfire, This Town Ain't Big Enough, Thraben Charm, Worldly Tutor |
| 2 | derived/land | 14 | Bountiful Landscape, Den of the Bugbear, Eiganjo, Seat of the Empire, Gloomlake Verge, Horizon Canopy, Nurturing Peatland, Restless Fortress, Restless Ridgeline, Restless Vents, Sheltering Landscape, Spymaster's Vault, Tranquil Landscape, Twisted Landscape, Waterlogged Grove |
| 2 | derived/sorcery | 12 | Beseech the Mirror, Bloodchief's Thirst, Council's Judgment, Day's Undoing, Dreams of Steel and Oil, Exorcise, Imperial Seal, Reckless Charge, Trash for Treasure, Unmarked Grave, Valgavoth's Onslaught, Witherbloom Command |
| 2 | derived/artifact | 9 | Assimilation Aegis, Collector's Cage, Cryptic Coat, Everflowing Chalice, Experimental Synthesizer, Talisman of Indulgence, Tangle Wire, Tormod's Crypt, Unlicensed Hearse |
| 2 | cast-copy | 5 | Archon of Emeria, Clockwork Percussionist, Gush, Hogaak, Arisen Necropolis, Kiki-Jiki, Mirror Breaker |
| 2 | derived/enchantment | 5 | Court of Garenbrig, Fires of Invention, Squandered Resources, Static Prison, Unable to Scream |
| 2 | derived/transform | 4 | Invasion of Gobakhan // Lightshield Array, Kytheon, Hero of Akros // Gideon, Battle-Forged, Michiko's Reign of Truth // Portrait of Michiko, Reckless Stormseeker // Storm-Charged Slasher |
| 2 | forms-loyalty | 4 | Dissection Tools, Mawloc, Torch the Tower, Unstoppable Slasher |
| 2 | combat-history | 3 | Emberheart Challenger, Heartfire Hero, Treachery |
| 2 | derived/class | 3 | Artist's Talent, Caretaker's Talent, Innkeeper's Talent |
| 2 | derived/saga | 3 | Elspeth Conquers Death, Summon: Esper Valigarmanda, The Huntsman's Redemption |
| 2 | derived/split | 3 | Fire // Ice, Spiked Corridor // Torture Pit, Unholy Annex // Ritual Chamber |
| 2 | selection | 3 | Bazaar of Baghdad, Chaos Defiler, Gix's Command |
| 2 | derived/planeswalker | 2 | Comet, Stellar Pup, Gideon, Ally of Zendikar |
| 2 | payment | 2 | Fyndhorn Elves, High Tide |
| 2 | permanent-engines | 2 | City of Brass, Vengevine |
| 2 | derived/adventure | 1 | Hildibrand Manderville // Gentleman's Rise |
| 2 | derived/meld | 1 | Phyrexian Dragon Engine |
| 2 | derived/modal_dfc | 1 | Valki, God of Lies // Tibalt, Cosmic Impostor |
| 2 | derived/prototype | 1 | Steel Seraph |
| 1 | derived/creature | 174 | Academy Rector, Accursed Marauder, Anep, Vizier of Hazoret, Anim Pakal, Thousandth Moon, Aphemia, the Cacophony, Appa, Aang's Companion, Armored Scrapgorger, Asmoranomardicadaistinaculdacar, Augur of Autumn, Avacyn, Angel of Horror, Avatar Kyoshi, Earthbender, Axebane Ferox, Azure Beastbinder, Balustrade Wurm, Bard, Heir of Girion, Blade Historian, Bloodsoaked Champion, Bloodthirsty Adversary, Bookwurm, Briarbridge Tracker, Brimaz, King of Oreskos, Calix, Guided by Fate, Carrion Feeder, Celes, Rune Knight, Cogwork Librarian, Conclave Mentor, Cryptbreaker, Deeproot Wayfinder, Dragonhawk, Fate's Tempest, Dragonsguard Elite, Earthshaker Khenra, Eladamri, Korvecdal, Elder Gargaroth, Ellivere of the Wild Court, Elves of Deep Shadow, Elvish Spirit Guide, Enduring Tenacity, Entity Tracker, Etherium Pteramander, Evolved Spinoderm, Falkenrath Aristocrat, Fallaji Archaeologist, Feather, the Redeemed, Fecund Greenshell, Frilled Mystic, Ghostly Dancers, Glaring Fleshraker, Glint-Sleeve Siphoner, Goblin Cratermaker, Gonti, Lord of Luxury, Gruff Triplets, Guardian of New Benalia, Hangarback Walker, Hazel's Brewmaster, Heliod, Sun-Crowned, Hellrider, Hoarding Broodlord, Hydroid Krasis, Iridescent Vinelasher, Jet Collector, Jolrael, Mwonvuli Recluse, Judith, the Scourge Diva, Karn, Legacy Reforged, Katara, Waterbending Master, Killian, Ink Duelist, Kitesail Larcenist, Klothys, God of Destiny, Knight of Autumn, Knight of the Ebon Legion, Kutzil, Malamet Exemplar, Leonin Lightscribe, Lodestone Golem, Lumra, Bellow of the Woods, Manifold Mouse, Michelangelo, the Heart, Mister Fantastic, Monoskelion, Murderous Redcap, Myr Retriever, Necron Deathmark, Niv-Mizzet Reborn, Nomads en-Kor, Oltec Matterweaver, Omnivorous Flytrap, Optimistic Scavenger, Oracle of the Alpha, Patchwork Automaton, Patchwork Beastie, Pelt Collector, Pestermite, Phantasmal Shieldback, Pia and Kiran Nalaar, Pia Nalaar, Consul of Revival, Plague Engineer, Polukranos, Unchained, Polukranos, World Eater, Primeval Herald, Quandrix Apprentice, Quandrix Cultivator, Queen Mother Ramonda, Quirion Beastcaller, Quirion Ranger, Raffine's Informant, Rakdos, the Muscle, Rampaging Ferocidon, Ranger of Eos, Ravenous Chupacabra, Razorkin Needlehead, Razorlash Transmogrant, Reckless Pyrosurfer, Recruiter of the Guard, Renegade Rallier, Roadkill Rodney, Samwise Gamgee, Sanctum Weaver, Satoru, the Infiltrator, Scholar of New Horizons, Scourge of the Skyclaves, Scrap Trawler, Selfless Savior, Selvala, Heart of the Wilds, Setessan Champion, Shelinda, Yevon Acolyte, Shigeki, Jukai Visionary, Shoreline Looter, Silent Hallcreeper, Simian Simulacrum, Simian Spirit Guide, Skittering Precursor, Skrelv, Defector Mite, Soulherder, Spell Queller, Spellbook Vendor, Sprite Dragon, Stalactite Stalker, Steamcore Scholar, Steel Overseer, Stonecoil Serpent, Sun Titan, Sundering Titan, Synth Eradicator, Tatsunari, Toad Rider, Terror of the Peaks, Teysa, Opulent Oligarch, Thalia, Heretic Cathar, The Duke, Rebel Sentry, The Gitrog Monster, The Jolly Balloon Man, The Reaper, King No More, Thought Monitor, Timeless Witness, Tinder Wall, Tinybones, the Pickpocket, Tithe Taker, Tourach, Dread Cantor, Tranquil Frillback, Trostani Discordant, Twitching Doll, Tyvar, the Pummeler, Unruly Krasis, Valgavoth, Terror Eater, Velomachus Lorehold, Vendilion Clique, Voice of Resurgence, Voracious Hydra, Vorinclex, Monstrous Raider, Wall of Blossoms, Warren Warleader, Whirler Rogue, Wild Nacatl, Witch of the Moors, Young Pyromancer, Zur, Eternal Schemer, Éomer, King of Rohan |
| 1 | derived/instant | 50 | Aether Gust, Bandage, Become Immense, Betrayer's Bargain, Blue Elemental Blast, Booster Tutor, Cache Grab, Censor, Confounding Riddle, Defiant Strike, Deliver from Chaos, Dismiss, Disrupt, Doom Blade, Dreadmaw's Ire, Dromoka's Command, Fading Hope, Faithless Salvaging, Fiery Temper, Flare of Denial, Goryo's Vengeance, Growth Spiral, Gut Shot, Harm's Way, Inscription of Abundance, Intrude on the Mind, Invert Polarity, Lightning Axe, Magmatic Sinkhole, March of Wretched Sorrow, Memory Deluge, Might of the Meek, Mystical Dispute, Phantom Interference, Planar Genesis, Prismari Command, Pyroblast, Quandrix Command, Repeal, Shoot the Sheriff, Shrapnel Blast, Siphon Insight, Submerge, Tamiyo's Safekeeping, Temur Battle Rage, Tune the Narrative, Turnabout, Tyvar's Stand, Vanishing Verse, Violent Urge |
| 1 | derived/sorcery | 34 | Abuelo's Awakening, Analyze the Pollen, Approach of the Second Sun, Attune with Aether, Battle Screech, Cruel Ultimatum, Dark Petition, Dread Return, Eldritch Evolution, Eureka, Explore, Fell, Feral Encounter, Grapeshot, Highway Robbery, Ill-Timed Explosion, Life from the Loam, Living Death, Mizzium Mortars, Perish, Pest Control, Rampant Growth, Regrowth, Replenish, Scorching Shot, Supreme Verdict, Sylvan Scrying, Traverse the Ulvenwald, Unburial Rites, Under the Skin, Unnerving Grasp, Worldsoul's Rage, Wrath of the Skies, Yuna's Decision |
| 1 | derived/artifact | 31 | Aetherflux Reservoir, Altar of Dementia, Ancient Cornucopia, Andúril, Flame of the West, Barbed Spike, Birthing Pod, Bonesplitter, Chromatic Sphere, Cloak and Dagger, Cranial Ram, Dusk Rose Reliquary, Ichor Wellspring, Jeweled Amulet, Krark-Clan Ironworks, Maul of the Skyclaves, Mishra's Research Desk, Mox Amber, Mystic Forge, Night Scythe, Oni-Cult Anvil, Relic of Progenitus, Shorikai, Genesis Engine, Sword of Feast and Famine, Sword of Light and Shadow, Talisman of Hierarchy, Talisman of Impulse, Talisman of Resilience, Talisman of Unity, The Underworld Cookbook, Unidentified Hovership, Winter Orb |
| 1 | derived/enchantment | 21 | Archnemesis, Bitter Reunion, Blood Moon, Chained to the Rocks, Control Magic, Court of Bounty, Court of Grace, Dead Weight, Dream Halls, Estrid's Invocation, Fall from Favor, Fight Rigging, Journey to Nowhere, Necropotence, Opposition, Ossification, Pernicious Deed, Ripples of Undeath, Seal of Fire, Shark Typhoon, Tortured Existence |
| 1 | derived/land | 16 | Cave of the Frost Dragon, Deceptive Landscape, Floodfarm Verge, Foreboding Landscape, Fountainport, Gemstone Mine, Hall of Storm Giants, Hushwood Verge, Restless Prairie, Restless Spire, Serra's Sanctum, Silent Clearing, Silverbluff Bridge, Sokenzan, Crucible of Defiance, Spire of Industry, Takenuma, Abandoned Mire |
| 1 | derived/transform | 12 | Heliod, the Radiant Dawn // Heliod, the Warped Eclipse, Huatli, Poet of Unity // Roar of the Fifth People, Invasion of Amonkhet // Lazotep Convert, Invasion of Ikoria // Zilortha, Apex of Ikoria, Legion's Landing // Adanto, the First Fort, Nicol Bolas, the Ravager // Nicol Bolas, the Arisen, Rona, Herald of Invasion // Rona, Tolarian Obliterator, Search for Azcanta // Azcanta, the Sunken Ruin, Suspicious Stowaway // Seafaring Werewolf, The Restoration of Eiganjo // Architect of Restoration, Thousand Moons Smithy // Barracks of the Thousand, Vorinclex // The Grand Evolution |
| 1 | derived/modal_dfc | 8 | Birgi, God of Storytelling // Harnfel, Horn of Bounty, Bridgeworks Battle // Tanglespan Bridgeworks, Brightclimb Pathway // Grimclimb Pathway, Fell the Profane // Fell Mire, Riverglide Pathway // Lavaglide Pathway, Shatterskull Smashing // Shatterskull, the Hammer Pass, Spikefield Hazard // Spikefield Cave, Sundering Eruption // Volcanic Fissure |
| 1 | derived/planeswalker | 7 | Elspeth, Knight-Errant, Garruk Wildspeaker, Kaito Shizuki, Ob Nixilis, the Adversary, The Eternal Wanderer, The Royal Scions, Vraska, Betrayal's Sting |
| 1 | selection | 6 | Breach the Multiverse, Demonic Consultation, Gamble, Hermit Druid, Reckless Rage, Transmute Artifact |
| 1 | derived/split | 5 | Claim // Fame, Commit // Memory, Dead // Gone, Roaring Furnace // Steaming Sauna, Walk-In Closet // Forgotten Cellar |
| 1 | permanent-engines | 5 | Arbor Elf, Astrid Peth, Illuminator Virtuoso, Insidious Roots, Voltaic Key |
| 1 | derived/saga | 4 | Kiora Bests the Sea God, Summon: Valefor, The Akroan War, The Cruelty of Gix |
| 1 | forms-loyalty | 3 | Chandra, Hope's Beacon, Pre-War Formalwear, Summon: Ixion |
| 1 | combat-history | 2 | Collector Ouphe, Time Vault |
| 1 | cast-copy | 1 | Old One Eye |
| 1 | derived/adventure | 1 | Kellan, the Fae-Blooded // Birthright Boon |
| 1 | derived/case | 1 | Case of the Gateway Express |
| 1 | payment | 1 | Oswald Fiddlebender |
