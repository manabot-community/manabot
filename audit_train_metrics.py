"""Verify u351-u400 training telemetry across all 9 w160-* arms from R2 (loopflow/prd)."""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import numpy as np
from etude.storage import storage_from_uri
import etude.train.read as tr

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


def read_arm(args):
    store, arm, seed = args
    rd = tr.read(store, "credit_assignment_forks", f"{arm}@{seed}")
    mset = set(rd.metrics())

    def mean_range(candidates, lo=351, hi=400):
        for c in candidates:
            if c in mset:
                pts = rd.points(c, clock="updates")
                x = np.asarray(pts.x)
                y = np.asarray(pts.y)
                mask = (x >= lo) & (x <= hi) & np.isfinite(y)
                if mask.any():
                    return float(y[mask].mean()), c
        return float("nan"), None

    def sum_all(candidates):
        for c in candidates:
            if c in mset:
                pts = rd.points(c, clock="updates")
                y = np.asarray(pts.y)
                return float(y[np.isfinite(y)].sum()), c
        return float("nan"), None

    vloss, k_vl = mean_range([m for m in sorted(mset) if m.endswith("value_loss")])
    ent, k_ent = mean_range([m for m in sorted(mset) if m.endswith("entropy")])
    ckl, k_ckl = mean_range([m for m in sorted(mset) if "collection_kl" in m])
    aadv, k_aadv = mean_range([m for m in sorted(mset) if "actor_advantage_abs_mean" in m])
    gnorm, k_gn = mean_range(["learning/grad_norm", "train/grad_norm", "grad_norm", "numerical/gradient_norm_before"])
    cfrac, k_cf = mean_range([m for m in sorted(mset) if "clip_frac" in m])
    m1_ret, k_m1r = mean_range([m for m in sorted(mset) if "main1" in m and "pass" in m and "ret" in m])
    m1_adv, k_m1a = mean_range([m for m in sorted(mset) if "main1" in m and "pass" in m and "adv" in m])
    nf, k_nf = sum_all([m for m in sorted(mset) if "nonfinite" in m])
    rej, k_rej = sum_all([m for m in sorted(mset) if "rejected_step" in m])
    skp, k_skp = sum_all([m for m in sorted(mset) if "skipped_step" in m])
    return arm, mset, (vloss, ent, ckl, aadv, gnorm, cfrac, m1_ret, m1_adv, nf, rej, skp), (k_vl, k_ent, k_ckl, k_aadv, k_gn, k_cf, k_m1r, k_m1a, k_nf, k_rej, k_skp)


def main() -> None:
    store = storage_from_uri("r2://manabot/jobs")
    with ThreadPoolExecutor(max_workers=4) as ex:
        results = list(ex.map(read_arm, [(store, arm, seed) for arm, seed in ARMS]))

    _, mset0, _, keys0 = results[0]
    print("Matched metric keys:", keys0)
    print("All relevant metrics:", [m for m in sorted(mset0) if any(w in m for w in ("value_loss", "entropy", "kl", "adv", "grad_norm", "clip", "pass", "nonfinite", "reject", "skip"))])
    print()
    for arm, _, vals, _ in results:
        vloss, ent, ckl, aadv, gnorm, cfrac, m1_ret, m1_adv, nf, rej, skp = vals
        print(
            f"  {arm:18s} | vloss={vloss:.4f} ent={ent:.4f} ckl={ckl:.4f} aadv={aadv:.4f} "
            f"gnorm={gnorm:.3f} clip={cfrac:.4f} m1ret={m1_ret*100:5.1f}% m1adv={m1_adv:+.4f} "
            f"| nf={nf:.0f} rej={rej:.0f} skp={skp:.0f}"
        )


if __name__ == "__main__":
    main()
