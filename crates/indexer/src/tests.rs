//! Sync, reorganisations and queries on a fake chain, in memory and on Postgres.

use std::cell::RefCell;

use super::*;

/// A fake best chain whose blocks can be replaced from a height (a reorganisation).
struct Fake {
    chain: RefCell<Vec<Indexed>>,
}

fn block(height: u64, prev: &str, fork: u8) -> Indexed {
    let hash = format!("{fork:02x}{height:062x}");
    let sender = format!("dswnm1sender{fork}");
    Indexed {
        block: BlockRow {
            height,
            hash: hash.clone(),
            prev_hash: prev.into(),
            timestamp: 1_800_000_000 + height * 120,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 16 << 16,
            rarity_bits: 8 << 16,
            miner: format!("dswnm1miner{fork}"),
            trace_digest: "d".repeat(64),
            nonce: "n".repeat(64),
            tx_count: 1,
            share_count: 1,
        },
        txs: vec![TxRow {
            id: format!("tx{fork}{height}"),
            height,
            position: 0,
            sender,
            nonce: height,
            fee: 100,
            kind: "transfer".into(),
            recipient: Some("dswnm1bob".into()),
            amount: Some(5),
            table_id: None,
            memo: Some(String::new()),
            // Read back as written, by the Postgres store too.
            duration_blocks: Some(720),
        }],
        shares: vec![ShareRow { height, position: 0, miner: "dswnm1sharer".into(), commitment: "c".repeat(64) }],
    }
}

fn chain(len: u64, fork_at: Option<u64>) -> Vec<Indexed> {
    let mut out: Vec<Indexed> = Vec::new();
    for h in 0..len {
        let fork = u8::from(fork_at.is_some_and(|f| h >= f));
        let prev = out.last().map_or_else(|| "0".repeat(64), |b| b.block.hash.clone());
        out.push(block(h, &prev, fork));
    }
    out
}

impl ChainSource for Fake {
    fn tip(&self) -> Result<u64, IndexError> {
        Ok(u64::try_from(self.chain.borrow().len()).unwrap_or(1) - 1)
    }
    fn hash_at(&self, height: u64) -> Result<String, IndexError> {
        let c = self.chain.borrow();
        Ok(c[usize::try_from(height).unwrap_or(0)].block.hash.clone())
    }
    fn block(&self, height: u64) -> Result<Indexed, IndexError> {
        Ok(self.chain.borrow()[usize::try_from(height).unwrap_or(0)].clone())
    }
}

fn exercise(store: &dyn Store) {
    let source = Fake { chain: RefCell::new(chain(10, None)) };
    assert_eq!(sync(&source, store).unwrap(), SyncReport { rolled_back: 0, appended: 10 });
    assert_eq!(store.tip().unwrap().unwrap().0, 9);
    assert_eq!(sync(&source, store).unwrap(), SyncReport::default(), "nothing new");
    // A reorganisation from height 6 with a longer branch.
    *source.chain.borrow_mut() = chain(13, Some(6));
    assert_eq!(sync(&source, store).unwrap(), SyncReport { rolled_back: 4, appended: 7 });
    let tip = store.tip().unwrap().unwrap();
    assert_eq!(tip, (12, source.hash_at(12).unwrap()));
    for h in 0..=12 {
        assert_eq!(store.hash_at(h).unwrap(), Some(source.hash_at(h).unwrap()), "height {h}");
    }
    // Rows of the abandoned branch are gone; the new ones are queryable.
    assert_eq!(store.tx("tx07").unwrap(), None);
    assert_eq!(store.tx("tx17").unwrap().unwrap().height, 7);
    assert_eq!(store.block(8).unwrap().unwrap(), source.block(8).unwrap());
    let bob = store.address_txs("dswnm1bob", 3).unwrap();
    assert_eq!(bob.iter().map(|t| t.height).collect::<Vec<_>>(), vec![12, 11, 10]);
    assert_eq!(store.address_txs("dswnm1sender0", 100).unwrap().len(), 6);
    assert_eq!(store.blocks(None, 3).unwrap().iter().map(|b| b.height).collect::<Vec<_>>(), vec![12, 11, 10]);
    assert_eq!(store.blocks(Some(2), 10).unwrap().iter().map(|b| b.height).collect::<Vec<_>>(), vec![1, 0]);
    assert_eq!(store.height_of(&source.hash_at(9).unwrap()).unwrap(), Some(9));
    assert_eq!(store.height_of("nope").unwrap(), None);
    // Rewards: blocks won by the new branch's miner (heights 6 to 12) with their fees, and the
    // shares paid to the sharer in every block.
    let mined = store.mined_blocks("dswnm1miner1", None, 3).unwrap();
    assert_eq!(
        mined.iter().map(|m| (m.block.height, m.fees)).collect::<Vec<_>>(),
        vec![(12, 100), (11, 100), (10, 100)]
    );
    assert_eq!(store.mined_blocks("dswnm1miner1", Some(7), 10).unwrap().len(), 1);
    assert_eq!(store.mined_blocks("dswnm1miner0", None, 100).unwrap().len(), 6);
    let paid = store.share_payouts("dswnm1sharer", Some(12), 2).unwrap();
    assert_eq!(
        paid,
        vec![
            SharePayout { height: 11, timestamp: 1_800_000_000 + 11 * 120, mine: 1, paid: 1 },
            SharePayout { height: 10, timestamp: 1_800_000_000 + 10 * 120, mine: 1, paid: 1 },
        ]
    );
    assert_eq!(store.share_payouts("dswnm1nobody", None, 10).unwrap().len(), 0);
    // Wallets seen: two miners, the share holder, two senders and the recipient; none twice.
    assert_eq!(store.address_count().unwrap(), 6);
    // A block that does not extend the tip is refused.
    assert!(matches!(store.append(&block(20, "x", 0)), Err(IndexError::NotNext(20))));
    // A shorter branch replaces a longer one when the node says so.
    *source.chain.borrow_mut() = chain(5, Some(3));
    assert_eq!(sync(&source, store).unwrap(), SyncReport { rolled_back: 10, appended: 2 });
    assert_eq!(store.tip().unwrap().unwrap().0, 4);
}

