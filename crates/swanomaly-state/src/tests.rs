//! End-to-end tests on a devnet: genesis, mined blocks replayed by the node, share rounds, rewards,
//! every transaction kind, the §6.10 rejection order and reorganisation rollback (ADR 0139: no committee).

use rand::SeedableRng;
use rand::rngs::StdRng;

use swanomaly_consensus::emission::allocate;
use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block, ticket_wins_share};
use swanomaly_consensus::rules::{minimum_fee, select_paid_shares};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::address::protocol_accounts::{
    BURN, DEV_FUND, DEV_FUND_VESTING, SPONSORSHIP_POOL, TABLE_COUNCIL,
};
use swanomaly_primitives::block::{Block, BlockBody, BlockHeader, ShareLeaf, Template, share_root};
use swanomaly_primitives::catalog::CATALOG;
use swanomaly_primitives::hash::{Hash, encode, tagged_hash};
use swanomaly_primitives::params::{BIT_UNIT, CYGNETS_PER_SWNM, L_MIN, U_T_CLAMP};
use swanomaly_primitives::state::{
    Account, Maturing, MaturingCredit, ModelParams, ModelRecord, ScheduledChange, StateKind, TABLE_ACTIVE,
    TABLE_DEPRECATED, TableState, TestnetParticipant, TokenomicsParams,
};
use swanomaly_primitives::transaction::{
    KeySignature, MultisigPolicy, RegistryAction, SignedTransaction, Transaction, TxKind, key_rotation_message,
};
use swanomaly_primitives::{Address, Network};

use crate::error::{BlockError, TxError};
use crate::exec::{self, protocol};
use crate::genesis::{self, GenesisConfig, GenesisError, ModelGenesis, TrainingGenesis};
use crate::replay::{AttemptReplay, ReplayError, Replayed};
use crate::store::{Overlay, StateKey, Store, Undo};
use crate::train::{HeldoutSums, ModelTrainer, StandInTrainer, TrainError, TrainRequest, Trained};
use crate::transition::{self, Assembled, ChainView, Executed, TemplateRequest};

const T0: u64 = 1_800_000_000;
const SWNM: u64 = CYGNETS_PER_SWNM;
const CHAIN: u32 = 3;

fn key(i: u8) -> KeyPair {
    KeyPair::from_secret(&[i; 32])
}

fn founder_policy(founders: &[KeyPair]) -> MultisigPolicy {
    MultisigPolicy::ed25519(2, &founders.iter().map(KeyPair::public_key).collect::<Vec<_>>(), vec![])
}

fn config(founders: &[KeyPair]) -> GenesisConfig {
    GenesisConfig {
        network: Network::Devnet,
        timestamp: T0,
        bitcoin_block_hash: [0xB7; 32],
        initial_difficulty_bits: L_MIN,
        tables: CATALOG.iter().map(|r| r.genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).unwrap()).collect(),
        dev_fund_policy: founder_policy(founders),
        table_council_policy: founder_policy(founders),
        // key(11) is a testnet-program participant; key(10) holds the liquid devnet faucet.
        allocations: vec![(key(11).address(), 1_000 * SWNM)],
        tokenomics: TokenomicsParams::brief_defaults(Network::Devnet),
        devnet_faucet: vec![(key(10).address(), 2_000 * SWNM)],
        training: TrainingGenesis::default(),
        founder_payout: None,
    }
}

/// A stand-in for the table engines: the trace digest is a hash of the seed, and every attempt reaches both rarity thresholds
/// unless `reject` names the seeds that must miss them. The real engines are tested in their own crates.
struct MockReplay {
    /// When set, every replay fails as if the node had no engine.
    no_engine: bool,
}

impl MockReplay {
    fn digest(seed: &Hash) -> Hash {
        tagged_hash("test/trace", seed)
    }
}

impl AttemptReplay for MockReplay {
    fn replay(
        &self,
        _table_id: u32,
        _table_version: u32,
        seed: &Hash,
        _rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        if self.no_engine {
            return Err(ReplayError::NoEngine);
        }
        Ok(Replayed { trace_digest: MockReplay::digest(seed), wins_block: true, wins_share: true })
    }
}

fn sign(tx: Transaction, signers: &[(u8, &KeyPair)]) -> SignedTransaction {
    let id = tx.id().unwrap();
    SignedTransaction {
        tx,
        signatures: signers.iter().map(|(i, k)| KeySignature::ed25519(*i, k.public_key(), k.sign(&id))).collect(),
    }
}

/// A signed transaction paying exactly the minimum fee for its size.
fn build(sender: Address, nonce: u64, kind: TxKind, signers: &[(u8, &KeyPair)]) -> SignedTransaction {
    let draft = sign(Transaction { chain_id: CHAIN, sender, nonce, fee: 0, kind: kind.clone() }, signers);
    let fee = minimum_fee(encode(&draft).unwrap().len());
    sign(Transaction { chain_id: CHAIN, sender, nonce, fee, kind }, signers)
}

fn transfer(from: &KeyPair, nonce: u64, to: Address, amount: u64) -> SignedTransaction {
    build(from.address(), nonce, TxKind::Transfer { to, amount, memo: vec![] }, &[(0, from)])
}

struct Devnet {
    founders: Vec<KeyPair>,
    genesis_hash: Hash,
    headers: Vec<BlockHeader>,
    hashes: Vec<Hash>,
    store: Store,
    undos: Vec<Undo>,
    #[allow(dead_code)]
    rng: StdRng,
    /// Seconds between the blocks the helper builds (120 unless a test changes it).
    gap: u64,
    /// First height of the release of the unlocked vesting founder coins (ADR 0158); off unless a test sets it.
    founder_release_from: u64,
    engine: MockReplay,
    /// The training step every block runs (the stand-in unless a test swaps it).
    trainer: Box<dyn ModelTrainer>,
}

impl Devnet {
    fn new() -> Devnet {
        Devnet::new_with(|_| {})
    }

    fn new_with(tweak: impl FnOnce(&mut GenesisConfig)) -> Devnet {
        let rng = StdRng::seed_from_u64(7);
        let founders = vec![key(1), key(2), key(3)];
        let mut cfg = config(&founders);
        tweak(&mut cfg);
        let g = genesis::build(&cfg).unwrap();
        Devnet {
            founders,
            genesis_hash: g.hash,
            headers: vec![g.block.header],
            hashes: vec![g.hash],
            store: g.store,
            undos: vec![],
            rng,
            gap: 120,
            founder_release_from: u64::MAX,
            engine: MockReplay { no_engine: false },
            trainer: Box::new(StandInTrainer),
        }
    }

    fn tip(&self) -> &BlockHeader {
        self.headers.last().unwrap()
    }

    fn height(&self) -> u64 {
        self.tip().height
    }

    fn parts(&self) -> (Vec<Hash>, Vec<u64>) {
        (
            self.hashes.iter().rev().take(6).copied().collect(),
            self.headers.iter().rev().take(11).map(|h| h.timestamp).collect(),
        )
    }

    fn with_view<T>(&self, f: impl FnOnce(&ChainView<'_>) -> T) -> T {
        let (ancestors, timestamps) = self.parts();
        let view = ChainView {
            chain_id: CHAIN,
            genesis_hash: self.genesis_hash,
            parent: self.tip(),
            parent_hash: *self.hashes.last().unwrap(),
            ancestors: &ancestors,
            timestamps: &timestamps,
            heldout_anchor: self
                .height()
                .checked_sub(719)
                .and_then(|lag| self.hashes.get(usize::try_from(lag).unwrap()).copied()),
            stall_relief_from: u64::MAX,
            stall_relief_scale: 1,
            open_lottery_from: u64::MAX,
            asert_half_life: swanomaly_primitives::params::ASERT_HALF_LIFE,
            founder_release_from: self.founder_release_from,
        };
        f(&view)
    }

    fn template(&self, txs: Vec<SignedTransaction>, payouts: Vec<ShareLeaf>) -> Assembled {
        let req = TemplateRequest {
            miner: key(20).address(),
            timestamp: self.tip().timestamp + self.gap,
            candidates: txs,
            share_payouts: payouts,
        };
        self.with_view(|v| transition::assemble(&self.store, v, &req, &self.engine, self.trainer.as_ref())).unwrap()
    }

    #[allow(clippy::unused_self, reason = "called as a method like the other Devnet helpers")]
    fn seal(&self, a: &Assembled, payouts: Vec<ShareLeaf>) -> Block {
        let template_hash = a.template.hash().unwrap();
        let (nonce, d) = (0u32..1_000_000)
            .map(|i| {
                let nonce = tagged_hash("test/nonce", &i.to_le_bytes());
                (nonce, MockReplay::digest(&attempt_seed(&template_hash, &nonce)))
            })
            .find(|(_, d)| {
                ticket_wins_block(&ticket(d, &template_hash), a.template.difficulty_bits, a.template.rarity_bits)
            })
            .unwrap();
        let header = transition::header_from_template(a.template.clone(), d, nonce);
        Block { header, body: BlockBody { transactions: a.executed.transactions.clone(), share_payouts: payouts } }
    }

    /// Finds a new winning attempt for a block whose header was edited (the ticket binds the template).
    #[allow(clippy::unused_self, reason = "called as a method like the other Devnet helpers")]
    fn reseal(&self, b: &mut Block) {
        let template_hash = b.header.template().hash().unwrap();
        let (nonce, d) = (0u32..1_000_000)
            .map(|i| {
                let nonce = tagged_hash("test/nonce", &i.to_le_bytes());
                (nonce, MockReplay::digest(&attempt_seed(&template_hash, &nonce)))
            })
            .find(|(_, d)| {
                ticket_wins_block(&ticket(d, &template_hash), b.header.difficulty_bits, b.header.rarity_bits)
            })
            .unwrap();
        b.header.trace_digest = d;
        b.header.nonce = nonce;
    }

    fn mine(&self, txs: Vec<SignedTransaction>, payouts: Vec<ShareLeaf>) -> Block {
        let a = self.template(txs, payouts.clone());
        self.seal(&a, payouts)
    }

    fn validate(&self, block: &Block) -> Result<Executed, BlockError> {
        self.with_view(|v| {
            transition::validate_block(
                &self.store,
                v,
                block,
                block.header.timestamp,
                &self.engine,
                self.trainer.as_ref(),
            )
        })
    }

    fn apply(&mut self, block: Block) -> Result<(), BlockError> {
        let executed = self.validate(&block)?;
        let undo = self.store.commit(executed.changes).unwrap();
        assert_eq!(self.store.root(), block.header.state_root);
        self.hashes.push(block.header.hash().unwrap());
        self.headers.push(block.header);
        self.undos.push(undo);
        Ok(())
    }

    fn step(&mut self, txs: Vec<SignedTransaction>) {
        let b = self.mine(txs, vec![]);
        self.apply(b).unwrap();
    }

    fn account(&self, a: &Address) -> Account {
        Overlay::new(&self.store).account(a).unwrap()
    }

    fn balance(&self, a: &Address) -> u64 {
        self.account(a).balance
    }

    fn table(&self, id: u32) -> TableState {
        Overlay::new(&self.store).table(id).unwrap().unwrap()
    }

    fn council_tx(&self, nonce: u64, kind: TxKind) -> SignedTransaction {
        build(protocol(TABLE_COUNCIL), nonce, kind, &[(0, &self.founders[0]), (1, &self.founders[1])])
    }

    /// Funds the Table Council from the devnet faucet: Development Fund credits mature only
    /// after 720 blocks (ADR 0087).
    fn fund_council(&mut self) {
        let faucet = key(10);
        let nonce = self.account(&faucet.address()).nonce;
        self.step(vec![transfer(&faucet, nonce, protocol(TABLE_COUNCIL), SWNM / 4)]);
        assert_eq!(self.balance(&protocol(TABLE_COUNCIL)), SWNM / 4);
    }

    /// Shares for the round of the next block (ADR 0177): every template is the next block's (same parent, table and difficulty); only
    /// the timestamp and the miner differ.
    fn share_round(&self, miners: &[u8]) -> Vec<ShareLeaf> {
        let tip = self.template(vec![], vec![]).template;
        let mut leaves = Vec::new();
        for (n, m) in miners.iter().enumerate() {
            let template = Template {
                timestamp: tip.timestamp.saturating_sub(1 + n as u64),
                miner: key(*m).address(),
                ..tip.clone()
            };
            let template_hash = template.hash().unwrap();
            let (nonce, d) = (0u32..1_000_000)
                .map(|i| {
                    let nonce = tagged_hash("test/share-nonce", &i.to_le_bytes());
                    (nonce, MockReplay::digest(&attempt_seed(&template_hash, &nonce)))
                })
                .find(|(_, d)| ticket_wins_share(&ticket(d, &template_hash), tip.difficulty_bits, tip.rarity_bits))
                .unwrap();
            leaves.push(ShareLeaf { template, nonce, trace_digest: d, ticket: ticket(&d, &template_hash) });
        }
        select_paid_shares(leaves)
    }
}

/// What the miner of a share gets of its value: the rest goes to the builder of the listing block (ADR 0177).
fn sharer_part(value: u64) -> u64 {
    value - value * swanomaly_primitives::params::SHARE_PRODUCER_BPS / swanomaly_primitives::params::BPS_DENOMINATOR
}

#[test]
fn genesis_is_deterministic_and_canonical() {
    let a = Devnet::new();
    let b = Devnet::new();
    assert_eq!(a.genesis_hash, b.genesis_hash);
    assert_eq!(a.store.root(), a.store.reference_root());
    let view = Overlay::new(&a.store);
    assert_eq!(view.tables().unwrap().len(), 228);
    assert_eq!(view.draw_candidates().unwrap().len(), 228);
    assert_eq!(view.chain_totals().unwrap().mined_supply, 0, "genesis creates no subsidy (ADR 0005)");
    let faucet = a.account(&key(10).address());
    assert_eq!(faucet.balance, 2_000 * SWNM);
    assert!(faucet.vesting.is_none(), "the devnet faucet is liquid (ADR 0087)");
    let user = a.account(&key(11).address());
    assert_eq!(user.balance, 1_000 * SWNM);
    assert!(user.vesting.is_some());
    assert_eq!(view.tokenomics().unwrap(), TokenomicsParams::brief_defaults(Network::Devnet));
    assert_eq!(a.tip().prev_hash, [0xB7; 32], "prev_hash is the Bitcoin block hash");
}

#[test]
fn genesis_rejects_bad_configurations() {
    let founders = vec![key(1), key(2), key(3)];
    let good = config(&founders);

    let mut c = good.clone();
    // No per-participant cap (brief F.3), but the payouts never exceed the 160,000 SWNM pool.
    c.allocations.push((key(12).address(), 156_000 * SWNM));
    assert!(genesis::build(&c).is_ok());
    c.allocations.push((key(13).address(), 3_001 * SWNM));
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::AllocationTotal);

