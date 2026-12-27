//! Work stream bodies sent once (§12.2). A node sends a template on every tip, every 30 s and when late shares of the closed round
//! arrive (at most every 5 s); the body (transactions up to 2 MB, paid shares) is most of it and often what was sent last time. A miner that
//! sets `short_body` on its request is sent only what the stream has not sent yet: the transactions it does not hold, the ids of all of
//! them in order, and each list only when it changed. The miner rebuilds the body and checks it against the roots of the template, so a
//! wrong rebuild is never mined. Both fields are additive: a node that does not know them sends full bodies, and so does this node to a
//! miner that does not ask.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use swanomaly_primitives::block::{ShareLeaf, Template, share_root, tx_root};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::transaction::SignedTransaction;

use crate::TemplateInfo;
use crate::grpc::pb;

/// Bytes of a transaction id that name it on a work stream.
const ID_LEN: usize = 8;

type ShortId = [u8; ID_LEN];

fn short_id(tx: &SignedTransaction) -> ShortId {
    let id = tx.tx.id().unwrap_or_default();
    let mut s = [0u8; ID_LEN];
    s.copy_from_slice(&id[..ID_LEN]);
    s
}

/// The ids of the last list seen, shared by the streams of a node: they all send the same transactions, and hashing each of them
/// once per stream would cost more than the bytes it saves.
#[derive(Debug, Default, Clone)]
pub struct IdCache(Arc<Mutex<LastIds>>);

/// A transaction root and the ids of its list.
type LastIds = Option<(Hash, Arc<[ShortId]>)>;

impl IdCache {
    fn ids(&self, root: Hash, transactions: &[SignedTransaction]) -> Arc<[ShortId]> {
        let cached =
            self.0.lock().ok().and_then(|c| c.as_ref().filter(|(r, _)| *r == root).map(|(_, ids)| Arc::clone(ids)));
        cached.unwrap_or_else(|| {
            let ids: Arc<[ShortId]> = transactions.iter().map(short_id).collect();
            if let Ok(mut c) = self.0.lock() {
                *c = Some((root, Arc::clone(&ids)));
            }
            ids
        })
    }
}

/// Node side: what one work stream was last sent.
#[derive(Debug, Default)]
pub struct Sent(Option<SentBody>);

#[derive(Debug)]
struct SentBody {
    tx_root: Hash,
    share_root: Hash,
    ids: Arc<[ShortId]>,
}

impl Sent {
    /// Shortens `reply`, the full reply for `info`, to what this stream does not hold yet. The first reply of a stream stays full.
    ///
    /// # Errors
    /// The transactions cannot be encoded.
    pub fn shorten(
        &mut self,
        mut reply: pb::TemplateReply,
        info: &TemplateInfo,
        cache: &IdCache,
    ) -> Result<pb::TemplateReply, borsh::io::Error> {
        let (txs, shares) = (info.template.tx_root, info.template.share_root);
        let Some(last) = &self.0 else {
            self.0 = Some(SentBody { tx_root: txs, share_root: shares, ids: cache.ids(txs, &info.transactions) });
            return Ok(reply);
        };
        reply.delta = true;
        reply.same_share_payouts = last.share_root == shares;
        if reply.same_share_payouts {
            reply.share_payouts.clear();
        }
        reply.same_transactions = last.tx_root == txs;
        let ids = if reply.same_transactions {
            reply.transactions.clear();
            Arc::clone(&last.ids)
        } else {
            let ids = cache.ids(txs, &info.transactions);
            let held: BTreeSet<&ShortId> = last.ids.iter().collect();
            let new: Vec<&SignedTransaction> =
                info.transactions.iter().zip(ids.iter()).filter(|(_, id)| !held.contains(id)).map(|(t, _)| t).collect();
            reply.transactions = borsh::to_vec(&new)?;
            reply.transaction_ids = ids.concat();
            ids
        };
        self.0 = Some(SentBody { tx_root: txs, share_root: shares, ids });
        Ok(reply)
    }
}

