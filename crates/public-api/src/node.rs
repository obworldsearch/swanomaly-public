//! The node behind the API: account reads and transaction broadcast over its gRPC.

use swanomaly_rpc::grpc::pb;

use crate::{AccountView, NodeApi, NodeNetwork, PolicyView, TableView};

/// A node reached over gRPC.
pub struct GrpcNode {
    client: pb::node_client::NodeClient<tonic::transport::Channel>,
}

impl GrpcNode {
    /// Connects lazily.
    pub fn new(url: &str) -> anyhow::Result<GrpcNode> {
        let channel = tonic::transport::Endpoint::from_shared(url.to_string())?.connect_lazy();
        Ok(GrpcNode { client: pb::node_client::NodeClient::new(channel) })
    }
}

#[tonic::async_trait]
impl NodeApi for GrpcNode {
    async fn account(&self, address: &str) -> Result<AccountView, String> {
        let a = self
            .client
            .clone()
            .get_account(pb::AccountRequest { address: address.to_string() })
            .await
            .map_err(|s| s.message().to_string())?
            .into_inner();
        Ok(AccountView {
            address: a.address,
            balance: a.balance,
            spendable: a.spendable,
            nonce: a.nonce,
            multisig: a.multisig,
            policy: if a.multisig_policy.is_empty() {
                None
            } else {
                Some(PolicyView::of(
                    &borsh::from_slice::<swanomaly_primitives::transaction::MultisigPolicy>(&a.multisig_policy)
                        .map_err(|_| "the node sent a policy that does not decode".to_string())?,
                ))
            },
        })
    }

    async fn send(&self, raw: Vec<u8>) -> Result<String, String> {
        let r =
            self.client.clone().send_transaction(pb::RawRequest { raw }).await.map_err(|s| s.message().to_string())?;
        Ok(hex::encode(r.into_inner().id))
    }

    async fn tables(&self) -> Result<Vec<TableView>, String> {
        let r = self.client.clone().get_table_registry(pb::Empty {}).await.map_err(|s| s.message().to_string())?;
        Ok(r.into_inner()
            .tables
            .into_iter()
            .map(|t| TableView {
                table_id: t.table_id,
                code: t.code,
                name: t.name,
                family: t.family,
                version: t.version,
                status: t.status,
                cost_class: t.cost_class,
                weight: t.base_weight,
                sponsored_weight: t.sponsored_weight,
                sigil: t.sigil,
                activation_height: t.activation_height,
            })
            .collect())
    }

    async fn sponsorships(&self) -> Result<Vec<crate::SponsorshipView>, String> {
        let r = self.client.clone().get_table_registry(pb::Empty {}).await.map_err(|s| s.message().to_string())?;
        Ok(r.into_inner()
            .sponsorships
            .into_iter()
            .map(|s| crate::SponsorshipView {
                id: hex::encode(s.id),
                table_id: s.table_id,
                weight: s.weight,
                start_height: s.start_height,
                end_height: s.end_height,
                pool_remaining: s.pool_remaining,
            })
            .collect())
    }

    async fn network(&self) -> Result<NodeNetwork, String> {
        let n = self.client.clone().get_network_info(pb::Empty {}).await.map_err(|s| s.message().to_string())?;
        let n = n.into_inner();
        Ok(NodeNetwork {
            chain_id: n.chain_id,
            network: n.network,
            peers: n.peers,
            mempool_transactions: n.mempool_transactions,
            protocol_version: n.protocol_version,
        })
    }

    async fn supply(&self) -> Result<crate::SupplyView, String> {
        let s = self.client.clone().get_supply(pb::Empty {}).await.map_err(|s| s.message().to_string())?;
        let s = s.into_inner();
        Ok(crate::SupplyView {
            height: s.height,
            max_supply: s.max_supply,
            mining_ceiling: s.mining_ceiling,
            mined_supply: s.mined_supply,
            created_supply: s.created_supply,
            total_supply: s.total_supply,
            circulating_supply: s.circulating_supply,
            burned: s.burned,
            founder_vesting_locked: s.founder_vesting_locked,
            testnet_vesting_locked: s.testnet_vesting_locked,
            loyalty_locked: s.loyalty_locked,
            sponsorship_pool: s.sponsorship_pool,
            round_pool: s.round_pool,
            operations_balance: s.operations_balance,
        })
    }