#[test]
fn the_memory_store_follows_reorganisations() {
    exercise(&MemoryStore::default());
}

#[test]
fn another_genesis_is_refused() {
    let store = MemoryStore::default();
    let source = Fake { chain: RefCell::new(chain(3, None)) };
    sync(&source, &store).unwrap();
    *source.chain.borrow_mut() = chain(3, Some(0));
    assert!(matches!(sync(&source, &store), Err(IndexError::Node(_))));
}

/// The Postgres tests share one database: two `CREATE TABLE IF NOT EXISTS` run at once can collide, and one test
/// empties the tables another reads. They take this lock.
static PG_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Against a real Postgres when `SWANOMALY_TEST_PG` names one (`just test-pg` starts it).
#[test]
fn postgres_follows_reorganisations() {
    let Ok(url) = std::env::var("SWANOMALY_TEST_PG") else {
        eprintln!("skipped: SWANOMALY_TEST_PG is not set");
        return;
    };
    let _one_at_a_time = PG_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let store = pg::PgStore::connect(&url).unwrap();
    store.rollback_to(0).unwrap();
    let mut c = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    c.batch_execute("DELETE FROM idx_block").unwrap();
    exercise(&store);
}

/// The public API's account only holds SELECT (deploy role `postgres`). `connect` runs the schema, which that account is
/// refused even for `IF NOT EXISTS`; `connect_read_only` must open the same database and read what the indexer wrote.
#[test]
fn a_select_only_account_opens_the_store_read_only() {
    let Ok(url) = std::env::var("SWANOMALY_TEST_PG") else {
        eprintln!("skipped: SWANOMALY_TEST_PG is not set");
        return;
    };
    let _one_at_a_time = PG_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let writer = pg::PgStore::connect(&url).unwrap();
    writer.rollback_to(0).unwrap();
    let mut admin = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    admin
        .batch_execute(
            "DO $$ BEGIN
                IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'swanomaly_test_reader') THEN
                    CREATE ROLE swanomaly_test_reader LOGIN;
                END IF;
             END $$;
             REVOKE ALL ON SCHEMA public FROM swanomaly_test_reader;
             GRANT USAGE ON SCHEMA public TO swanomaly_test_reader;
             GRANT SELECT ON ALL TABLES IN SCHEMA public TO swanomaly_test_reader;",
        )
        .unwrap();
    let reader_url = format!("{url} user=swanomaly_test_reader");
    assert!(pg::PgStore::connect(&reader_url).is_err(), "the schema statements are refused to a SELECT-only account");
    let reader = pg::PgStore::connect_read_only(&reader_url).unwrap();
    assert_eq!(reader.tip().unwrap(), writer.tip().unwrap());
}