    let mut c = good.clone();
    c.tokenomics.founder_operations_bps = 10_001;
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::InvalidTokenomics);

    // Table hashes are checked first, so they are filled to reach the faucet rule.
    let mut c = good.clone();
    c.network = Network::Testnet;
    for t in &mut c.tables {
        t.manifest_hash = [1; 32];
        t.package_hash = [2; 32];
        t.calibration_commitment = [3; 32];
    }
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::FaucetOutsideDevnet);

    let mut c = good.clone();
    c.allocations.push((protocol(BURN), SWNM));
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::BadAllocation);

    let mut c = good.clone();
    c.tables.push(c.tables[0].clone());
    assert!(matches!(genesis::build(&c).unwrap_err(), GenesisError::DuplicateTable(1001)));

    let mut c = good.clone();
    c.network = Network::Testnet;
    c.devnet_faucet.clear();
    assert!(matches!(genesis::build(&c).unwrap_err(), GenesisError::UnfilledHashes(_)), "testnet needs real hashes");

    let mut c = good.clone();
    c.network = Network::Mainnet;
    c.devnet_faucet.clear();
    c.tokenomics = TokenomicsParams::brief_defaults(Network::Mainnet);
    for t in &mut c.tables {
        t.manifest_hash = [1; 32];
        t.package_hash = [2; 32];
        t.calibration_commitment = [3; 32];
    }
    // The genesis weights of ADR 0017 satisfy the family band: mainnet genesis builds.
    assert!(genesis::build(&c).is_ok());
    // Class-default weights leave CYB, CHE and ALF under 2% (ADR 0010 point 4).
    for t in &mut c.tables {
        t.base_weight = swanomaly_primitives::family::CostClass::from_u8(t.cost_class).unwrap().default_base_weight();
    }
    match genesis::build(&c).unwrap_err() {
        GenesisError::FamilyBand(v) => {
            let codes: Vec<&str> = v.iter().map(|f| f.family.code()).collect();
            assert_eq!(codes, ["CYB", "CHE", "ALF"]);
        }
        e => panic!("unexpected {e:?}"),
    }
}

#[test]
fn blocks_pay_rewards_and_round_pools() {
    let mut d = Devnet::new();
    let user = key(10);
    let other = key(12).address();
    let tx = transfer(&user, 0, other, 100 * SWNM);
    let fee = tx.tx.fee;
    d.step(vec![tx]);

    let a = allocate(&TokenomicsParams::brief_defaults(Network::Devnet), 1, 10 * SWNM, fee);
    assert_eq!(d.balance(&other), 100 * SWNM);
    assert_eq!(d.balance(&user.address()), 1_900 * SWNM - fee);
    assert_eq!(d.account(&user.address()).nonce, 1);
    // Launch fund: 1 SWNM to the founder: 60% of the permanent 0.5 SWNM plus the extra 0.5 to
    // operations, 40% of the permanent part vesting (brief C.1, C.2, C.9).
    assert_eq!(d.balance(&protocol(DEV_FUND)), 80_000_000 + a.dust);
    assert_eq!(d.balance(&protocol(DEV_FUND_VESTING)), 20_000_000);
    assert_eq!(d.balance(&key(20).address()), a.winner);
    assert_eq!(d.balance(&protocol(BURN)), a.fee_burn);
    let totals = Overlay::new(&d.store).chain_totals().unwrap();
    assert_eq!((totals.height, totals.mined_supply, totals.round_pool), (1, 10 * SWNM, a.round_pool));
    assert_eq!(a.round_pool, 630_000_000, "ADR 0140: miners hold 90%, 70% of it for the shares");

    // Block 2 pays no share: round 1's pool is carried into block 2's pool and stays with the miners (ADR 0140 amended); the
    // operations account gets only block 2's own allocation.
    let ops_before = d.balance(&protocol(DEV_FUND));
    d.step(vec![]);
    assert_eq!(d.balance(&protocol(DEV_FUND)), ops_before + 80_000_000 + a.dust);
    let totals = Overlay::new(&d.store).chain_totals().unwrap();
    assert_eq!(totals.round_pool, 2 * a.round_pool, "the unpaid pool of round 1 is carried");

    // Block 3 pays round 2's replayed shares equally, from the carried pool as well; a share is paid at most a slot of the pool (ADR 0168).
    let leaves = d.share_round(&[30, 31, 32]);
    let block = d.mine(vec![], leaves.clone());
    d.apply(block).unwrap();
    let per_share = 2 * a.round_pool / swanomaly_primitives::params::SHARE_POOL_SLOTS;
    for leaf in &leaves {
        assert_eq!(d.balance(&leaf.miner()), sharer_part(per_share), "the builder keeps its part");
    }
    let totals = Overlay::new(&d.store).chain_totals().unwrap();
    assert_eq!(totals.mined_supply, 30 * SWNM);
    assert_eq!(d.store.root(), d.store.reference_root());

    // The state proves an account against the header's state root.
    let (value, proof) = d.store.prove(&StateKey::account(&other)).unwrap();
    let value = value.unwrap();
    assert!(proof.verify(
        &d.tip().state_root,
        &StateKey::account(&other).hash(),
        Some(&crate::jmt::value_hash(&value))
    ));
}

/// ADR 0131: a real genesis registers only the launch set; every entry must still be a catalog row.
#[test]
fn a_real_genesis_registers_only_the_active_tables() {
    let founders = vec![key(1), key(2), key(3)];
    let mut c = config(&founders);
    c.network = Network::Testnet;
    c.devnet_faucet.clear();
    for t in &mut c.tables {
        t.manifest_hash = [1; 32];
        t.package_hash = [2; 32];
        t.calibration_commitment = [3; 32];
    }
    // Twelve rows only, as the launch set: the genesis builds and exactly those twelve are drawn.
    c.tables.truncate(12);
    let g = genesis::build(&c).unwrap();
    assert_eq!(Overlay::new(&g.store).draw_candidates().unwrap().len(), 12);

    // A row that is not a catalog row is refused, whatever its other fields.
    let mut bad = c.clone();
    bad.tables[0].table_id = 1099;
    bad.tables[0].code = *b"ATM-99";
    assert_eq!(genesis::build(&bad).unwrap_err(), GenesisError::NotInCatalog(1099));
    // An id that disagrees with its code is refused too (the structural check of the entry catches it first).
    let mut bad = c.clone();
    bad.tables[0].code = bad.tables[1].code;
    assert_eq!(genesis::build(&bad).unwrap_err(), GenesisError::InvalidTable(bad.tables[0].table_id));

    // No table at all is refused on every network.
    let mut none = c.clone();
    none.tables.clear();
    assert_eq!(genesis::build(&none).unwrap_err(), GenesisError::NoTables);
    none.network = Network::Devnet;
    assert_eq!(genesis::build(&none).unwrap_err(), GenesisError::NoTables);
}

/// ADR 0132 (FQ-250, option a): the 2–8% family band binds a genesis of the full catalogue only. A mainnet launch set of
/// twelve tables with the same weight each (ADR 0135: ATM-11 included, no class difference, no family multiplier) is accepted and
/// its family shares are published.
#[test]
fn the_family_band_binds_the_full_catalogue_only() {
    const LAUNCH: [[u8; 6]; 12] = [
        *b"ATM-11", *b"ATM-03", *b"ATM-04", *b"OCE-01", *b"SWX-01", *b"GEO-08", *b"ENE-01", *b"CYB-01", *b"SPA-02",
        *b"MTH-02", *b"FIN-01", *b"PHY-12",
    ];
    let founders = vec![key(1), key(2), key(3)];
    let mut c = config(&founders);
    c.network = Network::Mainnet;
    c.devnet_faucet.clear();
    c.tokenomics = TokenomicsParams::brief_defaults(Network::Mainnet);
    for t in &mut c.tables {
        t.manifest_hash = [1; 32];
        t.package_hash = [2; 32];
        t.calibration_commitment = [3; 32];
        t.base_weight = swanomaly_primitives::family::CostClass::from_u8(t.cost_class).unwrap().default_base_weight();
    }
    let full = c.clone();
    c.tables.retain(|t| LAUNCH.contains(&t.code));
    assert_eq!(c.tables.len(), 12);
    for t in &mut c.tables {
        t.base_weight = genesis::LAUNCH_BASE_WEIGHT;
    }
    assert!(genesis::weights_are_equal(&c.tables));

    // Twelve tables in ten families cannot sit inside 2–8%, and the genesis is accepted all the same.
    // All ten families are over 8 % (ATM holds three tables, the nine others one each at 8.33 %).
    assert_eq!(genesis::family_band_violations(&c.tables).len(), 10);
    assert!(genesis::build(&c).is_ok());

    // The published shares: twelve tables at 100 make 1,200; ATM holds 300 of it (a quarter), every other family 100.
    let shares = genesis::family_shares(&c.tables);
    assert_eq!(shares.len(), 10);
    let atm = shares.iter().find(|f| f.family.code() == "ATM").unwrap();
    assert_eq!((atm.weight, atm.bps), (300, 2_500));
    let cyb = shares.iter().find(|f| f.family.code() == "CYB").unwrap();
    assert_eq!((cyb.weight, cyb.bps), (100, 833));
    let total_bps: u64 = shares.iter().map(|f| f.bps).sum();
    assert!((9_990..=10_000).contains(&total_bps), "{total_bps}");

    // One table at another weight is seen.
    c.tables[3].base_weight = 60;
    assert!(!genesis::weights_are_equal(&c.tables));

    // The full catalogue with the class weights is still refused (CYB, CHE and ALF under 2%, ADR 0010).
    assert!(genesis::is_full_catalogue(&full.tables));
    assert!(matches!(genesis::build(&full).unwrap_err(), GenesisError::FamilyBand(_)));
}

#[test]
fn invalid_blocks_fail_in_the_order_of_section_6_10() {
    let mut d = Devnet::new();
    d.step(vec![]);
    let good = d.mine(vec![transfer(&key(10), 0, key(12).address(), SWNM)], vec![]);
    assert!(d.validate(&good).is_ok());

    let mut b = good.clone();
    b.header.chain_id = 1;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Encoding);

    let mut b = good.clone();
    b.header.height += 1;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Parent);

    let mut b = good.clone();
    b.header.timestamp = d.tip().timestamp - 1_000;
    assert!(matches!(d.validate(&b).unwrap_err(), BlockError::Timestamp(_)));

    let mut b = good.clone();
    b.header.table_id = if good.header.table_id == 1001 { 1002 } else { 1001 };
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Header("table_id"));

    let mut b = good.clone();
    b.header.difficulty_bits += 1;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Header("difficulty_bits"));

    let mut b = good.clone();
    b.header.flags = 2;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Header("flags"));

    let mut b = good.clone();
    b.body.transactions.clear();
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::TxRoot);

    // A transaction replayed with a bad nonce is invalid even with a matching tx_root.
    let bad = d.mine(vec![], vec![]);
    let mut b = bad.clone();
    b.body.transactions = vec![transfer(&key(10), 5, key(12).address(), SWNM)];
    b.header.tx_root = swanomaly_primitives::block::tx_root(&b.body.transactions).unwrap();
    d.reseal(&mut b);
    assert!(matches!(d.validate(&b).unwrap_err(), BlockError::Transaction { index: 0, error: TxError::BadNonce }));

    // A share of another round (wrong height) or one that does not replay to its trace is refused.
    let mut leaves = d.share_round(&[30]);
    leaves[0].template.height += 1;
    let mut b = good.clone();
    b.body.share_payouts = leaves;
    b.header.share_root = share_root(&b.body.share_payouts).unwrap();
    d.reseal(&mut b);
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Shares("share template is not of this round"));
    let mut leaves = d.share_round(&[30]);
    leaves[0].trace_digest = [1; 32];
    let mut b = good.clone();
    b.body.share_payouts = leaves;
    b.header.share_root = share_root(&b.body.share_payouts).unwrap();
    d.reseal(&mut b);
    // The public ticket is checked before the replay (review F5): this share keeps the ticket of the true trace, which no longer
    // matches the digest it claims, so it is refused at the ticket. Either way it is refused.
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Shares("share ticket"));
    // A paid round with an empty payout list is fine; a payout list on the genesis round is not (height 1 here has a parent).

    let mut b = good.clone();
    b.header.state_root = [9; 32];
    d.reseal(&mut b);
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::StateRoot);

    // A trace digest whose ticket misses the hash target.
    let template_hash = good.header.template().hash().unwrap();
    let losing = (0u32..1_000_000)
        .map(|i| tagged_hash("test/lose", &i.to_le_bytes()))
        .find(|t| !ticket_wins_block(&ticket(t, &template_hash), good.header.difficulty_bits, good.header.rarity_bits))
        .unwrap();
    let mut b = good.clone();
    b.header.trace_digest = losing;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Ticket);

    // The winning attempt is replayed by the node: a trace digest that wins the ticket but is not the replay's is refused,
    // and so is a nonce that does not lead to the digest.
    let fake = (0u32..1_000_000)
        .map(|i| tagged_hash("test/fake", &i.to_le_bytes()))
        .find(|t| ticket_wins_block(&ticket(t, &template_hash), good.header.difficulty_bits, good.header.rarity_bits))
        .unwrap();
    let mut b = good.clone();
    b.header.trace_digest = fake;
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Replay("trace digest differs from the replay"));
    let mut b = good.clone();
    b.header.nonce = [7; 32];
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Replay("trace digest differs from the replay"));
    // A node without the engine of the drawn table cannot judge the block.
    d.engine.no_engine = true;
    assert_eq!(d.validate(&good).unwrap_err(), BlockError::Replay("engine"));
    d.engine.no_engine = false;
    assert!(d.validate(&good).is_ok());
}

