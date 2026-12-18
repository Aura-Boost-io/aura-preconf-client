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

## Quick check

[`examples/try.sh`](examples/try.sh) needs only `grpcurl` and `python3`.
It prints the edge version and the coverage, then streams every transaction
from the leader slots of one region for a few minutes:

```bash
AURA_API_KEY=<key> ./examples/try.sh ams 15      # region ams, 15 minutes
AURA_EDGE=198.13.134.177:7001 AURA_API_KEY=<key> ./examples/try.sh fra
```

## Feeds and regions

One stream serves **one feed and one region**. Every edge carries every
region, so connect to the edge nearest to *you*, not to the region.

| Feed | What it carries | Regions |
|---|---|---|
| `leader` | Transactions reported by the producing validator itself, during its leader slots | the regions of Aura's partner validators: today **`fra` and `ams`** |
| `bam` | BAM regions | `ams dfw dub ewr fra hkg iad lax lon pit sea sin slc sqq tyo` |
| `harmonic` | Harmonic regions | `ams ewr fra lon tyo sgp slc` |

**What carries data today: only `leader` in `fra` and `ams`.** `bam` and
`harmonic` subscriptions are accepted but have no data source yet, so they
stay silent. Ask `GetCoverage(feed, region)` which feed and region have
validators and how many slots they covered: a response with no validators
means that stream will be quiet.

Data only flows while a partner validator is the leader, a small share of
all slots. Minutes without a transaction between leader slots are normal;
use `include_slot_status: true` to see each leader slot start and end.

Region names are case-insensitive. A valid region with no data source is
accepted and stays quiet.

## Services

Package `aura.preconfs.edge.v1`. Every call carries the key in the `x-token`
metadata header.

