//! Streams preconfirmed transactions that touch one account.
//!
//! ```text
//! AURA_ENDPOINT=https://<edge>:7001 AURA_API_KEY=<key> \
//!   cargo run --example subscribe -- leader ams ComputeBudget111111111111111111111111111111
//! ```

use std::collections::HashMap;

use anyhow::{Context, Result};
use aura_preconf_client::proto::TransactionFilter;
use aura_preconf_client::{Payload, PreconfClient};
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<()> {
    let endpoint = std::env::var("AURA_ENDPOINT").context("set AURA_ENDPOINT")?;
    let key = std::env::var("AURA_API_KEY").context("set AURA_API_KEY")?;
    let mut args = std::env::args().skip(1);
    let feed = args.next().unwrap_or_else(|| "leader".into());
    let region = args.next().unwrap_or_else(|| "ams".into());
    let account = args
        .next()
        .unwrap_or_else(|| "ComputeBudget111111111111111111111111111111".into());

    let mut client = PreconfClient::connect_with_token(endpoint, key).await?;
    let filters = HashMap::from([(
        "watched".to_string(),
        TransactionFilter {
            account_include: vec![account],
            ..Default::default()
        },
    )]);
    let mut stream = client.subscribe(feed, region, filters, true).await?;
    while let Some(event) = stream.next().await {
        match event?.payload {
            Payload::Transaction(tx) => {
                println!(
                    "slot {} seq {} {} bytes signature {}",
                    tx.slot,
                    tx.seq,
                    tx.transaction.len(),
                    first_signature(&tx.transaction).unwrap_or_else(|| "?".into())
                );
            }
            Payload::SlotStart(start) => println!("slot {} start", start.slot),
            Payload::SlotEnd(end) => {
                println!(
                    "slot {} end, {} transactions",
                    end.slot, end.transaction_count
                );
            }
            Payload::Gap(gap) => println!("gap {gap:?}"),
            Payload::Clip(clip) => println!("clip {clip:?}"),
            Payload::Ping(_) | Payload::Unknown => {}
        }
    }
    Ok(())
}

/// The first signature of a legacy or v0 transaction (a short-vec count of
/// signatures, then 64-byte signatures).
fn first_signature(wire: &[u8]) -> Option<String> {
    let count = *wire.first()?;
    if count == 0 || count >= 0x80 {
        return None;
    }
    Some(bs58::encode(wire.get(1..65)?).into_string())
}