#[test]
fn reorganisation_rolls_state_back() {
    let mut d = Devnet::new();
    let genesis_root = d.store.root();
    d.step(vec![transfer(&key(10), 0, key(12).address(), SWNM)]);
    let r1 = d.store.root();
    d.step(vec![]);
    let undo2 = d.undos.pop().unwrap();
    d.store.revert(undo2).unwrap();
    assert_eq!(d.store.root(), r1);
    let undo1 = d.undos.pop().unwrap();
    d.store.revert(undo1).unwrap();
    assert_eq!(d.store.root(), genesis_root);
    assert_eq!(d.balance(&key(12).address()), 0);
}

#[test]
fn rewards_mature_after_720_blocks_and_no_reorg_orphans_a_spent_reward() {
    // Brief B: one rule, from genesis: block rewards and share payouts mature after 720 blocks.
    let mut d = Devnet::new();
    let winner = key(20);
    let a = allocate(&TokenomicsParams::brief_defaults(Network::Devnet), 1, 10 * SWNM, 0);
    d.step(vec![]); // block 1: the winner earns 2.64 SWNM (launch fund)
    assert_eq!(d.balance(&winner.address()), a.winner, "the whole reward joins the balance");
    assert_eq!(
        Overlay::new(&d.store).maturing(&winner.address()).unwrap(),
        Maturing { credits: vec![MaturingCredit { height: 1, amount: a.winner }] }
    );
    // Block 2 pays round 1's single share (a slot of the pool, ADR 0168); it matures at block 722.
    let leaves = d.share_round(&[30]);
    let block = d.mine(vec![], leaves.clone());
    d.apply(block).unwrap();
    let sharer = key(30);
    let paid_share = sharer_part(a.round_pool / swanomaly_primitives::params::SHARE_POOL_SLOTS);
    assert_eq!(d.balance(&sharer.address()), paid_share);
    while d.height() < 719 {
        d.step(vec![]);
    }
    // Block 720 = maturity − 1 of the block-1 reward: unspendable.
    let spend = transfer(&winner, 0, key(12).address(), SWNM);
    assert_eq!(d.template(vec![spend.clone()], vec![]).executed.rejected, vec![(0, TxError::InsufficientFunds)]);
    // The operations account matures the same way; the vesting account cannot transfer at all.
    let view = Overlay::new(&d.store);
    let ops = protocol(DEV_FUND);
    // Only the 80% operations credit of block 1 matures here: unpaid round pools are carried to the next pool, not credited (ADR 0140 amended).
    let at = |h: u64| view.spendable(&ops, &view.account(&ops).unwrap(), h, false).unwrap();
    assert_eq!(at(721) - at(720), 80_000_000);
    d.step(vec![]);
    // Block 721 = maturity: spendable. Only the block-1 reward has matured.
    let too_much = transfer(&winner, 0, key(12).address(), a.winner);
    assert_eq!(d.template(vec![too_much], vec![]).executed.rejected, vec![(0, TxError::InsufficientFunds)]);
    // The share paid in block 2 is a slot of the pool (ADR 0168): spend half of it.
    let share_spend = transfer(&sharer, 0, key(12).address(), paid_share / 2);
    assert_eq!(
        d.template(vec![share_spend.clone()], vec![]).executed.rejected,
        vec![(0, TxError::InsufficientFunds)],
        "the share paid in block 2 matures at block 722"
    );
    d.step(vec![spend.clone()]);
    assert_eq!(d.balance(&key(12).address()), SWNM);
    assert_eq!(d.template(vec![share_spend], vec![]).executed.rejected, vec![]);
    assert_eq!(d.store.root(), d.store.reference_root());

    // An automatic reorganisation replaces at most 720 blocks (`DEEP_REORG_GUARD`): from tip 721
    // it reaches back to block 2 and leaves block 1, which earned the spent reward, in place. The
    // spend leaves with the reorganisation, and on the new branch it is invalid until block 721
    // again, so it can never outlive its reward.
    for _ in 0..720 {
        let undo = d.undos.pop().unwrap();
        d.store.revert(undo).unwrap();
        d.headers.pop();
        d.hashes.pop();
    }
    assert_eq!(d.height(), 1);
    assert_eq!(d.balance(&winner.address()), a.winner, "the spent reward survives");
    assert_eq!(d.balance(&key(12).address()), 0);
    assert_eq!(d.template(vec![spend], vec![]).executed.rejected, vec![(0, TxError::InsufficientFunds)]);
}

/// ADR 0158: with the release active, the coins that unlock leave `DEV_FUND_VESTING` for `DEV_FUND` at every block, to the cygnet; the locked part
/// stays and still funds sponsorships only; the total supply does not move; and with the release off nothing changes.
#[test]
fn unlocked_founder_coins_flow_to_the_fund_account_when_the_release_is_active() {
    let fund = protocol(DEV_FUND);
    let vesting = protocol(DEV_FUND_VESTING);
    let (mut on, mut off) = (Devnet::new(), Devnet::new());
    on.founder_release_from = 1;
    for _ in 0..300 {
        on.step(vec![]);
        off.step(vec![]);
    }
    let params = Overlay::new(&on.store).tokenomics().unwrap();
    let fv = Overlay::new(&on.store).founder_vesting().unwrap();
    let reserved = swanomaly_consensus::emission::founder_reserved(&fv, &params);
    // The vesting account holds its locked part and the floor kept for fees: everything else that unlocked was released.
    assert_eq!(on.balance(&vesting), reserved + swanomaly_primitives::params::FOUNDER_RELEASE_KEEP);
    assert!(reserved > 0);
    // The floor is spendable outside a sponsorship (a policy replacement can pay its fee); the locked part is not: the floor plus a fee is refused.
    let spendable = Overlay::new(&on.store)
        .spendable(&vesting, &Overlay::new(&on.store).account(&vesting).unwrap(), on.height() + 1, false)
        .unwrap();
    assert_eq!(spendable, swanomaly_primitives::params::FOUNDER_RELEASE_KEEP);
    // The same blocks without the release keep every coin on the vesting account.
    assert!(off.balance(&vesting) > reserved);
    // What left the vesting account arrived on the fund account, and nothing else was created or lost.
    let released = off.balance(&vesting) - on.balance(&vesting);
    assert!(released > 0);
    assert_eq!(on.balance(&fund), off.balance(&fund) + released);
    let total = |d: &Devnet| crate::tokenomics::snapshot(&d.store).unwrap().total_supply();
    assert_eq!(total(&on), total(&off));
    // The locked coins are still locked: a plain transfer out of the vesting account is refused.
    let signers = [(0, &on.founders[0]), (1, &on.founders[1])];
    let transfer_out = build(
        vesting,
        0,
        TxKind::Transfer {
            to: key(12).address(),
            amount: swanomaly_primitives::params::FOUNDER_RELEASE_KEEP,
            memo: vec![],
        },
        &signers,
    );
    assert_eq!(on.template(vec![transfer_out], vec![]).executed.rejected, vec![(0, TxError::InsufficientFunds)]);
}

/// ADR 0164: with a payout address in the genesis, the operations part, the release of the unlocked vesting coins and the dust go to that
/// address (the operations part with its 720-block maturity) and nothing lands on `DEV_FUND`; the chain holds the same total either way,
/// and without a payout address the credits go to `DEV_FUND` exactly as before.
#[test]
fn the_fund_pays_straight_to_the_payout_address_when_the_genesis_has_one() {
    let fund = protocol(DEV_FUND);
    let vesting = protocol(DEV_FUND_VESTING);
    let payout = key(40).address();
    let (mut direct, mut classic) = (Devnet::new_with(|c| c.founder_payout = Some(payout)), Devnet::new());
    direct.founder_release_from = 1;
    classic.founder_release_from = 1;
    for _ in 0..300 {
        direct.step(vec![]);
        classic.step(vec![]);
    }
    // The record is in the state, and only on the chain that asked for it.
    assert_eq!(Overlay::new(&direct.store).founder_payout().unwrap(), Some(payout));
    assert_eq!(Overlay::new(&classic.store).founder_payout().unwrap(), None);
    // Nothing reaches DEV_FUND any more; everything it would have received reached the payout address, to the cygnet.
    assert_eq!(direct.balance(&fund), 0);
    assert!(classic.balance(&fund) > 0);
    assert_eq!(direct.balance(&payout), classic.balance(&fund));
    // The vesting account behaves identically on both chains: the locked part stays, the unlocked part left.
    assert_eq!(direct.balance(&vesting), classic.balance(&vesting));
    // The operations part keeps its 720-block maturity on the payout address: at block 300 nothing of it is spendable yet except the
    // released and rounding coins, which arrive without a lock.
    let account = Overlay::new(&direct.store).account(&payout).unwrap();
    let spendable = Overlay::new(&direct.store).spendable(&payout, &account, direct.height() + 1, false).unwrap();
    assert!(spendable < account.balance, "the operations part is still maturing");
    assert!(spendable > 0, "the released vesting coins are spendable at once");
    let total = |d: &Devnet| crate::tokenomics::snapshot(&d.store).unwrap().total_supply();
    assert_eq!(total(&direct), total(&classic));
}

/// ADR 0164: a payout address that is a protocol account is refused at genesis.
#[test]
fn a_payout_address_that_is_a_protocol_account_is_refused() {
    for name in [DEV_FUND, DEV_FUND_VESTING, TABLE_COUNCIL] {
        let mut cfg = config(&[key(1), key(2), key(3)]);
        cfg.founder_payout = Some(protocol(name));
        assert!(matches!(genesis::build(&cfg), Err(GenesisError::PayoutIsProtocolAccount)), "{name}");
    }
}

/// ADR 0164: a genesis without a payout address writes no payout record, so its state is the one it had before the rule.
#[test]
fn a_genesis_without_a_payout_address_has_no_payout_record() {
    let g = genesis::build(&config(&[key(1), key(2), key(3)])).unwrap();
    assert_eq!(g.store.iter_kind(StateKind::FounderPayout).count(), 0);
    let h = genesis::build(&{
        let mut c = config(&[key(1), key(2), key(3)]);
        c.founder_payout = Some(key(40).address());
        c
    })
    .unwrap();
    assert_eq!(h.store.iter_kind(StateKind::FounderPayout).count(), 1);
    assert_ne!(g.hash, h.hash, "the payout address is committed by the genesis hash");
}

#[test]
fn founder_vesting_coins_fund_sponsorships_only() {
    // Brief C.3: vesting founder coins can be spent at any time, but only in SponsorTable.
    let mut d = Devnet::new();
    d.step(vec![]);
    d.step(vec![]);
    let vesting = protocol(DEV_FUND_VESTING);
    assert_eq!(d.balance(&vesting), 40_000_000);
    let signers = [(0, &d.founders[0]), (1, &d.founders[1])];
    let transfer_out =
        build(vesting, 0, TxKind::Transfer { to: key(12).address(), amount: 1_000, memo: vec![] }, &signers);
    assert_eq!(d.template(vec![transfer_out], vec![]).executed.rejected, vec![(0, TxError::InsufficientFunds)]);
    let sponsor =
        build(vesting, 0, TxKind::SponsorTable { table_id: 1011, amount: 28_800_000, duration_blocks: 720 }, &signers);
    let spend = 28_800_000 + sponsor.tx.fee;
    d.step(vec![sponsor]);
    assert_eq!(d.table(1011).sponsored_weight, 1);
    assert_eq!(d.balance(&vesting), 60_000_000 - spend);
    let fv = Overlay::new(&d.store).founder_vesting().unwrap();
    assert_eq!(fv.sponsored, spend, "the sponsorship consumed locked coins first");
    // The founder's three keys never receive testnet payouts (brief F.6).
    let mut c = config(&d.founders);
    c.allocations.push((d.founders[2].address(), SWNM));
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::BadAllocation);
}

