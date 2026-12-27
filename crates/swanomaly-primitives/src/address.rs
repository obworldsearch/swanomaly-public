//! Networks and addresses (§6.1, §6.3).
//!
//! Address = Bech32m(prefix, 0x00 ‖ first 20 bytes of H("swanomaly/v1/address", ed25519 public key)).
//! A hybrid account (ADR 0134) uses version 0x01 and H("swanomaly/v1/address-hybrid", ed25519 key ‖ ML-DSA-65 key).
//! The 21-byte payload (version byte included) is converted to 5-bit groups as a whole (ADR 0007).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bech32::primitives::decode::CheckedHrpstring;
use bech32::{Bech32m, Hrp};
use borsh::{BorshDeserialize, BorshSerialize};

use crate::error::PrimitivesError;
use crate::hash::tagged_hash;
use crate::params::{
    ADDRESS_LEN, ADDRESS_PAYLOAD_LEN, ADDRESS_VERSION, ADDRESS_VERSION_HYBRID, ASERT_HALF_LIFE,
    MAINNET_ASERT_HALF_LIFE, MAINNET_OPEN_LOTTERY_HEIGHT, MAINNET_STALL_RELIEF_ACTIVATION_HEIGHT,
    MAINNET_STALL_RELIEF_SCALE, STALL_RELIEF_ACTIVATION_HEIGHT,
};
use crate::tags;
use crate::transaction::AuthKey;

/// A Swanomaly network (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Network {
    /// `chain_id` 1, prefix `swnm`.
    Mainnet,
    /// `chain_id` 2, prefix `tswnm`.
    Testnet,
    /// `chain_id` 3, prefix `dswnm`.
    Devnet,
}

/// The SLIP-0044 coin type of the mainnet wallets (D-13, ADR 0159): 1,000,000, chosen by the founder on 2026-12-16. It cannot change once a wallet
/// exists: the same recovery phrase would then give other addresses.
pub const MAINNET_COIN_TYPE: Option<u32> = Some(1_000_000);

impl Network {
    /// All networks.
    pub const ALL: [Network; 3] = [Network::Mainnet, Network::Testnet, Network::Devnet];

    /// Consensus (ADR 0153). The ASERT half-life of this network, in seconds: 1,200 on the mainnet, 3,600 on the testnet and the devnet.
    #[must_use]
    pub const fn asert_half_life(self) -> i64 {
        match self {
            Network::Mainnet => MAINNET_ASERT_HALF_LIFE,
            Network::Testnet | Network::Devnet => ASERT_HALF_LIFE,
        }
    }

    /// Consensus (ADR 0158). First height at which the unlocked coins of `DEV_FUND_VESTING` move to `DEV_FUND` by themselves: 1 on the mainnet, never
    /// (`u64::MAX`) on the testnet and the devnet, whose chains would fork.
    #[must_use]
    pub const fn founder_release_from(self) -> u64 {
        match self {
            Network::Mainnet => 1,
            Network::Testnet | Network::Devnet => u64::MAX,
        }
    }

    /// SLIP-0044 coin type of the wallet key path `m/44'/C'/0'/0'/i'` (D-13): 1 on the testnet and the devnet, the value SLIP-0044 keeps for test
    /// networks; the mainnet's is [`MAINNET_COIN_TYPE`], `None` until the founder fixes it. Every wallet (desktop, web, mobile, pool key files) takes
    /// it from here or from the same value in `packages/wallet/src/keys.ts` (a test keeps the two equal): two values would give two addresses to one phrase.
    #[must_use]
    pub const fn coin_type(self) -> Option<u32> {
        match self {
            Network::Mainnet => MAINNET_COIN_TYPE,
            Network::Testnet | Network::Devnet => Some(1),
        }
    }

    /// Consensus (ADR 0151, ADR 0153). First height of the stall relief on this network: 1 on the mainnet, 1,618 on the testnet and the devnet.
    #[must_use]
    pub const fn stall_relief_from(self) -> u64 {
        match self {
            Network::Mainnet => MAINNET_STALL_RELIEF_ACTIVATION_HEIGHT,
            Network::Testnet | Network::Devnet => STALL_RELIEF_ACTIVATION_HEIGHT,
        }
    }

