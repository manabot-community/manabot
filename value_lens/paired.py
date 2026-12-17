"""Paired parent-continuation Value Lens differences vs control (same roots, same rollouts)."""
from pathlib import Path
import numpy as np
from manabot.backends.inference import load_evaluator
from manabot.eval.value_lens import load_root_pack, score_critic_on_roots, _outcome_moment

D = Path(".lf/scratch/value_lens")
pack = load_root_pack(D / "pack_u1500/root-pack.json")
roots = [r.root for r in pack.roots]
a = np.array([_outcome_moment(r.half_a) for r in pack.roots])
b = np.array([_outcome_moment(r.half_b) for r in pack.roots])
pilot = np.array([_outcome_moment(r.pilot) for r in pack.roots])
turns = np.array([r.root.full_turn for r in pack.roots])
masks = {"overall": np.ones(len(roots), bool),
         "contested T2-7": (pilot >= .15) & (pilot <= .85) & (turns >= 2) & (turns <= 7),
         "contested T6+": (pilot >= .15) & (pilot <= .85) & (turns >= 6)}
preds = {}
for name in ["anchor-u1500-ema", "control-3h", "detached-mc-head-3h", "privileged-critic-distill-3h", "aux-mc-trunk-3h"]:
    pol = load_evaluator(D / "checkpoints" / f"{name}.safetensors", "bf16", device="mlx")
    preds[name] = score_critic_on_roots(pol, roots, streams=4)
    del pol
np.savez(D / "parent_predictions.npz", a=a, b=b, pilot=pilot, turns=turns, **preds)
rng = np.random.default_rng(0)
def gaps(p): return (p - a) * (p - b)
def debiased(p, m):
    t = (a + b) / 2
    return gaps(p)[m].mean() - ((t - p)[m].mean()) ** 2
for name, p in preds.items():
    if name == "control-3h": continue
    for s, m in masks.items():
        d = gaps(p)[m] - gaps(preds["control-3h"])[m]
        idx = np.flatnonzero(m)
        boots = []
        for _ in range(4000):
            j = rng.choice(idx, len(idx))
            mm = np.zeros_like(m); np.add.at(mm := np.zeros(len(m), int), j, 1)
            w = mm / mm.sum()
            t = (a + b) / 2
            def deb(q): return (w * gaps(q)).sum() - ((w * (t - q)).sum()) ** 2
            boots.append(deb(p) - deb(preds["control-3h"]))
        lo, hi = np.percentile(boots, [2.5, 97.5])
        print(f"{name:30s} {s:15s} n={m.sum():3d} raw diff {d.mean():+.4f} ± {d.std(ddof=1)/np.sqrt(len(d)):.4f} | "
              f"debiased diff {debiased(p,m)-debiased(preds['control-3h'],m):+.4f} [{lo:+.4f}, {hi:+.4f}]")