#[test]
fn testnet_payouts_pay_ten_percent_after_maturity_and_vest_the_rest() {
    let mut d = Devnet::new();
    let user = key(11); // 1,000 SWNM testnet payout
    let view = Overlay::new(&d.store);
    let account = view.account(&user.address()).unwrap();
    // 10% at genesis, mature at block 720; 90% linear over 131,400 blocks (brief F.4).
    assert_eq!(view.spendable(&user.address(), &account, 1, false).unwrap(), 684_932);
    assert_eq!(view.spendable(&user.address(), &account, 719, false).unwrap(), 492_465_754);
    assert_eq!(view.spendable(&user.address(), &account, 720, false).unwrap(), 10_493_150_685);
    assert_eq!(view.spendable(&user.address(), &account, 131_400, false).unwrap(), 1_000 * SWNM);
    let p = view.testnet_participant(&user.address()).unwrap().unwrap();
    assert_eq!((p.payout, p.periods, p.bonus), (1_000 * SWNM, 0, 0));
    // A share payout to the participant's address in block 2 marks loyalty period 0.
    d.step(vec![]);
    let leaves = d.share_round(&[11]);
    let block = d.mine(vec![], leaves);
    d.apply(block).unwrap();
    let p = Overlay::new(&d.store).testnet_participant(&user.address()).unwrap().unwrap();
    assert_eq!(p.periods, 0b1);
}

#[test]
fn loyalty_bonus_is_minted_at_block_64800_only_when_earned() {
    // Brief F.5, computed at the end of block 64,800 (exercised on the state directly: a chain
    // of 64,800 blocks is too long for a unit test).
    let d = Devnet::new();
    let mut o = Overlay::new(&d.store);
    let loyal = key(41).address();
    let casual = key(40).address();
    let p = |periods| TestnetParticipant { payout: 400 * SWNM, periods, bonus: 0 };
    o.put(StateKey::testnet_participant(&loyal), &p(0b1_1100_0111)).unwrap();
    o.put(StateKey::testnet_participant(&casual), &p(0b0_0001_1111)).unwrap();
    crate::transition::settle_loyalty(&mut o).unwrap();
    assert_eq!(o.account(&loyal).unwrap().balance, 100 * SWNM, "6 of 9 periods: +25%");
    assert_eq!(o.account(&casual).unwrap().balance, 0, "5 of 9: never minted");
    assert_eq!(o.testnet_participant(&loyal).unwrap().unwrap().bonus, 100 * SWNM);
    // The bonus vests linearly over the next 64,800 blocks.
    let acct = o.account(&loyal).unwrap();
    assert_eq!(o.spendable(&loyal, &acct, 64_801, false).unwrap(), 154_321);
    assert_eq!(o.spendable(&loyal, &acct, 97_200, false).unwrap(), 50 * SWNM);
    assert_eq!(o.spendable(&loyal, &acct, 129_600, false).unwrap(), 100 * SWNM);
}

#[test]
fn vesting_multisig_and_templates_skip_invalid_transactions() {
    let mut d = Devnet::new();
    let user = key(11); // 1,000 SWNM: 10% mature at block 720, 90% vest over 131,400 blocks
    let too_much = transfer(&user, 0, key(12).address(), SWNM);
    let a = d.template(vec![too_much], vec![]);
    assert_eq!(a.executed.transactions, Vec::<SignedTransaction>::new());
    assert_eq!(a.executed.rejected, vec![(0, TxError::InsufficientFunds)]);

    let policy = MultisigPolicy::ed25519(2, &[user.public_key(), key(13).public_key(), key(14).public_key()], vec![0]);
    let create =
        build(user.address(), 0, TxKind::MultisigCreate { policy: policy.clone() }, &[(0, &user), (1, &key(13))]);
    d.step(vec![create]);
    assert_eq!(d.account(&user.address()).multisig, Some(policy));

    // A single signature no longer authorises the account; the required key must sign.
    let single = transfer(&user, 1, key(12).address(), SWNM / 1_000);
    let without_required = build(
        user.address(),
        1,
        TxKind::Transfer { to: key(12).address(), amount: SWNM / 1_000, memo: vec![] },
        &[(1, &key(13)), (2, &key(14))],
    );
    let ok = build(
        user.address(),
        1,
        TxKind::Transfer { to: key(12).address(), amount: SWNM / 1_000, memo: b"invoice-hash".to_vec() },
        &[(0, &user), (2, &key(14))],
    );
    let a = d.template(vec![single, without_required, ok], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::Unauthorised), (1, TxError::Unauthorised)]);
    assert_eq!(a.executed.transactions.len(), 1);
}

#[test]
fn stateless_rules() {
    let user = key(10);
    let good = transfer(&user, 0, key(12).address(), SWNM);
    assert!(exec::check_stateless(&good, CHAIN).is_ok());
    assert_eq!(exec::check_stateless(&good, 1).unwrap_err(), TxError::WrongChain);

    let mut cheap = good.clone();
    cheap.tx.fee -= 1;
    let cheap = sign(cheap.tx, &[(0, &user)]);
    assert_eq!(exec::check_stateless(&cheap, CHAIN).unwrap_err(), TxError::FeeTooLow);

    let memo =
        build(user.address(), 0, TxKind::Transfer { to: user.address(), amount: 0, memo: vec![0; 65] }, &[(0, &user)]);
    assert_eq!(exec::check_stateless(&memo, CHAIN).unwrap_err(), TxError::MemoTooLong);

    let mut forged = good.clone();
    forged.tx.nonce = 1;
    assert_eq!(exec::check_stateless(&forged, CHAIN).unwrap_err(), TxError::InvalidSignature);

    let dup = build(user.address(), 0, good.tx.kind.clone(), &[(0, &user), (0, &user)]);
    assert_eq!(exec::check_stateless(&dup, CHAIN).unwrap_err(), TxError::Unauthorised);

    let bad_policy = MultisigPolicy::ed25519(3, &[user.public_key(), key(13).public_key()], vec![]);
    let tx = build(user.address(), 0, TxKind::MultisigCreate { policy: bad_policy }, &[(0, &user)]);
    assert_eq!(exec::check_stateless(&tx, CHAIN).unwrap_err(), TxError::InvalidPolicy);
}

/// Adds the group order L (little endian) to the scalar S of an Ed25519 signature: the same value modulo L in a non-canonical encoding.
fn add_group_order_to_s(sig: &mut [u8; 64]) {
    let l: [u8; 32] = [
        0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
    ];
    let mut carry = 0u16;
    for (byte, add) in sig[32..].iter_mut().zip(l) {
        let v = u16::from(*byte) + u16::from(add) + carry;
        *byte = (v & 0xff) as u8;
        carry = v >> 8;
    }
    assert_eq!(
        carry, 0,
        "S + L still fits in 32 bytes (the encoding top bits are the only check a weakened verifier would make)"
    );
    assert_eq!(
        sig[63] & 0xe0,
        0,
        "S + L stays below 2^253: it passes the cheap top-bits check of a `legacy_compatibility` verifier"
    );
}

/// Gate 4 of ADR 0144 (finding S3): an Ed25519 signature whose scalar S is not below L is refused where the node decides, in
/// `check_stateless`, for an Ed25519 key and for the Ed25519 half of a hybrid key. `ed25519-dalek`'s `legacy_compatibility` feature
/// would let S + L through `verify_strict`; this test links the feature set of the node's validation path, so a feature unification
/// that turned it on would fail here.
#[test]
fn ed25519_scalar_not_below_l_is_refused_by_the_stateless_checks() {
    use swanomaly_crypto::auth::HybridKeyPair;
    use swanomaly_primitives::transaction::AuthSig;

    // An Ed25519 account.
    let user = key(10);
    let good = transfer(&user, 0, key(12).address(), SWNM);
    assert!(exec::check_stateless(&good, CHAIN).is_ok());
    let mut bad = good.clone();
    let Some(KeySignature { signature: AuthSig::Ed25519(sig), .. }) = bad.signatures.first_mut() else {
        panic!("an Ed25519 signature")
    };
    add_group_order_to_s(sig);
    assert_eq!(exec::check_stateless(&bad, CHAIN).unwrap_err(), TxError::InvalidSignature);

    // A hybrid account: the Ed25519 half is checked the same way, and a valid ML-DSA half does not rescue it.
    let pair = HybridKeyPair::from_ed25519_seed(&[10; 32]);
    let tx = Transaction {
        chain_id: CHAIN,
        sender: pair.address(),
        nonce: 0,
        fee: 1_000_000,
        kind: TxKind::Transfer { to: key(12).address(), amount: SWNM, memo: vec![] },
    };
    let id = tx.id().unwrap();
    let signature = pair.sign_deterministic(&id).unwrap();
    let hybrid =
        SignedTransaction { tx, signatures: vec![KeySignature { key_index: 0, key: pair.public_key(), signature }] };
    assert!(exec::check_stateless(&hybrid, CHAIN).is_ok());
    let mut bad = hybrid.clone();
    let Some(KeySignature { signature: AuthSig::Hybrid { ed25519, .. }, .. }) = bad.signatures.first_mut() else {
        panic!("a hybrid signature")
    };
    add_group_order_to_s(ed25519);
    assert_eq!(exec::check_stateless(&bad, CHAIN).unwrap_err(), TxError::InvalidSignature);
}

#[test]
fn sponsorship_and_registry() {
    let mut d = Devnet::new();
    d.fund_council();
    let h = d.height() + 1;

    // Sponsor ATM-11 with 10 weight for 720 blocks at 40,000 cygnets per weight-block.
    let user = key(10);
    let nonce = d.account(&user.address()).nonce;
    let sponsor = build(
        user.address(),
        nonce,
        TxKind::SponsorTable { table_id: 1011, amount: 288_000_000, duration_blocks: 720 },
        &[(0, &user)],
    );
    let id = sponsor.tx.id().unwrap();
    let burn_before = d.balance(&protocol(BURN));
    d.step(vec![sponsor.clone()]);
    assert_eq!(d.table(1011).sponsored_weight, 10);
    assert_eq!(d.balance(&protocol(SPONSORSHIP_POOL)), 144_000_000);
    let fee_burn = allocate(&TokenomicsParams::brief_defaults(Network::Devnet), 1, 10 * SWNM, sponsor.tx.fee).fee_burn;
    assert_eq!(d.balance(&protocol(BURN)), burn_before + 144_000_000 + fee_burn);
    let candidates = Overlay::new(&d.store).draw_candidates().unwrap();
    assert_eq!(candidates.iter().find(|c| c.table_id == 1011).unwrap().weight, 110);
    // The public read of running campaigns (ADR 0169 option A) lists it with its window and its pool.
    let running = Overlay::new(&d.store).sponsorships().unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(
        (running[0].id, running[0].table_id, running[0].weight, running[0].pool_remaining),
        (id, 1011, 10, 144_000_000)
    );
    assert_eq!(running[0].end_height - running[0].start_height, 720);
    let end = h + 1 + 720;
    let schedule = Overlay::new(&d.store).schedule(end).unwrap();
    assert_eq!(schedule, vec![ScheduledChange::SponsorshipEnd { id }]);
    // Release (ADR 0017): a block drawn on ATM-11 at the first height of the window takes one
    // share per remaining block; the campaign end sweeps the rest into that block's round pool.
    let mut o = Overlay::new(&d.store);
    let pool_before = o.chain_totals().unwrap().round_pool;
    exec::release_sponsorships(&mut o, 1011, h + 1).unwrap();
    let first = 144_000_000u64.div_ceil(720);
    assert_eq!(o.sponsorship(&id).unwrap().unwrap().pool_remaining, 144_000_000 - first);
    assert_eq!(o.chain_totals().unwrap().round_pool, pool_before + first);
    exec::release_sponsorships(&mut o, 1012, h + 2).unwrap();
    assert_eq!(
        o.sponsorship(&id).unwrap().unwrap().pool_remaining,
        144_000_000 - first,
        "other tables release nothing"
    );
    exec::release_sponsorships(&mut o, 1011, h + 720).unwrap();
    assert_eq!(o.sponsorship(&id).unwrap().unwrap().pool_remaining, 0, "the last block of the window takes everything");
    assert_eq!(o.chain_totals().unwrap().round_pool, pool_before + 144_000_000);
    assert_eq!(o.account(&protocol(SPONSORSHIP_POOL)).unwrap().balance, 0);
    exec::end_sponsorship(&mut o, &id).unwrap();
    assert_eq!(o.table(1011).unwrap().unwrap().sponsored_weight, 0);
    assert!(o.sponsorship(&id).unwrap().is_none(), "ended campaigns are removed");

    // A campaign that never gets drawn hands its whole pool to the round pool of its last block.
    let mut o = Overlay::new(&d.store);
    let pool_before = o.chain_totals().unwrap().round_pool;
    exec::end_sponsorship(&mut o, &id).unwrap();
    assert_eq!(o.chain_totals().unwrap().round_pool, pool_before + 144_000_000);

    // The Council deprecates a table at once and schedules a reweight with the 2,160-block delay.
    let h = d.height() + 1;
    let early = d.council_tx(
        0,
        TxKind::RegistryUpdate {
            action: RegistryAction::Reweight { table_id: 2001, base_weight: 80, activation_height: h + 2_159 },
        },
    );
    let a = d.template(vec![early], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::ActivationTooEarly)]);
    let reweight = d.council_tx(
        0,
        TxKind::RegistryUpdate {
            action: RegistryAction::Reweight { table_id: 2001, base_weight: 80, activation_height: h + 2_160 },
        },
    );
    let deprecate = d.council_tx(
        1,
        TxKind::RegistryUpdate { action: RegistryAction::Deprecate { table_id: 1002, emergency: true } },
    );
    let not_council = build(
        user.address(),
        d.account(&user.address()).nonce,
        TxKind::RegistryUpdate { action: RegistryAction::Retire { table_id: 1002 } },
        &[(0, &user)],
    );
    let a = d.template(vec![reweight.clone(), deprecate.clone(), not_council], vec![]);
    assert_eq!(a.executed.rejected, vec![(2, TxError::WrongSender)]);
    d.step(vec![reweight, deprecate]);
    assert_eq!(d.table(1002).status, TABLE_DEPRECATED);
    assert_eq!(Overlay::new(&d.store).draw_candidates().unwrap().len(), 227);
    assert_eq!(Overlay::new(&d.store).schedule(h + 2_160).unwrap().len(), 1);
}

