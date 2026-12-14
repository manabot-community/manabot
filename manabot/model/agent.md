# Policy architecture

A policy scores one viewer’s legal offers. Its actor produces one logit per
offer and its critic estimates the signed outcome for that viewer.

## Observation admission

Read a live decision with `policy.observation_space.encode(env)`. The engine
projects the viewer’s nodes, edges, printed card programs and offers together.
A human-readable `managym.Observation` is a separate projection. Use
`DecisionSettings` to choose the action limit and overflow rule.

Each row retains its offer order. The [host preparer](../policy/README.md)
packs rows into a graph and program table, rebases references and records
which legal slots receive each score. Torch and MLX use the same preparation.

## Inference preparation

```python
from manabot.backends.torch.checkpoint import load_policy

policy, space = load_policy("policy.safetensors")
rows = space.encode(env)
batch = policy.prepare(rows, inference=True)
logits, values = policy.evaluate(batch)
scores = logits[0, :env.action_count()]
```

The program encoder shares printed card rules across occurrences of a
definition. The board encoder combines those embeddings with the live text
and numeric columns of each node. Attention stays within a game. Edge
messages distinguish committed relationships from offered actions.

The actor reads the source, target and binding of each offered edge, including
the product of the source and binding vectors. The critic pools transformed
nodes by multiplicity and combines the result with the viewer and turn nodes.

For repeated decisions, Torch’s `Inference` caches card rules for fixed
weights. Close it before an optimizer step. The learner encodes the programs
in each batch with gradients enabled. See [training ownership](training.md).

## Capacity identity and accounting

`PolicyConfig` sets the width, attention heads, board depth, program encoder
and depth, feed-forward multiplier, backbone and card-frame layout.
`policy.parameter_count` reports the number of learned scalars.

Each [checkpoint](../backends/README.md#policy-checkpoints) records the
architecture and decision settings alongside the ordered vocabulary and node
columns. The loader checks the architecture and column layout and joins
embedding rows by word key. A training input digest also binds the printed
card content. Frozen experiments keep their original receipts.
