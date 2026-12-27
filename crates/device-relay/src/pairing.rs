//! Rig pairing (§17.4, ADR 0017 Q-05, ADR 0042): `Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s` through the
//! relay. The rig shows a pairing code (QR); the phone starts the handshake; both sides pin the
//! peer's Noise static key and accept another one only after an authenticated `Rotate`.
//! This module does no I/O: it turns envelopes into envelopes, so the miner, the desktop app and
//! the tests drive it the same way.

use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};

use crate::MailboxId;

/// The Noise protocol name (ADR 0017, Q-05).
pub const NOISE_PARAMS: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
/// Prologue bound into every handshake.
pub const PROLOGUE: &[u8] = b"swanomaly/v1/rig-pairing";
/// How long a pairing code is good for, from the moment the rig shows it (review 2026-12-19, F4).
pub const PAIRING_WINDOW_SECS: u64 = 600;
/// A device's Noise static key is replaced once it is this old (ADR 0017, Q-05).
pub const ROTATE_AFTER_SECS: u64 = 30 * 24 * 3600;
const URI_PREFIX: &str = "swanomaly-pair:v1:";
const MAX_NOISE: usize = 65_535;

/// Pairing errors.
#[derive(Debug, PartialEq, Eq)]
pub enum PairingError {
    /// A pairing code that does not parse.
    BadCode,
    /// An envelope that does not decode or is not the expected step.
    BadEnvelope,
    /// Noise rejected a message (wrong pre-shared key, tampering, replay).
    Noise(String),
    /// The peer's static key is neither the pinned one nor an announced rotation.
    UnknownPeerKey,
    /// An application message that is not valid JSON of [`RigMessage`].
    BadMessage,
    /// The pairing code was used already, or is older than [`PAIRING_WINDOW_SECS`].
    CodeExpired,
}

impl std::fmt::Display for PairingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PairingError::BadCode => f.write_str("not an Swanomaly pairing code"),
            PairingError::BadEnvelope => f.write_str("unexpected relay envelope"),
            PairingError::Noise(e) => write!(f, "noise: {e}"),
            PairingError::UnknownPeerKey => f.write_str("the peer's key is not the paired one"),
            PairingError::BadMessage => f.write_str("unknown rig message"),
            PairingError::CodeExpired => f.write_str("the pairing code expired or was already used"),
        }
    }
}

impl std::error::Error for PairingError {}

#[allow(clippy::needless_pass_by_value, reason = "a map_err callback")]
fn noise(e: snow::Error) -> PairingError {
    PairingError::Noise(e.to_string())
}

/// A pairing code as the rig holds it while it waits for a phone: good for [`PAIRING_WINDOW_SECS`] and for one pairing. The code is a bearer
/// secret (whoever has seen the QR can start the handshake), and the first handshake to finish pins its phone key: left on screen for ever,
/// a photo of it would let someone else pair first and lock the real phone out (review 2026-12-19, F4). The rig answers hellos and completes a
/// first pairing only through the offer, which refuses once the window has closed or a pairing has succeeded. (After that the pairing key
/// stays in the rig's `Peer` for later sessions of the same phone, whose key is pinned.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingOffer {
    code: PairingCode,
    issued: u64,
    used: bool,
}

impl PairingOffer {
    /// A new offer, shown from `now` (unix seconds).
    #[must_use]
    pub fn new(relay: &str, mailbox: MailboxId, now: u64) -> PairingOffer {
        PairingOffer { code: PairingCode::new(relay, mailbox), issued: now, used: false }
    }

    /// The code to show.
    #[must_use]
    pub fn code(&self) -> &PairingCode {
        &self.code
    }

    /// Whether the offer can still start or finish a pairing at `now`.
    #[must_use]
    pub fn is_open(&self, now: u64) -> bool {
        !self.used && now.saturating_sub(self.issued) < PAIRING_WINDOW_SECS
    }

    /// Answers a phone's hello with the offer's key.
    ///
    /// # Errors
    /// [`PairingError::CodeExpired`] when the offer is closed; the errors of [`Responder::answer`].
    pub fn answer(
        &self,
        now: u64,
        me: MailboxId,
        key: &NoiseKey,
        hello: &Envelope,
    ) -> Result<(Responder, Vec<u8>), PairingError> {
        if !self.is_open(now) {
            return Err(PairingError::CodeExpired);
        }
        Responder::answer(me, key, hello, &self.code.psk)
    }