    /// Consensus (ADR 0165). The factor applied to the waiting time counted by the stall relief: 4 on the mainnet (one bit of relief per 300 s of waiting
    /// after the grace), 1 on the testnet and the devnet.
    #[must_use]
    pub const fn stall_relief_scale(self) -> u64 {
        match self {
            Network::Mainnet => MAINNET_STALL_RELIEF_SCALE,
            Network::Testnet | Network::Devnet => 1,
        }
    }

    /// Consensus. First height of the open lottery (`MAINNET_OPEN_LOTTERY_HEIGHT`); never on the testnet and the devnet.
    #[must_use]
    pub const fn open_lottery_from(self) -> u64 {
        match self {
            Network::Mainnet => MAINNET_OPEN_LOTTERY_HEIGHT,
            Network::Testnet | Network::Devnet => u64::MAX,
        }
    }

    /// Consensus chain id.
    #[must_use]
    pub const fn chain_id(self) -> u32 {
        match self {
            Network::Mainnet => 1,
            Network::Testnet => 2,
            Network::Devnet => 3,
        }
    }

    /// Bech32m human-readable part.
    #[must_use]
    pub const fn hrp(self) -> &'static str {
        match self {
            Network::Mainnet => "swnm",
            Network::Testnet => "tswnm",
            Network::Devnet => "dswnm",
        }
    }

    /// Network for a chain id.
    #[must_use]
    pub const fn from_chain_id(chain_id: u32) -> Option<Network> {
        match chain_id {
            1 => Some(Network::Mainnet),
            2 => Some(Network::Testnet),
            3 => Some(Network::Devnet),
            _ => None,
        }
    }
}

/// A 21-byte address: version byte 0x00 (Ed25519) or 0x01 (hybrid, ADR 0134) followed by a 20-byte payload (B.3).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
pub struct Address(pub [u8; ADDRESS_LEN]);

impl Address {
    /// Address of an Ed25519 public key (§6.3).
    #[must_use]
    pub fn from_ed25519_public_key(public_key: &[u8; 32]) -> Address {
        Self::from_payload_source(public_key)
    }

    /// Address of an account key of either scheme (ADR 0134): version 0x00 for Ed25519 (as
    /// [`Address::from_ed25519_public_key`]), version 0x01 for a hybrid key (the first 20 bytes of
    /// `H("swanomaly/v1/address-hybrid", ed25519_key || ml_dsa_key)`).
    #[must_use]
    pub fn from_auth_key(key: &AuthKey) -> Address {
        match key {
            AuthKey::Ed25519(k) => Self::from_ed25519_public_key(k),
            AuthKey::Hybrid { ed25519, ml_dsa_65 } => {
                let mut source = Vec::with_capacity(32 + ml_dsa_65.len());
                source.extend_from_slice(ed25519);
                source.extend_from_slice(ml_dsa_65.as_slice());
                let digest = tagged_hash(tags::ADDRESS_HYBRID, &source);
                let mut bytes = [0u8; ADDRESS_LEN];
                bytes[0] = ADDRESS_VERSION_HYBRID;
                bytes[1..].copy_from_slice(&digest[..ADDRESS_PAYLOAD_LEN]);
                Address(bytes)
            }
        }
    }

    /// Address of a protocol account (`DEV_FUND`, `SPONSORSHIP_POOL`, `BURN`).
    /// The payload hashes a fixed label instead of a key, so nobody holds a key for it
    /// (ADR 0007).
    #[must_use]
    pub fn protocol_account(name: &str) -> Address {
        let mut label = Vec::with_capacity(24 + name.len());
        label.extend_from_slice(b"swanomaly-protocol-account:");
        label.extend_from_slice(name.as_bytes());
        Self::from_payload_source(&label)
    }

    fn from_payload_source(source: &[u8]) -> Address {
        let digest = tagged_hash(tags::ADDRESS, source);
        let mut bytes = [0u8; ADDRESS_LEN];
        bytes[0] = ADDRESS_VERSION;
        bytes[1..].copy_from_slice(&digest[..ADDRESS_PAYLOAD_LEN]);
        Address(bytes)
    }