#[test]
fn per_table_correction_moves_with_block_times() {
    let mut d = Devnet::new();
    d.step(vec![]);
    let drawn = d.tip().table_id;
    // A 120 s block gives e = log2(1) = 0: c_t unchanged.
    assert_eq!(d.table(drawn).c_t, 0);
    assert_eq!(d.tip().rarity_bits % 4_096, 0);
    // DRAFT-0175: held at 0 whatever the block times (the Devnet helper's own spacing, then many blocks).
    for _ in 0..64 {
        d.step(vec![]);
    }
    assert!(Overlay::new(&d.store).tables().unwrap().iter().all(|t| t.c_t == 0));
}

#[test]
fn work_terms_stay_at_zero_on_schedule_and_centred_when_blocks_are_fast() {
    let mut d = Devnet::new();
    let centred = |d: &Devnet| {
        let tables = Overlay::new(&d.store).tables().unwrap();
        let active: Vec<i64> = tables.iter().filter(|t| t.status == TABLE_ACTIVE).map(|t| t.u_t).collect();
        let n = i64::try_from(active.len()).unwrap();
        let sum: i64 = active.iter().sum();
        assert!((0..n).contains(&sum), "sum of the work terms {sum} outside [0, {n})");
        assert!(active.iter().all(|u| u.abs() <= 2 * U_T_CLAMP), "a work term left its clamp");
        active
    };
    // Blocks exactly on the 120 s target leave every term at 0.
    for _ in 0..6 {
        d.step(vec![]);
        assert!(centred(&d).iter().all(|u| *u == 0));
    }
    // Fast blocks: the drawn table's term rises against the others, and the sum stays centred.
    d.gap = 30;
    for _ in 0..40 {
        d.step(vec![]);
        centred(&d);
    }
    assert!(centred(&d).iter().any(|u| *u != 0), "no work term moved after 40 fast blocks");
}

#[test]
fn supply_figures_account_for_every_coin() {
    let swnm = CYGNETS_PER_SWNM;
    let mut net = Devnet::new();
    let at_genesis = crate::tokenomics::snapshot(&net.store).unwrap();
    // Devnet genesis creates the 2,000 SWNM faucet and one 1,000 SWNM testnet payout, no subsidy.
    assert_eq!(at_genesis.created(), 3_000 * swnm);
    assert_eq!(at_genesis.total_supply(), 3_000 * swnm);
    assert_eq!(at_genesis.testnet_payouts, 1_000 * swnm);
    assert_eq!(at_genesis.circulating_supply(), 3_000 * swnm - at_genesis.testnet_vesting_locked);

    for _ in 0..3 {
        net.step(Vec::new());
    }
    let faucet = key(10);
    net.step(vec![transfer(&faucet, 0, key(11).address(), swnm)]);
    let s = crate::tokenomics::snapshot(&net.store).unwrap();
    assert_eq!(s.created(), 3_000 * swnm + s.mined_supply, "no coin appears outside genesis and mining");
    assert!(s.burned > 0, "half of the fee is burned");
    assert_eq!(s.total_supply(), s.created() - s.burned);
    assert!(s.founder_vesting_locked > 0);
    let held =
        s.founder_vesting_locked + s.testnet_vesting_locked + s.loyalty_locked + s.sponsorship_pool + s.round_pool;
    assert_eq!(s.circulating_supply(), s.total_supply() - held);
}

/// ADR 0127: a table registered with a base weight of 0 is a training-only table. It is never drawn for the lottery
/// and cannot be sponsored (sponsoring would give it a drawing weight); every other table is unchanged.
#[test]
fn a_training_only_table_is_never_drawn_and_cannot_be_sponsored() {
    let sponsor_tx = |d: &Devnet| {
        let user = key(10);
        let nonce = d.account(&user.address()).nonce;
        build(
            user.address(),
            nonce,
            TxKind::SponsorTable { table_id: 1011, amount: 288_000_000, duration_blocks: 720 },
            &[(0, &user)],
        )
    };
    // Unchanged for a normal table: the same sponsorship is accepted.
    let normal = Devnet::new();
    assert_eq!(normal.template(vec![sponsor_tx(&normal)], vec![]).executed.rejected, vec![]);

    let d = Devnet::new_with(|c| {
        for t in &mut c.tables {
            if t.table_id == 1011 {
                t.base_weight = 0;
            }
        }
    });
    let candidates = Overlay::new(&d.store).draw_candidates().unwrap();
    assert_eq!(candidates.iter().find(|c| c.table_id == 1011).unwrap().weight, 0);
    // Over many beacons the drawn table is never the training-only one, and the others are still drawn.
    let mut drawn = std::collections::BTreeSet::new();
    for seed in 0..=255u8 {
        let mut ancestors = [[0u8; 32]; swanomaly_primitives::params::BEACON_DEPTH];
        for (i, a) in ancestors.iter_mut().enumerate() {
            *a = [seed.wrapping_add(i as u8); 32];
            a[1] = seed;
        }
        let table = swanomaly_consensus::draw::draw(&ancestors, &candidates).unwrap();
        assert_ne!(table, 1011, "a training-only table is never drawn");
        drawn.insert(table);
    }
    assert!(drawn.len() > 1, "the other tables are still drawn");
    assert_eq!(d.template(vec![sponsor_tx(&d)], vec![]).executed.rejected, vec![(0, TxError::TrainingOnlyTable)]);
}

// ---- Hybrid Ed25519 + ML-DSA-65 accounts (ADR 0134) ----

use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_primitives::transaction::{AuthKey, AuthSig};

/// A signer of either scheme.
trait AnySigner {
    fn auth_key(&self) -> AuthKey;
    fn auth_sig(&self, id: &Hash) -> AuthSig;
}

impl AnySigner for KeyPair {
    fn auth_key(&self) -> AuthKey {
        AuthKey::Ed25519(self.public_key())
    }
    fn auth_sig(&self, id: &Hash) -> AuthSig {
        AuthSig::Ed25519(self.sign(id))
    }
}

impl AnySigner for HybridKeyPair {
    fn auth_key(&self) -> AuthKey {
        self.public_key()
    }
    fn auth_sig(&self, id: &Hash) -> AuthSig {
        self.sign_deterministic(id).unwrap()
    }
}

fn sign_any(tx: Transaction, signers: &[(u8, &dyn AnySigner)]) -> SignedTransaction {
    let id = tx.id().unwrap();
    SignedTransaction {
        tx,
        signatures: signers
            .iter()
            .map(|(i, s)| KeySignature { key_index: *i, key: s.auth_key(), signature: s.auth_sig(&id) })
            .collect(),
    }
}

/// Like [`build`], for signers of either scheme.
fn build_any(sender: Address, nonce: u64, kind: TxKind, signers: &[(u8, &dyn AnySigner)]) -> SignedTransaction {
    let draft = sign_any(Transaction { chain_id: CHAIN, sender, nonce, fee: 0, kind: kind.clone() }, signers);
    let fee = minimum_fee(encode(&draft).unwrap().len());
    sign_any(Transaction { chain_id: CHAIN, sender, nonce, fee, kind }, signers)
}

#[test]
fn a_hybrid_account_signs_and_an_ed25519_half_does_not() {
    let mut d = Devnet::new();
    let faucet = key(10);
    let hy = HybridKeyPair::from_ed25519_seed(&[0x61; 32]);
    assert_eq!(hy.address().0[0], 0x01);

    // Fund the hybrid address like any other.
    let nonce = d.account(&faucet.address()).nonce;
    d.step(vec![transfer(&faucet, nonce, hy.address(), 100 * SWNM)]);
    assert_eq!(d.balance(&hy.address()), 100 * SWNM);

    // A hybrid transfer: both halves sign, the record is the 5,360 bytes of the design page.
    let kind = TxKind::Transfer { to: key(12).address(), amount: SWNM, memo: vec![] };
    let ok = build_any(hy.address(), 0, kind.clone(), &[(0, &hy)]);
    assert_eq!(encode(&ok.signatures[0]).unwrap().len(), 5_360);
    assert!(ok.tx.fee >= 53_600, "fee {}", ok.tx.fee);

    // Only the Ed25519 half of the same account, as a plain Ed25519 key: that key is another
    // account (version 0x00), so it cannot spend from the hybrid address.
    let ed_half = KeyPair::from_secret(&[0x61; 32]);
    let stripped = build_any(hy.address(), 0, kind, &[(0, &ed_half)]);
    let a = d.template(vec![stripped, ok.clone()], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::Unauthorised)]);
    assert_eq!(a.executed.transactions.len(), 1);
    let before = d.balance(&key(12).address());
    d.step(vec![ok]);
    assert_eq!(d.balance(&key(12).address()), before + SWNM);
    assert_eq!(d.account(&hy.address()).nonce, 1);
}

#[test]
fn an_ed25519_account_moves_to_a_hybrid_key_without_moving_funds() {
    let mut d = Devnet::new();
    let user = key(10);
    let hy = HybridKeyPair::from_ed25519_seed(&[0x62; 32]);
    let address = user.address();

    // Step 1: 2 of 2 over {own Ed25519 key, hybrid key}, signed by both. The address is unchanged.
    let both = MultisigPolicy { threshold: 2, keys: vec![user.auth_key(), hy.auth_key()], required: vec![] };
    let nonce = d.account(&address).nonce;
    let create = build_any(address, nonce, TxKind::MultisigCreate { policy: both.clone() }, &[(0, &user), (1, &hy)]);
    d.step(vec![create]);
    assert_eq!(d.account(&address).multisig, Some(both));

    // The old Ed25519 key alone can no longer spend.
    let kind = TxKind::Transfer { to: key(12).address(), amount: SWNM, memo: vec![] };
    let nonce = d.account(&address).nonce;
    let old_only = build_any(address, nonce, kind.clone(), &[(0, &user)]);
    let a = d.template(vec![old_only], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::Unauthorised)]);

    // Step 2: 1 of 1 over {hybrid key}, authorised by the current 2-of-2 policy.
    let only_hybrid = MultisigPolicy { threshold: 1, keys: vec![hy.auth_key()], required: vec![] };
    let update =
        build_any(address, nonce, TxKind::MultisigUpdate { policy: only_hybrid.clone() }, &[(0, &user), (1, &hy)]);
    d.step(vec![update]);
    assert_eq!(d.account(&address).multisig, Some(only_hybrid));

    // Now the old Ed25519 key is useless, the hybrid key spends, and the address is the same.
    let nonce = d.account(&address).nonce;
    let old_key = build_any(address, nonce, kind.clone(), &[(0, &user)]);
    let new_key = build_any(address, nonce, kind, &[(0, &hy)]);
    let a = d.template(vec![old_key, new_key.clone()], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::Unauthorised)]);
    d.step(vec![new_key]);
}

#[test]
fn a_founder_multisig_moves_to_hybrid_keys_by_policy_update() {
    let mut d = Devnet::new();
    d.fund_council();
    let council = protocol(TABLE_COUNCIL);
    let hybrids: Vec<HybridKeyPair> = (0..3).map(|i| HybridKeyPair::from_ed25519_seed(&[0x70 + i; 32])).collect();
    let new_policy = MultisigPolicy {
        threshold: 2,
        keys: hybrids.iter().map(HybridKeyPair::public_key).collect(),
        required: vec![],
    };
    let founders = [key(1), key(2), key(3)];
    let nonce = d.account(&council).nonce;
    // Each new key proves that it signs (ADR 0176).
    let message = key_rotation_message(CHAIN, &council, nonce, &new_policy).unwrap();
    let proofs = hybrids.iter().map(|h| h.sign_deterministic(&message).unwrap()).collect();
    let update = build_any(
        council,
        nonce,
        TxKind::MultisigRotate { policy: new_policy.clone(), proofs },
        &[(0, &founders[0]), (1, &founders[1])],
    );
    d.step(vec![update]);
    assert_eq!(d.account(&council).multisig, Some(new_policy));

    // The old founder keys can no longer move the account; two hybrid keys can.
    let kind = TxKind::Transfer { to: key(12).address(), amount: 1_000, memo: vec![] };
    let nonce = d.account(&council).nonce;
    let old = build_any(council, nonce, kind.clone(), &[(0, &founders[0]), (1, &founders[1])]);
    let new = build_any(council, nonce, kind, &[(0, &hybrids[0]), (2, &hybrids[2])]);
    let a = d.template(vec![old, new.clone()], vec![]);
    assert_eq!(a.executed.rejected, vec![(0, TxError::Unauthorised)]);
    d.step(vec![new]);
}

