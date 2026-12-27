//! What a visitor needs to re-check a block without trusting the explorer's rendering (ADR 0106 §3, ADR 0139): the header bytes, with the
//! trace digest and the nonce of the winning attempt in the clear, the paid share leaves (each one self-contained: template, nonce, trace
//! digest, ticket) and the reward breakdown. Nothing is hidden: anyone can replay the winning attempt and every paid share with the table's
//! reference simulator and compare the trace digest.

use serde::Serialize;

use swanomaly_consensus::emission::{allocate, founder_shares, mined_through_on, subsidy_on};
use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::encode;

use crate::default_params;

/// Where the block's subsidy and fees go, in cygnets (§6.12, ADR 0087, ADR 0099).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BreakdownView {
    /// Block subsidy.
    pub subsidy: u64,
    /// Fees of the block's transactions.
    pub fees: u64,
    /// Block winner.
    pub winner: u64,
    /// Round share pool, paid to this round's shares in the next block.
    pub round_pool: u64,
    /// Development Fund operations account (rounding remainders included).
    pub founder_operations: u64,
    /// Development Fund vesting account.
    pub founder_vesting: u64,
    /// Burned fees.
    pub fee_burn: u64,
}

/// One block's re-checkable data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProofView {
    /// Height.
    pub height: u64,
    /// Chain id.
    pub chain_id: u32,
    /// Block hash as the server computes it, hex.
    pub hash: String,
    /// Borsh header, hex. The template is this without its last 64 bytes (trace digest and nonce).
    pub header: String,
    /// Borsh `ShareLeaf` list paid by this block, hex, in order.
    pub share_leaves: Vec<String>,
    /// Trace digest of the winning attempt, hex: replaying (template, nonce) gives it again. Empty for the genesis block.
    pub trace_digest: Option<String>,
    /// Nonce of the winning attempt, hex. Empty for the genesis block.
    pub nonce: Option<String>,
    /// Reward breakdown.
    pub rewards: BreakdownView,
}

/// Builds the view of one block.
pub fn proof_view(block: &Block) -> Result<ProofView, String> {
    let h = &block.header;
    let bad = |_| "block does not encode".to_string();
    let fees = block.body.transactions.iter().fold(0u64, |a, t| a.saturating_add(t.tx.fee));
    // Genesis creates no subsidy (ADR 0005) and carries no attempt.
    let subsidy =
        if h.height == 0 { 0 } else { subsidy_on(h.chain_id, h.height, mined_through_on(h.chain_id, h.height - 1)) };
    let params = default_params(h.chain_id);
    let a = allocate(&params, h.height, subsidy, fees);
    let (founder_operations, founder_vesting) = founder_shares(&params, &a);
    let attempt = (h.height > 0).then(|| (hex::encode(h.trace_digest), hex::encode(h.nonce)));
    let share_leaves = block
        .body
        .share_payouts
        .iter()
        .map(|leaf| encode(leaf).map(hex::encode))
        .collect::<Result<Vec<_>, _>>()
        .map_err(bad)?;
    Ok(ProofView {
        height: h.height,
        chain_id: h.chain_id,
        hash: hex::encode(h.hash().map_err(bad)?),
        header: hex::encode(encode(h).map_err(bad)?),
        share_leaves,
        trace_digest: attempt.as_ref().map(|a| a.0.clone()),
        nonce: attempt.map(|a| a.1),
        rewards: BreakdownView {
            subsidy,
            fees,
            winner: a.winner,
            round_pool: a.round_pool,
            founder_operations,
            founder_vesting,
            fee_burn: a.fee_burn,
        },
    })
}

#[cfg(test)]
mod tests {
    use swanomaly_consensus::lottery::{ticket, ticket_wins_block};
    use swanomaly_primitives::Address;
    use swanomaly_primitives::block::{BlockBody, BlockHeader, ShareLeaf, Template, share_root};

    use super::*;

    /// Read by `apps/explorer/test/verify.test.ts`: the browser checks must accept exactly what the chain's own code builds, paid shares included.
    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/explorer/test/fixtures/share-proof.json");
    const CHAIN: u32 = 3;

    fn template(miner: u8) -> Template {
        Template {
            version: 1,
            chain_id: CHAIN,
            height: 7,
            prev_hash: [0x11; 32],
            timestamp: 1_799_999_880,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 12 * 65_536,
            rarity_bits: 8 * 65_536,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0x21; 32],
            miner: Address([miner; 21]),
        }
    }

    fn fixture() -> serde_json::Value {
        // Three leaves: the Merkle tree has an inner node and a promoted leaf. The attempts are not replayed here (the fixture checks the
        // view and the browser's hashing, not a table simulator): the digests are stand-ins.
        let leaves: Vec<ShareLeaf> = (1u8..=3)
            .map(|i| {
                let template = template(i);
                let template_hash = template.hash().unwrap();
                ShareLeaf {
                    template,
                    nonce: [i + 40; 32],
                    trace_digest: [i + 10; 32],
                    ticket: ticket(&[i + 10; 32], &template_hash),
                }
            })
            .collect();
        let mut header = BlockHeader {
            version: 1,
            chain_id: CHAIN,
            height: 7,
            prev_hash: [0x11; 32],
            timestamp: 1_800_000_000,
            table_id: 1011,
            table_version: 1,
            // Four hash bits and a fraction, so that the cubic approximation of the target is used.
            difficulty_bits: 12 * 65_536 + 12_345,
            rarity_bits: 8 * 65_536,
            flags: 0,
            tx_root: [0; 32],
            share_root: share_root(&leaves).unwrap(),
            state_root: [0x22; 32],
            miner: Address([9; 21]),
            trace_digest: [0; 32],
            nonce: [0; 32],
        };
        let template_hash = header.template().hash().unwrap();
        let mut attempt = 0u64;
        loop {
            header.trace_digest[..8].copy_from_slice(&attempt.to_le_bytes());
            let t = ticket(&header.trace_digest, &template_hash);
            if ticket_wins_block(&t, header.difficulty_bits, header.rarity_bits) {
                break;
            }
            attempt += 1;
        }
        header.nonce = [0x5A; 32];
        let block = Block { header, body: BlockBody { transactions: Vec::new(), share_payouts: leaves } };
        serde_json::json!({ "proof": proof_view(&block).unwrap() })
    }

    #[test]
    fn the_browser_fixture_is_what_the_chain_code_builds() {
        let built = fixture();
        if std::env::var_os("SWANOMALY_WRITE_FIXTURES").is_some() {
            std::fs::write(FIXTURE, format!("{}\n", serde_json::to_string_pretty(&built).unwrap())).unwrap();
        }
        let committed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(FIXTURE).unwrap()).unwrap();
        assert_eq!(built, committed, "run with SWANOMALY_WRITE_FIXTURES=1 after a deliberate change");
    }

    #[test]
    fn the_attempt_is_served_in_the_clear() {
        let served = fixture();
        assert_eq!(served["proof"]["nonce"], hex::encode([0x5A; 32]));
        assert_eq!(served["proof"]["share_leaves"].as_array().unwrap().len(), 3);
        assert!(served["proof"]["rewards"]["subsidy"].as_u64().is_some());
    }
}
