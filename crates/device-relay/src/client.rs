//! A relay client for rigs (miner, desktop app) and tests: authenticates with the device's relay
//! key, then sends to and receives from mailboxes.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use swanomaly_crypto::ed25519::KeyPair;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::store::Watch;
use crate::{Frame, MailboxId, auth_message, mailbox_of};

/// What a connection receives.
#[derive(Debug, PartialEq, Eq)]
pub enum Incoming {
    /// A message from the mailbox.
    Message(Vec<u8>),
    /// A server frame (ok or error).
    Frame(Frame),
}

/// An authenticated relay connection.
pub struct RelayClient {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// This device's mailbox.
    pub mailbox: MailboxId,
}

impl RelayClient {
    /// Connects to `url` (ws://host:port) and opens the key's mailbox.
    ///
    /// # Errors
    /// Network failure or a refused signature.
    pub async fn connect(url: &str, key: &KeyPair) -> anyhow::Result<RelayClient> {
        let relay = crate::relay_id(url).ok_or_else(|| anyhow::anyhow!("not a relay url"))?;
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/v1/relay", url.trim_end_matches('/'))).await?;
        let challenge = match next_frame(&mut ws).await? {
            Frame::Challenge(c) => c,
            f => anyhow::bail!("unexpected {f:?}"),
        };
        let challenge: [u8; 32] = hex::decode(challenge)?.try_into().map_err(|_| anyhow::anyhow!("challenge size"))?;
        let auth = Frame::Auth {
            key: hex::encode(key.public_key()),
            sig: hex::encode(key.sign(&auth_message(&relay, &challenge))),
        };
        ws.send(Message::Text(serde_json::to_string(&auth)?.into())).await?;
        match next_frame(&mut ws).await? {
            Frame::Ready(m) if m == hex::encode(mailbox_of(&key.public_key())) => {}
            f => anyhow::bail!("relay refused: {f:?}"),
        }
        Ok(RelayClient { ws, mailbox: mailbox_of(&key.public_key()) })
    }

    /// Sends a message to a mailbox.
    ///
    /// # Errors
    /// Network failure.
    pub async fn send(&mut self, to: &MailboxId, message: &[u8]) -> anyhow::Result<()> {
        let mut frame = Vec::with_capacity(16 + message.len());
        frame.extend_from_slice(to);
        frame.extend_from_slice(message);
        self.ws.send(Message::Binary(frame.into())).await?;
        Ok(())
    }

    /// Replaces this device's watch.
    ///
    /// # Errors
    /// Network failure.
    pub async fn watch(&mut self, watch: Watch) -> anyhow::Result<()> {
        self.ws.send(Message::Text(serde_json::to_string(&Frame::Watch(watch))?.into())).await?;
        Ok(())
    }

    /// The next message or frame, waiting at most `wait`.
    ///
    /// # Errors
    /// Network failure, a closed connection or the timeout.
    pub async fn recv(&mut self, wait: Duration) -> anyhow::Result<Incoming> {
        loop {
            let msg =
                tokio::time::timeout(wait, self.ws.next()).await?.ok_or_else(|| anyhow::anyhow!("relay closed"))??;
            match msg {
                Message::Binary(b) => return Ok(Incoming::Message(b.to_vec())),
                Message::Text(t) => return Ok(Incoming::Frame(serde_json::from_str(&t)?)),
                Message::Close(_) => anyhow::bail!("relay closed"),
                _ => {}
            }
        }
    }

    /// The next mailbox message, skipping server frames other than errors.
    ///
    /// # Errors
    /// An error frame, network failure or the timeout.
    pub async fn recv_message(&mut self, wait: Duration) -> anyhow::Result<Vec<u8>> {
        loop {
            match self.recv(wait).await? {
                Incoming::Message(m) => return Ok(m),
                Incoming::Frame(Frame::Error(e)) => anyhow::bail!("relay: {e}"),
                Incoming::Frame(_) => {}
            }
        }
    }
}

async fn next_frame(ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>) -> anyhow::Result<Frame> {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await?
            .ok_or_else(|| anyhow::anyhow!("relay closed"))??;
        if let Message::Text(t) = msg {
            return Ok(serde_json::from_str(&t)?);
        }
    }
}
