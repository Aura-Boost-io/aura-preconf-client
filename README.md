# aura-preconf-client

Client package for the **Aura preconfirmation feed**: Solana transactions
streamed as the current leader receives them, before the block is confirmed.

This repository holds what a client needs:

- `proto/aura/preconfs/edge/v1/edge.proto`: the gRPC API. Generate a client
  in any language from it.
- A Rust crate (`aura_preconf_client`) with a typed client.
- `examples/subscribe.rs`: a complete subscriber.

## Access

1. **Get an API key**: create an account and a key at
   <https://fra.auraboost.wtf/portal>. The same key works for transaction
   landing and for this feed.
2. **Open the dashboard** at <https://preconf.auraboost.io> and sign in with
   that key. Press *Enable prepaid credits* if you see it: it gives you your
   own SOL deposit address. The dashboard shows your balance, deposits, usage
   and a step-by-step guide.
3. **Connect** to the edge nearest to you. Every call carries the key in the
   `x-token` metadata header. Edges use publicly trusted TLS certificates, so
   no extra CA is needed.

| Edge | Region code | Endpoint |
|---|---|---|
| Frankfurt | `fra` | `https://64.130.32.177:7001` |
| Amsterdam | `ams` | `https://198.13.134.177:7001` |
| New York | `ewr` | `https://45.63.11.162:7001` |

Questions: Telegram <https://t.me/auraboosting> or Discord
<https://discord.gg/Dn3fUaucVH>.

## Feeds and regions

One stream serves one feed and one region.

| Feed | What it carries |
|---|---|
| `leader` | Reported by the producing validator itself |
| `bam` | BAM regions: `ams dfw dub ewr fra hkg iad lax lon pit sea sin slc sqq tyo` |
| `harmonic` | Harmonic regions: `ams ewr fra lon tyo sgp slc` |

Region names are case-insensitive. A valid region with no data source yet
is accepted and stays quiet.

## Services

Package `aura.preconfs.edge.v1`.

| Service | Methods |
|---|---|
| `Feed` | `Subscribe` (server stream; feed named per request), `GetVersion`, `GetCoverage`, `GetReceipt` |
| `Harmonic` | `GetVersion`, `Subscribe` (server stream) |
| `BAM` | `GetVersion`, `Subscribe` (server stream) |

`Harmonic` and `BAM` have the shape of the public preconfs API, so existing
clients need few changes. `Feed` adds slot framing, gaps, coverage and
receipts.

## Filters

`transactions` is a map of named `TransactionFilter`s and must not be empty:
there is no full feed. A transaction is delivered when at least one filter
matches, and the update lists every filter name it matched. Within one
filter, every clause that is set must hold.

- **Positive clauses** (at least one is required):
  - `account_include`: any of these accounts;
  - `account_required`: all of these accounts;
  - `signer_include`: any of these signers;
  - `signature`: the first signature, base58;
  - `instructions`: any of these, each a `program_id` plus every `memcmp` and an optional `data_size`.
- **Narrowing clauses:** `account_exclude`, `signer_exclude`,
  `execution_results` (`SUCCESS`, `EXECUTION_FAILURE`, `FEES_ONLY`).

Account clauses also match the accounts a v0 transaction loads from address
lookup tables. Only top-level instructions are matched; CPIs are not visible.
Invalid input fails with `INVALID_ARGUMENT`, and the message names the filter,
the field and the value.

## Updates

- `transaction`: the raw Solana wire bytes (legacy, v0 or v1), plus `slot`,
  an optional `result`, and the edge's per-region `seq`.
- `slot_start` / `slot_end` (on `Feed`, with `include_slot_status`): slot
  boundaries. `slot_end` carries the transaction count, the sequence range and
  a Merkle root.
- `gap`: the edge lost upstream data for a range.
- `clip`: matching transactions were withheld because your stream fell behind.
- `ping`: keepalive.

## Your client must

- Decode the raw transaction bytes itself.
- Deduplicate by first signature.
- Reconnect with jittered backoff. There is no replay of what was missed
  while disconnected.
- Reconcile with confirmed blocks: a preconfirmation is not a confirmation.
- Treat a repeated `slot_start` for the same slot as a restart of that slot.

## Billing

Usage is paid from **prepaid credits**:

- One credit is $0.0001.
- A delivered transaction costs 1 credit ($100 per million).
- Each leader slot in which you received at least one transaction costs at
  least 20 credits ($0.002).
- Only delivered transactions are counted: a transaction none of your filters
  matched is never billed.

**Top-ups.** Send **SOL** to the deposit address shown in your dashboard. It
is a wallet Aura derives for your account alone. Never send *from* that
address. The deposit is credited once its transaction is finalized, at the
Pyth SOL/USD price published at its block time; the USD value is rounded down
to whole credits. Other tokens are not credited: they are recorded as
rejected and refunded by hand.

**Running out.** A key with no credits is refused when it subscribes, and an
open stream ends with `RESOURCE_EXHAUSTED` when its credits run out. A key not
yet linked to a credit account gets `FAILED_PRECONDITION`.

## Rust

```toml
[dependencies]
aura-preconf-client = { git = "https://github.com/Aura-Boost-io/aura-preconf-client" }
```

```rust
use aura_preconf_client::{Payload, PreconfClient};

let mut client = PreconfClient::connect_with_token("https://<edge>:7001", api_key).await?;
let mut stream = client.subscribe("leader", "ams", filters, true).await?;
while let Some(event) = stream.next().await {
    if let Payload::Transaction(tx) = event?.payload {
        // tx.transaction (wire bytes), tx.slot, tx.seq, ...
    }
}
```

Run the example:

```bash
AURA_ENDPOINT=https://<edge>:7001 AURA_API_KEY=<key> \
  cargo run --example subscribe -- leader ams <account>
```

For mTLS or a shared connection pool, build the tonic channel yourself and
use `PreconfClient::with_channel`.

## grpcurl

```bash
grpcurl -import-path proto -proto aura/preconfs/edge/v1/edge.proto \
  -H "x-token: $AURA_API_KEY" \
  -d '{"feed":"leader","region":"ams","include_slot_status":true,
       "transactions":{"watched":{"account_include":["<account>"]}}}' \
  <edge>:7001 aura.preconfs.edge.v1.Feed/Subscribe
```

## Receipts

On edges that sign receipts, `GetReceipt(feed, region, slot, signature)`
proves that a transaction was delivered in a slot. It returns the leaf index,
a Merkle path and the edge's signed slot anchor. `GetVersion.edge_pubkey` is
the Ed25519 key that verifies the anchor.

The Merkle tree is binary, over transaction signatures in acceptance order:

- `leaf = SHA-256(0x00 || signature)`
- `node = SHA-256(0x01 || left || right)`
- An odd node is paired with itself.

## License

Apache-2.0.