    /// Bech32m string for `network`.
    pub fn encode(&self, network: Network) -> Result<String, PrimitivesError> {
        let hrp = Hrp::parse(network.hrp()).map_err(|_| PrimitivesError::InvalidBech32)?;
        bech32::encode_lower::<Bech32m>(hrp, &self.0).map_err(|_| PrimitivesError::InvalidBech32)
    }

    /// Parses a Bech32m address and checks that it belongs to `network`. Only the canonical spelling is accepted: lower case, with the two
    /// padding bits of the last symbol at zero, so that one address has exactly one string (review 2026-12-19, L-3). Without it the 21
    /// bytes fill 34 symbols with two spare bits, and every value of those bits is a valid Bech32m string of the same address (four
    /// strings, eight with the upper-case spelling): a tool that keys on the text could be bypassed or confused.
    pub fn decode(s: &str, network: Network) -> Result<Address, PrimitivesError> {
        let parsed = CheckedHrpstring::new::<Bech32m>(s).map_err(|_| PrimitivesError::InvalidBech32)?;
        if parsed.hrp().to_lowercase() != network.hrp() {
            return Err(PrimitivesError::WrongNetwork);
        }
        let bytes: Vec<u8> = parsed.byte_iter().collect();
        let array: [u8; ADDRESS_LEN] =
            bytes.as_slice().try_into().map_err(|_| PrimitivesError::InvalidAddressPayload)?;
        if array[0] != ADDRESS_VERSION && array[0] != ADDRESS_VERSION_HYBRID {
            return Err(PrimitivesError::InvalidAddressPayload);
        }
        let address = Address(array);
        if address.encode(network)? != s {
            return Err(PrimitivesError::InvalidBech32);
        }
        Ok(address)
    }

    /// Raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; ADDRESS_LEN] {
        &self.0
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address(")?;
        for b in &self.0 {
            write!(f, "{b:02x}")?;
        }
        write!(f, ")")
    }
}

/// Protocol account names (§6.3).
pub mod protocol_accounts {
    /// The founder's Development Fund (5% of every subsidy): the public operations account, which
    /// receives 60% of each credit with the normal 720-block maturity (brief C.1, ADR 0087).
    pub const DEV_FUND: &str = "DEV_FUND";
    /// The vesting part of the founder's share (40% of each Development Fund credit), unlocked
    /// linearly over 262,800 blocks from the block that earned it and spendable earlier only in
    /// `SponsorTable` transactions (brief C.2, C.3, ADR 0087). Same 2-of-3 founder policy as
    /// `DEV_FUND`. Not one of the four accounts of §6.3.
    pub const DEV_FUND_VESTING: &str = "DEV_FUND_VESTING";
    /// Holds the non-burned half of sponsorships until released to round pools.
    pub const SPONSORSHIP_POOL: &str = "SPONSORSHIP_POOL";
    /// Burn sink: no key, balance only grows.
    pub const BURN: &str = "BURN";
    /// All protocol accounts.
    pub const ALL: [&str; 3] = [DEV_FUND, SPONSORSHIP_POOL, BURN];
    /// The Table Council: the founder's 2-of-3 multisig that signs registry, committee and
    /// sealing-epoch transactions (§6.16, ADR 0013). Not one of the four accounts of §6.3.
    pub const TABLE_COUNCIL: &str = "TABLE_COUNCIL";
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn known_key_round_trips_on_every_network() {
        let addr = Address::from_ed25519_public_key(&[7u8; 32]);
        assert_eq!(addr.0[0], 0);
        for net in Network::ALL {
            let s = addr.encode(net).unwrap();
            assert!(s.starts_with(&alloc::format!("{}1q", net.hrp())), "{s}");
            assert_eq!(Address::decode(&s, net).unwrap(), addr);
        }
    }

    #[test]
    fn wrong_network_is_rejected() {
        let addr = Address::from_ed25519_public_key(&[1u8; 32]);
        let s = addr.encode(Network::Testnet).unwrap();
        assert_eq!(Address::decode(&s, Network::Mainnet), Err(PrimitivesError::WrongNetwork));
    }