| Service | Method | Request | Returns |
|---|---|---|---|
| `Feed` | `Subscribe` | `SubscribeRequest` | stream of `Update` |
| `Feed` | `GetVersion` | `{}` | `version`, `region` (the edge: `fra`, `ams`, `nyc`), `edge_pubkey` (receipt key, empty when receipts are off) |
| `Feed` | `GetCoverage` | `feed`, `region`, `slots` (look-back; 0 = current epoch) | `coverage` (0..1), `observed_slots`, `covered_slots`, `validators[]`: `validator_id`, `identity`, `covered_slots`, `transactions`, `last_slot` |
| `Feed` | `GetReceipt` | `feed`, `region`, `slot`, `signature` (64 bytes) | see [Receipts](#receipts) |
| `Harmonic` | `Subscribe` | `region`, `transactions` | stream of `HarmonicUpdate` |
| `BAM` | `Subscribe` | `region`, `transactions` | stream of `BamUpdate` |
| `Harmonic`, `BAM` | `GetVersion` | `{}` | as above |

`Harmonic` and `BAM` have the shape of the public preconfs API, so existing
clients need few changes; their feed is implied by the service. `Feed` adds
slot framing, gaps, coverage and receipts. Auth, filters, limits and billing
are the same for all three.

### `SubscribeRequest` (Feed)

| Field | Type | Meaning |
|---|---|---|
| `feed` | string | `leader`, `bam` or `harmonic` (required) |
| `region` | string | one region of that feed (required) |
| `transactions` | map name → `TransactionFilter` | named filters, at least one (required) |
| `include_slot_status` | bool | also send `slot_start` / `slot_end` for slots where nothing matched (default false) |

## Filters

There is no full feed: `transactions` must hold at least one filter and every
filter must select something. A transaction is delivered when **at least one
filter** matches, and the update lists every filter name it matched (`filters`).
Within one filter, **every clause that is set must hold**; an empty clause is
ignored.

`TransactionFilter` fields (keys are base58 32-byte public keys):

| Field | Kind | Matches when |
|---|---|---|
| `account_include` | positive | the transaction uses **any** of these accounts |
| `account_required` | positive | the transaction uses **all** of these accounts |
| `signer_include` | positive | any of these accounts signed it |
| `signature` | positive | its first signature (base58, 64 bytes) is one of these |
| `instructions` | positive | any top-level instruction matches any entry (below) |
| `account_exclude` | narrowing | it uses **none** of these accounts |
| `signer_exclude` | narrowing | none of these accounts signed it |
| `execution_results` | narrowing | its result is one of `EXECUTION_RESULT_SUCCESS` (1), `EXECUTION_RESULT_EXECUTION_FAILURE` (2), `EXECUTION_RESULT_FEES_ONLY` (3) |

At least one positive field must be set; narrowing fields alone are refused.

`InstructionFilter` (one entry of `instructions`):

| Field | Meaning |
|---|---|
| `program_id` | the instruction's program (required) |
| `memcmp[]` | each `{offset, bytes}` must equal the instruction data at `offset`: up to 4 entries, each 1..128 bytes (base64 in JSON) |
| `data_size` | optional: the instruction data is exactly this many bytes |

Account clauses also match the accounts a v0 transaction loads from address
lookup tables. Only top-level instructions are matched; CPIs are not visible.

Example: every transaction that calls Jupiter v6 and did not fail.

```json
{"feed":"leader","region":"ams","include_slot_status":true,
 "transactions":{"jup":{"instructions":[{"program_id":"JUP6LkbZbjS1jKKwapdHNd6AQ2FZjSb6bS3Pf7VvTB8"}],
                        "execution_results":["EXECUTION_RESULT_SUCCESS"]}}}
```

## Limits

| Limit | Value |
|---|---|
| filters per subscription | 64 |
| filter name | 1..64 bytes |
| entries in one account, signer or signature list | 10,000 |
| entries across all filters of one subscription | 20,000 |
| `memcmp` entries per instruction | 4, each 1..128 bytes |
| concurrent streams per key | 4 |
| `GetCoverage` / `GetReceipt` | rate-limited per key (`RESOURCE_EXHAUSTED`, retry shortly) |
| receipts kept | the last 64 closed slots |

## Updates

`Feed.Subscribe` sends `Update { filters, payload }`; `filters` names the
filters a transaction matched (empty for other payloads). Payloads:

| Payload | Fields |
|---|---|
| `transaction` | `transaction` (raw Solana wire bytes: legacy, v0 or v1), `slot`, `result` (optional), `region`, `feed`, `seq` (per feed and region, monotonic), `validator_id` and `source_node` (who supplied it), `observed_ts_ns` (seen by the validator) and `delivered_ts_ns` (sent by the edge) for latency, `revision`; BAM only: `sequence_id`, `bundle_position`, `is_revert_on_error` |
| `slot_start` | `slot`, `region`, `feed` |
| `slot_end` | `slot`, `region`, `feed`, `transaction_count`, `first_seq`, `last_seq`, `closed_ts_ns`, `inferred` (closed on a timer: the source sent no end), `root` and `anchor_signature` (signed anchor, when receipts are on) |
| `gap` | `feed`, `region`, `slot`, `missing`: the edge lost upstream data for that slot |
| `clip` | `transactions`: matching transactions withheld because your stream fell behind |
| `ping` | keepalive, every 5 s |

`revision: true` re-sends a transaction already delivered only to fill in
`result`; it keeps the original `seq` and is not billed again.

`HarmonicUpdate` has `transaction` (`transaction`, `slot`, `result`, `region`,
`seq`), `slot_start`, `slot_end`, `clip` and `ping`; Harmonic streams always
carry slot framing. `BamUpdate` has `transaction` (`transaction`, `slot`,
`result`, `node`, `sequence`, `bundle_position`, `is_revert_on_error`), `clip`
and `ping`, without slot framing.

## Errors

| Status | Meaning | What to do |
|---|---|---|
| `UNAUTHENTICATED` | no `x-token`, or the key is not entitled to preconfs | send the key; check it in the portal |
| `PERMISSION_DENIED` | the key is not entitled to this feed and region, or the stream was closed by Aura (the message says why) | subscribe within your entitlement |
| `INVALID_ARGUMENT` | a missing feed or region, or an invalid filter: the message names the filter, the field and the value | fix the request |
| `FAILED_PRECONDITION` | the key is not linked to prepaid credits yet, or no price is set for this feed and region | enable prepaid credits on the dashboard |
| `RESOURCE_EXHAUSTED` | credits ran out, too many concurrent streams, or the coverage/receipt query rate was exceeded | deposit, close streams, or retry shortly |
| `UNAVAILABLE` | the edge is draining for a restart, or metering is down | reconnect, ideally to another edge |

## Your client must

- Decode the raw transaction bytes itself.
- Deduplicate by first signature.
- Reconnect with jittered backoff. There is no replay of what was missed
  while disconnected.
- Reconcile with confirmed blocks: a preconfirmation is not a confirmation.
- Treat a repeated `slot_start` for the same slot as a restart of that slot.

## Billing

Usage is paid from **prepaid credits**:

- One credit is $0.000001 (one micro-dollar).
- A delivered transaction costs $0.0001 (100 credits; $100 per million).
- Each leader slot in which you received at least one transaction costs at
  least $0.00149 (1,490 credits).
- The dashboard's Account page always shows the prices in force.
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
