//! Explorer Postgres (§19): blocks, transactions and paid shares of the best chain. A block and its
//! rows are written in one transaction; a rollback deletes blocks above a height, and their rows
//! follow by cascade.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, TryLockError};

use postgres::{Client, NoTls, Row};

use crate::{BlockRow, IndexError, Indexed, MinedBlock, SharePayout, ShareRow, Store, TxRow, check_next};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS idx_block (
    height BIGINT PRIMARY KEY,
    hash TEXT NOT NULL UNIQUE,
    prev_hash TEXT NOT NULL,
    timestamp BIGINT NOT NULL,
    table_id INTEGER NOT NULL,
    table_version INTEGER NOT NULL,
    difficulty_bits BIGINT NOT NULL,
    rarity_bits BIGINT NOT NULL,
    miner TEXT NOT NULL,
    trace_digest TEXT NOT NULL,
    nonce TEXT NOT NULL,
    tx_count INTEGER NOT NULL,
    share_count INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_block_miner ON idx_block (miner, height DESC);
CREATE TABLE IF NOT EXISTS idx_tx (
    id TEXT PRIMARY KEY,
    height BIGINT NOT NULL REFERENCES idx_block (height) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    sender TEXT NOT NULL,
    nonce BIGINT NOT NULL,
    fee BIGINT NOT NULL,
    kind TEXT NOT NULL,
    recipient TEXT,
    amount BIGINT,
    table_id INTEGER,
    memo TEXT
);
ALTER TABLE idx_tx ADD COLUMN IF NOT EXISTS duration_blocks INTEGER;
CREATE INDEX IF NOT EXISTS idx_tx_sender ON idx_tx (sender, height DESC);
CREATE INDEX IF NOT EXISTS idx_tx_recipient ON idx_tx (recipient, height DESC);
CREATE TABLE IF NOT EXISTS idx_share (
    height BIGINT NOT NULL REFERENCES idx_block (height) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    miner TEXT NOT NULL,
    commitment TEXT NOT NULL,
    PRIMARY KEY (height, position)
);
CREATE INDEX IF NOT EXISTS idx_share_miner ON idx_share (miner, height DESC);";

#[allow(clippy::needless_pass_by_value)] // Used as `map_err(err)`.
fn err(e: postgres::Error) -> IndexError {
    IndexError::Store(e.to_string())
}

fn i64_of(v: u64) -> Result<i64, IndexError> {
    i64::try_from(v).map_err(|_| IndexError::Store("value out of range".into()))
}

fn i32_of(v: u32) -> Result<i32, IndexError> {
    i32::try_from(v).map_err(|_| IndexError::Store("value out of range".into()))
}

fn u64_of(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn u32_of(v: i32) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

/// Connections the public API opens for its reads. One connection behind a lock serialised every read: the load test of 2026-12-16 saturated at about
/// 1,000 requests per second on the endpoints that read the database, while the cached ones answered 2,000 per second in under 2 ms.
pub const READ_CONNECTIONS: usize = 8;

/// The indexer's Postgres store: one connection for the indexer (it writes in order), several for the public API's reads.
pub struct PgStore {
    clients: Vec<Mutex<Client>>,
    next: AtomicUsize,
}

const TX_COLUMNS: &str =
    "id, height, position, sender, nonce, fee, kind, recipient, amount, table_id, memo, duration_blocks";

fn tx_row(r: &Row) -> TxRow {
    TxRow {
        id: r.get(0),
        height: u64_of(r.get(1)),
        position: u32_of(r.get(2)),
        sender: r.get(3),
        nonce: u64_of(r.get(4)),
        fee: u64_of(r.get(5)),
        kind: r.get(6),
        recipient: r.get(7),
        amount: r.get::<_, Option<i64>>(8).map(u64_of),
        table_id: r.get::<_, Option<i32>>(9).map(u32_of),
        memo: r.get(10),
        duration_blocks: r.get::<_, Option<i32>>(11).map(u32_of),
    }
}

impl PgStore {
    /// Connects and creates the schema if needed.
    pub fn connect(url: &str) -> Result<PgStore, IndexError> {
        let mut client = Client::connect(url, NoTls).map_err(err)?;
        client.batch_execute(SCHEMA).map_err(err)?;
        Ok(PgStore { clients: vec![Mutex::new(client)], next: AtomicUsize::new(0) })
    }

    /// Connects without touching the schema. The public API's account only holds SELECT (deploy role
    /// `postgres`): even `CREATE TABLE IF NOT EXISTS` is refused to it, so only the indexer creates tables.
    pub fn connect_read_only(url: &str) -> Result<PgStore, IndexError> {
        Self::connect_read_only_with(url, READ_CONNECTIONS)
    }

    /// [`connect_read_only`](Self::connect_read_only) with `connections` connections (at least one): reads go to whichever is free.
    pub fn connect_read_only_with(url: &str, connections: usize) -> Result<PgStore, IndexError> {
        let clients = (0..connections.max(1))
            .map(|_| Client::connect(url, NoTls).map(Mutex::new).map_err(err))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PgStore { clients, next: AtomicUsize::new(0) })
    }

    fn with<T>(&self, f: impl FnOnce(&mut Client) -> Result<T, IndexError>) -> Result<T, IndexError> {
        let n = self.clients.len();
        let start = self.next.fetch_add(1, Ordering::Relaxed) % n;
        // The first free connection from a rotating start; when all are busy, wait for the one the rotation points at.
        for i in 0..n {
            match self.clients[(start + i) % n].try_lock() {
                Ok(mut c) => return f(&mut c),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Poisoned(_)) => return Err(IndexError::Store("lock".into())),
            }
        }
        let mut c = self.clients[start].lock().map_err(|_| IndexError::Store("lock".into()))?;
        f(&mut c)
    }
}

