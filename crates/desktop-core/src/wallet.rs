//! Wallet keys (§17.3): a 24-word BIP-39 phrase, Ed25519 keys by SLIP-0010 on the fully hardened
//! path m/44'/C'/0'/0'/i', addresses and transfers through the node's own types.
//!
//! C is the SLIP-0044 coin type. Mainnet's is still to register (D-13), so mainnet derivation is
//! refused; devnet and testnet use 1, SLIP-0044's "Testnet (all coins)" (ADR 0041, ADR 0043).

use bip39::{Language, Mnemonic};
use hmac::{Hmac, Mac};
use sha2::Sha512;
use swanomaly_consensus::rules::minimum_fee;
use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::transaction::{
    AuthKey, KeySignature, MultisigPolicy, SignedTransaction, Transaction, TxKind,
};
use swanomaly_primitives::{Address, Network};
use zeroize::Zeroizing;

const HARDENED: u32 = 0x8000_0000;

/// SLIP-0044 coin type of a network; `None` until registered (D-13).
#[must_use]
pub fn coin_type(network: Network) -> Option<u32> {
    network.coin_type()
}

/// A new 24-word recovery phrase from the OS CSPRNG.
///
/// # Panics
/// Never: 32 bytes is a valid BIP-39 entropy length.
#[must_use]
pub fn new_phrase() -> Zeroizing<String> {
    let mut entropy = Zeroizing::new([0u8; 32]);
    rand::RngExt::fill(&mut rand::rng(), entropy.as_mut());
    // 32 bytes is a valid BIP-39 entropy length.
    #[allow(clippy::expect_used)]
    let m = Mnemonic::from_entropy_in(Language::English, entropy.as_ref()).expect("32 bytes of entropy");
    Zeroizing::new(m.to_string())
}

/// Normalises a typed phrase (case, spaces).
#[must_use]
pub fn normalise(phrase: &str) -> String {
    phrase.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// Whether `phrase` is a valid 24-word English phrase.
#[must_use]
pub fn is_phrase(phrase: &str) -> bool {
    let p = normalise(phrase);
    p.split(' ').count() == 24 && Mnemonic::parse_in(Language::English, &p).is_ok()
}

/// SLIP-0010 node: key and chain code.
pub struct Node {
    /// Private key.
    pub key: Zeroizing<[u8; 32]>,
    /// Chain code.
    pub chain_code: Zeroizing<[u8; 32]>,
}

fn split(i: &[u8]) -> Node {
    let mut key = Zeroizing::new([0u8; 32]);
    let mut chain_code = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&i[..32]);
    chain_code.copy_from_slice(&i[32..64]);
    Node { key, chain_code }
}

fn hmac512(key: &[u8], parts: &[&[u8]]) -> Zeroizing<Vec<u8>> {
    // HMAC accepts keys of any length.
    #[allow(clippy::expect_used)]
    let mut mac = Hmac::<Sha512>::new_from_slice(key).expect("any key length");
    for p in parts {
        mac.update(p);
    }
    Zeroizing::new(mac.finalize().into_bytes().to_vec())
}

/// SLIP-0010 Ed25519 master node.
#[must_use]
pub fn master(seed: &[u8]) -> Node {
    split(&hmac512(b"ed25519 seed", &[seed]))
}

/// Hardened child; `index` without the hardened bit.
#[must_use]
pub fn child(parent: &Node, index: u32) -> Node {
    let i = (index | HARDENED).to_be_bytes();
    split(&hmac512(parent.chain_code.as_ref(), &[&[0u8], parent.key.as_ref(), &i]))
}

/// Derives along hardened indexes.
#[must_use]
pub fn derive(seed: &[u8], path: &[u32]) -> Node {
    path.iter().fold(master(seed), |n, &i| child(&n, i))
}

/// Wallet errors.
#[derive(Debug, PartialEq, Eq)]
pub enum WalletError {
    /// Not a 24-word English phrase.
    BadPhrase,
    /// Mainnet derivation waits for the coin type (D-13).
    MainnetCoinType,
    /// Address or transaction encoding failed.
    Encoding(String),
}

impl std::fmt::Display for WalletError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WalletError::BadPhrase => f.write_str("not a valid 24-word recovery phrase"),
            WalletError::MainnetCoinType => f.write_str("the mainnet SLIP-0044 coin type is not registered yet (D-13)"),
            WalletError::Encoding(e) => write!(f, "encoding: {e}"),
        }
    }
}

impl std::error::Error for WalletError {}

/// The key of account `index` of a phrase on a network.
///
/// # Errors
/// A bad phrase, or mainnet.
pub fn account_key(phrase: &str, network: Network, index: u32) -> Result<KeyPair, WalletError> {
    let secret = account_secret(phrase, network, index)?;
    Ok(KeyPair::from_secret(&secret))
}