    async fn models(&self) -> Result<crate::AiView, String> {
        let r = self.client.clone().get_models(pb::Empty {}).await.map_err(|s| s.message().to_string())?.into_inner();
        Ok(crate::AiView {
            height: r.height,
            training_start_height: r.training_start_height,
            window_blocks: 0,
            first_scored_height: 0,
            models: r
                .models
                .into_iter()
                .map(|m| crate::AiModelView {
                    table_id: m.table_id,
                    code: String::new(),
                    version: m.version,
                    training_only: m.training_only,
                    task_version: m.task_version,
                    k: m.k,
                    h: m.h,
                    model_hash: m.model_hash,
                    open_window: m.open_window.as_ref().map(ai_window),
                    last_frozen: m.last_frozen.as_ref().map(ai_window),
                })
                .collect(),
        })
    }

    async fn model_weights(&self, table_id: u32, height: Option<u64>) -> Result<Option<crate::AiWeightsView>, String> {
        let request = pb::ModelWeightsRequest { table_id, height };
        let reply = match self.client.clone().get_model_weights(request).await {
            Ok(r) => r.into_inner(),
            // No model on this table, or a height the node does not keep.
            Err(s) if s.code() == tonic::Code::InvalidArgument => return Ok(None),
            Err(s) => return Err(s.message().to_string()),
        };
        let model = reply.model.ok_or("the node sent no model")?;
        Ok(Some(crate::AiWeightsView {
            table_id,
            height: reply.height,
            block_hash: hex::encode(&reply.block_hash),
            version: model.version,
            dim: reply.dim,
            hidden: reply.hidden,
            weights: reply.weights,
            model_hash: model.model_hash,
            training_only: model.training_only,
        }))
    }

    async fn raw_block(&self, height: u64) -> Result<Vec<u8>, String> {
        let request = pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) };
        let reply = self.client.clone().get_block(request).await.map_err(|s| s.message().to_string())?;
        Ok(reply.into_inner().raw)
    }
}

/// A held-out window as the API shows it. The Brier score is the mean of the squared errors, which the node sums in Q32 units;
/// integers only, in millionths.
fn ai_window(w: &pb::HeldoutWindow) -> crate::AiWindow {
    let micro_mean = |sum: &str| -> Option<u128> {
        let sum = sum.parse::<u128>().ok()?;
        let runs = u128::from(w.n).checked_mul(1 << 32).filter(|r| *r > 0)?;
        sum.checked_mul(1_000_000).map(|s| s / runs)
    };
    let (brier, baseline) = (micro_mean(&w.score_num), micro_mean(&w.baseline_num));
    let skill = brier.zip(baseline).filter(|(_, base)| *base > 0).and_then(|(b, base)| {
        let (b, base) = (i128::try_from(b).ok()?, i128::try_from(base).ok()?);
        Some((base - b) * 1_000_000 / base)
    });
    let show = |v: Option<u128>| v.and_then(|v| i128::try_from(v).ok()).map(crate::micro_decimal);
    crate::AiWindow {
        window: w.window,
        first_version: w.first_version,
        model_version: w.model_version,
        scored_runs: w.n,
        brier: show(brier),
        baseline_brier: show(baseline),
        skill: skill.map(crate::micro_decimal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(n: u64, score: u128, base: u128) -> pb::HeldoutWindow {
        pb::HeldoutWindow {
            window: 3,
            first_version: 9,
            score_num: score.to_string(),
            baseline_num: base.to_string(),
            n,
            model_version: 0,
        }
    }

    #[test]
    fn the_brier_score_is_the_mean_squared_error_in_q32() {
        // Two runs, a squared error of 0.1 each for the model and 0.2 for the baseline (Q32: 2^32 is 1.0).
        let q = 1u128 << 32;
        let w = ai_window(&held(2, 2 * q / 10, 2 * q / 5));
        assert_eq!(w.scored_runs, 2);
        assert_eq!(w.brier.as_deref(), Some("0.099999"));
        assert_eq!(w.baseline_brier.as_deref(), Some("0.199999"));
        // Half the baseline's error: a skill of about one half.
        assert_eq!(w.skill.as_deref(), Some("0.500002")); // the means are truncated to millionths first
    }

    #[test]
    fn a_window_with_no_scored_run_has_no_score() {
        let w = ai_window(&held(0, 0, 0));
        assert_eq!((w.brier, w.baseline_brier, w.skill), (None, None, None));
    }

    #[test]
    fn a_model_worse_than_the_baseline_has_a_negative_skill() {
        let q = 1u128 << 32;
        let w = ai_window(&held(1, q / 2, q / 4));
        assert_eq!(w.skill.as_deref(), Some("-1.000000"));
    }
}