impl Store for PgStore {
    fn tip(&self) -> Result<Option<(u64, String)>, IndexError> {
        self.with(|c| {
            let rows = c.query("SELECT height, hash FROM idx_block ORDER BY height DESC LIMIT 1", &[]).map_err(err)?;
            Ok(rows.first().map(|r| (u64_of(r.get(0)), r.get(1))))
        })
    }

    fn hash_at(&self, height: u64) -> Result<Option<String>, IndexError> {
        let h = i64_of(height)?;
        self.with(|c| {
            let rows = c.query("SELECT hash FROM idx_block WHERE height = $1", &[&h]).map_err(err)?;
            Ok(rows.first().map(|r| r.get(0)))
        })
    }

    fn append(&self, x: &Indexed) -> Result<(), IndexError> {
        let tip = self.tip()?;
        check_next(tip.as_ref(), &x.block)?;
        let b = &x.block;
        self.with(|c| {
            let mut t = c.transaction().map_err(err)?;
            t.execute(
                "INSERT INTO idx_block (height, hash, prev_hash, timestamp, table_id, table_version, difficulty_bits,
                 rarity_bits, miner, trace_digest, nonce, tx_count, share_count)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
                &[
                    &i64_of(b.height)?,
                    &b.hash,
                    &b.prev_hash,
                    &i64_of(b.timestamp)?,
                    &i32_of(b.table_id)?,
                    &i32_of(b.table_version)?,
                    &b.difficulty_bits,
                    &b.rarity_bits,
                    &b.miner,
                    &b.trace_digest,
                    &b.nonce,
                    &i32_of(b.tx_count)?,
                    &i32_of(b.share_count)?,
                ],
            )
            .map_err(err)?;
            for tx in &x.txs {
                t.execute(
                    &format!("INSERT INTO idx_tx ({TX_COLUMNS}) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"),
                    &[
                        &tx.id,
                        &i64_of(tx.height)?,
                        &i32_of(tx.position)?,
                        &tx.sender,
                        &i64_of(tx.nonce)?,
                        &i64_of(tx.fee)?,
                        &tx.kind,
                        &tx.recipient,
                        &tx.amount.map(i64_of).transpose()?,
                        &tx.table_id.map(i32_of).transpose()?,
                        &tx.memo,
                        &tx.duration_blocks.map(i32_of).transpose()?,
                    ],
                )
                .map_err(err)?;
            }
            for s in &x.shares {
                t.execute(
                    "INSERT INTO idx_share (height, position, miner, commitment) VALUES ($1, $2, $3, $4)",
                    &[&i64_of(s.height)?, &i32_of(s.position)?, &s.miner, &s.commitment],
                )
                .map_err(err)?;
            }
            t.commit().map_err(err)
        })
    }

    fn rollback_to(&self, height: u64) -> Result<(), IndexError> {
        let h = i64_of(height)?;
        self.with(|c| c.execute("DELETE FROM idx_block WHERE height > $1", &[&h]).map(|_| ()).map_err(err))
    }

    fn block(&self, height: u64) -> Result<Option<Indexed>, IndexError> {
        let h = i64_of(height)?;
        self.with(|c| {
            let rows =
                c.query(&format!("SELECT {BLOCK_COLUMNS} FROM idx_block WHERE height = $1"), &[&h]).map_err(err)?;
            let Some(r) = rows.first() else { return Ok(None) };
            let block = block_row(r);
            let txs = c
                .query(&format!("SELECT {TX_COLUMNS} FROM idx_tx WHERE height = $1 ORDER BY position"), &[&h])
                .map_err(err)?
                .iter()
                .map(tx_row)
                .collect();
            let shares = c
                .query(
                    "SELECT height, position, miner, commitment FROM idx_share WHERE height = $1 ORDER BY position",
                    &[&h],
                )
                .map_err(err)?
                .iter()
                .map(|r| ShareRow {
                    height: u64_of(r.get(0)),
                    position: u32_of(r.get(1)),
                    miner: r.get(2),
                    commitment: r.get(3),
                })
                .collect();
            Ok(Some(Indexed { block, txs, shares }))
        })
    }

    fn tx(&self, id: &str) -> Result<Option<TxRow>, IndexError> {
        self.with(|c| {
            let rows = c.query(&format!("SELECT {TX_COLUMNS} FROM idx_tx WHERE id = $1"), &[&id]).map_err(err)?;
            Ok(rows.first().map(tx_row))
        })
    }

    fn address_txs(&self, address: &str, limit: u32) -> Result<Vec<TxRow>, IndexError> {
        let lim = i64::from(limit);
        self.with(|c| {
            let rows = c
                .query(
                    &format!(
                        "SELECT {TX_COLUMNS} FROM idx_tx WHERE sender = $1 OR recipient = $1
                         ORDER BY height DESC, position DESC LIMIT $2"
                    ),
                    &[&address, &lim],
                )
                .map_err(err)?;
            Ok(rows.iter().map(tx_row).collect())
        })
    }

    fn blocks(&self, before: Option<u64>, limit: u32) -> Result<Vec<BlockRow>, IndexError> {
        let below = before.map_or(Ok(i64::MAX), i64_of)?;
        let lim = i64::from(limit);
        self.with(|c| {
            let rows = c
                .query(
                    &format!("SELECT {BLOCK_COLUMNS} FROM idx_block WHERE height < $1 ORDER BY height DESC LIMIT $2"),
                    &[&below, &lim],
                )
                .map_err(err)?;
            Ok(rows.iter().map(block_row).collect())
        })
    }

    fn height_of(&self, hash: &str) -> Result<Option<u64>, IndexError> {
        self.with(|c| {
            let rows = c.query("SELECT height FROM idx_block WHERE hash = $1", &[&hash]).map_err(err)?;
            Ok(rows.first().map(|r| u64_of(r.get(0))))
        })
    }

    fn mined_blocks(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<MinedBlock>, IndexError> {
        let below = before.map_or(Ok(i64::MAX), i64_of)?;
        let lim = i64::from(limit);
        self.with(|c| {
            let rows = c
                .query(
                    &format!(
                        "SELECT {BLOCK_COLUMNS}, (SELECT COALESCE(SUM(fee), 0)::BIGINT FROM idx_tx t WHERE t.height = b.height)
                         FROM idx_block b WHERE miner = $1 AND height < $2 ORDER BY height DESC LIMIT $3"
                    ),
                    &[&miner, &below, &lim],
                )
                .map_err(err)?;
            // The fee sum is the column right after the block's own columns (indexes 0 to BLOCK_COLUMN_COUNT - 1).
            Ok(rows.iter().map(|r| MinedBlock { block: block_row(r), fees: u64_of(r.get(BLOCK_COLUMN_COUNT)) }).collect())
        })
    }

    fn share_payouts(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<SharePayout>, IndexError> {
        let below = before.map_or(Ok(i64::MAX), i64_of)?;
        let lim = i64::from(limit);
        self.with(|c| {
            let rows = c
                .query(
                    "SELECT s.height, b.timestamp, COUNT(*)::BIGINT, b.share_count
                     FROM idx_share s JOIN idx_block b ON b.height = s.height
                     WHERE s.miner = $1 AND s.height < $2
                     GROUP BY s.height, b.timestamp, b.share_count ORDER BY s.height DESC LIMIT $3",
                    &[&miner, &below, &lim],
                )
                .map_err(err)?;
            Ok(rows
                .iter()
                .map(|r| SharePayout {
                    height: u64_of(r.get(0)),
                    timestamp: u64_of(r.get(1)),
                    mine: u32::try_from(r.get::<_, i64>(2)).unwrap_or(u32::MAX),
                    paid: u32_of(r.get(3)),
                })
                .collect())
        })
    }

    fn address_count(&self) -> Result<u64, IndexError> {
        self.with(|c| {
            let row = c
                .query_one(
                    "SELECT COUNT(*)::BIGINT FROM (
                         SELECT miner FROM idx_block WHERE height > 0
                         UNION SELECT miner FROM idx_share
                         UNION SELECT sender FROM idx_tx
                         UNION SELECT recipient FROM idx_tx WHERE recipient IS NOT NULL
                     ) seen",
                    &[],
                )
                .map_err(err)?;
            Ok(u64_of(row.get(0)))
        })
    }
}