    #[test]
    fn corrupted_checksum_is_rejected() {
        let addr = Address::from_ed25519_public_key(&[2u8; 32]);
        let mut s = addr.encode(Network::Mainnet).unwrap();
        let last = s.pop().unwrap();
        s.push(if last == 'q' { 'p' } else { 'q' });
        assert!(Address::decode(&s, Network::Mainnet).is_err());
    }

    #[test]
    fn bech32_non_m_checksum_is_rejected() {
        let addr = Address::from_ed25519_public_key(&[3u8; 32]);
        let hrp = Hrp::parse("swnm").unwrap();
        let legacy = bech32::encode_lower::<bech32::Bech32>(hrp, &addr.0).unwrap();
        assert!(Address::decode(&legacy, Network::Mainnet).is_err());
    }

    /// Review 2026-12-19, L-3: the 21 bytes are 34 symbols with two padding bits; only the zero padding is an address.
    #[test]
    fn non_zero_padding_bits_are_rejected() {
        use bech32::primitives::iter::{ByteIterExt, Fe32IterExt};
        use bech32::{Bech32m, Fe32};
        let addr = Address::from_ed25519_public_key(&[7u8; 32]);
        let canonical = addr.encode(Network::Mainnet).unwrap();
        let hrp = Hrp::parse("swnm").unwrap();
        let symbols: alloc::vec::Vec<Fe32> = addr.0.iter().copied().bytes_to_fes().collect();
        let last = symbols.len() - 1;
        for padding in 0u8..4 {
            let mut v = symbols.clone();
            v[last] = Fe32::try_from(v[last].to_u8() | padding).unwrap();
            let text: alloc::string::String = v.into_iter().with_checksum::<Bech32m>(&hrp).chars().collect();
            // A valid Bech32m string either way; only the zero padding is the canonical one.
            assert!(CheckedHrpstring::new::<Bech32m>(&text).is_ok(), "pad {padding}");
            assert_eq!(Address::decode(&text, Network::Mainnet).is_ok(), text == canonical, "pad {padding}: {text}");
        }
    }

    #[test]
    fn upper_and_mixed_case_spellings_are_rejected() {
        let addr = Address::from_auth_key(&hybrid_key(7, 9));
        for net in Network::ALL {
            let s = addr.encode(net).unwrap();
            assert!(Address::decode(&s.to_uppercase(), net).is_err(), "upper case");
            let mut mixed = s.clone();
            mixed.replace_range(..1, &s[..1].to_uppercase());
            assert!(Address::decode(&mixed, net).is_err(), "mixed case");
            assert_eq!(Address::decode(&s, net).unwrap(), addr);
        }
    }

