//! The node as a chain source, over its public gRPC, at the node's rate limit (§6.19).

use std::time::Duration;

use swanomaly_primitives::Network;
use swanomaly_rpc::grpc::pb;

use crate::{ChainSource, IndexError, Indexed, extract};

/// A node followed over gRPC. Owns a small runtime, so callers stay blocking.
pub struct GrpcSource {
    rt: tokio::runtime::Runtime,
    client: pb::node_client::NodeClient<tonic::transport::Channel>,
    network: Network,
}

fn node_err(s: &tonic::Status) -> IndexError {
    IndexError::Node(s.message().to_string())
}

impl GrpcSource {
    /// Connects to a node.
    pub fn connect(url: &str) -> Result<GrpcSource, IndexError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| IndexError::Node(e.to_string()))?;
        let mut client = rt
            .block_on(pb::node_client::NodeClient::connect(url.to_string()))
            .map_err(|e| IndexError::Node(e.to_string()))?;
        let info = rt.block_on(client.get_network_info(pb::Empty {})).map_err(|s| node_err(&s))?.into_inner();
        let network = Network::from_chain_id(info.chain_id).ok_or_else(|| IndexError::Node("unknown chain".into()))?;
        Ok(GrpcSource { rt, client, network })
    }

    /// The followed network.
    #[must_use]
    pub fn network(&self) -> Network {
        self.network
    }

    /// Runs a call, waiting while the node's rate limit refuses it.
    fn call<T, F, Fut>(&self, f: F) -> Result<T, IndexError>
    where
        F: Fn(pb::node_client::NodeClient<tonic::transport::Channel>) -> Fut,
        Fut: std::future::Future<Output = Result<tonic::Response<T>, tonic::Status>>,
    {
        for _ in 0..3_000 {
            match self.rt.block_on(f(self.client.clone())) {
                Err(s) if s.code() == tonic::Code::ResourceExhausted => std::thread::sleep(Duration::from_millis(100)),
                Err(s) => return Err(node_err(&s)),
                Ok(r) => return Ok(r.into_inner()),
            }
        }
        Err(IndexError::Node("rate limited for too long".into()))
    }
}

fn at(height: u64) -> pb::BlockRequest {
    pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) }
}

impl ChainSource for GrpcSource {
    fn tip(&self) -> Result<u64, IndexError> {
        Ok(self.call(|mut c| async move { c.get_network_info(pb::Empty {}).await })?.height)
    }

    fn hash_at(&self, height: u64) -> Result<String, IndexError> {
        Ok(hex::encode(self.call(|mut c| async move { c.get_header(at(height)).await })?.hash))
    }

    fn block(&self, height: u64) -> Result<Indexed, IndexError> {
        let reply = self.call(|mut c| async move { c.get_block(at(height)).await })?;
        let block: swanomaly_primitives::block::Block =
            borsh::from_slice(&reply.raw).map_err(|e| IndexError::Node(format!("block {height}: {e}")))?;
        let hash: [u8; 32] = reply.hash.as_slice().try_into().map_err(|_| IndexError::Node("block hash".into()))?;
        let computed = block.header.hash().map_err(|e| IndexError::Node(e.to_string()))?;
        if computed != hash {
            return Err(IndexError::Node(format!("block {height}: the node's hash does not match the header")));
        }
        extract(&hash, &block, self.network)
    }
}
