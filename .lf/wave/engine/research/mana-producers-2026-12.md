# Spending mana from distinct producers

The `engine-performance` follow-up is to reduce the cost of presenting the
same legal mana choices when many distinct sources have floated one unit each.
A source-sensitive cast and its spend observation both grow faster than the
number of choices. The effect reproduces on the LCI 2 branch base with
Barracks of the Thousand.

```sh
cargo run --release --features benchmark --example bench_states \
  --manifest-path managym/Cargo.toml -- cave-producers basic-producers \
  --sizes 8,16,32 --layers step:cast,observe
```

The [recipes](../../../../managym/examples/bench_states/lci_permanents.rs)
float N Mountains and Islands in alternation, plus Tecutlan and The Myriad
Pools or two more basics. Different counter counts distinguish copies. Cast
Sol Ring and inspect the choice of which unit to spend. On the archived
`933554deaa` engine, use the same recipe with Plains replacing Mountains,
Thousand Moons Smithy replacing the Grinder, and an Island replacing the
Well. Transform only the Smithy. The two engines use different cards, so
these are independent reproductions of the scaling pattern.

Median of three operations, µs on an arm64 MacBook, N = 8 / 16 / 32.
Setup and forks are outside the timed operation. Each cast took one payment plan.

| Engine and board | Cast | Observe spend | Spend offers |
| --- | ---: | ---: | ---: |
| `933554deaa` Barracks | 30.2 / 50.5 / 178.5 | 17.6 / 37.8 / 161.5 | 10 / 18 / 34 |
| `933554deaa` basics | 10.6 / 11.7 / 14.3 | 5.4 / 6.3 / 8.5 | 2 / 2 / 2 |
| `b6c340e53b` Tecutlan and Pools | 24.8 / 44.2 / 169.5 | 14.4 / 35.3 / 156.0 | 10 / 18 / 34 |
| `b6c340e53b` basics | 10.6 / 11.5 / 13.9 | 5.3 / 6.2 / 8.2 | 2 / 2 / 2 |

Profile `mana_spend_choices` and `pooled_mana_sources` in
`managym/src/flow/mana.rs`. Both linearly search previously seen producers
for each run, with equivalence checks for same-definition sources. Count those
comparisons as N grows. Preserve exact producer identity, ordered offers,
viewer visibility and the resulting triggers. Verify indistinguishable
sources still fold, the basics control stays at two offers and the same
command trace yields the same receipts. The LCI pair above has digest
`a63cc32eaa0c13d5000b3516fe44a816d11df6a0531bb4cdf561a1b9d26447ff`.