    /// Completes the pairing; the offer is spent only if it succeeds (a failed handshake does not use up the code).
    ///
    /// # Errors
    /// [`PairingError::CodeExpired`] when the offer is closed; the errors of [`Responder::complete`].
    pub fn complete(
        &mut self,
        now: u64,
        responder: Responder,
        finish: &Envelope,
        peer: &mut Peer,
    ) -> Result<Session, PairingError> {
        if !self.is_open(now) {
            return Err(PairingError::CodeExpired);
        }
        let session = responder.complete(finish, peer)?;
        self.used = true;
        Ok(session)
    }
}

/// What the rig shows as a QR code: the relay, the rig's mailbox and a fresh pre-shared key.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode {
    /// Relay WebSocket URL.
    pub relay: String,
    /// The rig's mailbox.
    pub mailbox: MailboxId,
    /// Pre-shared key (Noise psk3).
    pub psk: [u8; 32],
}

// The pre-shared key is a secret: it is never written by `{:?}`, so that a log line or a panic message cannot carry it (review 2026-12-19, F9).
impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingCode")
            .field("relay", &self.relay)
            .field("mailbox", &hex::encode(self.mailbox))
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Peer")
            .field("mailbox", &hex::encode(self.mailbox))
            .field("pinned", &self.pinned.map(hex::encode))
            .field("announced", &self.announced.map(hex::encode))
            .finish_non_exhaustive()
    }
}

impl PairingCode {
    /// A code with a fresh pre-shared key.
    #[must_use]
    pub fn new(relay: &str, mailbox: MailboxId) -> PairingCode {
        let mut psk = [0u8; 32];
        rand::RngExt::fill(&mut rand::rng(), &mut psk);
        PairingCode { relay: relay.to_owned(), mailbox, psk }
    }

    /// `swanomaly-pair:v1:<mailbox hex>:<psk hex>:<relay url>`.
    #[must_use]
    pub fn to_uri(&self) -> String {
        format!("{URI_PREFIX}{}:{}:{}", hex::encode(self.mailbox), hex::encode(self.psk), self.relay)
    }

    /// Parses a scanned code.
    ///
    /// # Errors
    /// [`PairingError::BadCode`].
    pub fn parse(uri: &str) -> Result<PairingCode, PairingError> {
        let rest = uri.trim().strip_prefix(URI_PREFIX).ok_or(PairingError::BadCode)?;
        let mut parts = rest.splitn(3, ':');
        let (Some(m), Some(k), Some(relay)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(PairingError::BadCode);
        };
        let mailbox: MailboxId = hex::decode(m).ok().and_then(|v| v.try_into().ok()).ok_or(PairingError::BadCode)?;
        let psk: [u8; 32] = hex::decode(k).ok().and_then(|v| v.try_into().ok()).ok_or(PairingError::BadCode)?;
        if !(relay.starts_with("ws://") || relay.starts_with("wss://")) {
            return Err(PairingError::BadCode);
        }
        Ok(PairingCode { relay: relay.to_owned(), mailbox, psk })
    }
}

/// A device's Noise static key.
#[derive(Clone)]
pub struct NoiseKey {
    /// X25519 private key.
    pub private: [u8; 32],
    /// X25519 public key.
    pub public: [u8; 32],
    /// Creation time (unix seconds).
    pub created: u64,
}

impl std::fmt::Debug for NoiseKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoiseKey")
            .field("public", &hex::encode(self.public))
            .field("created", &self.created)
            .finish_non_exhaustive()
    }
}

fn builder() -> snow::Builder<'static> {
    // NOISE_PARAMS is a constant that parses.
    #[allow(clippy::expect_used)]
    snow::Builder::new(NOISE_PARAMS.parse().expect("valid Noise parameters"))
}

impl NoiseKey {
    /// A fresh key.
    ///
    /// # Errors
    /// When the RNG fails.
    pub fn generate(now: u64) -> Result<NoiseKey, PairingError> {
        let kp = builder().generate_keypair().map_err(noise)?;
        let private = kp.private.as_slice().try_into().map_err(|_| PairingError::Noise("key size".into()))?;
        let public = kp.public.as_slice().try_into().map_err(|_| PairingError::Noise("key size".into()))?;
        Ok(NoiseKey { private, public, created: now })
    }

