# Observations and the policy network

At priority, two legal casts can come from the same card. They can have
different costs, permission to cast from different zones, or different
instructions for where the spell goes after it resolves. How does the network
know which one it scored?

The engine publishes an ordered list of offers. A `managym.Observation`
shows the viewer the board and those choices. The policy reads a graph from
the **live game at that same decision**. Each offered edge carries the native
action index. The network scores the edge, and the game accepts the index.

## Score a decision

This example runs on CPU with randomly initialized weights. It demonstrates
the mapping from a score to a legal move. Use a [trained checkpoint](#running-a-checkpoint-on-a-later-revision)
to play a game.

```python
import managym
from manabot.backends.torch.policy import Policy
from manabot.policy.config import PolicyConfig

env = managym.Env(seed=42)
observation, _ = env.reset([
    managym.authored_deck_setup("tla-baseline-v1", key)
    for key in ("tla_red", "tla_white")
])
policy = Policy.from_config(PolicyConfig(width=64, heads=4, depth=2))
rows = policy.observation_space.encode(env)
batch = policy.prepare(rows, inference=True)
logits, values = policy.evaluate(batch)
count = int(rows.action_counts[0])
assert count == len(observation.action_space.actions)
action = int(logits[0, :count].argmax())
print(action, observation.action_space.actions[action].action_type, float(values[0]))
observation, reward, terminated, truncated, info = env.step(action)
```

Reread the game after every step. The old graph remains usable for learning,
but its action indexes belong to the old decision. For interactive play,
[Commands](engine-python.md) bind choices to a particular revision.

## Policy inputs

The native [policy graph](engine.md#policy-graph) has four kinds of nodes.
The turn node gives the clock and the current priority question. Player
nodes carry life, mana and zone counts. Object nodes represent cards,
permanents and stack objects. Effect nodes hold rules that affect other
nodes. A nonchoosing viewer can have a board and a value without any offers.

### Relations and facts

An `Answers` edge connects a question to its answer. During targeting, it
links the relevant span of the spell's instructions to a candidate creature.
After selection, the committed edge preserves that binding through payment.
A numeric answer or a pass can point back to the holder itself. The other
edges identify sources, affected objects, attachments, attacks and blocks.

Keep the underlying effect when it can change a later decision. Two
identical creatures might both have flying now, yet one loses it at cleanup
and the other loses it when an Aura leaves. A resolved effect can cover a
fixed set of creatures while a static ability also reaches later entrants.
The source, membership and duration matter even when the stats match.

The reader projects only what this viewer can see. A face-down permanent
can be a public 3/3 with a counter while its printing stays private. A
remembered library card has a position, distinct from a known card in hand.
See [library knowledge](engine.md#remembered-library-positions) and
[history gating](engine.md#runtime-facts-history-gating-and-coverage).
Rules-relevant history travels in the graph. The policy does not consume
the viewer event log or the optional decision-memory recording.

### Catalog naming input

Each visible printing contributes its public rules program. A `CardDefId`
indexes the installed catalog and can change when cards are added. The
network learns word embeddings. It has no learned table of printing IDs.
Host preparation expands references to other definitions transitively,
stopping at a generic reference marker on cycles such as Hare Apparent.
Card-naming offers and committed names keep a name literal so Bear Cub and
Runeclaw Bear remain distinct choices even with identical rules text.

Both object layouts use one attention token per node. `card_frames=False`
gives 20 columns plus sparse runtime programs. `card_frames=True` adds
27 frame columns and supplies power and toughness off the battlefield.
Both retain counters, layered characteristics and the visible printing.

### Observation limits and compatibility

`DecisionSettings` defaults to 512 actions and `action_overflow="error"`.
Exceeding the limit raises `managym.ObservationCapacity` on a scalar read.
With `"first-legal"` only the first `max_actions` offers receive logits.
A prefix keeps native indexes, so slice to `rows.action_counts[i]` before
choosing or normalizing. The full engine action list can be longer.
Academy uses `PolicySpace(complete_offers=True)` for all choices.

Vector stepping writes reward and terminal flags to registered buffers.
Read live slots separately. Each `PolicyRow` points into immutable packed
tables, so selecting, repeating and reordering rows preserves the original
offer bindings. The native preparer rebases node and edge indexes and writes
the graph, programs, legal mask and offer slots into a shared `Prepared`
batch for Torch and MLX. [Policy data structures](../manabot/policy/README.md)
and [execution budgets](training-loop.md#execution-budgets-and-micro-batching)
describe how a learner can split a large batch without dropping actions.

## What the network does

The policy encodes each holder's program longer than two tokens with
either a contextual packed GRU (`encoder="gru"` / `"separate-gru"`) or the
default pre-norm Transformer (`encoder="transformer"`, `program_depth=2` layers
by default), then pools the contextual token states inside each edge's span.
Shorter programs bypass the sequence encoder and pool raw token embeddings
directly. The Transformer encoder runs packed variable-length attention with the
same head count as the board blocks (`PolicyConfig.heads`), per-head QK RMSNorm,
FP32 rotary position embeddings (requiring an even head width), a feed-forward
layer per block (`2 × width` ReLU on `backbone="layernorm_relu"`, or a
64-aligned parameter-matched `SwiGLU` on `backbone="rmsnorm_swiglu"`), and a
final norm (`LayerNorm`, or `RMSNorm` with `eps=1e-5` on `rmsnorm_swiglu`)
before pooling.

The pooled span, the literal, and the committed or offered status contribute
to the edge binding. Each node kind projects its columns through a two-layer
projection and normalizes its printed card content, summed live text, and
column streams separately with `LayerNorm` before combining them. Absent streams
remain zero and multiplicity stays on the count path. After attention, every
board block exchanges messages in both directions on committed and offered edges,
followed by a feed-forward block whose expansion multiplier is `PolicyConfig.mlp_mult`
(or `PolicyConfig.heads` when `mlp_mult` is `None`). Each direction uses separate
incoming degree normalization for the two statuses. The graph keeps the same
attention tokens as the visible position. Fresh policies scale residual output
projections by `1 / sqrt(2 * num_layers)` (`depth` in board blocks,
`program_depth` in program blocks), start edge-message output projections at
zero, and initialize the final critic projection with `gain=0.01`.

To score an offer, the policy reads its two endpoint states, its binding,
and the elementwise product of the holder state and binding through a hidden
`ReLU` (or `SiLU` on `rmsnorm_swiglu`) layer to a scalar logit.

The value head computes a count-weighted mean over live nodes (after a `ReLU`/`SiLU` hidden
projection, accumulated in fp32 so stacked copies match their unstacked
expansion), concatenates it with the chooser's player node and the turn node,
and maps that through a hidden `ReLU`/`SiLU` layer in fp32 to a scalar value.

For a chooser read this is the chooser's signed outcome estimate. A win
for that player has target +1 and a loss has target −1. The chooser can
differ from the turn owner under a control effect.

A fixed inference session caches vectors for printed programs at its
current weights, device and precision. Collection closes the cache before
the optimizer step. Learning recomputes those vectors with gradients.
See the [Torch policy](../manabot/backends/torch/policy.py), [MLX policy](../manabot/backends/mlx/policy.py)
and [standing training recipe](../manabot/recipes/tla_trophy.md).

## Running a checkpoint on a later revision

Load the policy with its saved decision settings. Score the current chooser
before stepping the game.

```python
from manabot.backends.torch.checkpoint import load_policy

policy, space = load_policy("policy.safetensors")
rows = space.encode(env)
logits, values = policy.evaluate(policy.prepare(rows, inference=True))
legal_logits = logits[0, :rows.action_counts[0]]
```

Use v0.3.4 for v11 policies, legacy PyTorch files and early saves with implicit
architecture settings. The current reader requires explicit `PolicyConfig`
fields in both `architecture` and `hypers.agent_hypers`, including
`card_frames`, `program_depth`, `mlp_mult` and `backbone`. Transformer
checkpoints must record `program_encoder="rope_qk_norm"`. See the
[portable format](../manabot/backends/README.md#policy-checkpoints).

### What a checkpoint is bound to

A portable checkpoint records its architecture, decision settings,
`world_binding` and `writer_catalog`. The loader checks the model settings
against the architecture and the ordered node columns against the selected
`card_frames` layout. A layout mismatch or a duplicate word key fails the
load. The saved input identifier `"scene"` stays unchanged.

The loader matches learned embedding rows by word key. Rows that moved in
the runtime catalog keep their learned vectors. New words start with zero
vectors. The engine supplies current printed card programs. Changes to
rules or printed programs can change play, so compare predictions on the
[pinned pilot](development.md#pinned-pilots) and measure playing strength
again on the current revision.

Academy shows the loader's reason for incompatible checkpoints. For a
checkpoint bound to two decks, either seating of those decks is valid.
For a larger roster, both decks must belong to it. Sideboards count.

- The **training corpus** of a checkpoint consists of the decks its run actually
  trained on through the update that wrote it. Recorded outcomes identify each
  completed matchup, including which deck was on the play. The configured
  roster alone cannot establish which matchups occurred.
- A **format** (TLA Limited, Standard) is a named card pool plus deck rules.
- **Card identity** is the definition key (`tla.aang_swift_savior`,
  `token.spirit`). Each revision can assign a different row number to a
  definition. Tables indexed by card or name bind by key or name.
- An **execution record** (a replay, a scored evaluation, a frozen receipt)
  names the revision that produced it and is reproduced there. Main does not
  replay another revision's games exactly; a checkpoint running here after
  rules changed is new play, measured again.

A decision added to the engine keeps the previous automatic behaviour as a
selectable action or a seat default, so a pilot trained before it can still be
seated.

### The rename table

Keep the [historical token ledger](../managym/src/cards/token_renames.rs)
intact. To trace a v11 record key, use `scripts/pinned_pilot.py names --at
<writer-revision>` from a v0.3.4 checkout.
