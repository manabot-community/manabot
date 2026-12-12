"""Verify deduplication, chump/mana behaviour, and u351-u400 training telemetry from R2 (loopflow/prd)."""

from __future__ import annotations

from collections import defaultdict
import io
import json
import os
import tempfile

import duckdb
import numpy as np
from etude.eval.block import read as read_block
from etude.storage import storage_from_uri

ARMS = [
    ("w160-control-a", 67901),
    ("w160-segment-070", 67901),
    ("w160-control-b", 67902),
    ("w160-strat", 67901),
    ("w160-round-010", 67901),
    ("w160-round-000", 67901),
    ("w160-round-fixed", 67901),
    ("w160-v095", 67901),
    ("w160-round-raw", 67901),
]


def main() -> None:
    store = storage_from_uri("r2://manabot/jobs")
    keys = [
        k
        for k in store.keys("credit_assignment_forks/")
        if k.startswith("credit_assignment_forks/tla-w160-")
    ]
    key_set = set(keys)
    folders = sorted({k.split("/")[1] for k in keys})

    # Check if any (tname_group, arm, upd, deal_seed) appears in >1 block
    seen_match_keys = defaultdict(list)
    behav_by_arm_upd = defaultdict(lambda: defaultdict(float))
    kl_rows_by_key = {}

    with tempfile.TemporaryDirectory() as tmpdir:
        con = duckdb.connect(":memory:")
        for folder in folders:
            tname = folder.rsplit("-", 1)[0]
            prefix = f"credit_assignment_forks/{folder}/"
            block_jsons = [k for k in keys if k.startswith(prefix + "blocks/") and k.endswith("/block.json")]
            for bj in sorted(block_jsons):
                bname = bj.split("/")[-2]
                blk = read_block(store, prefix, bname, experiment="credit_assignment_forks")
                matches_meta = {}
                for rec in blk.matches:
                    m = rec.match
                    p0 = m.players[0]
                    arm = p0.checkpoint.policy.job
                    upd = int(round(p0.checkpoint.at["updates"]))
                    deal_seed = int(m.config["seed"])
                    matches_meta[m.key] = (arm, upd, deal_seed)
                    seen_match_keys[(tname, arm, upd, deal_seed)].append(folder)

                for tfile in ("behaviour.parquet", "timing_kl.parquet"):
                    tkey = prefix + f"blocks/{bname}/{tfile}"
                    if tkey not in key_set:
                        continue
                    tmp_path = os.path.join(tmpdir, f"{folder}_{bname}_{tfile}")
                    with open(tmp_path, "wb") as f:
                        f.write(store.get(tkey))
                    rows = con.execute(f"SELECT * FROM read_parquet('{tmp_path}')").fetchall()
                    cols = [d[0] for d in con.description]
                    col_idx = {c: i for i, c in enumerate(cols)}
                    if tfile == "behaviour.parquet" and tname.startswith("tla-w160-native-v4"):
                        for row in rows:
                            if row[col_idx["seat"]] != 0:
                                continue
                            arm, upd, deal_seed = matches_meta[row[col_idx["match"]]]
                            b = behav_by_arm_upd[(arm, upd)]
                            for cname in cols:
                                if cname in ("match", "seat", "group", "game", "game_seat"):
                                    continue
                                val = row[col_idx[cname]]
                                if isinstance(val, (int, float)) and not isinstance(val, bool):
                                    b[cname] += float(val)
                    elif tfile == "timing_kl.parquet":
                        for row in rows:
                            if row[col_idx["seat"]] != 0:
                                continue
                            arm, upd, deal_seed = matches_meta[row[col_idx["match"]]]
                            kl_rows_by_key[(arm, upd, deal_seed)] = {
                                c: row[col_idx[c]] for c in cols if c not in ("match", "seat")
                            }
        con.close()

    dups = {k: v for k, v in seen_match_keys.items() if len(v) > 1}
    print(f"Duplicate (tname, arm, upd, deal) across folders: {len(dups)}")

    print("\n=== BEHAVIOUR: CHUMP & MANA UTIL AT u400 (128d vs native-v4) ===")
    for arm, _ in ARMS:
        b = behav_by_arm_upd[(arm, 400)]
        catk = 100.0 * b["chump_attacks"] / max(b["attackers_declared"], 1)
        cblk = 100.0 * b["chump_blocks"] / max(b["blockers_declared"], 1)
        cblk_comm = 100.0 * b["chump_blocks"] / max(b["blockers_committed"], 1)
        me = 100.0 * b["mana_use_early"] / max(b["mana_turns_early"], 1)
        mm = 100.0 * b["mana_use_mid"] / max(b["mana_turns_mid"], 1)
        ml = 100.0 * b["mana_use_late"] / max(b["mana_turns_late"], 1)
        print(
            f"  {arm:18s} | chump_atk={catk:4.1f}% chump_blk(decl)={cblk:4.1f}% (comm={cblk_comm:4.1f}%) | "
            f"mana E/M/L = {me:4.1f}% / {mm:4.1f}% / {ml:4.1f}%"
        )

    print("\n=== TRAINING TELEMETRY (u351-u400 mean) ===")
    # Inspect training metrics format on first arm
    sample_keys = [k for k in store.keys("credit_assignment_forks/w160-control-a@67901/") if "metric" in k or "history" in k or "train" in k or k.endswith(".parquet") or k.endswith(".json")]
    print("  sample train keys:", [k.split("w160-control-a@67901/")[1] for k in sample_keys][:20])

    with tempfile.TemporaryDirectory() as tmpdir:
        con = duckdb.connect(":memory:")
        for arm, seed in ARMS:
            run_prefix = f"credit_assignment_forks/{arm}@{seed}/"
            rkeys = list(store.keys(run_prefix))
            m_parquets = sorted([k for k in rkeys if k.endswith(".parquet") and "metrics" in k])
            if not m_parquets:
                m_parquets = sorted([k for k in rkeys if k.endswith(".parquet")])
            if arm == "w160-control-a":
                print("  metric parquet sample:", m_parquets[:5])
            all_rows = []
            cols = None
            for idx, mk in enumerate(m_parquets):
                p = os.path.join(tmpdir, f"{arm}_{idx}.parquet")
                with open(p, "wb") as f:
                    f.write(store.get(mk))
                rows = con.execute(f"SELECT * FROM read_parquet('{p}')").fetchall()
                if cols is None:
                    cols = [d[0] for d in con.description]
                all_rows.extend(rows)
            if not cols:
                print(f"  {arm:18s}: NO PARQUET METRICS FOUND")
                continue
            if arm == "w160-control-a":
                print("  metric cols sample:", [c for c in cols if any(w in c for w in ("value", "entropy", "kl", "adv", "grad", "clip", "pass", "nonfinite", "reject", "skip", "update"))][:40])
            cidx = {c: i for i, c in enumerate(cols)}
            # Filter u351..u400 and also check full u1..u400 for nonfinite/rejected/skipped
            u_col = "updates" if "updates" in cidx else ("step" if "step" in cidx else None)
            last50 = [r for r in all_rows if r[cidx[u_col]] is not None and 351 <= r[cidx[u_col]] <= 400] if u_col else all_rows[-50:]

            def mean_col(name_candidates, subset=last50):
                for nc in name_candidates:
                    if nc in cidx:
                        vals = [float(r[cidx[nc]]) for r in subset if r[cidx[nc]] is not None and not np.isnan(float(r[cidx[nc]]))]
                        if vals:
                            return float(np.mean(vals)), nc
                return float("nan"), None

            def sum_col(name_candidates, subset=all_rows):
                for nc in name_candidates:
                    if nc in cidx:
                        vals = [float(r[cidx[nc]]) for r in subset if r[cidx[nc]] is not None and not np.isnan(float(r[cidx[nc]]))]
                        return float(np.sum(vals)), nc
                return float("nan"), None

            vloss, _ = mean_col(["train/value_loss", "value_loss"])
            ent, _ = mean_col(["train/entropy", "entropy", "train/policy_entropy"])
            ckl, _ = mean_col(["train/collection_kl", "collection_kl", "train/kl"])
            aadv, _ = mean_col(["train/actor_advantage_abs_mean", "actor_advantage_abs_mean"])
            gnorm, _ = mean_col(["train/grad_norm", "grad_norm"])
            cfrac, _ = mean_col(["train/clip_fraction", "train/clip_frac", "clip_fraction"])
            m1_ret, _ = mean_col(["train/cast_timing/main1_pass_retention", "cast_timing/main1_pass_retention", "train/main1_pass_retention"])
            m1_adv, _ = mean_col(["train/cast_timing/main1_pass_adv_mean", "cast_timing/main1_pass_adv_mean", "train/main1_pass_adv_mean"])
            nf, _ = sum_col(["train/nonfinite", "nonfinite", "train/nonfinite_steps"])
            rej, _ = sum_col(["train/rejected_steps", "rejected_steps"])
            skp, _ = sum_col(["train/skipped_steps", "skipped_steps"])
            print(
                f"  {arm:18s} (n50={len(last50):2d}) | vloss={vloss:.4f} ent={ent:.4f} ckl={ckl:.4f} "
                f"aadv={aadv:.4f} gnorm={gnorm:.3f} clip={cfrac:.4f} m1ret={m1_ret:.4f} m1adv={m1_adv:+.4f} "
                f"| nf={nf:.0f} rej={rej:.0f} skp={skp:.0f}"
            )
        con.close()


if __name__ == "__main__":
    main()
