//! Client for the Aura Solana preconfirmation feed.
//!
//! [`PreconfClient`] attaches the API key (`x-token`), uses TLS with the
//! public web roots for `https://` endpoints, and turns each `Update` into a
//! typed [`Event`]. The generated stubs for every service are in [`proto`].

/// Generated messages and clients for `aura.preconfs.edge.v1`.
pub mod proto {
    tonic::include_proto!("aura.preconfs.edge.v1");
}

use std::collections::HashMap;
use std::pin::Pin;

use anyhow::{Context, Result};
use futures::{Stream, StreamExt};
use prost::bytes::Bytes;
use tonic::metadata::{Ascii, MetadataValue};
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};
use tonic::{Request, Status};

use crate::proto::feed_client::FeedClient;
use crate::proto::{
    CoverageClip, CoverageRequest, CoverageResponse, Gap, Ping, PreconfTransaction, ReceiptRequest,
    ReceiptResponse, SlotEnd, SlotStart, SubscribeRequest, TransactionFilter, Update,
    VersionRequest, VersionResponse, update,
};

/// One decoded update from the edge feed.
#[derive(Clone, Debug)]
pub struct Event {
    /// Names of the request filters this update matched; empty for pings and
    /// slot boundaries.
    pub filters: Vec<Bytes>,
    pub payload: Payload,
}

#[derive(Clone, Debug)]
pub enum Payload {
    Transaction(PreconfTransaction),
    Ping(Ping),
    SlotStart(SlotStart),
    SlotEnd(SlotEnd),
    Clip(CoverageClip),
    Gap(Gap),
    /// A payload variant this client version does not know.
    Unknown,
}

impl Event {
    pub fn transaction(&self) -> Option<&PreconfTransaction> {
        match &self.payload {
            Payload::Transaction(transaction) => Some(transaction),
            _ => None,
        }
    }
}

impl From<Update> for Event {
    fn from(update: Update) -> Self {
        let payload = match update.payload {
            Some(update::Payload::Transaction(transaction)) => Payload::Transaction(transaction),
            Some(update::Payload::Ping(ping)) => Payload::Ping(ping),
            Some(update::Payload::SlotStart(start)) => Payload::SlotStart(start),
            Some(update::Payload::SlotEnd(end)) => Payload::SlotEnd(end),
            Some(update::Payload::Clip(clip)) => Payload::Clip(clip),
            Some(update::Payload::Gap(gap)) => Payload::Gap(gap),
            None => Payload::Unknown,
        };
        Self {
            filters: update.filters,
            payload,
        }
    }
}

pub type EventStream = Pin<Box<dyn Stream<Item = Result<Event, Status>> + Send>>;

/// A subscriber connection. It can be cloned cheaply: the tonic channel is
/// reference counted and the token is a small metadata value.
#[derive(Clone)]
pub struct PreconfClient {
    inner: FeedClient<Channel>,
    token: Option<MetadataValue<Ascii>>,
}

impl PreconfClient {
    /// Connect without a token. Only `version()` works on this connection;
    /// subscriptions, coverage and receipts require a token.
    pub async fn connect(endpoint: impl Into<String>) -> Result<Self> {
        let endpoint: String = endpoint.into();
        let mut target = Endpoint::from_shared(endpoint.clone())
            .with_context(|| format!("invalid edge endpoint {endpoint:?}"))?;
        if endpoint.starts_with("https://") {
            target = target
                .tls_config(ClientTlsConfig::new().with_webpki_roots())
                .context("configuring TLS")?;
        }
        let channel = target
            .connect()
            .await
            .with_context(|| format!("connecting to edge {endpoint}"))?;
        Ok(Self {
            inner: FeedClient::new(channel),
            token: None,
        })
    }

    pub async fn connect_with_token(
        endpoint: impl Into<String>,
        token: impl Into<String>,
    ) -> Result<Self> {
        let mut client = Self::connect(endpoint).await?;
        client.set_token(token)?;
        Ok(client)
    }

    /// Wrap an already-connected channel. Useful for mTLS or a shared pool.
    pub fn with_channel(channel: Channel, token: Option<String>) -> Result<Self> {
        let token = token.map(parse_token).transpose()?;
        Ok(Self {
            inner: FeedClient::new(channel),
            token,
        })
    }

