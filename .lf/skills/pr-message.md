---
extends: builtin
---
## In this repository

- Reconcile `.lf/scratch/plan.md` across all passes before publishing: keep earlier-pass benchmarks and digests, attribute each build or check to the pass and commit that ran it, and never mark already-run checks as unmeasured or post-merge.
- Verify walkthrough sequences against actual rules and tests (legal starting state and exact offered choices).
- Check negative scope claims ("no engine code changed") against `git diff --stat`; name the reused algorithm or file instead.
- Keep three-letter Magic set codes (e.g. `HOB`, `FRA`) unless the full name appears in the diff or `.lf/wave/coverage/targets.tsv`.
