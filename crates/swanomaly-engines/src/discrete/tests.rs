use super::*;

fn seed(i: u8) -> [u8; 32] {
    [i; 32]
}

#[test]
fn bitset_bits_and_bytes() {
    let mut b = BitSet::new(70);
    assert_eq!((b.len(), b.count()), (70, 0));
    assert!(b.insert(0) && b.insert(9) && b.insert(69));
    assert!(!b.insert(70));
    assert!(b.contains(9) && !b.contains(8) && !b.contains(1_000));
    assert_eq!(b.count(), 3);
    let bytes = b.to_le_bytes();
    assert_eq!(bytes.len(), 9);
    assert_eq!((bytes[0], bytes[1], bytes[8]), (1, 2, 0b10_0000));
    b.remove(9);
    b.remove(500);
    assert!(!b.contains(9) && b.contains(69));
    b.clear();
    assert_eq!(b.count(), 0);
}

#[test]
fn fisher_yates_is_a_deterministic_permutation() {
    let mut a: Vec<u32> = (0..1_000).collect();
    let mut b = a.clone();
    fisher_yates(&mut a, &mut Prng::substream(&seed(1), 1));
    fisher_yates(&mut b, &mut Prng::substream(&seed(1), 1));
    assert_eq!(a, b);
    let mut sorted = a.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..1_000).collect::<Vec<_>>());
    assert_ne!(a, sorted);
    // A partial reshuffle keeps the prefix.
    let mut c = a.clone();
    fisher_yates_from(&mut c, 600, &mut Prng::substream(&seed(1), 17));
    assert_eq!(c[..600], a[..600]);
    assert_ne!(c[600..], a[600..]);
    let mut empty: [u32; 0] = [];
    fisher_yates_from(&mut empty, 3, &mut Prng::substream(&seed(1), 1));
}

#[test]
fn fisher_yates_is_uniform_on_three_items() {
    // 6 permutations, 60,000 shuffles: each about 10,000 (5 sigma ≈ 456).
    let mut counts = [0u32; 6];
    let mut prng = Prng::substream(&seed(2), 1);
    for _ in 0..60_000 {
        let mut v = [0u8, 1, 2];
        fisher_yates(&mut v, &mut prng);
        let idx = usize::from(v[0]) * 2 + usize::from(v[1] > v[2]);
        counts[idx] += 1;
    }
    assert!(counts.iter().all(|c| c.abs_diff(10_000) < 456), "{counts:?}");
}

/// Naive clique count by enumerating every subset (test oracle).
fn naive_cliques(adj: &[u64], n: usize, j: u32) -> u64 {
    let mut total = 0;
    for mask in 0u64..(1 << n) {
        if mask.count_ones() != j {
            continue;
        }
        let ok = (0..n).filter(|v| mask >> v & 1 == 1).all(|v| (adj[v] | 1 << v) & mask == mask);
        total += u64::from(ok);
    }
    total
}

#[test]
fn clique_counts_match_enumeration() {
    let mut prng = Prng::substream(&seed(3), 1);
    for _ in 0..20 {
        let n = 12;
        let mut adj = [0u64; 12];
        for u in 0..n {
            for v in u + 1..n {
                if prng.next_u32() & 1 == 1 {
                    adj[u] |= 1 << v;
                    adj[v] |= 1 << u;
                }
            }
        }
        for j in 0..=6 {
            assert_eq!(count_cliques(&adj, (1 << n) - 1, j), naive_cliques(&adj, n, j), "j = {j}");
        }
    }
    // Complete graph K_10: C(10, j).
    let adj: Vec<u64> = (0..10).map(|v| ((1u64 << 10) - 1) & !(1 << v)).collect();
    assert_eq!(count_cliques(&adj, (1 << 10) - 1, 5), 252);
    assert_eq!(count_cliques(&adj, (1 << 10) - 1, 3), 120);
}

