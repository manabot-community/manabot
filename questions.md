Simian Spirit Guide: hand mana works only at priority (not inside payment windows / affordability); simplest reversible option, revisit later.
Tinder Wall: no CombatState::departed_blockers needed — PermanentId is append-only, so a departed blocker stays in attacker_to_blockers; SourceRelation::BlockedBySource reads it via CombatRelations (Game impl) using the source's LKI permanent.
Simian ninjutsu ignore is tagged with this Task id 4907e2 (no separate bug Task filed, headless); file one before merge if wanted.
