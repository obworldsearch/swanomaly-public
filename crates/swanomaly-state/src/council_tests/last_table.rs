//! The last drawable table stays: whatever the Council signs, in whatever order, with delayed changes pending and several
//! activating at one height, a table that can be drawn remains.

use swanomaly_consensus::draw::{beacon_input, draw};
use swanomaly_primitives::params::REGISTRY_ACTIVATION_DELAY;
use swanomaly_primitives::state::TABLE_ACTIVE;

use super::*;

fn one_table_is_drawn(c: &Chain<'_>) {
    assert!(!c.drawable().is_empty(), "height {}: no drawable table, the chain is stopped", c.height);
    let beacon = beacon_input(&[[c.height.to_le_bytes()[0]; 32]], &[9; 32]);
    let drawn = draw(&beacon, &c.view.draw_candidates().unwrap()).expect("a table is drawn");
    assert_eq!(c.view.table(drawn).unwrap().unwrap().status, TABLE_ACTIVE);
}

#[test]
fn the_last_drawable_table_is_never_deprecated() {
    let g = genesis_with(&[100, 100, 0]);
    let mut c = Chain::new(&g, one_table_is_drawn);
    let weightless = c.weightless();
    let weighted: Vec<usize> = (0..3).filter(|t| *t != weightless).collect();
    c.send(Op::Deprecate { t: weighted[0], emergency: true }).unwrap();
    // A training-only table does not count: the last weighted one stays, emergency or not.
    for emergency in [true, false] {
        assert_eq!(c.send(Op::Deprecate { t: weighted[1], emergency }), Err(TxError::InvalidRegistryAction));
    }
    // And the training-only table itself can go.
    c.send(Op::Deprecate { t: weightless, emergency: true }).unwrap();
    c.advance(10_000);
    assert_eq!(c.drawable(), vec![c.id(weighted[1])]);
}

#[test]
fn delayed_deprecations_of_every_table_at_one_height_keep_one() {
    let g = genesis_with(&[100, 60, 25]);
    let mut c = Chain::new(&g, one_table_is_drawn);
    for t in 0..3 {
        c.send(Op::Deprecate { t, emergency: false }).unwrap();
    }
    c.advance(1 + REGISTRY_ACTIVATION_DELAY - 1);
    assert_eq!(c.drawable().len(), 3);
    c.advance(1 + REGISTRY_ACTIVATION_DELAY);
    // In the order they were signed: the first two go, the third is skipped.
    assert_eq!(c.drawable(), vec![c.id(2)]);
}

#[test]
fn an_emergency_deprecation_while_others_are_pending_keeps_one() {
    let g = genesis_with(&[100, 100, 100]);
    let mut c = Chain::new(&g, one_table_is_drawn);
    c.send(Op::Deprecate { t: 0, emergency: false }).unwrap();
    c.send(Op::Deprecate { t: 1, emergency: false }).unwrap();
    c.height = 100;
    c.send(Op::Deprecate { t: 2, emergency: true }).unwrap();
    c.advance(10_000);
    assert_eq!(c.drawable(), vec![c.id(1)]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]
    #[test]
    fn no_sequence_of_council_transactions_empties_the_draw(weights in weights(), steps in sequence()) {
        let g = genesis_with(&weights);
        Chain::new(&g, one_table_is_drawn).run(steps);
    }
}