    /// Whether the key is due for rotation.
    #[must_use]
    pub fn needs_rotation(&self, now: u64) -> bool {
        now.saturating_sub(self.created) >= ROTATE_AFTER_SECS
    }
}

/// Envelope kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum Kind {
    /// Handshake message 1 (phone to rig).
    Hello = 0,
    /// Handshake message 2 (rig to phone).
    Reply = 1,
    /// Handshake message 3 (phone to rig).
    Finish = 2,
    /// Transport message.
    Data = 3,
}

/// What travels in a relay message. The relay never parses it.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Envelope {
    /// The sender's mailbox, for the answer.
    pub from: MailboxId,
    /// Handshake step or data.
    pub kind: Kind,
    /// Session chosen by the phone.
    pub session: u64,
    /// Noise message.
    pub body: Vec<u8>,
}

impl Envelope {
    /// Borsh bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        borsh::to_vec(self).unwrap_or_default()
    }

    /// Decodes an envelope.
    ///
    /// # Errors
    /// [`PairingError::BadEnvelope`].
    pub fn decode(bytes: &[u8]) -> Result<Envelope, PairingError> {
        borsh::from_slice(bytes).map_err(|_| PairingError::BadEnvelope)
    }
}

/// Rig status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigStatus {
    /// Searching.
    Mining,
    /// Stopped by the user.
    Stopped,
    /// Throttled or stopped by the thermal guard.
    Throttled,
}

/// Remote actions (the phone asks for biometric confirmation first, §17.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Start mining.
    Start,
    /// Stop mining.
    Stop,
}

/// Application messages: operational statistics and commands only (§17.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RigMessage {
    /// Periodic statistics from the rig.
    Stats {
        /// Status.
        status: RigStatus,
        /// Simulation attempts per second.
        attempts_per_second: u64,
        /// Device temperatures in whole degrees Celsius.
        temperatures_c: Vec<i16>,
        /// Alert texts (overheating, offline worker, …).
        alerts: Vec<String>,
    },
    /// A command from the phone.
    Command {
        /// Command id, echoed in the result.
        id: u64,
        /// The action.
        action: Action,
    },
    /// The rig's answer to a command.
    CommandResult {
        /// The command id.
        id: u64,
        /// Whether the rig carried it out.
        ok: bool,
    },
    /// The rig found a block.
    BlockFound {
        /// Its height.
        height: u64,
    },
    /// The sender will use this Noise static key from its next handshake on.
    Rotate {
        /// New X25519 public key, hex.
        static_key: String,
    },
}

/// A paired peer as one side remembers it.
#[derive(Clone, PartialEq, Eq)]
pub struct Peer {
    /// The peer's mailbox.
    pub mailbox: MailboxId,
    /// The pre-shared key of the pairing.
    pub psk: [u8; 32],
    /// The peer's pinned Noise static key (`None` until the first handshake).
    pub pinned: Option<[u8; 32]>,
    /// A rotation the peer announced in an authenticated session.
    pub announced: Option<[u8; 32]>,
}

impl Peer {
    /// A peer known only from a pairing code.
    #[must_use]
    pub fn from_code(code: &PairingCode) -> Peer {
        Peer { mailbox: code.mailbox, psk: code.psk, pinned: None, announced: None }
    }

    /// Whether `remote` may be this rig's key: the pinned one, an announced rotation, or any key while none is pinned yet. Changes nothing.
    fn allows(&self, remote: &[u8; 32]) -> bool {
        self.pinned.is_none_or(|p| p == *remote) || self.announced == Some(*remote)
    }

    /// Pins the key a session proved after its first authenticated message (see [`Session::confirmed_key`]); nothing to do for a session that
    /// has proved none. The phone does not pin from the rig's reply: that message is not covered by the pre-shared key (`XXpsk3` mixes the key
    /// in the third message), so a forged reply would pin the forger's key for good (review 2026-12-19, F3).
    pub fn admit_confirmed(&mut self, session: &mut Session) -> Result<(), PairingError> {
        match session.confirmed_key() {
            Some(key) => self.admit(Some(&key)),
            None => Ok(()),
        }
    }

