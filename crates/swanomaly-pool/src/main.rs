//! `swanomaly-pool`: the reference pool. See `docs/POOL-OPERATORS.md`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use clap::{Parser, Subcommand};
use swanomaly_node::replay::ReferenceReplay;
use swanomaly_pool::keyfile::{self, PoolKey};
use swanomaly_pool::ledger::Ledger;
use swanomaly_pool::server::{PoolState, ServerConfig, serve};
use swanomaly_pool::settle::{Settler, Upstream, retry};
use swanomaly_pool::split::{ALL_BPS, Fee, MAX_LOYALTY_ROUNDS, Scheme};
use swanomaly_pool::{DEFAULT_POOL_SHARE_BITS, payout};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

#[derive(Parser)]
#[command(name = "swanomaly-pool", version, about = "Reference mining pool for Swanomaly (see docs/POOL-OPERATORS.md)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args, Clone)]
struct Common {
    /// Node gRPC endpoint, for example `http://127.0.0.1:28546`.
    #[arg(long)]
    upstream: String,
    /// The pool address: the miner address of every template the pool hands out.
    #[arg(long)]
    pool_address: String,
    /// Data directory: the shares file and the ledger.
    #[arg(long)]
    data_dir: PathBuf,
}

#[derive(Subcommand)]
enum Command {
    /// Runs the pool: serves the workers and books the pool address's rewards from the chain.
    Serve {
        #[command(flatten)]
        common: Common,
        /// Address to listen on. The pool speaks plain gRPC: keep it on a private network or behind a TLS proxy.
        #[arg(long, default_value = "127.0.0.1:28556")]
        listen: SocketAddr,
        /// A pool share is 2^(2 + bits) times easier than a block (at most 16). A network share is 64 times easier: up to 4 bits the
        /// pool counts network shares only, and 10 bits make its shares 64 times more frequent.
        #[arg(long, default_value_t = DEFAULT_POOL_SHARE_BITS)]
        pool_share_bits: u32,
        /// Pool fee in basis points (100 = 1 %); the hard cap is 1000 (10 %).
        #[arg(long, default_value_t = 0)]
        fee_bps: u32,
        /// Accounting scheme: `prop` splits every reward by the pool shares of its round; `solo` gives a block's reward to its finder and
        /// the pay of a paid share to its sender.
        #[arg(long, value_enum, default_value_t = SchemeArg::Prop)]
        scheme: SchemeArg,
        /// With `--scheme solo`: the part of the block reward (after the fee) that goes to the finder, in basis points; the rest is
        /// split by the pool shares of the round (9000 = 90 % to the finder).
        #[arg(long, default_value_t = ALL_BPS, value_parser = clap::value_parser!(u32).range(0..=10_000))]
        solo_finder_bps: u32,
        /// With `--scheme solo` and `--solo-finder-bps` under 10000: split the rest by the pool shares of this many rounds (the
        /// block's own and the ones before), not of the block's round only ("solo loyalty"). 0: the block's round.
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u32).range(0..=i64::from(MAX_LOYALTY_ROUNDS)))]
        solo_loyalty_rounds: u32,
        /// Smallest payout, cygnets (1 SWNM = 100,000,000 cygnets); stated to the workers, used by `payout` as its default.
        #[arg(long, default_value_t = 10_000_000)]
        min_payout: u64,
        /// Calls per second one client IP may make.
        #[arg(long, default_value_t = 100)]
        rate_per_second: u32,
        /// Reverse proxies (address or network, repeatable or comma-separated) whose `x-forwarded-for` the rate limit believes. Empty
        /// (the default): the socket peer is the client and the header is ignored.
        #[arg(long = "trusted-proxy", value_delimiter = ',')]
        trusted_proxies: Vec<String>,
        /// Most work streams open at once.
        #[arg(long, default_value_t = 1000)]
        max_workers: usize,
        /// Most work streams one client address keeps open: raise it for farms with many miners behind one address.
        #[arg(long, default_value_t = 32)]
        max_streams_per_address: usize,
        /// Seconds between two bookings of the chain's credits.
        #[arg(long, default_value_t = 30)]
        settle_interval_secs: u64,
        /// Book the blocks above this height: where a first start begins (default: the tip, rewards before the pool ran are not its
        /// workers'), and, when the books stop below it, where a later start goes on (after an outage longer than the node's history).
        #[arg(long)]
        start_height: Option<u64>,
    },
    /// Pays the workers whose matured balance reaches the minimum, with `Transfer` transactions from the pool account.
    Payout {
        #[command(flatten)]
        common: Common,
        /// File with the pool account's secret (64 hexadecimal characters). Never printed, never logged.
        #[arg(long)]
        key_file: PathBuf,
        /// Smallest payout, cygnets.
        #[arg(long, default_value_t = 10_000_000)]
        min_payout: u64,
        /// Show what would be paid, send nothing, write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Removes from the books a payment the node refuses for good (it blocks the later payments); the worker is owed it again.
    VoidPayment {
        #[command(flatten)]
        common: Common,
        /// The transaction id (hex) shown when the node refused the payment.
        #[arg(long)]
        tx: String,
    },
    /// Records transactions of the pool account made outside this tool, without which `payout` refuses to pay. Never use it to get past
    /// books that are older than the last payment: that pays twice.
    AcceptNonce {
        #[command(flatten)]
        common: Common,
        /// The account's nonce now, as `payout` states it.
        #[arg(long)]
        nonce: u64,
    },
    /// Prints what each worker has earned, what has matured and what has been paid.
    Owed {
        /// Data directory.
        #[arg(long)]
        data_dir: PathBuf,
        /// Node gRPC endpoint, to read the tip (without it nothing counts as matured).
        #[arg(long)]
        upstream: Option<String>,
    },
    /// Writes a new pool key file (owner-only, never overwrites) and prints the address of the account. By default the account is
    /// hybrid (quantum-resistant, address version 0x01) and a 24-word recovery phrase is written next to the key file (`<out>.phrase`) so
    /// that a wallet can import the account; `--classical` makes the classical Ed25519 account of earlier versions (no phrase).
    Keygen {
        /// Where to write the key file.
        #[arg(long)]
        out: PathBuf,
        /// `devnet`, `testnet` or `mainnet` (a hybrid key follows the wallet key path of that network).
        #[arg(long, default_value = "devnet")]
        network: String,
        /// A hybrid account (the default).
        #[arg(long, conflicts_with = "classical")]
        hybrid: bool,
        /// A classical Ed25519 account (address version 0x00), as an explicit choice.
        #[arg(long)]
        classical: bool,
    },
}

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq)]
enum SchemeArg {
    /// Proportional per round.
    Prop,
    /// Solo, with an optional part shared (`--solo-finder-bps`).
    Solo,
}