#[test]
fn hybrid_rules_of_the_stateless_check() {
    let hy = HybridKeyPair::from_ed25519_seed(&[0x63; 32]);
    let kind = TxKind::Transfer { to: key(12).address(), amount: 1, memo: vec![] };
    let good = build_any(hy.address(), 0, kind.clone(), &[(0, &hy)]);
    assert!(exec::check_stateless(&good, CHAIN).is_ok());

    // A tampered ML-DSA half fails, a tampered Ed25519 half fails.
    for flip_ml in [true, false] {
        let mut bad = good.clone();
        let AuthSig::Hybrid { ed25519, ml_dsa_65 } = &mut bad.signatures[0].signature else { panic!() };
        if flip_ml {
            ml_dsa_65[10] ^= 1;
        } else {
            ed25519[10] ^= 1;
        }
        assert_eq!(exec::check_stateless(&bad, CHAIN).unwrap_err(), TxError::InvalidSignature);
    }

    // The scheme of the signature must equal the scheme of its key.
    let mut mixed = good.clone();
    let AuthSig::Hybrid { ed25519, .. } = &good.signatures[0].signature else { panic!() };
    mixed.signatures[0].signature = AuthSig::Ed25519(*ed25519);
    assert_eq!(exec::check_stateless(&mixed, CHAIN).unwrap_err(), TxError::InvalidSignature);

    // Sixteen hybrid signers stay well below the block limit; equal key indexes are refused.
    let signers: Vec<(u8, &dyn AnySigner)> = (0..16).map(|i| (i, &hy as &dyn AnySigner)).collect();
    let sixteen = build_any(hy.address(), 0, kind.clone(), &signers);
    assert!(encode(&sixteen).unwrap().len() < 100_000);
    assert!(exec::check_stateless(&sixteen, CHAIN).is_ok());
    let repeated = build_any(hy.address(), 0, kind, &[(0, &hy), (0, &hy)]);
    assert_eq!(exec::check_stateless(&repeated, CHAIN).unwrap_err(), TxError::Unauthorised);
}

#[test]
fn a_policy_may_hold_hybrid_keys_but_not_a_malformed_ed25519_half() {
    let hy = HybridKeyPair::from_ed25519_seed(&[0x64; 32]);
    let ok = MultisigPolicy { threshold: 1, keys: vec![hy.auth_key()], required: vec![] };
    assert!(exec::validate_policy(&ok).is_ok());
    // An all-zero Ed25519 half is a small-order point.
    let AuthKey::Hybrid { ml_dsa_65, .. } = hy.auth_key() else { panic!() };
    let bad =
        MultisigPolicy { threshold: 1, keys: vec![AuthKey::Hybrid { ed25519: [0; 32], ml_dsa_65 }], required: vec![] };
    assert_eq!(exec::validate_policy(&bad).unwrap_err(), TxError::InvalidPolicy);
    // Duplicate keys are refused for hybrid keys too.
    let dup = MultisigPolicy { threshold: 1, keys: vec![hy.auth_key(), hy.auth_key()], required: vec![] };
    assert_eq!(exec::validate_policy(&dup).unwrap_err(), TxError::InvalidPolicy);
}

// ---- ADR 0142: every block trains the model of its table ----

/// A linear model of three features with zero weights on `table_id`.
fn model_genesis(table_id: u32) -> ModelGenesis {
    ModelGenesis {
        table_id,
        task_version: 1,
        dim: 3,
        hidden: 0,
        params: ModelParams { k: 32, h: 8, lr_q16: 32_768, clip: 262_144, baseline_q16: 6_554 },
        weights: vec![0; 4],
        data_hash: None,
    }
}

fn catalogue_ids() -> Vec<u32> {
    CATALOG.iter().map(|r| r.table_code().unwrap().table_id()).collect()
}

fn training(ids: impl IntoIterator<Item = u32>, start_height: u64) -> impl FnOnce(&mut GenesisConfig) {
    move |c| c.training = TrainingGenesis { start_height, models: ids.into_iter().map(model_genesis).collect() }
}

impl Devnet {
    fn model(&self, id: u32) -> Option<ModelRecord> {
        Overlay::new(&self.store).model(id).unwrap()
    }

    fn heldout(&self, id: u32) -> Option<swanomaly_primitives::state::HeldoutRecord> {
        Overlay::new(&self.store).heldout(id).unwrap()
    }
}

/// A trainer that does what a node skipping or botching the step would do.
#[derive(Clone, Copy)]
enum Faulty {
    /// Returns the weights unchanged and scores nothing.
    Skips,
    /// Does the stand-in's step and then moves one weight by one unit.
    OneUnitOff,
    /// Cannot compute the step.
    Fails,
    /// Returns one weight too many.
    WrongLength,
    /// Claims more held-out runs than it was given.
    ScoresTooMuch,
}

impl ModelTrainer for Faulty {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        let honest = StandInTrainer.train(r)?;
        match self {
            Faulty::Skips => Ok(Trained { weights: r.weights.to_vec(), heldout: HeldoutSums::default() }),
            Faulty::OneUnitOff => {
                let mut weights = honest.weights;
                weights[0] = weights[0].saturating_add(1);
                Ok(Trained { weights, ..honest })
            }
            Faulty::Fails => Err(TrainError::Failed),
            Faulty::WrongLength => {
                let mut weights = honest.weights;
                weights.push(0);
                Ok(Trained { weights, ..honest })
            }
            Faulty::ScoresTooMuch => {
                Ok(Trained { heldout: HeldoutSums { n: u32::from(r.params.h) + 1, ..honest.heldout }, ..honest })
            }
        }
    }
}

// ---- ADR 0149 part C: the genesis binds the dataset hash of a real-data model into the state ----

/// A genesis with a model on every registered table, each carrying `hash` as its dataset hash.
fn training_with_data(hash: Option<Hash>) -> impl FnOnce(&mut GenesisConfig) {
    move |c| {
        let models = c
            .tables
            .iter()
            .map(|t| {
                let mut m = model_genesis(t.table_id);
                m.data_hash = hash;
                m
            })
            .collect();
        c.training = TrainingGenesis { start_height: 0, models };
    }
}

#[test]
fn the_genesis_binds_the_dataset_hash_and_the_state_root_covers_it() {
    let (a, b) = ([0xAA; 32], [0xBB; 32]);
    let none = Devnet::new_with(training_with_data(None));
    let with_a = Devnet::new_with(training_with_data(Some(a)));
    let with_b = Devnet::new_with(training_with_data(Some(b)));
    let id = Overlay::new(&with_a.store).model_tables().unwrap()[0];
    assert_eq!(Overlay::new(&none.store).dataset(id).unwrap(), None);
    assert_eq!(Overlay::new(&with_a.store).dataset(id).unwrap().map(|d| d.hash), Some(a));
    assert_eq!(Overlay::new(&with_b.store).dataset(id).unwrap().map(|d| d.hash), Some(b));
    // Another file, or none, is another state: another genesis state root, hence another chain.
    let roots = [none.store.root(), with_a.store.root(), with_b.store.root()];
    assert!(
        roots[0] != roots[1] && roots[1] != roots[2] && roots[0] != roots[2],
        "the dataset hash is not in the state root"
    );
    // A genesis with no real-data model writes no dataset record at all (the state of every earlier genesis is unchanged).
    assert_eq!(none.store.iter_kind(StateKind::Dataset).count(), 0);
    assert_eq!(
        with_a.store.iter_kind(StateKind::Dataset).count(),
        Overlay::new(&with_a.store).model_tables().unwrap().len()
    );
}

/// A trainer that checks the hash the state passes it and does the stand-in's step.
struct ExpectsData(Option<Hash>);

impl ModelTrainer for ExpectsData {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        if r.data_hash != self.0 {
            return Err(TrainError::WrongData);
        }
        StandInTrainer.train(r)
    }
}

#[test]
fn a_training_step_receives_the_dataset_hash_of_the_genesis_and_a_wrong_one_refuses_the_block() {
    let hash = [0xCD; 32];
    let mut d = Devnet::new_with(training_with_data(Some(hash)));
    let mut refused = 0;
    for _ in 0..30 {
        d.trainer = Box::new(ExpectsData(Some(hash)));
        let b = d.mine(vec![], vec![]);
        if Overlay::new(&d.store).model(b.header.table_id).unwrap().is_some() {
            // A node whose trainer holds another file (or none) refuses the block of the trained table.
            for other in [Some([0xEE; 32]), None] {
                d.trainer = Box::new(ExpectsData(other));
                assert!(matches!(d.validate(&b), Err(BlockError::Train(_))));
            }
            refused += 1;
            d.trainer = Box::new(ExpectsData(Some(hash)));
        }
        d.apply(b).unwrap();
        if refused >= 2 {
            break;
        }
    }
    assert!(refused >= 2, "the trained table was never drawn");
}

#[test]
fn a_block_trains_the_model_of_its_table_and_no_other() {
    let ids = catalogue_ids();
    let with: Vec<u32> = ids.iter().copied().step_by(2).collect();
    let mut d = Devnet::new_with(training(with.clone(), 0));
    let (mut hit, mut miss) = (0, 0);
    for _ in 0..40 {
        let before: Vec<_> = ids.iter().map(|id| (d.model(*id), d.heldout(*id))).collect();
        d.step(vec![]);
        let drawn = d.tip().table_id;
        for (i, id) in ids.iter().enumerate() {
            let after = (d.model(*id), d.heldout(*id));
            if *id == drawn && with.contains(id) {
                let (old, new) = (before[i].0.as_ref().unwrap(), after.0.as_ref().unwrap());
                assert_eq!(new.version, old.version + 1);
                assert_ne!(new.weights, old.weights);
                assert_eq!((new.dim, new.hidden, new.params, new.task_version), (old.dim, old.hidden, old.params, 1));
                // Before height 720 nothing is scored: the window exists, empty, in window 0.
                let held = after.1.unwrap();
                assert_eq!((held.window, held.n, held.frozen), (0, 0, None));
                hit += 1;
            } else {
                assert_eq!(before[i], after, "table {id} changed while table {drawn} was drawn");
                if *id == drawn {
                    miss += 1;
                }
            }
        }
    }
    assert!(hit > 3 && miss > 3, "the draw gave {hit} model blocks and {miss} other blocks");
    assert!(d.model(ids[1]).is_none() && d.heldout(ids[1]).is_none());
}

#[test]
fn nothing_trains_before_the_start_height_and_a_chain_without_models_is_unchanged() {
    let ids = catalogue_ids();
    let mut d = Devnet::new_with(training(ids.clone(), 12));
    for _ in 0..11 {
        d.step(vec![]);
        assert!(ids.iter().all(|id| d.model(*id).unwrap().version == 0));
        assert_eq!(d.store.iter_kind(StateKind::Heldout).count(), 0);
    }
    assert_eq!(d.height(), 11);
    d.step(vec![]);
    assert_eq!(d.model(d.tip().table_id).unwrap().version, 1);

    // Off: the models exist but no block trains them.
    let mut off = Devnet::new_with(training(ids.clone(), swanomaly_primitives::params::TRAINING_OFF));
    for _ in 0..5 {
        off.step(vec![]);
    }
    assert!(ids.iter().all(|id| off.model(*id).unwrap().version == 0));

    // No model in the genesis: no training key anywhere and the same blocks as before this change.
    let mut plain = Devnet::new();
    for _ in 0..3 {
        plain.step(vec![]);
    }
    for kind in [StateKind::Model, StateKind::Heldout, StateKind::TrainingParams] {
        assert_eq!(plain.store.iter_kind(kind).count(), 0);
    }
}

#[test]
fn the_state_root_commits_to_the_training_step() {
    let ids = catalogue_ids();
    let honest = Devnet::new_with(training(ids.clone(), 0));
    let block = honest.mine(vec![], vec![]);
    assert!(honest.validate(&block).is_ok());
    // Every kind of botched step gives another state root or a refusal, and the honest node refuses the block.
    for (fault, expected) in [
        (Faulty::Skips, Some(BlockError::StateRoot)),
        (Faulty::OneUnitOff, Some(BlockError::StateRoot)),
        (Faulty::Fails, None),
        (Faulty::WrongLength, None),
        (Faulty::ScoresTooMuch, None),
    ] {
        let mut bad = Devnet::new_with(training(ids.clone(), 0));
        bad.trainer = Box::new(fault);
        let Some(expected) = expected else {
            // The botched trainer cannot even build the block; an honest block checked by it is refused, never accepted.
            let verdict = bad.validate(&block);
            assert!(matches!(verdict, Err(BlockError::Train(_))), "{verdict:?}");
            continue;
        };
        let forged = bad.mine(vec![], vec![]);
        assert_ne!(forged.header.state_root, block.header.state_root);
        assert_eq!(honest.validate(&forged).unwrap_err(), expected);
    }
}

#[test]
fn a_window_closes_every_720_blocks_into_a_frozen_record() {
    let ids = catalogue_ids();
    let mut d = Devnet::new_with(training(ids.clone(), 0));
    let mut steps_in_window_1 = std::collections::BTreeMap::<u32, u64>::new();
    for h in 1..=1_439u64 {
        d.step(vec![]);
        if h >= 720 {
            *steps_in_window_1.entry(d.tip().table_id).or_default() += 1;
        }
        if h == 719 {
            // Window 0 had no held-out run: the window moves on and nothing is frozen.
            for id in &ids {
                if let Some(rec) = d.heldout(*id) {
                    assert_eq!((rec.window, rec.n, rec.frozen), (1, 0, None));
                }
            }
        }
        if h == 1_438 {
            // One block before the close the window is still open and holds the scored runs so far.
            let drawn = steps_in_window_1.keys().copied().next().unwrap();
            let rec = d.heldout(drawn).unwrap();
            assert_eq!((rec.window, rec.frozen), (1, None));
            assert!(rec.n > 0);
        }
    }
    assert_eq!(d.height(), 1_439);
    let mut frozen_count = 0;
    for id in &ids {
        let Some(rec) = d.heldout(*id) else { continue };
        let model = d.model(*id).unwrap();
        assert_eq!((rec.window, rec.n, rec.score_num, rec.baseline_num), (2, 0, 0, 0));
        let steps = steps_in_window_1.get(id).copied().unwrap_or(0);
        if steps == 0 {
            assert!(rec.frozen.is_none());
            continue;
        }
        let f = rec.frozen.expect("a window with scored runs is frozen");
        assert_eq!((f.window, f.n, f.model_version), (1, 8 * steps, model.version));
        assert!(f.first_version <= f.model_version && f.score_num > 0 && f.baseline_num > 0);
        frozen_count += 1;
    }
    assert!(frozen_count > 100, "{frozen_count} models were frozen");
    // The next window opens at 1,440 and accumulates again.
    d.step(vec![]);
    let drawn = d.tip().table_id;
    let rec = d.heldout(drawn).unwrap();
    assert_eq!((rec.window, rec.n), (2, 8));
    assert!(rec.frozen.is_some() || !steps_in_window_1.contains_key(&drawn));
}

