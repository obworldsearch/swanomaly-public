//! A table of weight 0 is never given a draw weight: it has no attempt to play.

use super::*;

fn weight_zero_stays(c: &Chain<'_>) {
    for (id, at_genesis) in &c.genesis_entries {
        if at_genesis.base_weight == 0 {
            let now = c.view.table(*id).unwrap().unwrap().entry.base_weight;
            assert_eq!(now, 0, "height {}: table {id} of weight 0 was given a draw weight", c.height);
        }
    }
}

#[test]
fn a_table_of_weight_zero_is_never_given_a_weight() {
    let g = genesis_with(&[100, 0]);
    let mut c = Chain::new(&g, weight_zero_stays);
    let weightless = c.weightless();
    assert_eq!(c.send(Op::Reweight { t: weightless, weight: 80, late: 0 }), Err(TxError::TrainingOnlyTable));
    // By an Upgrade either, whether the entry is otherwise accepted or not.
    let current = c.view.table(c.id(weightless)).unwrap().unwrap().entry;
    let weighted =
        TableEntry { version: 2, base_weight: 80, activation_height: 1 + REGISTRY_ACTIVATION_DELAY, ..current };
    let upgrade = TxKind::RegistryUpdate { action: RegistryAction::Upgrade(weighted) };
    let stx = c.sign(upgrade);
    let ctx = TxContext { chain_id: CHAIN, height: c.height };
    assert_eq!(exec::apply(&mut c.view, &ctx, &stx), Err(TxError::TrainingOnlyTable));
    // The other table is reweighted as before, and never to 0.
    assert_eq!(c.send(Op::Reweight { t: 1 - weightless, weight: 0, late: 0 }), Err(TxError::InvalidRegistryAction));
    c.send(Op::Reweight { t: 1 - weightless, weight: 5, late: 0 }).unwrap();
    c.advance(10_000);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]
    #[test]
    fn no_sequence_of_council_transactions_weighs_a_training_only_table(weights in weights(), steps in sequence()) {
        let g = genesis_with(&weights);
        Chain::new(&g, weight_zero_stays).run(steps);
    }
}