    #[test]
    fn protocol_accounts_are_distinct() {
        let addrs: Vec<Address> = protocol_accounts::ALL.iter().map(|n| Address::protocol_account(n)).collect();
        for (i, a) in addrs.iter().enumerate() {
            for b in addrs.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn borsh_encoding_is_the_raw_21_bytes() {
        let addr = Address::from_ed25519_public_key(&[9u8; 32]);
        let bytes = crate::hash::encode(&addr).unwrap();
        assert_eq!(bytes.as_slice(), addr.0.as_slice());
    }

    fn hybrid_key(e: u8, m: u8) -> AuthKey {
        AuthKey::Hybrid { ed25519: [e; 32], ml_dsa_65: alloc::boxed::Box::new([m; 1952]) }
    }

    #[test]
    fn hybrid_address_is_version_one_and_round_trips() {
        let addr = Address::from_auth_key(&hybrid_key(7, 9));
        assert_eq!(addr.0[0], 0x01);
        for net in Network::ALL {
            let s = addr.encode(net).unwrap();
            assert_eq!(Address::decode(&s, net).unwrap(), addr);
        }
        // Another version byte is still refused.
        let mut other = addr;
        other.0[0] = 0x02;
        let s = other.encode(Network::Devnet).unwrap();
        assert_eq!(Address::decode(&s, Network::Devnet), Err(PrimitivesError::InvalidAddressPayload));
    }

    /// Shared with the Python specification executor (`spec-exec/tests/test_primitives.py`).
    #[test]
    fn hybrid_address_known_vector() {
        let addr = Address::from_auth_key(&hybrid_key(7, 9));
        let hex = hex::encode(addr.0);
        assert_eq!(hex, "01dcc19f3eb74d84b491dc77bc81aca2c49cd9d77f");
    }

    #[test]
    fn hybrid_address_commits_to_both_halves_and_differs_from_the_ed25519_one() {
        let base = Address::from_auth_key(&hybrid_key(7, 9));
        assert_ne!(base, Address::from_auth_key(&hybrid_key(8, 9)), "another Ed25519 half");
        assert_ne!(base, Address::from_auth_key(&hybrid_key(7, 10)), "another ML-DSA half");
        assert_ne!(base, Address::from_auth_key(&AuthKey::Ed25519([7; 32])), "the bare Ed25519 key");
        assert_eq!(Address::from_auth_key(&AuthKey::Ed25519([7; 32])), Address::from_ed25519_public_key(&[7; 32]));
    }

    #[test]
    fn key_and_signature_encodings_have_the_sizes_of_the_design() {
        use crate::transaction::{AuthSig, KeySignature};
        assert_eq!(crate::hash::encode(&AuthKey::Ed25519([1; 32])).unwrap().len(), 33);
        assert_eq!(crate::hash::encode(&hybrid_key(1, 2)).unwrap().len(), 1 + 32 + 1952);
        assert_eq!(crate::hash::encode(&AuthSig::Ed25519([0; 64])).unwrap().len(), 65);
        let hybrid_sig = AuthSig::Hybrid { ed25519: [0; 64], ml_dsa_65: alloc::boxed::Box::new([0; 3309]) };
        assert_eq!(crate::hash::encode(&hybrid_sig).unwrap().len(), 1 + 64 + 3309);
        let record = KeySignature { key_index: 0, key: hybrid_key(1, 2), signature: hybrid_sig };
        assert_eq!(crate::hash::encode(&record).unwrap().len(), 5_360);
        assert_eq!(crate::hash::encode(&KeySignature::ed25519(0, [1; 32], [2; 64])).unwrap().len(), 99);
    }

    #[test]
    fn unknown_scheme_tags_and_wrong_lengths_fail_to_decode() {
        use crate::transaction::AuthSig;
        use borsh::BorshDeserialize;
        let mut bytes = crate::hash::encode(&AuthKey::Ed25519([1; 32])).unwrap();
        assert_eq!(AuthKey::try_from_slice(&bytes).unwrap(), AuthKey::Ed25519([1; 32]));
        for tag in 2..=255u8 {
            bytes[0] = tag;
            assert!(AuthKey::try_from_slice(&bytes).is_err(), "key tag {tag}");
        }
        let mut sig = crate::hash::encode(&AuthSig::Ed25519([3; 64])).unwrap();
        for tag in 2..=255u8 {
            sig[0] = tag;
            assert!(AuthSig::try_from_slice(&sig).is_err(), "signature tag {tag}");
        }
        // A hybrid key cut short, or with trailing bytes, does not decode.
        let hybrid = crate::hash::encode(&hybrid_key(1, 2)).unwrap();
        assert!(AuthKey::try_from_slice(&hybrid[..hybrid.len() - 1]).is_err());
        let mut longer = hybrid.clone();
        longer.push(0);
        assert!(AuthKey::try_from_slice(&longer).is_err());
        assert_eq!(AuthKey::try_from_slice(&hybrid).unwrap(), hybrid_key(1, 2));
    }

    proptest! {
        #[test]
        fn any_key_round_trips(key in any::<[u8; 32]>()) {
            let addr = Address::from_ed25519_public_key(&key);
            let s = addr.encode(Network::Devnet).unwrap();
            prop_assert_eq!(Address::decode(&s, Network::Devnet).unwrap(), addr);
            prop_assert!(Address::decode(&s.to_uppercase(), Network::Devnet).is_err());
        }
    }
}
