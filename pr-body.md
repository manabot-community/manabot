Conformance sampling compared proposals but never played an offered cast or activation through its targets and mana payment, so an unpayable offer could go unnoticed. Now each sampled priority decision forks a few of those offers and walks them to the next priority decision. An offer that leaves no legal non-terminal action fails the case with a receipt that replays.

## What changes

- **Probe cadence.** Boundaries still fall every `PROBE_INTERVAL` commands. The priority probe runs at most once per interval, at the first priority decision at or after the boundary. Mulligans and payment waits defer it. The final sample always runs the proposal check, and the priority probe when due.
- **Offers.** Casts and activations come from the whole action space, including abilities of cards outside the battlefield, such as graveyard flashback. If more than four are offered, four are chosen with a seeded RNG, so a given seed picks the same ones.
- **Walks.** Each offer runs on an unobserved fork and takes seeded choices for targets and payment, for at most 16 follow-up choices. The walk ends at the next priority decision or at game end. Hitting the 16-choice cap ends the walk without failing it. Payment decisions count only as coverage. A cost that completes without a decision is not counted.
- **Failures.** An `AgentError`, or a missing or empty non-terminal action space, fails the case. The message carries the seed, offer index, offered action, and choice prefix. `replay` restores the position from the command tape and repeats those choices.
- **Encoding.** Actions are JSON-encoded only when a fork fails. The encoding helper is shared with `selected_action`.
- **Test visibility.** Manual-payment fixture helpers are now `pub(crate)` so the probe tests can reuse them. Engine behavior is unchanged. The `flow/mana.rs` edit only changes test-module visibility.

## Risks and limits

- **Two catalog cases now time out on debug builds.** `coverage --cards bro.transmogrant_altar` and `--cards hob.bolgs_company` pass with the fork count at 0 and exceed the 30 s per-step limit with the probe. Transmogrant Altar stalls in coupled payment search; Bolg's Company is not traced. Filed as `bce69c`. Whether the nightly `--sets all` run fails on them is unmeasured.
- Each sampled priority decision now forks up to four games, so conformance runs take longer. The QA note already records that a full debug `--sets all` run exceeds a 5-minute bound and should run in groups of four set files.
- Offers beyond four per decision are sampled, so an unpayable offer in a wide action space can be missed on a given seed.

## Checked

On an M4 Max, after merging `main` at `0d8c527575`:

- 14 focused tests pass: the probe, replay, the #1348 Dragonfly Swarm and SOS 780738 Rubble Rouser boards, and the six-orientation check.
- CI's bounded fuzz arguments (seed 24301, 32 cases, cap 512) ran 6845 commands with no failures in 54.6 s wall, debug build. No same-host timing without the probe.

## After merge

Watch conformance job duration. Also watch for new `priority offer after` failures in long fuzz runs. Reproduce each one with `replay` before treating it as an engine bug.