    fn admit(&mut self, remote: Option<&[u8]>) -> Result<(), PairingError> {
        let remote: [u8; 32] = remote.and_then(|r| r.try_into().ok()).ok_or(PairingError::UnknownPeerKey)?;
        match self.pinned {
            None => self.pinned = Some(remote),
            Some(p) if p == remote => {}
            Some(_) if self.announced == Some(remote) => {
                self.pinned = Some(remote);
                self.announced = None;
            }
            Some(_) => return Err(PairingError::UnknownPeerKey),
        }
        Ok(())
    }
}

/// An established session.
pub struct Session {
    /// The peer's mailbox.
    pub peer: MailboxId,
    /// Session id.
    pub id: u64,
    me: MailboxId,
    transport: snow::TransportState,
    /// The rig's key from the handshake, not pinned until a message from it has opened.
    pending: Option<[u8; 32]>,
    authenticated: bool,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("peer", &hex::encode(self.peer)).field("id", &self.id).finish_non_exhaustive()
    }
}

impl Session {
    /// Encrypts a message into an envelope for the peer.
    ///
    /// # Errors
    /// When Noise fails (nonce exhausted).
    pub fn seal(&mut self, message: &RigMessage) -> Result<Vec<u8>, PairingError> {
        let json = serde_json::to_vec(message).map_err(|_| PairingError::BadMessage)?;
        let mut buf = vec![0u8; MAX_NOISE];
        let n = self.transport.write_message(&json, &mut buf).map_err(noise)?;
        buf.truncate(n);
        Ok(Envelope { from: self.me, kind: Kind::Data, session: self.id, body: buf }.encode())
    }

    /// Decrypts a data envelope of this session.
    ///
    /// # Errors
    /// Wrong session, tampering or an unknown message.
    pub fn open(&mut self, envelope: &Envelope) -> Result<RigMessage, PairingError> {
        if envelope.kind != Kind::Data || envelope.session != self.id || envelope.from != self.peer {
            return Err(PairingError::BadEnvelope);
        }
        let mut buf = vec![0u8; MAX_NOISE];
        let n = self.transport.read_message(&envelope.body, &mut buf).map_err(noise)?;
        self.authenticated = true;
        serde_json::from_slice(buf.get(..n).ok_or(PairingError::BadMessage)?).map_err(|_| PairingError::BadMessage)
    }

    /// The remote key to pin, once a message of the session has opened (that proves the peer knows the pairing key); once only.
    pub fn confirmed_key(&mut self) -> Option<[u8; 32]> {
        if self.authenticated { self.pending.take() } else { None }
    }

    /// Records a `Rotate` received in this session on the peer.
    ///
    /// # Errors
    /// A malformed key.
    pub fn accept_rotation(peer: &mut Peer, message: &RigMessage) -> Result<bool, PairingError> {
        let RigMessage::Rotate { static_key } = message else { return Ok(false) };
        let key: [u8; 32] =
            hex::decode(static_key).ok().and_then(|v| v.try_into().ok()).ok_or(PairingError::BadMessage)?;
        peer.announced = Some(key);
        Ok(true)
    }
}

fn step(hs: &mut snow::HandshakeState, input: Option<&[u8]>) -> Result<Vec<u8>, PairingError> {
    let mut buf = vec![0u8; MAX_NOISE];
    if let Some(input) = input {
        hs.read_message(input, &mut buf).map_err(noise)?;
    }
    let n = hs.write_message(&[], &mut buf).map_err(noise)?;
    buf.truncate(n);
    Ok(buf)
}

/// The phone between Hello and Reply.
pub struct Initiator {
    me: MailboxId,
    session: u64,
    peer_mailbox: MailboxId,
    hs: snow::HandshakeState,
}

