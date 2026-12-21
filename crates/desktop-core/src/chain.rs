//! Chain reads and broadcast through the public API (§18.1): balance, nonce, history, status.

use serde::{Deserialize, Serialize};

/// An account as the API serves it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Address.
    pub address: String,
    /// Balance in cygnets.
    pub balance: u64,
    /// Spendable now, in cygnets.
    pub spendable: u64,
    /// Next nonce.
    pub nonce: u64,
    /// The account has a multisig policy (after the conversion to a hybrid key, ADR 0134).
    #[serde(default)]
    pub multisig: bool,
}

/// A transaction as the API serves it (the fields the wallet shows).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tx {
    /// Id, hex.
    pub id: String,
    /// Block height.
    pub height: u64,
    /// Sender.
    pub sender: String,
    /// Nonce of the transaction in its sender's sequence.
    #[serde(default)]
    pub nonce: u64,
    /// Fee in cygnets.
    pub fee: u64,
    /// Kind.
    pub kind: String,
    /// Recipient.
    pub recipient: Option<String>,
    /// Amount in cygnets.
    pub amount: Option<u64>,
}

/// Tip of the indexed chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tip {
    /// Height.
    pub height: u64,
    /// Hash, hex.
    pub hash: String,
}

#[derive(Deserialize)]
struct ApiError {
    error: String,
}

fn read<T: serde::de::DeserializeOwned>(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> anyhow::Result<T> {
    let mut r = r.map_err(|e| anyhow::anyhow!("the API is unreachable: {e}"))?;
    let status = r.status();
    let body = r.body_mut().read_to_string()?;
    if !status.is_success() {
        let msg = serde_json::from_str::<ApiError>(&body).map_or(body, |e| e.error);
        anyhow::bail!("{msg}");
    }
    Ok(serde_json::from_str(&body)?)
}

/// The operating system's trust store, read once (no bundled root data, §22.3). The default ureq root set is the
/// bundled one, which this build leaves out: asking for it panics on the first https request.
fn system_roots() -> &'static [ureq::tls::Certificate<'static>] {
    static ROOTS: std::sync::OnceLock<Vec<ureq::tls::Certificate<'static>>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| {
        rustls_native_certs::load_native_certs()
            .certs
            .iter()
            .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
            .collect()
    })
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(system_roots())).build();
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .tls_config(tls)
        .build()
        .into()
}

/// The public API at `base` (http://host:port).
#[derive(Debug, Clone)]
pub struct Api {
    base: String,
}

impl Api {
    /// A client.
    #[must_use]
    pub fn new(base: &str) -> Api {
        Api { base: base.trim_end_matches('/').to_owned() }
    }

    /// Chain tip.
    ///
    /// # Errors
    /// Network or API errors.
    pub fn tip(&self) -> anyhow::Result<Tip> {
        read(agent().get(format!("{}/v1/status", self.base)).call())
    }

    /// An account.
    ///
    /// # Errors
    /// Network or API errors.
    pub fn account(&self, address: &str) -> anyhow::Result<Account> {
        read(agent().get(format!("{}/v1/address/{address}", self.base)).call())
    }

    /// Latest transactions of an address.
    ///
    /// # Errors
    /// Network or API errors.
    pub fn history(&self, address: &str) -> anyhow::Result<Vec<Tx>> {
        read(agent().get(format!("{}/v1/address/{address}/txs?limit=50", self.base)).call())
    }

    /// Mining rewards of an address (blocks won, share payouts), as the API serves them.
    ///
    /// # Errors
    /// Network or API errors.
    pub fn rewards(&self, address: &str) -> anyhow::Result<serde_json::Value> {
        read(agent().get(format!("{}/v1/address/{address}/rewards?limit=100", self.base)).call())
    }

    /// Latest transactions of an address with every served field (bonus tiers when listed).
    ///
    /// # Errors
    /// Network or API errors.
    pub fn history_full(&self, address: &str) -> anyhow::Result<serde_json::Value> {
        read(agent().get(format!("{}/v1/address/{address}/txs?limit=100", self.base)).call())
    }

    /// The Table Registry's public fields.
    ///
    /// # Errors
    /// Network or API errors.
    pub fn tables(&self) -> anyhow::Result<serde_json::Value> {
        read(agent().get(format!("{}/v1/tables", self.base)).call())
    }

    /// The AI models of the chain at its tip, as the API serves them (`GET /v1/ai`).
    ///
    /// # Errors
    /// Network or API errors.
    pub fn ai(&self) -> anyhow::Result<serde_json::Value> {
        read(agent().get(format!("{}/v1/ai", self.base)).call())
    }

    /// The held-out windows that have closed, one list per model (`GET /v1/ai/history`). `None` when the server has no such endpoint or
    /// does not answer: the screens then show the last closed window of each model only.
    #[must_use]
    pub fn ai_history(&self) -> Option<serde_json::Value> {
        read(agent().get(format!("{}/v1/ai/history", self.base)).call()).ok()
    }

    /// Broadcasts a signed transaction; returns its id.
    ///
    /// # Errors
    /// Network errors or the node's refusal.
    pub fn broadcast(&self, raw: &[u8]) -> anyhow::Result<String> {
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        let body = serde_json::json!({ "raw": hex::encode(raw) }).to_string();
        let id: Id = read(
            agent()
                .post(format!("{}/v1/tx", self.base))
                .header("content-type", "application/json")
                .send(body.as_bytes()),
        )?;
        Ok(id.id)
    }
}
