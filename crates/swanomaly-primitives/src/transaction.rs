//! Transactions (§6.13, Appendix B.4). Normative Borsh layouts.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use borsh::{BorshDeserialize, BorshSerialize};

use crate::address::Address;
use crate::error::PrimitivesError;
use crate::hash::{Hash, hash_borsh};
use crate::tags;

/// An unsigned transaction (B.4).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Transaction {
    /// Chain id.
    pub chain_id: u32,
    /// Sender account.
    pub sender: Address,
    /// Sender nonce.
    pub nonce: u64,
    /// Fee in cygnets, at least serialised size × `BASE_FEE_PER_BYTE`.
    pub fee: u64,
    /// Transaction body.
    pub kind: TxKind,
}

impl Transaction {
    /// `tx_id = signing message = H("swanomaly/v1/tx", borsh(Transaction))` (B.4).
    pub fn id(&self) -> Result<Hash, PrimitivesError> {
        hash_borsh(tags::TX, self)
    }
}

/// A transaction with its signatures (B.4).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct SignedTransaction {
    /// The transaction.
    pub tx: Transaction,
    /// One signature per signing key.
    pub signatures: Vec<KeySignature>,
}

/// Length of an ML-DSA-65 public key (FIPS 204), in bytes (ADR 0134).
pub const ML_DSA_65_PUBLIC_KEY_LEN: usize = 1952;
/// Length of an ML-DSA-65 signature (FIPS 204), in bytes (ADR 0134).
pub const ML_DSA_65_SIGNATURE_LEN: usize = 3309;

/// A public key of an account or a multisig policy (ADR 0134). Borsh tags follow declaration
/// order; any other tag fails to decode.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum AuthKey {
    /// An Ed25519 key.
    Ed25519([u8; 32]),
    /// A hybrid key: an Ed25519 key and an ML-DSA-65 key. Both halves must sign.
    Hybrid {
        /// Ed25519 public key.
        ed25519: [u8; 32],
        /// ML-DSA-65 public key (1,952 bytes).
        ml_dsa_65: Box<[u8; ML_DSA_65_PUBLIC_KEY_LEN]>,
    },
}

/// A signature over the tx id (ADR 0134). Its scheme must equal the scheme of its key.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum AuthSig {
    /// An Ed25519 signature.
    Ed25519([u8; 64]),
    /// A hybrid signature: both halves must verify.
    Hybrid {
        /// Ed25519 signature.
        ed25519: [u8; 64],
        /// ML-DSA-65 signature (3,309 bytes) under the context `swanomaly/v1/tx-ml-dsa-65`.
        ml_dsa_65: Box<[u8; ML_DSA_65_SIGNATURE_LEN]>,
    },
}

/// One signature with the key that made it (B.4, ADR 0134).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct KeySignature {
    /// Index of the key in the account's multisig policy (0 for single-key accounts).
    pub key_index: u8,
    /// Public key.
    pub key: AuthKey,
    /// Signature over the tx id.
    pub signature: AuthSig,
}

impl AuthSig {
    /// An all-zero signature of the scheme of `key`: a placeholder that has the size of a real one
    /// (fee estimation before signing).
    #[must_use]
    pub fn zeroed_for(key: &AuthKey) -> AuthSig {
        match key {
            AuthKey::Ed25519(_) => AuthSig::Ed25519([0; 64]),
            AuthKey::Hybrid { .. } => {
                AuthSig::Hybrid { ed25519: [0; 64], ml_dsa_65: Box::new([0; ML_DSA_65_SIGNATURE_LEN]) }
            }
        }
    }
}

impl KeySignature {
    /// An Ed25519 signature record.
    #[must_use]
    pub fn ed25519(key_index: u8, public_key: [u8; 32], signature: [u8; 64]) -> KeySignature {
        KeySignature { key_index, key: AuthKey::Ed25519(public_key), signature: AuthSig::Ed25519(signature) }
    }
}