impl Initiator {
    /// Starts a handshake with a peer; returns the Hello envelope.
    ///
    /// # Errors
    /// When Noise fails.
    pub fn start(me: MailboxId, key: &NoiseKey, peer: &Peer) -> Result<(Initiator, Vec<u8>), PairingError> {
        let mut hs = builder()
            .local_private_key(&key.private)
            .map_err(noise)?
            .psk(3, &peer.psk)
            .map_err(noise)?
            .prologue(PROLOGUE)
            .map_err(noise)?
            .build_initiator()
            .map_err(noise)?;
        let mut sid = [0u8; 8];
        rand::RngExt::fill(&mut rand::rng(), &mut sid);
        let session = u64::from_le_bytes(sid);
        let body = step(&mut hs, None)?;
        let env = Envelope { from: me, kind: Kind::Hello, session, body }.encode();
        Ok((Initiator { me, session, peer_mailbox: peer.mailbox, hs }, env))
    }

    /// Handles the rig's Reply; returns the session and the Finish envelope.
    ///
    /// # Errors
    /// Wrong step, wrong pre-shared key, or a rig key that is not the paired one.
    pub fn finish(mut self, reply: &Envelope, peer: &Peer) -> Result<(Session, Vec<u8>), PairingError> {
        if reply.kind != Kind::Reply || reply.session != self.session || reply.from != self.peer_mailbox {
            return Err(PairingError::BadEnvelope);
        }
        let mut buf = vec![0u8; MAX_NOISE];
        self.hs.read_message(&reply.body, &mut buf).map_err(noise)?;
        let remote: [u8; 32] =
            self.hs.get_remote_static().and_then(|r| r.try_into().ok()).ok_or(PairingError::UnknownPeerKey)?;
        if !peer.allows(&remote) {
            return Err(PairingError::UnknownPeerKey);
        }
        let n = self.hs.write_message(&[], &mut buf).map_err(noise)?;
        buf.truncate(n);
        let env = Envelope { from: self.me, kind: Kind::Finish, session: self.session, body: buf }.encode();
        let transport = self.hs.into_transport_mode().map_err(noise)?;
        Ok((
            Session {
                peer: self.peer_mailbox,
                id: self.session,
                me: self.me,
                transport,
                pending: Some(remote),
                authenticated: false,
            },
            env,
        ))
    }
}

/// The rig between Hello and Finish.
pub struct Responder {
    me: MailboxId,
    session: u64,
    peer_mailbox: MailboxId,
    hs: snow::HandshakeState,
}

impl Responder {
    /// Answers a Hello with the pre-shared key of `peer` (the paired phone, or the open pairing
    /// code for a new phone); returns the Reply envelope.
    ///
    /// # Errors
    /// Wrong step or a Noise failure.
    pub fn answer(
        me: MailboxId,
        key: &NoiseKey,
        hello: &Envelope,
        psk: &[u8; 32],
    ) -> Result<(Responder, Vec<u8>), PairingError> {
        if hello.kind != Kind::Hello {
            return Err(PairingError::BadEnvelope);
        }
        let mut hs = builder()
            .local_private_key(&key.private)
            .map_err(noise)?
            .psk(3, psk)
            .map_err(noise)?
            .prologue(PROLOGUE)
            .map_err(noise)?
            .build_responder()
            .map_err(noise)?;
        let body = step(&mut hs, Some(&hello.body))?;
        let env = Envelope { from: me, kind: Kind::Reply, session: hello.session, body }.encode();
        Ok((Responder { me, session: hello.session, peer_mailbox: hello.from, hs }, env))
    }

    /// The phone's mailbox.
    #[must_use]
    pub fn peer_mailbox(&self) -> MailboxId {
        self.peer_mailbox
    }

    /// Handles the Finish; checks the phone's key against `peer` and returns the session.
    ///
    /// # Errors
    /// Wrong step, wrong pre-shared key, or a phone key that is not the paired one.
    pub fn complete(mut self, finish: &Envelope, peer: &mut Peer) -> Result<Session, PairingError> {
        if finish.kind != Kind::Finish || finish.session != self.session || finish.from != self.peer_mailbox {
            return Err(PairingError::BadEnvelope);
        }
        let mut buf = vec![0u8; MAX_NOISE];
        self.hs.read_message(&finish.body, &mut buf).map_err(noise)?;
        peer.admit(self.hs.get_remote_static())?;
        let transport = self.hs.into_transport_mode().map_err(noise)?;
        Ok(Session {
            peer: self.peer_mailbox,
            id: self.session,
            me: self.me,
            transport,
            pending: None,
            authenticated: false,
        })
    }
}
