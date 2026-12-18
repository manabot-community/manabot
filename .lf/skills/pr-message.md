---
extends: builtin
---
## In this repository

- Read `.lf/scratch/plan.md` for recorded benchmarks (with digests), batch identities, and PR/commit provenance; never mark already-run checks as unmeasured or post-merge.
- Check negative scope claims ("no engine code changed") against `git diff --stat`; name the specific algorithm or file reused instead of claiming broader areas are untouched.
- Keep three-letter Magic set codes (e.g. `HOB`, `FRA`) unless the full name appears in the diff or `.lf/wave/coverage/targets.tsv`.
