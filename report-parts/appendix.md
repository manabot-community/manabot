## Appendix: Provenance, Cost, and Operational Log

### Commits & Operational Notes

- **2026-12-23 (`cfe5f9166`):** Pre-launch operational fixes before any scored run: aligned Stage 2a TLA input staging filename to `tla_pools.json`, fixed Stage 3 swap legs to `leg_indices=(0, 3)` (play + draw with `seat=0` piloting `hero_deck`), enabled CUDA `bf16` autocast for Stage 1 `ProgramBlock` jagged attention, and cached `_world_name_to_def_map()`.
- **2026-12-23 (Colab capacity fallback):** `colab-g4-s8` returned persistent `HTTP 503` (no capacity); switched all Colab training/probe runs to the pre-declared **`colab-l4-4x-s2`** fallback (zero RunPod).
- **2026-12-24 (`83a4d2fb7`):** `jepa-deck-dyn@79202` attempt 1 hit `_managym.PyAgentError: empty non-terminal action space: PayOrNot` in 1 of 4,000 sealed games (`SOS`, `game_seed=780738`, filed as defect Task `24d3a8`). Added per-game error logging/skipping in `collect_sealed_heuristic_transitions` and resumed (`132,607` transitions collected cleanly on seed `79202`; `133,857` with `0` skips on seed `79201`).
- **2026-12-24 (`9773daa31` / `2a5e80c7a` / `0ba1a139f`):** `jepa-deck-dyn@79201` attempt 1 hit CUDA OOM (`11.24 + 10.70 GiB` on 22.03 GiB L4 when sharing with `@79202`). Split `deck_loss.backward()` and `dynamics_loss.backward()` (mathematically identical gradients, ~half peak VRAM) and pinned completed Stage 1 R2 encoder SHA-256s in `STAGE1_PINS` so `training_jobs()` declares Stage 2 deterministically.

### Etude Run Receipts & Settled Cost (`~$4.24` of `$15.00` cap; `$0` MLX evals; zero active rentals)

| Stage / Run | Etude UID | Commit | Machine | Result | Cost |
| --- | --- | --- | --- | --- | ---: |
| `jepa-deck@79201` | `5c51b88e86e1450eaabf8ac5ca1847f4` | `cfe5f9166` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps) | ~$0.61 |
| `jepa-deck@79202` | `0e3edb3e411a4edba51a7fc3757e598b` | `cfe5f9166` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps) | ~$0.61 |
| `jepa-deck-dyn@79201` | `1911524883fb4d22b6e39741a3fa246f` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`10,000` steps, attempt 2/3) | ~$0.83 |
| `jepa-deck-dyn@79202` | `854b5a857d1749559a9174353a9a3cae` | `83a4d2fb7` | `colab-l4-4x-s2-61a613d06f0e` | `succeeded` (`10,000` steps, attempt 2/3) | ~$0.48 |
| `e0-tla-s0@0` | `8cd04e4370a346ee9c73b2d10a5dfb70` | `0ba1a139f` | `colab-l4-4x-s2-d61d6d68251c` | `succeeded` (`33,000` steps) | ~$0.15 |
| `e0-fdn-s0@0` | `c3d71a2a1c9048b6a6803fc6b98ce6ae` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.08 |
| `e0-vow-s0@0` | `702c369273cf44bc9297715215a837f0` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.21 |
| `e0-fra-s0@0` | `0b997cf6d2564a1ca06c13d068dfbb09` | `0ba1a139f` | `colab-l4-4x-s2-4261980406fa` | `succeeded` (`33,000` steps) | ~$0.21 |
| `probe-rank-role-s0@0` | `b51963ef754840bcbd4410a0a83504d0` | `0ba1a139f` | `colab-l4-4x-s2-d61d6d68251c` | `succeeded` (`1,500` steps) | ~$0.09 |
| `e0-tla-s1@0` | `b953890c786c4f18987c7c4bba06ba86` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.10 |
| `e0-fdn-s1@0` | `d4c23d40d0154dd9a1a38bfbb6c00935` | `2a5e80c7a` | `colab-l4-4x-s2-23ec9c0cb8e2` | `succeeded` (`33,000` steps) | ~$0.24 |
| `e0-vow-s1@0` | `753edff0c4b04984b7a38c16839d7c74` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.31 |
| `e0-fra-s1@0` | `9dc45086ff214f25a1af415c7ebd6289` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`33,000` steps) | ~$0.17 |
| `probe-rank-role-s1@0` | `7830d7c213f14ec6b7e6f9ff4d2599ae` | `2a5e80c7a` | `colab-l4-4x-s2-6fddbf1533b7` | `succeeded` (`1,500` steps) | ~$0.16 |
| `swap-games-tla-6b4c4aa4f813` | `47402cdddebb8f7443e2807ad0dd061a` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| `swap-games-fdn-3dd489719235` | `8c9077dc871096e836652318cd16b638` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| `swap-games-dft-1810bfa23303` | `534d0b57abee9059fbf281038d346ac9` | `cfe5f9166` | Local M4 Max MLX `bf16` | `768/768` (`1,536` games, 0 failed) | $0.00 |
| **Total (`etude limits`)** | — | — | **Colab L4 + Local MLX** | **14/14 runs + 4,608/4,608 games** | **~$4.24** |