/// Why a shortened body could not be rebuilt. The miner then opens a new stream, whose first template is full.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BodyError {
    /// A list did not decode.
    #[error("the {0} do not decode")]
    Decode(&'static str),
    /// A shortened body before any full one.
    #[error("a shortened template arrived before a full one")]
    NoBase,
    /// An id that names no transaction held or sent.
    #[error("a transaction named by the template was never sent")]
    Missing,
    /// The rebuilt list is not the one the template commits to.
    #[error("the rebuilt {0} do not match the template")]
    Mismatch(&'static str),
}

/// Miner side: the body of the last template of one work stream.
#[derive(Debug, Default)]
pub struct Held(Option<(Vec<SignedTransaction>, Vec<ShareLeaf>)>);

fn decode<T: borsh::BorshDeserialize>(bytes: &[u8], what: &'static str) -> Result<Vec<T>, BodyError> {
    borsh::from_slice(bytes).map_err(|_| BodyError::Decode(what))
}

impl Held {
    /// The body of `reply`, whose template is `template`: decoded as it is when full, rebuilt and checked against the roots when
    /// shortened.
    ///
    /// # Errors
    /// The reply does not decode, or a shortened one does not rebuild to the lists the template commits to.
    pub fn body(
        &mut self,
        reply: &pb::TemplateReply,
        template: &Template,
    ) -> Result<(Vec<SignedTransaction>, Vec<ShareLeaf>), BodyError> {
        let body = if reply.delta {
            let (held_txs, held_shares) = self.0.take().ok_or(BodyError::NoBase)?;
            let shares =
                if reply.same_share_payouts { held_shares } else { decode(&reply.share_payouts, "share payouts")? };
            let txs = if reply.same_transactions {
                held_txs
            } else {
                rebuild(held_txs, &reply.transaction_ids, decode(&reply.transactions, "transactions")?)?
            };
            if tx_root(&txs).ok() != Some(template.tx_root) {
                return Err(BodyError::Mismatch("transactions"));
            }
            if share_root(&shares).ok() != Some(template.share_root) {
                return Err(BodyError::Mismatch("share payouts"));
            }
            (txs, shares)
        } else {
            (decode(&reply.transactions, "transactions")?, decode(&reply.share_payouts, "share payouts")?)
        };
        self.0 = Some(body.clone());
        Ok(body)
    }
}

/// The list named by `ids`, out of the transactions held and those just sent.
fn rebuild(
    held: Vec<SignedTransaction>,
    ids: &[u8],
    new: Vec<SignedTransaction>,
) -> Result<Vec<SignedTransaction>, BodyError> {
    let (ids, rest) = ids.as_chunks::<ID_LEN>();
    if !rest.is_empty() {
        return Err(BodyError::Decode("transaction ids"));
    }
    let mut by_id: BTreeMap<ShortId, SignedTransaction> =
        held.into_iter().chain(new).map(|t| (short_id(&t), t)).collect();
    ids.iter().map(|id| by_id.remove(id).ok_or(BodyError::Missing)).collect()
}

#[cfg(test)]
mod tests {
    use prost::Message as _;
    use swanomaly_primitives::Address;
    use swanomaly_primitives::transaction::{AuthKey, AuthSig, KeySignature, Transaction, TxKind};

    use super::*;

    fn tx(n: u64) -> SignedTransaction {
        let kind = TxKind::Transfer { to: Address([2; 21]), amount: 1, memo: Vec::new() };
        let signature =
            KeySignature { key_index: 0, key: AuthKey::Ed25519([3; 32]), signature: AuthSig::Ed25519([4; 64]) };
        SignedTransaction {
            tx: Transaction { chain_id: 3, sender: Address([1; 21]), nonce: n, fee: 1_000, kind },
            signatures: vec![signature],
        }
    }

    fn leaf(n: u8, template: &Template) -> ShareLeaf {
        ShareLeaf { template: template.clone(), nonce: [n; 32], trace_digest: [n; 32], ticket: [n; 32] }
    }

    /// The reply of a node for these lists, as the service builds it before shortening.
    fn info(transactions: Vec<SignedTransaction>, shares: u8) -> (TemplateInfo, pb::TemplateReply) {
        let mut template = Template {
            version: 1,
            chain_id: 3,
            height: 7,
            prev_hash: [9; 32],
            timestamp: 1,
            table_id: 1,
            table_version: 1,
            difficulty_bits: 1,
            rarity_bits: 1,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: Address([5; 21]),
        };
        let share_payouts: Vec<ShareLeaf> = (0..shares).map(|n| leaf(n, &template)).collect();
        template.tx_root = tx_root(&transactions).unwrap();
        template.share_root = share_root(&share_payouts).unwrap();
        let reply = pb::TemplateReply {
            template: borsh::to_vec(&template).unwrap(),
            transactions: borsh::to_vec(&transactions).unwrap(),
            share_payouts: borsh::to_vec(&share_payouts).unwrap(),
            ..Default::default()
        };
        (TemplateInfo { template, transactions, share_payouts, hash_bits: 0 }, reply)
    }

    /// Sends the lists over the stream and rebuilds them on the other side; returns what was sent.
    fn pass(
        sent: &mut Sent,
        held: &mut Held,
        cache: &IdCache,
        transactions: Vec<SignedTransaction>,
        shares: u8,
    ) -> pb::TemplateReply {
        let (info, full) = info(transactions, shares);
        let reply = sent.shorten(full, &info, cache).unwrap();
        let (txs, leaves) = held.body(&reply, &info.template).unwrap();
        assert_eq!((txs, leaves), (info.transactions, info.share_payouts));
        reply
    }

    #[test]
    fn each_transaction_is_sent_once_and_the_miner_rebuilds_the_same_body() {
        let (mut sent, mut held, cache) = (Sent::default(), Held::default(), IdCache::default());
        let first = pass(&mut sent, &mut held, &cache, vec![tx(1), tx(2), tx(3)], 2);
        assert!(!first.delta && !first.transactions.is_empty(), "the first template of a stream is full");

        let same = pass(&mut sent, &mut held, &cache, vec![tx(1), tx(2), tx(3)], 2);
        assert!(same.delta && same.same_transactions && same.same_share_payouts);
        assert!(same.transactions.is_empty() && same.transaction_ids.is_empty() && same.share_payouts.is_empty());

        // One left, one new, another order: only the new one travels, the ids give the order.
        let changed = pass(&mut sent, &mut held, &cache, vec![tx(4), tx(1), tx(3)], 3);
        assert_eq!(borsh::from_slice::<Vec<SignedTransaction>>(&changed.transactions).unwrap(), vec![tx(4)]);
        assert_eq!(changed.transaction_ids.len(), 3 * ID_LEN);
        assert!(!changed.same_transactions && !changed.same_share_payouts);

        let emptied = pass(&mut sent, &mut held, &cache, Vec::new(), 0);
        assert!(emptied.transaction_ids.is_empty() && !emptied.same_transactions);
    }

    #[test]
    fn a_body_that_does_not_rebuild_is_an_error_and_never_a_wrong_block() {
        let (mut sent, cache) = (Sent::default(), IdCache::default());
        let (a, full_a) = info(vec![tx(1), tx(2)], 0);
        let first = sent.shorten(full_a, &a, &cache).unwrap();
        let (b, full_b) = info(vec![tx(2), tx(3)], 0);
        let second = sent.shorten(full_b, &b, &cache).unwrap();

        assert_eq!(Held::default().body(&second, &b.template), Err(BodyError::NoBase));
        let after_first = || {
            let mut held = Held::default();
            held.body(&first, &a.template).unwrap();
            held
        };
        let mut missing = second.clone();
        missing.transactions = borsh::to_vec(&Vec::<SignedTransaction>::new()).unwrap();
        assert_eq!(after_first().body(&missing, &b.template), Err(BodyError::Missing));
        let mut swapped = second.clone();
        swapped.transaction_ids.rotate_left(ID_LEN);
        assert_eq!(after_first().body(&swapped, &b.template), Err(BodyError::Mismatch("transactions")));
        let mut cut = second.clone();
        cut.transaction_ids.pop();
        assert_eq!(after_first().body(&cut, &b.template), Err(BodyError::Decode("transaction ids")));
    }

    /// Bytes of one template on the stream, before (the full reply) and after. `cargo test -p swanomaly-rpc -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_template_bytes() {
        println!("transactions,full_reply,unchanged,345_new_in_the_list,new_tip_all_new");
        for count in [0u64, 4_000, 8_259] {
            let (mut sent, mut held, cache) = (Sent::default(), Held::default(), IdCache::default());
            let base: Vec<_> = (0..count).map(tx).collect();
            let full = pass(&mut sent, &mut held, &cache, base.clone(), 32).encoded_len();
            let unchanged = pass(&mut sent, &mut held, &cache, base.clone(), 32).encoded_len();
            // About five seconds of transactions at the rate that fills a block; a full block keeps its size.
            let new = if count == 0 { 0 } else { 345 };
            let grown: Vec<_> = (new..count + new).map(tx).collect();
            let five_seconds = pass(&mut sent, &mut held, &cache, grown, 32).encoded_len();
            let next: Vec<_> = (1_000_000..1_000_000 + count).map(tx).collect();
            let tip = pass(&mut sent, &mut held, &cache, next, 32).encoded_len();
            println!("{count},{full},{unchanged},{five_seconds},{tip}");
        }
    }
}
