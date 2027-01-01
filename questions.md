# Questions and assumptions

## Assumptions taken in concept review (2026-12-31), all reversible before publish

- **Forage progress lives on the receipt, not in a `ForageUpfront` enum.** The brief's title names `ForageUpfront`; read as "forage inside `Decision::ManaUpfront`", which holds. The enum itself duplicated `CostComponent::Forage { exiled }` and the receipt. Serialized shape becomes `"forage": true`. This is the one choice that gets sticky once shipped on 0.4.x (suspended-decision JSON), so object now if the enum shape was wanted.
- **One `ManaActivation` per Forage ability, not two sharing an `ability_index`.** Contradicts the brief's "scan_sources emitting both activations" (design context from a prototype whose reasoning could not be read: `7124f909` resolves to no Work or commit here). Taken because the solver identifies activations by `(permanent, kind)` and coupling, which `facts.forage` forces, never reads the second entry. Fallback: restore the second entry only with a named flat-model screen that needs it.

## Pass 1
- Used the existing batched `interchangeable_permanent_reps` for Food search and menu checks. This shares a single reference census across candidates and preserves individual legal choices.
- Nested the task's local native lock around the engine guide's native build lock. Both locks released between commands.

## Pass 2
- The catalog tests are under `--test catalog` and BLB under `--test a_c`, as listed in the card testing guide. The planned `--test cards` and `--test definitions` do not exist.
- No native extension is installed here. Both full refresh commands require a rebuilt release extension, excluded from this step. Use the local snapshot to add the single printing and fixture now and defer native refresh verification.

## Built concept review (2026-12-31)
- Assumed the Task's outcome is Forage mana support plus the Thornvault Forager admission, with "closes 100% BLB" depending on Heirloom Epic as a separate Task. Advanced on that reading; the PR must say 276/277.

## Compress
- Used the admitted Thornvault Forager for policy input and solver fixtures. Kept the printed scenarios in the BLB tests and custom costs, reservations and restrictions in the engine tests. The receipt still stores progress under the original contribution tags.