const BLOCK_COLUMNS: &str = "height, hash, prev_hash, timestamp, table_id, table_version, difficulty_bits, rarity_bits, \
     miner, trace_digest, nonce, tx_count, share_count";

/// How many columns `BLOCK_COLUMNS` lists: a query that adds a column after them reads it at this index.
const BLOCK_COLUMN_COUNT: usize = 13;

fn block_row(r: &Row) -> BlockRow {
    BlockRow {
        height: u64_of(r.get(0)),
        hash: r.get(1),
        prev_hash: r.get(2),
        timestamp: u64_of(r.get(3)),
        table_id: u32_of(r.get(4)),
        table_version: u32_of(r.get(5)),
        difficulty_bits: r.get(6),
        rarity_bits: r.get(7),
        miner: r.get(8),
        trace_digest: r.get(9),
        nonce: r.get(10),
        tx_count: u32_of(r.get(11)),
        share_count: u32_of(r.get(12)),
    }
}

#[cfg(test)]
mod column_tests {
    use super::{BLOCK_COLUMN_COUNT, BLOCK_COLUMNS};

    /// A column added to or removed from the list without the count made the public API panic on every mined-blocks request.
    #[test]
    fn the_block_column_count_matches_the_list() {
        assert_eq!(BLOCK_COLUMNS.split(',').count(), BLOCK_COLUMN_COUNT);
    }
}
