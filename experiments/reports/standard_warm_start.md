# Does Limited pretraining transfer to Standard?

Can a Limited policy beat a model trained from scratch on Standard after the same number of learner decisions? I expect the warm start to help most on familiar combat decisions and the 20% Limited mix to preserve more Limited strength at a cost on Standard. The warm runs retain the parent's lower policy damping, so the comparison measures the whole transfer recipe. The six training runs have a combined cap of $14.70. Local evaluation costs $0 in rentals.

## How to read the comparison

Start with the largest multiple of 50 updates saved by all six runs. Each update covers 16,384 learner decisions. Compare the two seeds separately before interpreting averages. The four-hour endpoints show how hardware placement and game length affect the result. A run that exhausts its budget early cannot stand in for a full endpoint.

Both warm arms import only the u2500 EMA of the nine-set Limited champion. All arms start with empty AdamW moments, 0.01 decoupled weight decay and a fresh 25-update linear ramp to 0.0001. The rate stays there. Warm arms hold tau at 0.0067. The cold control starts at 0.1 with a power of 0.3.

Each Standard panel uses 64 deals with closed lists. Four games per deal give each policy both decks on the play and draw. A training component contributes one representative to evaluation, regardless of event weight.

The unseen panel includes all 21 pairings between unseen components and 43 against the training field. For transfer, count only the games in which the policy piloted the unseen deck. The deck column identifies that side. Read the three broad groups first and treat individual archetypes as descriptive.

Held-out TLA, FDN and DFT pools test retention with another 64 deals per set. DFT has 100 playable held-out pools. After 50 disjoint pairings, 28 pools return with different opponents.

The local audit and baseline are pending. No training result is available yet.