/// The 32-byte Ed25519 secret of account `index`.
///
/// # Errors
/// A bad phrase, or mainnet.
pub fn account_secret(phrase: &str, network: Network, index: u32) -> Result<Zeroizing<[u8; 32]>, WalletError> {
    let coin = coin_type(network).ok_or(WalletError::MainnetCoinType)?;
    let m = Mnemonic::parse_in(Language::English, normalise(phrase)).map_err(|_| WalletError::BadPhrase)?;
    if m.word_count() != 24 {
        return Err(WalletError::BadPhrase);
    }
    let seed = Zeroizing::new(m.to_seed(""));
    Ok(derive(seed.as_ref(), &[44, coin, 0, 0, index]).key)
}

/// The address of a key on a network.
///
/// # Errors
/// Encoding failure.
pub fn address_of(key: &KeyPair, network: Network) -> Result<String, WalletError> {
    Address::from_ed25519_public_key(&key.public_key())
        .encode(network)
        .map_err(|e| WalletError::Encoding(e.to_string()))
}

/// The hybrid Ed25519 + ML-DSA-65 key pair of an account (ADR 0134): its ML-DSA seed is derived from the
/// account's Ed25519 seed, so the recovery phrase gives both keys.
#[must_use]
pub fn hybrid_of(secret: &[u8; 32]) -> HybridKeyPair {
    HybridKeyPair::from_ed25519_seed(secret)
}

/// The hybrid (version 0x01) address of an account (ADR 0134): the hash of its Ed25519 and ML-DSA-65 keys together.
///
/// # Errors
/// Encoding failure.
pub fn hybrid_address_of(secret: &[u8; 32], network: Network) -> Result<String, WalletError> {
    hybrid_of(secret).address().encode(network).map_err(|e| WalletError::Encoding(e.to_string()))
}

/// The two accounts of one recovery phrase (ADR 0144, decision D4): the hybrid account is the primary address; the
/// classical account (version 0x00, the Ed25519 key alone) stays derivable and spendable, so funds on it are never hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    /// Version 0x01 address; every payment carries both signatures.
    #[default]
    Hybrid,
    /// Version 0x00 address; Ed25519, or the hybrid key once converted in place.
    Classical,
}

/// Where an account is in the conversion to a hybrid key (ADR 0134), from the public API: whether the
/// account has a multisig policy, and the kinds of the transactions it sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConversionPhase {
    /// No policy: an ordinary Ed25519 account.
    None,
    /// The 2-of-2 policy exists but the 1-of-1 update was not sent: neither key alone can move funds.
    Created,
    /// The hybrid key alone signs.
    Hybrid,
}

/// The phase of an account: `sent` are its own transactions as (kind, nonce).
#[must_use]
pub fn conversion_phase(multisig: bool, sent: &[(&str, u64)]) -> ConversionPhase {
    if !multisig {
        return ConversionPhase::None;
    }
    let latest =
        sent.iter().filter(|(k, _)| matches!(*k, "multisig_create" | "multisig_update")).max_by_key(|(_, n)| *n);
    match latest {
        Some(("multisig_create", _)) => ConversionPhase::Created,
        _ => ConversionPhase::Hybrid,
    }
}

fn enc_err(e: &swanomaly_primitives::PrimitivesError) -> WalletError {
    WalletError::Encoding(e.to_string())
}

/// How a key signs the transaction id.
type SignFn<'a> = dyn Fn(&[u8; 32]) -> Result<swanomaly_primitives::transaction::AuthSig, WalletError> + 'a;

/// Signs `tx` with every signer (key index, key, how to sign), sets the minimum fee for the signed size
/// and returns (raw Borsh bytes, id, fee). The fee does not change the signature length, so the size
/// measured with fee 0 is the final size.
fn finish(
    network: Network,
    sender: Address,
    nonce: u64,
    kind: &TxKind,
    signers: &[(u8, AuthKey, &SignFn)],
) -> Result<(Vec<u8>, [u8; 32], u64), WalletError> {
    let make = |fee: u64| -> Result<(SignedTransaction, [u8; 32]), WalletError> {
        let tx = Transaction { chain_id: network.chain_id(), sender, nonce, fee, kind: kind.clone() };
        let id = tx.id().map_err(|e| enc_err(&e))?;
        let mut signatures = Vec::new();
        for (key_index, key, sign) in signers {
            signatures.push(KeySignature { key_index: *key_index, key: key.clone(), signature: sign(&id)? });
        }
        Ok((SignedTransaction { tx, signatures }, id))
    };
    let (draft, _) = make(0)?;
    let fee = minimum_fee(swanomaly_primitives::hash::encode(&draft).map_err(|e| enc_err(&e))?.len());
    let (stx, id) = make(fee)?;
    Ok((swanomaly_primitives::hash::encode(&stx).map_err(|e| enc_err(&e))?, id, fee))
}

fn ed_signer(
    key: &KeyPair,
) -> impl Fn(&[u8; 32]) -> Result<swanomaly_primitives::transaction::AuthSig, WalletError> + '_ {
    move |id| Ok(swanomaly_primitives::transaction::AuthSig::Ed25519(key.sign(id)))
}

fn hybrid_signer(
    hybrid: &HybridKeyPair,
) -> impl Fn(&[u8; 32]) -> Result<swanomaly_primitives::transaction::AuthSig, WalletError> + '_ {
    move |id| hybrid.sign(id, &mut rand::rng()).map_err(|e| WalletError::Encoding(e.to_string()))
}

