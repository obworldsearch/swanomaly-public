//! No transaction adds a table or a table version: after any sequence, the registry holds the entries of the genesis, weights
//! apart, so the simulator and calibration curve the genesis was checked against still play each of them.

use super::*;

fn entries_of_the_genesis(c: &Chain<'_>) {
    let tables = c.view.tables().unwrap();
    assert_eq!(tables.len(), c.genesis_entries.len(), "height {}: no table enters after the genesis", c.height);
    for t in tables {
        let at_genesis = &c.genesis_entries[&t.entry.table_id];
        let weight_apart = TableEntry { base_weight: t.entry.base_weight, ..at_genesis.clone() };
        assert_eq!(t.entry, weight_apart, "height {}: only the weight changes", c.height);
    }
}

#[test]
fn no_transaction_adds_a_table_or_a_version() {
    let g = genesis_with(&[100, 60]);
    let mut c = Chain::new(&g, entries_of_the_genesis);
    for t in 0..2 {
        assert_eq!(c.send(Op::Add { t }), Err(TxError::InvalidRegistryAction));
        assert_eq!(c.send(Op::Upgrade { t }), Err(TxError::InvalidRegistryAction));
    }
    c.send(Op::Reweight { t: 0, weight: u32::MAX, late: 0 }).unwrap();
    c.advance(10_000);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]
    #[test]
    fn no_sequence_of_council_transactions_changes_an_entry(weights in weights(), steps in sequence()) {
        let g = genesis_with(&weights);
        Chain::new(&g, entries_of_the_genesis).run(steps);
    }
}