#[test]
fn the_seeds_of_a_step_are_domain_separated_fixed_width_hashes() {
    use crate::train::{heldout_seed, train_seed};
    let (parent, height, table) = ([0x11u8; 32], 1_234u64, 1_003u32);
    let concat = |tag: &str, i: u32| {
        let mut bytes = parent.to_vec();
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&table.to_le_bytes());
        bytes.extend_from_slice(&i.to_le_bytes());
        tagged_hash(tag, &bytes)
    };
    for i in [0u32, 1, 31] {
        assert_eq!(train_seed(&parent, height, table, i), concat("swanomaly/v1/train", i));
        assert_eq!(heldout_seed(&parent, height, table, i), concat("swanomaly/v1/heldout", i));
    }
    assert_ne!(train_seed(&parent, height, table, 0), heldout_seed(&parent, height, table, 0));
    assert_ne!(train_seed(&parent, height, table, 0), train_seed(&parent, height + 1, table, 0));
    assert_ne!(train_seed(&parent, height, table, 0), train_seed(&parent, height, table + 1, 0));
    assert_ne!(train_seed(&parent, height, table, 0), train_seed(&parent, height, table, 1));
}

type ModelEdit = Box<dyn Fn(&mut ModelGenesis)>;

#[test]
fn genesis_rejects_bad_models() {
    let id = catalogue_ids()[0];
    let bad: [(&str, ModelEdit); 8] = [
        ("unknown table", Box::new(|m| m.table_id = 999_999)),
        ("weights do not fit the shape", Box::new(|m| m.weights.push(0))),
        ("no inputs", Box::new(|m| (m.dim, m.weights) = (0, vec![0]))),
        ("hidden layer too large", Box::new(|m| m.hidden = 33)),
        ("no training seeds", Box::new(|m| m.params.k = 0)),
        ("too many held-out seeds", Box::new(|m| m.params.h = 65)),
        ("learning rate zero", Box::new(|m| m.params.lr_q16 = 0)),
        ("baseline above one", Box::new(|m| m.params.baseline_q16 = 65_537)),
    ];
    for (what, edit) in bad {
        let founders = vec![key(1), key(2), key(3)];
        let mut cfg = config(&founders);
        let mut m = model_genesis(id);
        edit(&mut m);
        let bad_id = m.table_id;
        cfg.training = TrainingGenesis { start_height: 0, models: vec![m] };
        assert_eq!(genesis::build(&cfg).unwrap_err(), GenesisError::InvalidModel(bad_id), "{what}");
    }
    let founders = vec![key(1), key(2), key(3)];
    let mut cfg = config(&founders);
    cfg.training = TrainingGenesis { start_height: 0, models: vec![model_genesis(id), model_genesis(id)] };
    assert_eq!(genesis::build(&cfg).unwrap_err(), GenesisError::InvalidModel(id), "duplicate model");
}

/// Counts the replays it is asked for and refuses them all.
struct CountingRefusal(std::sync::atomic::AtomicUsize);

impl AttemptReplay for CountingRefusal {
    fn replay(&self, _t: u32, _v: u32, _seed: &Hash, _b: i64) -> Result<Replayed, ReplayError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(ReplayError::NoEngine)
    }
}

/// Review F5: a share whose public ticket is wrong is refused before any simulator runs. The accept and reject outcome is the same
/// for every input (a conjunction of the same conditions), only the cheap condition is tested first.
#[test]
fn a_share_with_a_wrong_ticket_is_refused_before_its_replay() {
    let round = transition::RoundParams {
        height: 5,
        prev_hash: [7; 32],
        table_id: 1011,
        table_version: 1,
        difficulty_bits: 20 * BIT_UNIT,
        rarity_bits: 10 * BIT_UNIT,
    };
    let template = Template {
        version: swanomaly_primitives::params::PROTOCOL_VERSION,
        chain_id: CHAIN,
        height: round.height,
        prev_hash: round.prev_hash,
        timestamp: T0,
        table_id: round.table_id,
        table_version: round.table_version,
        difficulty_bits: round.difficulty_bits,
        rarity_bits: round.rarity_bits,
        flags: 0,
        tx_root: [0; 32],
        share_root: [0; 32],
        state_root: [0; 32],
        miner: Address::from_ed25519_public_key(&[1; 32]),
    };
    let leaf = ShareLeaf { template, nonce: [3; 32], trace_digest: [4; 32], ticket: [0xFF; 32] };
    let replay = CountingRefusal(std::sync::atomic::AtomicUsize::new(0));
    let err = transition::check_share(CHAIN, &round, &leaf, &replay).unwrap_err();
    assert_eq!(err, BlockError::Shares("share ticket"));
    assert_eq!(replay.0.load(std::sync::atomic::Ordering::SeqCst), 0, "no replay for a ticket that cannot pass");
}

/// Review F6 (genesis builder check, not a chain rule): the founder payout address never holds a testnet-program allocation or a faucet
/// entry, as the founder's keys and the protocol accounts do not (brief F.6).
#[test]
fn the_founder_payout_address_never_receives_a_testnet_allocation() {
    let payout = key(40).address();
    let mut c = config(&[key(1), key(2), key(3)]);
    c.founder_payout = Some(payout);
    c.allocations.push((payout, SWNM));
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::BadAllocation);

    let mut c = config(&[key(1), key(2), key(3)]);
    c.founder_payout = Some(payout);
    c.devnet_faucet.push((payout, SWNM));
    assert_eq!(genesis::build(&c).unwrap_err(), GenesisError::BadAllocation);

    // Another address still receives its allocation, and without a payout address nothing changes.
    let mut c = config(&[key(1), key(2), key(3)]);
    c.founder_payout = Some(payout);
    c.allocations.push((key(41).address(), SWNM));
    assert!(genesis::build(&c).is_ok());
}

/// Review F7: a mainnet genesis carries exactly the tokenomics of the brief (ADR 0087, 0115, 0128, 0147, pinned by the frozen
/// parameters); another network may set other values inside the range checks.
#[test]
fn a_mainnet_genesis_pins_the_tokenomics_of_the_brief() {
    use swanomaly_primitives::state::TokenomicsParams;
    type Edit = Box<dyn Fn(&mut TokenomicsParams)>;
    let brief = TokenomicsParams::brief_defaults(Network::Mainnet);
    assert_eq!(genesis::check_tokenomics_for(Network::Mainnet, &brief), Ok(()));
    let edits: [(&str, Edit); 10] = [
        ("slow_start_blocks", Box::new(|t| t.slow_start_blocks -= 1)),
        ("slow_start_initial_bps", Box::new(|t| t.slow_start_initial_bps -= 1)),
        ("founder_operations_bps", Box::new(|t| t.founder_operations_bps -= 1)),
        ("founder_vesting_blocks", Box::new(|t| t.founder_vesting_blocks -= 1)),
        ("testnet_ceiling", Box::new(|t| t.testnet_ceiling -= 1)),
        ("testnet_conversion_cap", Box::new(|t| t.testnet_conversion_cap -= 1)),
        ("testnet_tswnm_per_swnm", Box::new(|t| t.testnet_tswnm_per_swnm += 1)),
        ("dev_fund_bps", Box::new(|t| t.dev_fund_bps -= 1)),
        ("launch_dev_fund_bps", Box::new(|t| t.launch_dev_fund_bps += 1)),
        ("launch_fund_blocks", Box::new(|t| t.launch_fund_blocks -= 1)),
    ];
    for (what, edit) in &edits {
        let mut t = brief;
        edit(&mut t);
        assert_eq!(
            genesis::check_tokenomics_for(Network::Mainnet, &t),
            Err(GenesisError::TokenomicsNotBrief),
            "{what}"
        );
        // In range, so the other networks accept it.
        assert_eq!(genesis::check_tokenomics_for(Network::Testnet, &t), Ok(()), "{what}");
    }
}

// ADR 0168: a listed share is paid at most pool / SHARE_POOL_SLOTS and the rest of the pool is carried.
#[test]
fn a_single_listed_share_is_paid_a_slot_and_the_rest_is_carried() {
    let mut d = Devnet::new();
    d.step(vec![]);
    d.step(vec![]);
    let all = d.share_round(&[30, 31, 32, 33]);
    assert_eq!(all.len(), 4);
    let one: Vec<ShareLeaf> = all.iter().filter(|l| l.miner() == key(33).address()).cloned().collect();
    assert_eq!(one.len(), 1);
    let single = d.mine(vec![], one);
    d.apply(single).expect("a block that lists one share is valid");
    let pool = allocate(&TokenomicsParams::brief_defaults(Network::Devnet), 1, 10 * SWNM, 0).round_pool;
    let paid = d.balance(&key(33).address());
    assert!(
        paid > 0 && paid <= 2 * pool / swanomaly_primitives::params::SHARE_POOL_SLOTS,
        "one share is paid at most a slot of the pool of two rounds"
    );
    for m in [30, 31, 32] {
        assert_eq!(d.balance(&key(m).address()), 0, "a share that is not listed is paid nothing, its value is carried");
    }
}

// ADR 0177: shares are those of the block's own round, the builder gets a part of each one it lists, and nothing is created or lost.
#[test]
fn listing_shares_pays_their_miners_and_the_builder_out_of_the_pool() {
    let (mut d, mut quiet) = (Devnet::new(), Devnet::new());
    let pool = |d: &Devnet| Overlay::new(&d.store).chain_totals().unwrap().round_pool;
    let mut paid = 0u64;
    for n in 0..8u8 {
        let miners: Vec<u8> = (30..31 + n % 4).collect();
        let shares = d.share_round(&miners);
        let value = pool(&d) / swanomaly_primitives::params::SHARE_POOL_SLOTS;
        let builder = d.balance(&key(20).address());
        let before: u64 = shares.iter().map(|s| d.balance(&s.miner())).sum();
        let block = d.mine(vec![], shares.clone());
        d.apply(block).unwrap();
        quiet.step(vec![]);
        let listed = shares.len() as u64;
        let after: u64 = shares.iter().map(|s| d.balance(&s.miner())).sum();
        assert_eq!(after - before, listed * sharer_part(value));
        let winner = allocate(&TokenomicsParams::brief_defaults(Network::Devnet), d.height(), 10 * SWNM, 0).winner;
        assert_eq!(d.balance(&key(20).address()) - builder, winner + listed * (value - sharer_part(value)));
        paid += listed * value;
        assert_eq!(pool(&d) + paid, pool(&quiet));
    }
    let (with, without) =
        (crate::tokenomics::snapshot(&d.store).unwrap(), crate::tokenomics::snapshot(&quiet.store).unwrap());
    assert_eq!((with.mined_supply, with.created()), (without.mined_supply, without.created()));
}

// A share of the round a block closed can no longer be listed, so it cannot be computed after the fact or paid twice.
#[test]
fn a_share_of_a_closed_round_is_refused() {
    let mut d = Devnet::new();
    d.step(vec![]);
    let late = d.share_round(&[30]);
    d.step(vec![]);
    let mut b = d.mine(vec![], vec![]);
    b.body.share_payouts = late;
    b.header.share_root = share_root(&b.body.share_payouts).unwrap();
    d.reseal(&mut b);
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Shares("share template is not of this round"));
}

// A share computed on a competing block of the same height must not be paid: everything about it is right for its own parent (ticket and
// replay included), so only the parent check can refuse it (ADR 0177). The same for a share of another difficulty (ADR 0151).
#[test]
fn a_share_of_another_parent_or_difficulty_is_refused() {
    let mut d = Devnet::new();
    d.step(vec![]);
    let good = d.share_round(&[30]).remove(0);
    let regrind = |template: Template| {
        let template_hash = template.hash().unwrap();
        let (nonce, digest) = (0u32..1_000_000)
            .map(|i| {
                let nonce = tagged_hash("test/share-nonce", &i.to_le_bytes());
                (nonce, MockReplay::digest(&attempt_seed(&template_hash, &nonce)))
            })
            .find(|(_, t)| {
                ticket_wins_share(&ticket(t, &template_hash), template.difficulty_bits, template.rarity_bits)
            })
            .unwrap();
        ShareLeaf { template, nonce, trace_digest: digest, ticket: ticket(&digest, &template_hash) }
    };
    let sibling = Template { prev_hash: [7; 32], ..good.template.clone() };
    let easier = Template { difficulty_bits: good.template.difficulty_bits - 1, ..good.template.clone() };
    for template in [sibling, easier] {
        let leaf = regrind(template);
        let mut b = d.mine(vec![], vec![]);
        b.body.share_payouts = vec![leaf];
        b.header.share_root = share_root(&b.body.share_payouts).unwrap();
        d.reseal(&mut b);
        assert_eq!(d.validate(&b).unwrap_err(), BlockError::Shares("share template is not of this round"));
    }
    // The unchanged share is accepted: the refusals above are due to the changed field alone.
    let block = d.mine(vec![], vec![good]);
    d.apply(block).unwrap();
}