/// Transaction bodies (B.4). Borsh tags follow declaration order.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum TxKind {
    /// Move SWNM with an optional memo of at most 64 bytes (hashes only, §22.6).
    Transfer {
        /// Recipient.
        to: Address,
        /// Amount in cygnets.
        amount: u64,
        /// Memo, at most 64 bytes.
        memo: Vec<u8>,
    },
    /// Create an M-of-N account.
    MultisigCreate {
        /// New policy.
        policy: MultisigPolicy,
    },
    /// Change an M-of-N account.
    MultisigUpdate {
        /// New policy.
        policy: MultisigPolicy,
    },
    /// Raise a table's draw weight for a duration (§6.15).
    SponsorTable {
        /// Table.
        table_id: u32,
        /// Amount in cygnets.
        amount: u64,
        /// Duration, 720 to 262,800 blocks.
        duration_blocks: u32,
    },
    /// Table Registry change (§6.16).
    RegistryUpdate {
        /// The change.
        action: RegistryAction,
    },
    /// Replace the policy of a founder account (Table Council, Development Fund), with proof that every new key can sign (ADR 0176).
    MultisigRotate {
        /// New policy.
        policy: MultisigPolicy,
        /// One signature per key of the new policy, in key order, over [`key_rotation_message`].
        proofs: Vec<AuthSig>,
    },
}

/// What each new key of a `MultisigRotate` signs: it binds the chain, the account, the account's nonce and the whole new policy, so
/// a proof serves one replacement only and is no transaction signature (another hash context).
pub fn key_rotation_message(
    chain_id: u32,
    sender: &Address,
    nonce: u64,
    policy: &MultisigPolicy,
) -> Result<Hash, PrimitivesError> {
    hash_borsh(tags::KEY_ROTATION, &(chain_id, sender, nonce, policy))
}

/// M-of-N policy over keys of either scheme (B.4, ADR 0134).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct MultisigPolicy {
    /// Signatures required.
    pub threshold: u8,
    /// Keys.
    pub keys: Vec<AuthKey>,
    /// Key indexes that must always sign (founder key).
    pub required: Vec<u8>,
}

impl MultisigPolicy {
    /// A policy over Ed25519 keys only.
    #[must_use]
    pub fn ed25519(threshold: u8, keys: &[[u8; 32]], required: Vec<u8>) -> MultisigPolicy {
        MultisigPolicy { threshold, keys: keys.iter().map(|k| AuthKey::Ed25519(*k)).collect(), required }
    }
}

/// Registry actions (B.4).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum RegistryAction {
    /// Add a table.
    Add(TableEntry),
    /// Upgrade a table to a new version.
    Upgrade(TableEntry),
    /// Change a base weight.
    Reweight {
        /// Table.
        table_id: u32,
        /// New base weight.
        base_weight: u32,
        /// Activation height.
        activation_height: u64,
    },
    /// Deprecate a table (emergency = from the next block).
    Deprecate {
        /// Table.
        table_id: u32,
        /// Emergency deprecation.
        emergency: bool,
    },
    /// Retire a table.
    Retire {
        /// Table.
        table_id: u32,
    },
}

/// A Table Registry entry (B.4). Public fields only (§7.2).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct TableEntry {
    /// `table_id` = family ordinal × 1,000 + number.
    pub table_id: u32,
    /// Version.
    pub version: u32,
    /// Code, e.g. `ATM-01`.
    pub code: [u8; 6],
    /// Public name, at most 48 bytes, short and generic.
    pub public_name: String,
    /// Family code.
    pub family: [u8; 3],
    /// Sigil index.
    pub sigil: u16,
    /// 0 = S, 1 = M, 2 = L.
    pub cost_class: u8,
    /// Base draw weight.
    pub base_weight: u32,
    /// `α_t` in Q16.16.
    pub alpha_q16: u32,
    /// Bit units.
    pub cal_min: i64,
    /// Bit units.
    pub cal_max: i64,
    /// Static work offset `w_t` in bit units (ADR 0118): `round(log2(WORK_REF_CYCLES / cycles))`, a multiple of
    /// `CAL_STEP` within ±8 bits. Added to the global difficulty L for blocks of this table.
    pub work_offset: i64,
    /// Manifest hash.
    pub manifest_hash: Hash,
    /// Package hash.
    pub package_hash: Hash,
    /// Hash of the public calibration thresholds shipped in the table package (ADR 0139, OPEN-1). A node compares it with the curve compiled into its build at
    /// start-up and after each block (ADR 0167); it covers the curve only, not the simulator code.
    pub calibration_commitment: Hash,
    /// Activation height.
    pub activation_height: u64,
}

/// Maximum public table name length in bytes (B.4).
pub const PUBLIC_NAME_MAX: usize = 48;