    pub fn set_token(&mut self, token: impl Into<String>) -> Result<()> {
        self.token = Some(parse_token(token.into())?);
        Ok(())
    }

    fn request<T>(&self, value: T) -> Request<T> {
        let mut request = Request::new(value);
        if let Some(token) = &self.token {
            request.metadata_mut().insert("x-token", token.clone());
        }
        request
    }

    fn token_request<T>(&self, value: T) -> Result<Request<T>, Status> {
        if self.token.is_none() {
            return Err(Status::unauthenticated("x-token is required"));
        }
        Ok(self.request(value))
    }

    pub async fn version(&mut self) -> Result<VersionResponse, Status> {
        Ok(self
            .inner
            .get_version(self.request(VersionRequest {}))
            .await?
            .into_inner())
    }

    pub async fn subscribe(
        &mut self,
        feed: impl Into<String>,
        region: impl Into<String>,
        filters: HashMap<String, TransactionFilter>,
        include_slot_status: bool,
    ) -> Result<EventStream, Status> {
        let request = self.token_request(SubscribeRequest {
            feed: feed.into(),
            region: region.into(),
            transactions: filters,
            include_slot_status,
        })?;
        let stream = self.inner.subscribe(request).await?.into_inner();
        Ok(Box::pin(stream.map(|item| item.map(Event::from))))
    }

    pub async fn coverage(
        &mut self,
        feed: impl Into<String>,
        region: impl Into<String>,
        slots: u64,
    ) -> Result<CoverageResponse, Status> {
        let request = self.token_request(CoverageRequest {
            feed: feed.into(),
            region: region.into(),
            slots,
        })?;
        Ok(self.inner.get_coverage(request).await?.into_inner())
    }

    pub async fn receipt(
        &mut self,
        feed: impl Into<String>,
        region: impl Into<String>,
        slot: u64,
        signature: impl Into<Bytes>,
    ) -> Result<ReceiptResponse, Status> {
        let request = self.token_request(ReceiptRequest {
            feed: feed.into(),
            region: region.into(),
            slot,
            signature: signature.into(),
        })?;
        Ok(self.inner.get_receipt(request).await?.into_inner())
    }
}

fn parse_token(token: String) -> Result<MetadataValue<Ascii>> {
    token
        .parse()
        .map_err(|_| anyhow::anyhow!("subscriber token is not valid ASCII metadata"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_payload_variant_maps_to_a_typed_event() {
        let transaction = PreconfTransaction {
            slot: 1,
            ..Default::default()
        };
        let cases = [
            (
                Some(update::Payload::Transaction(transaction.clone())),
                "transaction",
            ),
            (Some(update::Payload::Ping(Ping {})), "ping"),
            (
                Some(update::Payload::SlotStart(SlotStart::default())),
                "slot_start",
            ),
            (
                Some(update::Payload::SlotEnd(SlotEnd::default())),
                "slot_end",
            ),
            (Some(update::Payload::Clip(CoverageClip::default())), "clip"),
            (Some(update::Payload::Gap(Gap::default())), "gap"),
            (None, "unknown"),
        ];
        for (payload, name) in cases {
            let event = Event::from(Update {
                filters: vec![Bytes::from_static(b"f")],
                payload,
            });
            let actual = match &event.payload {
                Payload::Transaction(_) => "transaction",
                Payload::Ping(_) => "ping",
                Payload::SlotStart(_) => "slot_start",
                Payload::SlotEnd(_) => "slot_end",
                Payload::Clip(_) => "clip",
                Payload::Gap(_) => "gap",
                Payload::Unknown => "unknown",
            };
            assert_eq!(actual, name);
            assert_eq!(event.filters.len(), 1);
        }
        let event = Event::from(Update {
            filters: vec![],
            payload: Some(update::Payload::Transaction(transaction)),
        });
        assert!(event.transaction().is_some());
        let ping = Event::from(Update {
            filters: vec![],
            payload: Some(update::Payload::Ping(Ping {})),
        });
        assert!(ping.transaction().is_none());
    }
}