async fn connect(url: &str) -> anyhow::Result<Upstream> {
    // Keep-alive: a connection to a remote node that died in silence is closed and opened again.
    let mut endpoint = Endpoint::from_shared(url.to_string())?
        .connect_timeout(Duration::from_secs(10))
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .http2_keep_alive_interval(Duration::from_secs(30))
        .keep_alive_timeout(Duration::from_secs(10))
        .keep_alive_while_idle(true);
    if url.starts_with("https://") {
        endpoint = endpoint.tls_config(ClientTlsConfig::new().with_native_roots())?;
    }
    let channel: Channel = endpoint.connect().await.with_context(|| format!("connecting to {url}"))?;
    Ok(Upstream::new(channel))
}

async fn network_of(upstream: &Upstream) -> anyhow::Result<(Network, u64)> {
    let info = retry(|| {
        let mut node = upstream.clone();
        async move { node.get_network_info(pb::Empty {}).await }
    })
    .await
    .context("get_network_info")?;
    Ok((Network::from_chain_id(info.chain_id).context("unknown chain id")?, info.height))
}

fn network_named(name: &str) -> anyhow::Result<Network> {
    match name {
        "devnet" => Ok(Network::Devnet),
        "testnet" => Ok(Network::Testnet),
        "mainnet" => Ok(Network::Mainnet),
        other => bail!("unknown network {other:?}: devnet, testnet or mainnet"),
    }
}

