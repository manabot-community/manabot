- Slice 2: The Belligerent's "until end of turn" look/play-from-top is granted to the Vehicle itself (`ApplyContinuous GrantStatic`, EndOfTurn), so it ends if the Vehicle leaves mid-turn; simplest reversible choice. Revisit with the play-permission-slot work in slice 3+.
- Slice 2: Song of Stupefaction gates its mill on CardsInLibrary >= 2 (CR 701.13b) per plan.

- Compress used the existing native extension for unchanged catalog, field and label checks. The Rust targets exercise the updated engine directly.

- Card-perf uses the current Workspace base (933554deaa). Vary N per zone for Jewel, hold Tomb grants at three while scaling creatures, and use counted basic lands to distinguish otherwise identical mana origins.

- Engine-measure preserves named static routes and the existing Tomb digest. A change to which Commands can be issued needs a separate rules decision. Use the archived counter build only for frequencies, and ordinary release binaries for every retired-instruction comparison.

- Engine-implement treats the explicit performance comparison as the exception to the general no-release-build rule. Only the three named benchmark examples run in release. Pass 2 uses fresh base, retained pre-change and updated binaries in that order and the reverse, so both comparisons share the same two updated runs.

- CI repair keeps the LCI paraphrase for Oracle ruling `21e14e6da2fb` in both shards. The OTJ wording matches the source text in the local rulings snapshot, and the ledger requires a shared paraphrase. Both witness references stay attached to their own card.

- Sync onto main keeps both LCI batches and appends Bore and Dread after main's Net. The automatically merged Oracle ledger keeps main's Stalactite Stalker row for the duplicated descent ruling, shares a paraphrase per ruling hash, and preserves both batches' dispositions and witnesses.
