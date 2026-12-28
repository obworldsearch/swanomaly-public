//! Every address the chain has shown, with its balance (explorer Wallets page).
//!
//! The names, the block that first showed each one and the roles come from the scan of [`crate::network_history`], so the
//! list and the count agree. The balances are the node's own answers at its tip, one read per address, kept for
//! [`BALANCE_TTL`]: a busy page asks the node at most once per address in that time. An address is a payout or account
//! string a block or a transaction named: one person can use several, so this is not a list of people.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::network_history::{self, Named, Names};
use crate::{Api, ApiError, NodeApi, Reply};

/// How long a balance is kept before the node is asked again.
const BALANCE_TTL: Duration = Duration::from_secs(30);
/// Addresses of a page when the request does not say, and at most.
const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 500;
/// Balances asked of the node at the same time by one request.
const AT_ONCE: usize = 8;
/// Balances kept; past this the old ones are dropped.
const KEPT: usize = 20_000;

/// Balance and spendable part, cygnets.
type Balance = (u64, u64);

/// The balances read lately.
#[derive(Default)]
pub(crate) struct Balances {
    kept: Mutex<HashMap<Arc<str>, (Instant, Balance)>>,
}

impl Balances {
    fn fresh(&self, address: &str) -> Option<Balance> {
        let kept = self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.get(address).filter(|(at, _)| at.elapsed() < BALANCE_TTL).map(|(_, b)| *b)
    }

    fn keep(&self, address: Arc<str>, balance: Balance) {
        let mut kept = self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if kept.len() >= KEPT {
            kept.retain(|_, (at, _)| at.elapsed() < BALANCE_TTL);
            if kept.len() >= KEPT {
                kept.clear();
            }
        }
        kept.insert(address, (Instant::now(), balance));
    }

    /// The balances of `names`, in their order. `None` where the node gave no answer: never a zero in its place.
    async fn read(&self, node: &Arc<dyn NodeApi>, names: &[Named]) -> Vec<Option<Balance>> {
        let mut found: Vec<Option<Balance>> = names.iter().map(|n| self.fresh(&n.address)).collect();
        let missing: Vec<usize> = (0..names.len()).filter(|&i| found[i].is_none()).collect();
        for some in missing.chunks(AT_ONCE) {
            let mut asked = tokio::task::JoinSet::new();
            for &i in some {
                let (node, address) = (Arc::clone(node), Arc::clone(&names[i].address));
                asked.spawn(async move { (i, node.account(&address).await.ok().map(|a| (a.balance, a.spendable))) });
            }
            while let Some(answer) = asked.join_next().await {
                if let Ok((i, Some(balance))) = answer {
                    self.keep(Arc::clone(&names[i].address), balance);
                    found[i] = Some(balance);
                }
            }
        }
        found
    }
}

/// One address of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedAddress {
    /// The address.
    pub address: String,
    /// Balance at the node's tip, cygnets; null when the node did not answer for it.
    pub balance: Option<u64>,
    /// Spendable now, cygnets; null when the node did not answer for it.
    pub spendable: Option<u64>,
    /// The block that first named it.
    pub first_height: u64,
    /// What it has done so far: `miner`, `share_holder`, `sender`, `recipient`.
    pub roles: Vec<&'static str>,
}

/// A page of the addresses the chain has shown, in the order they appeared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressPage {
    /// Last block the list includes.
    pub height: u64,
    /// True when the list reaches the tip of the store. Otherwise it is exact through `height` only.
    pub complete: bool,
    /// Addresses in the whole list.
    pub total: u32,
    /// Position of the first address of this page.
    pub offset: u32,
    /// The addresses.
    pub addresses: Vec<ListedAddress>,
}

#[derive(Deserialize)]
pub(crate) struct PageQuery {
    offset: Option<u32>,
    limit: Option<u32>,
}

/// `GET /v1/addresses`: every address the chain has shown, oldest first, with its balance.
pub(crate) async fn addresses(State(api): State<Arc<Api>>, Query(q): Query<PageQuery>) -> Reply<AddressPage> {
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.map_or(DEFAULT_LIMIT, |l| usize::try_from(l).unwrap_or(MAX_LIMIT)).clamp(1, MAX_LIMIT);
    let from = usize::try_from(offset).unwrap_or(usize::MAX);
    let Names { height, complete, total, list: names } = network_history::names(&api, from, limit).await?;
    let balances = api.balances.read(&api.node, &names).await;
    if !names.is_empty() && balances.iter().all(Option::is_none) {
        return Err(ApiError::internal("the node gave no balance"));
    }
    let addresses = names
        .into_iter()
        .zip(balances)
        .map(|(n, b)| ListedAddress {
            address: n.address.to_string(),
            balance: b.map(|b| b.0),
            spendable: b.map(|b| b.1),
            first_height: n.first_height,
            roles: n.roles,
        })
        .collect();
    Ok(axum::Json(AddressPage { height, complete, total, offset, addresses }))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::{AccountView, TableView};

    /// A node whose balance is the length of the address, that refuses "bad" and counts the questions.
    struct Counting(AtomicU32);

    #[tonic::async_trait]
    impl NodeApi for Counting {
        async fn account(&self, address: &str) -> Result<AccountView, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if address == "bad" {
                return Err("no such account".into());
            }
            let balance = u64::try_from(address.len()).unwrap();
            Ok(AccountView {
                address: address.into(),
                balance,
                spendable: balance - 1,
                nonce: 0,
                multisig: false,
                policy: None,
            })
        }
        async fn send(&self, _: Vec<u8>) -> Result<String, String> {
            Err("unused".into())
        }
        async fn tables(&self) -> Result<Vec<TableView>, String> {
            Err("unused".into())
        }
    }

    fn named(address: &str) -> Named {
        Named { address: address.into(), first_height: 1, roles: vec!["miner"] }
    }

    #[tokio::test]
    async fn balances_keep_their_order_and_a_refusal_is_not_a_zero() {
        let counting = Arc::new(Counting(AtomicU32::new(0)));
        let node: Arc<dyn NodeApi> = counting.clone();
        let mut names: Vec<Named> = (1..=20).map(|n| named(&"a".repeat(n))).collect();
        names.insert(3, named("bad"));
        let balances = Balances::default();
        let got = balances.read(&node, &names).await;
        assert_eq!(got.len(), 21);
        assert_eq!(got[0], Some((1, 0)));
        assert_eq!(got[3], None);
        assert_eq!(got[20], Some((20, 19)));
        assert_eq!(counting.0.load(Ordering::SeqCst), 21);
        // Asked again at once: only the address that had no answer goes back to the node.
        assert_eq!(balances.read(&node, &names).await, got);
        assert_eq!(counting.0.load(Ordering::SeqCst), 22);
    }
}