#[allow(clippy::too_many_lines)]
async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Keygen { out, network, hybrid: _, classical } => {
            let kind = if classical { keyfile::KeyKind::Classical } else { keyfile::KeyKind::Hybrid };
            let made = keyfile::generate(&out, network_named(&network)?, kind)?;
            println!("wrote {} (keep it secret and backed up)", out.display());
            if let Some(phrase) = &made.phrase_path {
                println!(
                    "wrote the 24-word recovery phrase to {} (import it in a wallet, store it offline, then delete the file)",
                    phrase.display()
                );
                println!("pool address (hybrid): {}", made.hybrid_address);
                println!("legacy address of the same key (classical): {}", made.classical_address);
            } else {
                println!("pool address (classical): {}", made.classical_address);
            }
            Ok(())
        }
        Command::Owed { data_dir, upstream } => {
            let tip = match upstream {
                Some(url) => network_of(&connect(&url).await?).await?.1,
                None => 0,
            };
            let books = Ledger::open(&data_dir)?.books()?;
            println!(
                "tip {tip}; booked up to block {}",
                books.cursor.map_or_else(|| "none".to_string(), |c| c.to_string())
            );
            println!("{:<48} {:>16} {:>16} {:>16}", "worker", "earned", "matured", "paid");
            for (worker, b) in books.balances(tip) {
                println!("{worker:<48} {:>16} {:>16} {:>16}", b.earned, b.matured, b.paid);
            }
            let r = books.retained();
            println!(
                "kept by the pool: fees {}, rounding remainders {}, unattributed credits {}",
                r.fee, r.remainder, r.unattributed
            );
            Ok(())
        }
        Command::VoidPayment { common, tx } => {
            let upstream = connect(&common.upstream).await?;
            let ledger = Ledger::open(&common.data_dir)?;
            payout::void(&upstream, &ledger, &common.pool_address, &tx).await?;
            println!("payment {tx} voided: the worker is owed it again");
            Ok(())
        }
        Command::AcceptNonce { common, nonce } => {
            let upstream = connect(&common.upstream).await?;
            let ledger = Ledger::open(&common.data_dir)?;
            payout::accept_nonce(&upstream, &ledger, &common.pool_address, nonce).await?;
            println!("nonce {nonce} accepted");
            Ok(())
        }
        Command::Payout { common, key_file, min_payout, dry_run } => {
            let upstream = connect(&common.upstream).await?;
            let key = PoolKey::read(&key_file)?;
            let ledger = Ledger::open(&common.data_dir)?;
            let report = payout::run(&upstream, &ledger, &key, &common.pool_address, min_payout, dry_run).await?;
            println!("tip {}", report.tip);
            for (worker, amount) in &report.planned {
                println!("would pay {amount} cygnets to {worker}");
            }
            for (worker, amount, tx) in &report.sent {
                println!("paid {amount} cygnets to {worker} (transaction {tx})");
            }
            println!(
                "sent {}, sent again {}, not funded {}, under the minimum {}, left for the next run {}",
                report.sent.len(),
                report.resent,
                report.unfunded,
                report.below_minimum,
                report.deferred
            );
            Ok(())
        }
        Command::Serve {
            common,
            listen,
            pool_share_bits,
            fee_bps,
            scheme,
            solo_finder_bps,
            solo_loyalty_rounds,
            min_payout,
            rate_per_second,
            trusted_proxies,
            max_workers,
            max_streams_per_address,
            settle_interval_secs,
            start_height,
        } => {
            let fee = Fee::new(fee_bps)?;
            ensure!(
                scheme == SchemeArg::Solo || solo_finder_bps == ALL_BPS,
                "--solo-finder-bps only applies to --scheme solo"
            );
            ensure!(
                solo_loyalty_rounds == 0 || (scheme == SchemeArg::Solo && solo_finder_bps < ALL_BPS),
                "--solo-loyalty-rounds splits what the finder does not get: it needs --scheme solo and --solo-finder-bps under 10000"
            );
            let scheme = match scheme {
                SchemeArg::Prop => Scheme::Proportional,
                SchemeArg::Solo => Scheme::Solo { finder_bps: solo_finder_bps, loyalty_rounds: solo_loyalty_rounds },
            };
            ensure!(
                pool_share_bits <= miner_core::MAX_POOL_SHARE_BITS,
                "--pool-share-bits is at most {}",
                miner_core::MAX_POOL_SHARE_BITS
            );
            let upstream = connect(&common.upstream).await?;
            let (network, tip) = network_of(&upstream).await?;
            let pool = Address::decode(&common.pool_address, network)
                .with_context(|| format!("--pool-address is not an address of this network ({network:?})"))?;
            let ledger = Ledger::open(&common.data_dir)?;
            let cursor = ledger.books()?.cursor;
            let shares = Arc::new(Mutex::new(
                ledger.load_shares(cursor.unwrap_or(0).saturating_sub(swanomaly_pool::settle::SHARE_RETENTION))?,
            ));
            let cfg = ServerConfig {
                pool_text: pool.encode(network)?,
                pool,
                network,
                bits: pool_share_bits,
                fee,
                scheme,
                stale_after: Duration::from_secs(90),
                min_payout,
                rate_per_second,
                max_workers,
                max_streams_per_client: max_streams_per_address,
                max_replays: std::thread::available_parallelism().map_or(2, std::num::NonZero::get),
                proxies: swanomaly_rpc::TrustedProxies::parse(&trusted_proxies)?,
            };
            tracing::info!(
                %listen, pool = %cfg.pool_text, ?network, tip, pool_share_bits, fee_bps, min_payout,
                scheme = %cfg.scheme.name(),
                "pool starting"
            );
            if !listen.ip().is_loopback() {
                tracing::warn!("the pool speaks plain gRPC: keep it on a private network or behind a TLS proxy");
            }
            let state =
                PoolState::new(cfg, upstream.clone(), Arc::new(ReferenceReplay), Arc::clone(&shares), ledger.shares()?);
            let settler = Settler {
                upstream,
                ledger,
                shares,
                pool,
                network,
                fee,
                scheme,
                start_height,
                final_heights: Mutex::default(),
            };
            let tasks = [
                tokio::spawn(Arc::clone(&state).follow_upstream()),
                tokio::spawn(Arc::clone(&state).housekeeping()),
                tokio::spawn(async move {
                    loop {
                        match settler.run_once().await {
                            Ok(r) if r.blocks > 0 || r.voided > 0 => {
                                tracing::info!(
                                    tip = r.tip,
                                    blocks = r.blocks,
                                    credited = r.credited,
                                    voided = r.voided,
                                    "booked"
                                );
                            }
                            Ok(_) => {}
                            Err(e) => {
                                tracing::error!(error = %format!("{e:#}"), "booking the chain's credits failed; trying again");
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(settle_interval_secs.max(1))).await;
                    }
                }),
            ];
            let listener = tokio::net::TcpListener::bind(listen).await.with_context(|| format!("binding {listen}"))?;
            let result = serve(state, listener, async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await;
            for t in &tasks {
                t.abort();
            }
            result
        }
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(run(cli))
}