// A block of the previous protocol version is refused, whatever else it holds (programs of the previous share rule, ADR 0177).
#[test]
fn a_block_of_another_protocol_version_is_refused() {
    let mut d = Devnet::new();
    d.step(vec![]);
    let mut b = d.mine(vec![], vec![]);
    b.header.version -= 1;
    d.reseal(&mut b);
    assert_eq!(d.validate(&b).unwrap_err(), BlockError::Encoding);
}

// ---- ADR 0172 (PROPOSED): a training-only model table trains on every block and changes nothing the miners see ----

/// The seven launch tables (ADR 0135, ADR 0166).
const LAUNCH_IDS: [u32; 7] = [1003, 1004, 9001, 9004, 8006, 15001, 23012];
/// SPA-10, the training-only table of the draft.
const TESS: u32 = 8010;

/// The seven launch tables at one weight, a model on each, and, with `eighth`, SPA-10 at weight 0 with its own model.
fn launch(eighth: bool) -> impl FnOnce(&mut GenesisConfig) {
    move |c| {
        c.tables.retain(|t| LAUNCH_IDS.contains(&t.table_id));
        for t in &mut c.tables {
            t.base_weight = genesis::LAUNCH_BASE_WEIGHT;
        }
        let mut models: Vec<ModelGenesis> = LAUNCH_IDS.iter().map(|id| model_genesis(*id)).collect();
        if eighth {
            c.tables.push(tess_entry(&c.tables[0]));
            models.push(model_genesis(TESS));
        }
        c.training = TrainingGenesis { start_height: 0, models };
    }
}

fn tess_entry(like: &swanomaly_primitives::transaction::TableEntry) -> swanomaly_primitives::transaction::TableEntry {
    let mut e = like.clone();
    e.table_id = TESS;
    e.code = *b"SPA-10";
    e.family = *b"SPA";
    e.sigil = 10;
    e.public_name = "TESS light-curve vetting".into();
    e.base_weight = 0;
    e.work_offset = 0;
    e
}

/// Two chains in lockstep, one with the seven tables, one with the seven and SPA-10: the second executes every block on the same chain
/// view as the first (same parent, ancestors and timestamps). Draw, difficulty, allocation and every state entry except the three of
/// SPA-10 are identical, block after block, across two held-out windows.
#[test]
fn a_training_only_model_table_changes_nothing_the_miners_see() {
    let mut seven = Devnet::new_with(launch(false));
    let mut eight = Devnet::new_with(launch(true));
    let tess_keys = [StateKey::table(TESS), StateKey::model(TESS), StateKey::heldout(TESS)];
    let weights = |d: &Devnet| {
        Overlay::new(&d.store).draw_candidates().unwrap().into_iter().filter(|c| c.weight > 0).collect::<Vec<_>>()
    };
    assert_eq!(weights(&seven), weights(&eight));
    let mut drawn_tables = std::collections::BTreeSet::new();
    for h in 1..=1_500u64 {
        // Uneven block times, so that the difficulty corrections of the drawn tables really move.
        let gap = 30 + (h * 37) % 400;
        (seven.gap, eight.gap) = (gap, gap);
        let txs = if h % 50 == 0 {
            let faucet = key(10);
            let nonce = seven.account(&faucet.address()).nonce;
            vec![transfer(&faucet, nonce, key(12).address(), SWNM / 100)]
        } else {
            vec![]
        };
        let a = seven.template(txs.clone(), vec![]);
        let request = TemplateRequest {
            miner: key(20).address(),
            timestamp: seven.tip().timestamp + gap,
            candidates: txs,
            share_payouts: vec![],
        };
        let b = seven
            .with_view(|v| transition::assemble(&eight.store, v, &request, &eight.engine, eight.trainer.as_ref()))
            .unwrap();
        assert_eq!(
            (a.template.table_id, a.template.difficulty_bits, a.template.rarity_bits),
            (b.template.table_id, b.template.difficulty_bits, b.template.rarity_bits),
            "block {h}"
        );
        assert_eq!(a.executed.allocation, b.executed.allocation, "block {h}");
        assert_eq!(a.executed.tx_root, b.executed.tx_root);
        drawn_tables.insert(a.template.table_id);
        let block = seven.seal(&a, vec![]);
        seven.apply(block).unwrap();
        eight.store.commit(b.executed.changes).unwrap();
        let others = |d: &Devnet| {
            d.store
                .entries()
                .filter(|(k, _)| !tess_keys.contains(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Vec<_>>()
        };
        if h % 100 == 1 || h == 1_439 || h == 1_500 {
            assert_eq!(others(&seven), others(&eight), "block {h}");
        }
        // The extra step ran: one version per block, drawn or not.
        assert_eq!(eight.model(TESS).unwrap().version, h);
    }
    assert_eq!(drawn_tables, LAUNCH_IDS.into_iter().collect(), "every launch table was drawn and SPA-10 never");
    assert_eq!(seven.store.len() + 3, eight.store.len());
    assert_eq!(eight.table(TESS).u_t, 0, "no work term on a table nobody mines");
    // Window 1 (blocks 720..1439) scored H runs a block for SPA-10, far more than for any drawn table.
    let frozen = eight.heldout(TESS).unwrap().frozen.unwrap();
    assert_eq!((frozen.window, frozen.n, frozen.first_version, frozen.model_version), (1, 720 * 8, 719, 1_439));
    for id in LAUNCH_IDS {
        assert!(eight.heldout(id).unwrap().frozen.unwrap().n < 720 * 8);
    }
}

/// The extra step is part of block validity: a node that skips it, or trains on another file, refuses every block, whatever the table
/// drawn; and undoing a block restores the weights of the one before.
#[test]
fn the_extra_step_is_committed_by_the_state_root_and_undone_with_the_block() {
    struct SkipsTess;
    impl ModelTrainer for SkipsTess {
        fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
            if r.table_id == TESS {
                return Ok(Trained { weights: r.weights.to_vec(), heldout: HeldoutSums::default() });
            }
            StandInTrainer.train(r)
        }
    }
    struct NoTessFile;
    impl ModelTrainer for NoTessFile {
        fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
            if r.table_id == TESS { Err(TrainError::WrongData) } else { StandInTrainer.train(r) }
        }
    }
    let mut d = Devnet::new_with(launch(true));
    for _ in 0..5 {
        d.step(vec![]);
    }
    let block = d.mine(vec![], vec![]);
    d.trainer = Box::new(SkipsTess);
    assert_eq!(d.validate(&block).unwrap_err(), BlockError::StateRoot);
    d.trainer = Box::new(NoTessFile);
    assert_eq!(d.validate(&block).unwrap_err(), BlockError::Train("the dataset is not the one the genesis binds"));
    d.trainer = Box::new(StandInTrainer);
    let before = d.model(TESS).unwrap();
    d.apply(block).unwrap();
    assert_ne!(d.model(TESS).unwrap().weights, before.weights);
    let root = d.headers[d.headers.len() - 2].state_root;
    d.store.revert(d.undos.pop().unwrap()).unwrap();
    assert_eq!((d.model(TESS).unwrap(), d.store.root()), (before, root));
}

/// The Table Council can still stop the extra step: a deprecated table is no longer trained.
#[test]
fn a_deprecated_training_only_table_stops_training() {
    let mut d = Devnet::new_with(launch(true));
    d.fund_council();
    let stop = d.council_tx(
        0,
        TxKind::RegistryUpdate { action: RegistryAction::Deprecate { table_id: TESS, emergency: true } },
    );
    d.step(vec![stop]);
    let at = d.model(TESS).unwrap().version;
    for _ in 0..5 {
        d.step(vec![]);
    }
    assert_eq!(d.model(TESS).unwrap().version, at);
}

/// ADR 0172 and 0174: the Table Council cannot give a training-only model table a draw weight, by `Reweight` or by `Upgrade` (it has
/// no simulator: once drawn, the nodes would stop). No `Upgrade` passes at all, and a `Reweight` of a drawn table stands.
#[test]
fn a_training_only_model_table_cannot_be_given_a_draw_weight() {
    let mut d = Devnet::new_with(launch(true));
    d.fund_council();
    let entry = |d: &Devnet, weight: u32| {
        let mut e = d.table(TESS).entry;
        (e.version, e.base_weight, e.activation_height) = (e.version + 1, weight, 100_000);
        e
    };
    let reweight = |table_id| RegistryAction::Reweight { table_id, base_weight: 80, activation_height: 100_000 };
    for (action, expected) in [
        (reweight(TESS), vec![(0, TxError::TrainingOnlyTable)]),
        (RegistryAction::Upgrade(entry(&d, 80)), vec![(0, TxError::TrainingOnlyTable)]),
        (RegistryAction::Upgrade(entry(&d, 0)), vec![(0, TxError::InvalidRegistryAction)]),
        (reweight(LAUNCH_IDS[0]), vec![]),
    ] {
        let tx = d.council_tx(0, TxKind::RegistryUpdate { action: action.clone() });
        assert_eq!(d.template(vec![tx], vec![]).executed.rejected, expected, "{action:?}");
    }
}

/// ADR 0176: a mainnet never starts with a founder policy that one lost or stolen key can freeze or take. The devnet keeps the freedom.
#[test]
fn a_mainnet_genesis_refuses_a_founder_policy_below_the_floor() {
    let mut good = config(&[key(1), key(2), key(3)]);
    launch(true)(&mut good);
    good.network = Network::Mainnet;
    good.devnet_faucet.clear();
    good.tokenomics = TokenomicsParams::brief_defaults(Network::Mainnet);
    for t in good.tables.iter_mut().filter(|t| t.table_id != TESS) {
        (t.manifest_hash, t.package_hash, t.calibration_commitment) = ([1; 32], [2; 32], [3; 32]);
    }
    assert!(genesis::build(&good).is_ok(), "2 of 3, three different keys");
    let keys = |n: &[u8]| n.iter().map(|i| key(*i).public_key()).collect::<Vec<_>>();
    let weak = [
        ("1 of 3", MultisigPolicy::ed25519(1, &keys(&[1, 2, 3]), vec![])),
        ("3 of 3", MultisigPolicy::ed25519(3, &keys(&[1, 2, 3]), vec![])),
        ("2 of 2", MultisigPolicy::ed25519(2, &keys(&[1, 2]), vec![])),
        ("a required key", MultisigPolicy::ed25519(2, &keys(&[1, 2, 3]), vec![0])),
    ];
    for (what, policy) in weak {
        for council in [false, true] {
            let mut bad = good.clone();
            if council {
                bad.table_council_policy = policy.clone();
            } else {
                bad.dev_fund_policy = policy.clone();
            }
            assert_eq!(genesis::build(&bad).unwrap_err(), GenesisError::WeakFounderPolicy, "{what}");
            bad.network = Network::Devnet;
            bad.tokenomics = TokenomicsParams::brief_defaults(Network::Devnet);
            assert!(genesis::build(&bad).is_ok(), "{what} on the devnet");
        }
    }
}

/// The public-network genesis accepts a table outside the catalogue, without package or calibration, only when it is a training-only
/// model table.
#[test]
fn only_a_training_only_model_table_needs_no_catalogue_row_and_no_package() {
    let mut good = config(&[key(1), key(2), key(3)]);
    launch(true)(&mut good);
    good.network = Network::Mainnet;
    good.devnet_faucet.clear();
    good.tokenomics = TokenomicsParams::brief_defaults(Network::Mainnet);
    for t in good.tables.iter_mut().filter(|t| t.table_id != TESS) {
        (t.manifest_hash, t.package_hash, t.calibration_commitment) = ([1; 32], [2; 32], [3; 32]);
    }
    assert!(genesis::build(&good).is_ok());
    let mut no_model = good.clone();
    no_model.training.models.retain(|m| m.table_id != TESS);
    assert_eq!(genesis::build(&no_model).unwrap_err(), GenesisError::NotInCatalog(TESS));
    let mut drawable = good.clone();
    drawable.tables.last_mut().unwrap().base_weight = 100;
    assert_eq!(genesis::build(&drawable).unwrap_err(), GenesisError::NotInCatalog(TESS));
    let mut unfilled = good.clone();
    unfilled.tables[0].package_hash = [0; 32];
    assert!(matches!(genesis::build(&unfilled).unwrap_err(), GenesisError::UnfilledHashes(_)));
}

/// The cost of a whole scratch copy of the state, as the number of accounts grows: the node builds and copies one to check a block of a
/// side branch before it stores it.
#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn measure_the_cost_of_a_scratch_copy_of_the_state() {
    let genesis = Devnet::new().store;
    for accounts in [1_000u32, 10_000, 100_000] {
        let mut values: std::collections::BTreeMap<StateKey, Vec<u8>> =
            genesis.entries().map(|(k, v)| (k.clone(), v.clone())).collect();
        for i in 0..accounts {
            let mut a = [0u8; 21];
            a[..4].copy_from_slice(&i.to_le_bytes());
            values.insert(StateKey::account(&Address(a)), vec![0u8; 18]);
        }
        let entries = values.len();
        let start = std::time::Instant::now();
        let built = Store::from_values(values).unwrap();
        let build_time = start.elapsed();
        let start = std::time::Instant::now();
        let copy = built.clone();
        eprintln!("MEASURE state entries={entries} build={build_time:?} copy={:?}", start.elapsed());
        assert_eq!(copy.root(), built.root());
    }
}