/// A signed transfer with the minimum fee: (raw Borsh bytes, id, fee). With `hybrid` the account has
/// finished its conversion (ADR 0134): its address is unchanged and the hybrid key signs alone.
///
/// # Errors
/// A bad recipient or encoding failure.
pub fn signed_transfer_with(
    key: &KeyPair,
    hybrid: Option<&HybridKeyPair>,
    network: Network,
    nonce: u64,
    to: &str,
    amount: u64,
    memo: &[u8],
) -> Result<(Vec<u8>, [u8; 32], u64), WalletError> {
    let to = Address::decode(to.trim(), network).map_err(|e| enc_err(&e))?;
    let kind = TxKind::Transfer { to, amount, memo: memo.to_vec() };
    let ed = ed_signer(key);
    match hybrid {
        None => finish(network, key.address(), nonce, &kind, &[(0, AuthKey::Ed25519(key.public_key()), &ed)]),
        Some(h) => {
            let hs = hybrid_signer(h);
            finish(network, key.address(), nonce, &kind, &[(0, h.public_key(), &hs)])
        }
    }
}

/// A signed transfer from an Ed25519 account.
///
/// # Errors
/// A bad recipient or encoding failure.
pub fn signed_transfer(
    key: &KeyPair,
    network: Network,
    nonce: u64,
    to: &str,
    amount: u64,
    memo: &[u8],
) -> Result<(Vec<u8>, [u8; 32], u64), WalletError> {
    signed_transfer_with(key, None, network, nonce, to, amount, memo)
}

/// A signed transfer from the HYBRID account (version 0x01 sender): the hybrid key signs alone. (raw bytes, id, fee).
///
/// # Errors
/// A bad recipient or encoding failure.
pub fn signed_transfer_hybrid(
    hybrid: &HybridKeyPair,
    network: Network,
    nonce: u64,
    to: &str,
    amount: u64,
    memo: &[u8],
) -> Result<(Vec<u8>, [u8; 32], u64), WalletError> {
    let to = Address::decode(to.trim(), network).map_err(|e| enc_err(&e))?;
    let kind = TxKind::Transfer { to, amount, memo: memo.to_vec() };
    let hs = hybrid_signer(hybrid);
    finish(network, hybrid.address(), nonce, &kind, &[(0, hybrid.public_key(), &hs)])
}

/// Size and network fee of a payment with an empty memo, from the consensus fee rule (never a typed figure).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PaymentCost {
    /// Size of the signed transaction, bytes.
    pub bytes: usize,
    /// Minimum network fee, cygnets.
    pub fee: u64,
}

/// The cost of one payment from the hybrid account and from the classical (Ed25519) account.
///
/// # Errors
/// Encoding failure.
pub fn payment_cost(kind: AccountKind) -> Result<PaymentCost, WalletError> {
    // Every field is fixed-width, so a throwaway key and any amount give the size of every empty-memo payment.
    let seed = [0x5a_u8; 32];
    let key = KeyPair::from_secret(&seed);
    let to = address_of(&key, Network::Devnet)?;
    let (raw, _, fee) = match kind {
        AccountKind::Hybrid => signed_transfer_hybrid(&hybrid_of(&seed), Network::Devnet, 0, &to, 1, &[])?,
        AccountKind::Classical => signed_transfer(&key, Network::Devnet, 0, &to, 1, &[])?,
    };
    Ok(PaymentCost { bytes: raw.len(), fee })
}

/// The two steps of the conversion of an Ed25519 account to a hybrid key, without changing its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversionStep {
    /// `MultisigCreate` 2 of 2 over {own Ed25519 key, hybrid key}, signed by both.
    Create,
    /// `MultisigUpdate` 1 of 1 over {hybrid key}, signed by both; sent only once a block holds the first.
    Update,
}

/// The signed transaction of one conversion step: (raw bytes, id, fee).
///
/// # Errors
/// Encoding failure.
pub fn signed_conversion(
    key: &KeyPair,
    hybrid: &HybridKeyPair,
    network: Network,
    nonce: u64,
    step: ConversionStep,
) -> Result<(Vec<u8>, [u8; 32], u64), WalletError> {
    let own = AuthKey::Ed25519(key.public_key());
    let kind = match step {
        ConversionStep::Create => TxKind::MultisigCreate {
            policy: MultisigPolicy { threshold: 2, keys: vec![own.clone(), h_key(hybrid)], required: vec![] },
        },
        ConversionStep::Update => TxKind::MultisigUpdate {
            policy: MultisigPolicy { threshold: 1, keys: vec![h_key(hybrid)], required: vec![] },
        },
    };
    let (ed, hs) = (ed_signer(key), hybrid_signer(hybrid));
    finish(network, key.address(), nonce, &kind, &[(0, own, &ed), (1, h_key(hybrid), &hs)])
}

fn h_key(hybrid: &HybridKeyPair) -> AuthKey {
    hybrid.public_key()
}