#[test]
fn difference_set_matches_the_sidon_verifier() {
    // Optimal Golomb ruler with 5 marks (length 11): 0, 1, 4, 9, 11 (OEIS A003022 gives G(5) = 11).
    let mut d = DifferenceSet::new(20);
    for x in [0, 1, 4, 9, 11] {
        assert!(d.admissible(x), "{x}");
        d.insert(x);
    }
    assert!(is_sidon(d.elements()));
    // 2 makes difference 1 again (2 − 1), 5 repeats 4 (5 − 1 = 4 − 0), 7 is not, 6 is the
    // midpoint of 1 and 11.
    assert!(!d.admissible(2) && !d.admissible(5) && !d.admissible(6) && !d.admissible(4));
    assert!(!d.admissible(21));
    assert!(!is_sidon(&[0, 1, 2]) && !is_sidon(&[0, 3, 3]) && is_sidon(&[]) && is_sidon(&[5]));
    // Random insertion orders agree with the verifier at every step.
    let mut prng = Prng::substream(&seed(4), 1);
    for _ in 0..50 {
        let mut order: Vec<u32> = (0..=60).collect();
        fisher_yates(&mut order, &mut prng);
        let mut set = DifferenceSet::new(60);
        for x in order {
            let mut with: Vec<u32> = set.elements().to_vec();
            with.push(x);
            let ok = set.admissible(x);
            assert_eq!(ok, is_sidon(&with));
            if ok {
                set.insert(x);
            }
        }
        assert!(is_sidon(set.elements()));
        set.clear();
        assert!(set.is_empty());
        // Clearing removed every difference: any two values are admissible again.
        assert!(set.admissible(0));
        set.insert(0);
        assert!(set.admissible(1) && set.admissible(60));
    }
}

#[test]
fn u256_arithmetic() {
    let a = U256::from_u128(u128::MAX);
    let b = a.checked_add_u64(1).unwrap();
    assert_eq!(b, U256([0, 0, 1, 0]));
    assert_eq!((b.bit_len(), a.bit_len(), U256::ZERO.bit_len(), U256::ONE.bit_len()), (129, 128, 0, 1));
    assert_eq!(b.shr1(), U256([0, 1 << 63, 0, 0]));
    assert_eq!(b.shr(128), U256::ONE);
    assert_eq!(b.shr(1), b.shr1());
    assert_eq!(b.shr(300), U256::ZERO);
    assert!(U256([0, 0, 0, u64::MAX]).checked_add(&U256([0, 0, 0, 1])).is_none());
    assert!(b > a);
    assert!(U256::ONE.is_one() && U256::ONE.is_odd());
    assert_eq!(a.low_u128(), u128::MAX);
    let (top, s) = b.top64();
    assert_eq!((top, s), (1 << 63, 65));
    assert_eq!(U256::from_u128(5).top64(), (5, 0));
    assert_eq!(b.to_le_bytes()[16], 1);
}

#[test]
fn log2_units_is_exact_at_powers_of_two_and_monotone() {
    for k in [0u32, 1, 17, 63, 64, 65, 130, 200] {
        let v = U256::ONE.checked_add(&U256::ZERO).unwrap();
        let mut p = v;
        for _ in 0..k {
            p = p.checked_add(&p).unwrap();
        }
        assert_eq!(log2_units(&p), i64::from(k) * 65_536, "2^{k}");
    }
    assert_eq!(log2_units(&U256::ZERO), i64::MIN);
    // log2(3) = 1.58496…: floor in 1/65,536 units is 103,872.
    assert_eq!(log2_units(&U256::from_u128(3)), 103_872);
    let mut last = i64::MIN;
    for v in [1u128, 2, 3, 1_000, 1 << 70, (1 << 70) + (1 << 40), u128::MAX] {
        let l = log2_units(&U256::from_u128(v));
        assert!(l >= last);
        last = l;
    }
}
