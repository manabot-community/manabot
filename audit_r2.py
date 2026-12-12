"""Independent full audit of credit_assignment_forks Scene w160l8-p4 R2 data (loopflow/prd)."""

from __future__ import annotations

from collections import defaultdict
import json
import math
import os
import tempfile

import duckdb
import numpy as np
from etude.eval.block import read as read_block
from etude.storage import storage_from_uri

ARMS = [
    "w160-control-a",
    "w160-segment-070",
    "w160-control-b",
    "w160-strat",
    "w160-round-010",
    "w160-round-000",
    "w160-round-fixed",
    "w160-v095",
    "w160-round-raw",
]


def load_tla_w160_blocks(store):
    keys = [
        k
        for k in store.keys("credit_assignment_forks/")
        if k.startswith("credit_assignment_forks/tla-w160-")
    ]
    key_set = set(keys)
    folders = sorted({k.split("/")[1] for k in keys})
    print(f"Found {len(folders)} tla-w160-* eval folders")

    battle_deals = defaultdict(lambda: defaultdict(list))
    behav_by_arm_upd = defaultdict(lambda: defaultdict(float))
    kl_by_arm_upd = defaultdict(lambda: defaultdict(float))
    kl_deals = defaultdict(set)

    failed = []
    invalid_plays = 0
    behav_cols_seen = set()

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
                    if rec.state != "done" or rec.error is not None:
                        failed.append((folder, bname, arm, upd, deal_seed, rec.state, rec.error))
                    matches_meta[m.key] = (arm, upd, deal_seed)

                for tfile in ("plays.parquet", "behaviour.parquet", "timing_kl.parquet"):
                    tkey = prefix + f"blocks/{bname}/{tfile}"
                    if tkey not in key_set:
                        continue
                    tmp_path = os.path.join(tmpdir, f"{folder}_{bname}_{tfile}")
                    with open(tmp_path, "wb") as f:
                        f.write(store.get(tkey))
                    rows = con.execute(f"SELECT * FROM read_parquet('{tmp_path}')").fetchall()
                    cols = [d[0] for d in con.description]
                    col_idx = {c: i for i, c in enumerate(cols)}

                    if tfile == "plays.parquet":
                        for row in rows:
                            if row[col_idx["seat"]] != 0:
                                continue
                            rank = row[col_idx["match"]]
                            arm, upd, deal_seed = matches_meta[rank]
                            valid = bool(row[col_idx["valid"]])
                            if not valid:
                                invalid_plays += 1
                            score = float(row[col_idx["score"]])
                            battle_deals[(tname, arm, upd)][deal_seed].append((score, valid))
                    elif tfile == "behaviour.parquet":
                        behav_cols_seen.update(cols)
                        if not tname.startswith("tla-w160-native-v4"):
                            continue
                        for row in rows:
                            if row[col_idx["seat"]] != 0:
                                continue
                            rank = row[col_idx["match"]]
                            arm, upd, deal_seed = matches_meta[rank]
                            b = behav_by_arm_upd[(arm, upd)]
                            for cname in cols:
                                if cname in ("match", "seat", "group", "game", "game_seat"):
                                    continue
                                val = row[col_idx[cname]]
                                if isinstance(val, (int, float)) and not isinstance(val, bool):
                                    b[cname] += float(val)
                            b["_rows"] += 1
                    elif tfile == "timing_kl.parquet":
                        for row in rows:
                            if row[col_idx["seat"]] != 0:
                                continue
                            rank = row[col_idx["match"]]
                            arm, upd, deal_seed = matches_meta[rank]
                            kl_deals[(arm, upd)].add(deal_seed)
                            k = kl_by_arm_upd[(arm, upd)]
                            for cname in cols:
                                if cname in ("match", "seat"):
                                    continue
                                val = row[col_idx[cname]]
                                if isinstance(val, (int, float)):
                                    k[cname] += float(val)
        con.close()

    print(f"\nFailed matches: {len(failed)} | Invalid play legs: {invalid_plays}")
    if failed:
        for f in failed[:10]:
            print("  FAILED:", f)

    print("\n=== 1. NATIVE-V4 (pooled curve + endpoint-extra) ===")
    nv4_pooled = defaultdict(lambda: defaultdict(list))
    for (tname, arm, upd), deals_map in battle_deals.items():
        if tname in ("tla-w160-native-v4-curve", "tla-w160-native-v4-endpoint-extra"):
            for d, legs in deals_map.items():
                nv4_pooled[(arm, upd)][d].extend(legs)

    for arm in ARMS:
        parts = []
        for upd in (100, 200, 300, 400):
            dmap = nv4_pooled[(arm, upd)]
            nd = len(dmap)
            ng = sum(len(v) for v in dmap.values())
            complete = sum(1 for v in dmap.values() if len(v) == 4 and all(ok for _, ok in v))
            dmeans = [np.mean([sc for sc, _ in v]) for v in dmap.values()]
            mean = 100.0 * np.mean(dmeans) if dmeans else float("nan")
            se = 100.0 * np.std(dmeans, ddof=1) / math.sqrt(len(dmeans)) if len(dmeans) > 1 else float("nan")
            parts.append(f"u{upd}: {complete}/{nd}d ({ng}g) {mean:.2f}%±{se:.2f}")
        print(f"  {arm:18s} | " + " | ".join(parts))

    print("\n=== 2. H2H vs w160-control-a ===")
    for arm in ARMS:
        if arm == "w160-control-a":
            continue
        parts = []
        for upd in (200, 300, 400):
            tname = f"tla-w160-control-a-u{upd}"
            dmap = battle_deals[(tname, arm, upd)]
            if not dmap:
                continue
            nd = len(dmap)
            ng = sum(len(v) for v in dmap.values())
            complete = sum(1 for v in dmap.values() if len(v) == 4 and all(ok for _, ok in v))
            dmeans = [np.mean([sc for sc, _ in v]) for v in dmap.values()]
            mean = 100.0 * np.mean(dmeans)
            se = 100.0 * np.std(dmeans, ddof=1) / math.sqrt(len(dmeans))
            lo, hi = mean - 1.96 * se, mean + 1.96 * se
            parts.append(f"u{upd}: {complete}/{nd}d ({ng}g) {mean:.2f}%±{se:.2f} [{lo:.2f}, {hi:.2f}]")
        print(f"  {arm:18s} | " + " | ".join(parts))

    print("\n=== 3. LIVE BEHAVIOUR AT u400 (pooled 128d vs native-v4) ===")
    print("  behaviour cols:", sorted(behav_cols_seen))
    for arm in ARMS:
        b = behav_by_arm_upd[(arm, 400)]
        m1 = 100.0 * b.get("main1_casts", 0) / max(b.get("main1_offers", 1), 1)
        m2 = 100.0 * b.get("main2_casts", 0) / max(b.get("main2_offers", 1), 1)
        opp = 100.0 * b.get("opponent_turn_casts", 0) / max(b.get("opponent_turn_offers", 1), 1)
        # Check chump keys dynamically
        catk = 100.0 * b.get("chump_attacks", 0) / max(b.get("attack_declarations", b.get("attacks", b.get("chump_attack_opportunities", 1))), 1)
        cblk = 100.0 * b.get("chump_blocks", 0) / max(b.get("block_declarations", b.get("blocks", b.get("chump_block_opportunities", 1))), 1)
        # Print raw chump/mana fields on first arm
        if arm == ARMS[0]:
            print("  sample u400 sums:", {k: round(v, 2) for k, v in sorted(b.items())})
        print(
            f"  {arm:18s} | M1={m1:5.1f}% M2={m2:5.1f}% Opp={opp:5.1f}% | rows={b.get('_rows', 0):.0f}"
        )

    print("\n=== 4. FIXED-PARENT TIMING KL AT u200 & u400 (32 deals) ===")
    for upd in (200, 400):
        print(f"  -- u{upd} --")
        for arm in ARMS:
            k = kl_by_arm_upd[(arm, upd)]
            nd = len(kl_deals[(arm, upd)])
            m1_kl = k.get("main1_kl_sum", 0) / max(k.get("main1_rows", 1), 1)
            m2_kl = k.get("main2_kl_sum", 0) / max(k.get("main2_rows", 1), 1)
            op_kl = k.get("opponent_turn_kl_sum", 0) / max(k.get("opponent_turn_rows", 1), 1)
            m1_dc = 100.0 * k.get("main1_cast_delta_sum", 0) / max(k.get("main1_rows", 1), 1)
            m2_dc = 100.0 * k.get("main2_cast_delta_sum", 0) / max(k.get("main2_rows", 1), 1)
            op_dc = 100.0 * k.get("opponent_turn_cast_delta_sum", 0) / max(k.get("opponent_turn_rows", 1), 1)
            print(
                f"  {arm:18s} ({nd:2d}d) | dCast M1={m1_dc:+6.2f} M2={m2_dc:+6.2f} Opp={op_dc:+6.2f} pp | "
                f"KL M1={m1_kl:.3f} M2={m2_kl:.3f} Opp={op_kl:.3f}"
            )


if __name__ == "__main__":
    store = storage_from_uri("r2://manabot/jobs")
    load_tla_w160_blocks(store)
