# #1348 and SOS 780738

Both crashes came from offering a cast with mana that would disappear on announcement. In #1348 moving Fire Nation Attacks to the stack drops Dragonfly Swarm from 4 to 3 power and costs Raucous Audience its second green mana. In 24d3a8 Tome Blast itself was the only card Rubble Rouser could exile. The four lands left after announcement cannot pay {4}{R}. Rolling back at payment would put the same unpayable choice back at priority, so the empty-action invariant remains in place.

- Ring 1 checks casts on the announced board whenever a board rule, mana ability cost or output, or price adjustment observes the move. Debug builds compare in-place prices against announcement.
- Ring 2 covers both incidents and casts from hand, library and exile, including target and mode legality.
- Ring 3 is filed under engine as b6fd14 to step sampled priority offers through payment entry.
- Ring 4 is filed under engine as 3bf0de to run bounded multi-set native rollouts.

The rebuilt CPython 3.13 debug extension offered only Pass Priority in the issue's exact script. Its next() lookup then raises StopIteration because the flashback action is absent. With mana_floats=("all", "off"), tapping Raucous Audience for {G}{G} made flashback available. PayCost resolved it, exiled Fire Nation Attacks and created two Soldiers with the Swarm at power 3.

Using the sealed deck builder from cfe5f9166 and HeuristicPlayer(max_actions=64), SOS seed 780738 reached the same four-land Rubble Rouser board at step 20. The two cast actions focused Tablet of Discovery and Stargaze in hand. Tome Blast was alone in the graveyard. The game terminated normally after 251 steps.

The two preview regressions first reported {4}{R} against a {5}{R} flashback quote with a graveyard discount, and {G}{G} for Audience on the eight-land board. After the fix the discounted preview matches the quote, and the undiscounted preview shows {G} from Audience. The spell spends the previewed one red and eight green, resolves and goes to exile. All 19 focused debug tests and cargo fmt passed.
