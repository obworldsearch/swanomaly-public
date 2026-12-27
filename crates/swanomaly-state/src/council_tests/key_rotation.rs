//! A founder policy is replaced only with proof that every new key signs, and never goes below two signatures with a spare key
//! (ADR 0176). The invariant, over random sequences of replacements: the account keeps a policy that can still sign after losing any
//! one key and that no single key can use.

use swanomaly_consensus::rules::minimum_fee;
use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_primitives::address::protocol_accounts::{DEV_FUND, DEV_FUND_VESTING};
use swanomaly_primitives::params::FOUNDER_RELEASE_KEEP;
use swanomaly_primitives::state::Account;
use swanomaly_primitives::transaction::{AuthKey, AuthSig, key_rotation_message};

use super::*;

const COUNCIL: &str = TABLE_COUNCIL;

fn ed(i: u8) -> KeyPair {
    KeyPair::from_secret(&[i; 32])
}

fn hybrid(i: u8) -> HybridKeyPair {
    HybridKeyPair::from_ed25519_seed(&[i; 32])
}

fn policy(threshold: u8, members: &[u8]) -> MultisigPolicy {
    MultisigPolicy::ed25519(threshold, &members.iter().map(|i| ed(*i).public_key()).collect::<Vec<_>>(), vec![])
}

fn hybrid_policy(threshold: u8, members: &[u8]) -> MultisigPolicy {
    let keys = members.iter().map(|i| hybrid(*i).public_key()).collect();
    MultisigPolicy { threshold, keys, required: vec![] }
}

/// The proofs of `members`, in order, for a replacement of `account` at `nonce`.
fn proofs(account: &str, nonce: u64, new: &MultisigPolicy, members: &[u8]) -> Vec<AuthSig> {
    let message = key_rotation_message(CHAIN, &protocol(account), nonce, new).unwrap();
    members.iter().map(|i| AuthSig::Ed25519(ed(*i).sign(&message))).collect()
}

fn hybrid_proofs(account: &str, nonce: u64, new: &MultisigPolicy, members: &[u8]) -> Vec<AuthSig> {
    let message = key_rotation_message(CHAIN, &protocol(account), nonce, new).unwrap();
    members.iter().map(|i| hybrid(*i).sign_deterministic(&message).unwrap()).collect()
}

/// `kind` from `account`, signed by the given (index, key) pairs.
fn signed(account: &str, nonce: u64, kind: TxKind, signers: &[(u8, u8)]) -> SignedTransaction {
    let tx = Transaction { chain_id: CHAIN, sender: protocol(account), nonce, fee: FEE, kind };
    let id = tx.id().unwrap();
    let signatures =
        signers.iter().map(|(at, k)| KeySignature::ed25519(*at, ed(*k).public_key(), ed(*k).sign(&id))).collect();
    SignedTransaction { tx, signatures }
}

/// The founder accounts of a devnet genesis, each with keys 1, 2 and 3 (2 of 3) and coins to pay fees.
fn chain(g: &Genesis) -> Overlay<'_> {
    let mut view = Overlay::new(&g.store);
    for name in [TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING] {
        view.credit(&protocol(name), 1_000 * CYGNETS_PER_SWNM).unwrap();
    }
    view
}

fn apply(view: &mut Overlay<'_>, stx: &SignedTransaction) -> Result<(), TxError> {
    let checkpoint = view.checkpoint();
    let result = exec::apply(view, &TxContext { chain_id: CHAIN, height: 1 }, stx).map(|_| ());
    if result.is_err() {
        view.rollback(checkpoint);
    }
    result
}

fn rotate(
    view: &mut Overlay<'_>,
    account: &str,
    nonce: u64,
    new: &MultisigPolicy,
    members: &[u8],
) -> Result<(), TxError> {
    let kind = TxKind::MultisigRotate { policy: new.clone(), proofs: proofs(account, nonce, new, members) };
    apply(view, &signed(account, nonce, kind, &[(0, 1), (1, 2)]))
}

fn policy_on_chain(view: &Overlay<'_>, account: &str) -> MultisigPolicy {
    view.account(&protocol(account)).unwrap().multisig.unwrap()
}

#[test]
fn a_replacement_with_every_proof_is_accepted_on_each_founder_account() {
    let g = genesis_with(&[100]);
    for account in [TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING] {
        let mut view = chain(&g);
        // Key 3 is lost: a new key 4 takes its place, signed by the two others.
        let new = policy(2, &[1, 2, 4]);
        rotate(&mut view, account, 0, &new, &[1, 2, 4]).unwrap();
        assert_eq!(policy_on_chain(&view, account), new, "{account}");
        // The new key signs, the old one no longer does.
        let pay = TxKind::Transfer { to: ed(9).address(), amount: 1, memo: vec![] };
        assert_eq!(apply(&mut view, &signed(account, 1, pay.clone(), &[(0, 1), (2, 3)])), Err(TxError::Unauthorised));
        if account != DEV_FUND_VESTING {
            apply(&mut view, &signed(account, 1, pay, &[(0, 1), (2, 4)])).unwrap();
        }
        // Growing to 3 of 5 works the same way.
        let five = policy(3, &[1, 2, 4, 5, 6]);
        let nonce = view.account(&protocol(account)).unwrap().nonce;
        let kind =
            TxKind::MultisigRotate { policy: five.clone(), proofs: proofs(account, nonce, &five, &[1, 2, 4, 5, 6]) };
        apply(&mut view, &signed(account, nonce, kind, &[(0, 1), (2, 4)])).unwrap();
        assert_eq!(policy_on_chain(&view, account), five);
    }
}

#[test]
fn a_new_key_that_cannot_sign_is_never_installed() {
    let g = genesis_with(&[100]);
    let mut view = chain(&g);
    let new = policy(2, &[1, 2, 4]);
    let good = proofs(COUNCIL, 0, &new, &[1, 2, 4]);
    let send = |view: &mut Overlay<'_>, policy: &MultisigPolicy, proofs: Vec<AuthSig>| {
        let kind = TxKind::MultisigRotate { policy: policy.clone(), proofs };
        apply(view, &signed(COUNCIL, 0, kind, &[(0, 1), (1, 2)]))
    };
    // A missing proof, one too many, and proofs in the wrong order.
    assert_eq!(send(&mut view, &new, good[..2].to_vec()), Err(TxError::InvalidPolicy));
    assert_eq!(send(&mut view, &new, [good.clone(), good[..1].to_vec()].concat()), Err(TxError::InvalidPolicy));
    let swapped = vec![good[1].clone(), good[0].clone(), good[2].clone()];
    assert_eq!(send(&mut view, &new, swapped), Err(TxError::InvalidSignature));
    // A mistyped key: one bit of the public key changed, the holder's proof no longer fits (or the key is not a point).
    let mut typo = new.clone();
    let AuthKey::Ed25519(bytes) = &mut typo.keys[2] else { panic!() };
    bytes[0] ^= 1;
    let mistyped = send(&mut view, &typo, proofs(COUNCIL, 0, &typo, &[1, 2, 4]));
    assert!(matches!(mistyped, Err(TxError::InvalidSignature | TxError::InvalidPolicy)), "{mistyped:?}");
    // A proof made for another account, another nonce, another chain or another policy.
    for wrong in [
        proofs(DEV_FUND, 0, &new, &[1, 2, 4]),
        proofs(COUNCIL, 1, &new, &[1, 2, 4]),
        proofs(COUNCIL, 0, &policy(2, &[1, 2, 4, 5]), &[1, 2, 4]),
    ] {
        assert_eq!(send(&mut view, &new, wrong), Err(TxError::InvalidSignature));
    }
    let message = key_rotation_message(CHAIN + 1, &protocol(COUNCIL), 0, &new).unwrap();
    let other_chain = [1u8, 2, 4].map(|i| AuthSig::Ed25519(ed(i).sign(&message))).to_vec();
    assert_eq!(send(&mut view, &new, other_chain), Err(TxError::InvalidSignature));
    assert_eq!(policy_on_chain(&view, COUNCIL), policy(2, &[1, 2, 3]));
    send(&mut view, &new, good).unwrap();
}

#[test]
fn the_old_path_and_weak_policies_are_refused() {
    let g = genesis_with(&[100]);
    let mut view = chain(&g);
    for account in [TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING] {
        let update = TxKind::MultisigUpdate { policy: policy(2, &[1, 2, 4]) };
        assert_eq!(apply(&mut view, &signed(account, 0, update, &[(0, 1), (1, 2)])), Err(TxError::InvalidPolicy));
    }
    // One signature, no spare key, a required key.
    assert_eq!(rotate(&mut view, COUNCIL, 0, &policy(1, &[1, 2, 3]), &[1, 2, 3]), Err(TxError::InvalidPolicy));
    assert_eq!(rotate(&mut view, COUNCIL, 0, &policy(2, &[1, 2]), &[1, 2]), Err(TxError::InvalidPolicy));
    assert_eq!(rotate(&mut view, COUNCIL, 0, &policy(3, &[1, 2, 3]), &[1, 2, 3]), Err(TxError::InvalidPolicy));
    let required = MultisigPolicy { required: vec![0], ..policy(2, &[1, 2, 3]) };
    assert_eq!(rotate(&mut view, COUNCIL, 0, &required, &[1, 2, 3]), Err(TxError::InvalidPolicy));
    // One stolen key, with every new key proved, moves nothing.
    let new = policy(2, &[7, 8, 9]);
    let kind = TxKind::MultisigRotate { policy: new.clone(), proofs: proofs(COUNCIL, 0, &new, &[7, 8, 9]) };
    assert_eq!(apply(&mut view, &signed(COUNCIL, 0, kind, &[(0, 1)])), Err(TxError::Unauthorised));
    assert_eq!(policy_on_chain(&view, COUNCIL), policy(2, &[1, 2, 3]));
}

#[test]
fn an_ordinary_account_keeps_the_old_path_and_cannot_use_the_founders() {
    let g = genesis_with(&[100]);
    let mut view = chain(&g);
    let owner = ed(20);
    view.credit(&owner.address(), 100 * CYGNETS_PER_SWNM).unwrap();
    let send = |view: &mut Overlay<'_>, nonce, kind, signers: &[u8]| {
        let tx = Transaction { chain_id: CHAIN, sender: owner.address(), nonce, fee: FEE, kind };
        let id = tx.id().unwrap();
        let signatures = signers
            .iter()
            .enumerate()
            .map(|(at, k)| KeySignature::ed25519(u8::try_from(at).unwrap(), ed(*k).public_key(), ed(*k).sign(&id)))
            .collect();
        apply(view, &SignedTransaction { tx, signatures })
    };
    send(&mut view, 0, TxKind::MultisigCreate { policy: policy(2, &[20, 21]) }, &[20, 21]).unwrap();
    let one = policy(1, &[21]);
    let mine = key_rotation_message(CHAIN, &owner.address(), 1, &one).unwrap();
    let rotation = TxKind::MultisigRotate { policy: one.clone(), proofs: vec![AuthSig::Ed25519(ed(21).sign(&mine))] };
    assert_eq!(send(&mut view, 1, rotation, &[20, 21]), Err(TxError::WrongSender));
    // A 1-of-1 is still the owner's choice (the wallet's conversion to a hybrid key uses it).
    send(&mut view, 1, TxKind::MultisigUpdate { policy: one }, &[20, 21]).unwrap();
}

#[test]
fn hybrid_keys_are_never_replaced_by_keys_without_the_post_quantum_half() {
    let g = genesis_with(&[100]);
    let mut view = chain(&g);
    // Ed25519 to hybrid is allowed.
    let strong = hybrid_policy(2, &[31, 32, 33]);
    let kind =
        TxKind::MultisigRotate { policy: strong.clone(), proofs: hybrid_proofs(COUNCIL, 0, &strong, &[31, 32, 33]) };
    apply(&mut view, &signed(COUNCIL, 0, kind, &[(0, 1), (1, 2)])).unwrap();
    let back = |new: MultisigPolicy, proofs: Vec<AuthSig>| {
        let tx = Transaction {
            chain_id: CHAIN,
            sender: protocol(COUNCIL),
            nonce: 1,
            fee: FEE,
            kind: TxKind::MultisigRotate { policy: new, proofs },
        };
        let id = tx.id().unwrap();
        let signatures = [(0u8, 31u8), (1, 32)]
            .map(|(at, k)| KeySignature {
                key_index: at,
                key: hybrid(k).public_key(),
                signature: hybrid(k).sign_deterministic(&id).unwrap(),
            })
            .to_vec();
        SignedTransaction { tx, signatures }
    };
    let weak = policy(2, &[1, 2, 3]);
    assert_eq!(
        apply(&mut view, &back(weak.clone(), proofs(COUNCIL, 1, &weak, &[1, 2, 3]))),
        Err(TxError::InvalidPolicy)
    );
    let mut mixed = hybrid_policy(2, &[31, 32, 33]);
    mixed.keys[2] = AuthKey::Ed25519(ed(1).public_key());
    let mut mixed_proofs = hybrid_proofs(COUNCIL, 1, &mixed, &[31, 32, 33]);
    mixed_proofs[2] = proofs(COUNCIL, 1, &mixed, &[1])[0].clone();
    assert_eq!(apply(&mut view, &back(mixed, mixed_proofs)), Err(TxError::InvalidPolicy));
    // And a hybrid replacement of a hybrid key goes through.
    let next = hybrid_policy(2, &[31, 32, 34]);
    let next_proofs = hybrid_proofs(COUNCIL, 1, &next, &[31, 32, 34]);
    apply(&mut view, &back(next.clone(), next_proofs)).unwrap();
    assert_eq!(policy_on_chain(&view, COUNCIL), next);
}

/// One attempted replacement: who the new keys are, the threshold, which proof is spoiled and whether the signers are the current ones.
fn attempt() -> impl Strategy<Value = (Vec<u8>, u8, Option<usize>, bool)> {
    (
        prop::sample::subsequence((1..=7u8).collect::<Vec<_>>(), 1..=6),
        0..=7u8,
        prop::option::weighted(0.2, 0..6usize),
        prop::bool::weighted(0.85),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]
    #[test]
    fn a_founder_account_always_keeps_a_policy_that_survives_one_lost_or_stolen_key(
        steps in prop::collection::vec(attempt(), 1..12)
    ) {
        let g = genesis_with(&[100]);
        let mut view = chain(&g);
        let mut members: Vec<u8> = vec![1, 2, 3];
        let mut threshold = 2u8;
        let mut nonce = 0u64;
        for (new_members, new_threshold, spoiled, current_signers) in steps {
            let new = policy(new_threshold, &new_members);
            let mut given = proofs(COUNCIL, nonce, &new, &new_members);
            let spoiled = spoiled.filter(|s| *s < given.len());
            if let Some(s) = spoiled {
                given[s] = proofs(COUNCIL, nonce + 1, &new, &new_members)[s].clone();
            }
            let signers: Vec<(u8, u8)> = if current_signers {
                members.iter().take(usize::from(threshold)).enumerate().map(|(at, k)| (u8::try_from(at).unwrap(), *k)).collect()
            } else {
                vec![(0, members[0])]
            };
            let kind = TxKind::MultisigRotate { policy: new.clone(), proofs: given };
            let result = apply(&mut view, &signed(COUNCIL, nonce, kind, &signers));
            let expected = current_signers
                && spoiled.is_none()
                && new_threshold >= 2
                && new_members.len() > usize::from(new_threshold);
            prop_assert_eq!(result.is_ok(), expected, "{:?} of {:?}: {:?}", new_threshold, &new_members, result);
            if expected {
                (members, threshold) = (new_members, new_threshold);
                nonce += 1;
            }
            let on_chain = policy_on_chain(&view, COUNCIL);
            prop_assert_eq!(&on_chain, &policy(threshold, &members));
            prop_assert!(on_chain.threshold >= 2 && on_chain.keys.len() > usize::from(on_chain.threshold));
        }
        // Whatever happened, the account still signs: with any one of its keys left aside, and never with one alone.
        for lost in 0..members.len() {
            let signers: Vec<(u8, u8)> = members
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != lost)
                .take(usize::from(threshold))
                .map(|(at, k)| (u8::try_from(at).unwrap(), *k))
                .collect();
            let pay = TxKind::Transfer { to: ed(9).address(), amount: 1, memo: vec![] };
            let checkpoint = view.checkpoint();
            prop_assert_eq!(apply(&mut view, &signed(COUNCIL, nonce, pay.clone(), &signers)), Ok(()));
            view.rollback(checkpoint);
            prop_assert_eq!(apply(&mut view, &signed(COUNCIL, nonce, pay, &signers[..1])), Err(TxError::Unauthorised));
        }
    }
}

/// Two entries built on one secret would let one stolen secret count twice, and one lost secret take two keys away (in 2 of 3, the
/// account would then be frozen for ever). Refused, whatever form the two entries take.
#[test]
fn entries_built_on_one_secret_are_refused() {
    let g = genesis_with(&[100]);
    let mut view = chain(&g);
    // A hybrid key, and its own Ed25519 half listed again as an Ed25519 key.
    let mut twice = policy(2, &[31, 32, 31]);
    twice.keys[0] = hybrid(31).public_key();
    let message = key_rotation_message(CHAIN, &protocol(COUNCIL), 0, &twice).unwrap();
    let given = vec![
        hybrid(31).sign_deterministic(&message).unwrap(),
        AuthSig::Ed25519(ed(32).sign(&message)),
        AuthSig::Ed25519(ed(31).sign(&message)),
    ];
    let kind = TxKind::MultisigRotate { policy: twice.clone(), proofs: given };
    assert_eq!(apply(&mut view, &signed(COUNCIL, 0, kind, &[(0, 1), (1, 2)])), Err(TxError::InvalidPolicy));
    assert_eq!(policy_on_chain(&view, COUNCIL), policy(2, &[1, 2, 3]));

    // The rule itself, on the shapes no honest tool builds: one ML-DSA half under two Ed25519 halves, and the reverse.
    let AuthKey::Hybrid { ml_dsa_65, .. } = hybrid(31).public_key() else { panic!() };
    let AuthKey::Hybrid { ed25519, .. } = hybrid(32).public_key() else { panic!() };
    let mut shared_ml = hybrid_policy(2, &[31, 32, 33]);
    shared_ml.keys[1] = AuthKey::Hybrid { ed25519, ml_dsa_65: ml_dsa_65.clone() };
    let AuthKey::Hybrid { ed25519: first, .. } = hybrid(31).public_key() else { panic!() };
    let AuthKey::Hybrid { ml_dsa_65: other, .. } = hybrid(34).public_key() else { panic!() };
    let mut shared_ed = hybrid_policy(2, &[31, 32, 33]);
    shared_ed.keys[2] = AuthKey::Hybrid { ed25519: first, ml_dsa_65: other };
    for bad in [shared_ml, shared_ed, twice] {
        assert!(!exec::founder_policy_floor(&bad), "{bad:?}");
    }
    assert!(exec::founder_policy_floor(&hybrid_policy(2, &[31, 32, 33])));
    assert!(exec::founder_policy_floor(&policy(2, &[1, 2, 3])));
}

/// On the mainnet the vesting account keeps only `FOUNDER_RELEASE_KEEP` outside what is locked (ADR 0158): every replacement of its
/// policy is paid from that. From the largest hybrid policy that can exist, the way back to 2 of 3 hybrid keys stays within it, so no
/// policy of the account is one it cannot afford to leave.
#[test]
fn the_vesting_account_can_always_pay_its_way_back_to_two_of_three() {
    let g = genesis_with(&[100]);
    let mut view = Overlay::new(&g.store);
    let vesting = protocol(DEV_FUND_VESTING);
    let members: Vec<u8> = (101..=116).collect();
    let current = hybrid_policy(15, &members);
    assert!(exec::founder_policy_floor(&current));
    view.set_account(
        &vesting,
        &Account { balance: FOUNDER_RELEASE_KEEP, multisig: Some(current), ..Account::default() },
    )
    .unwrap();
    let new = hybrid_policy(2, &[121, 122, 123]);
    let kind = TxKind::MultisigRotate {
        policy: new.clone(),
        proofs: hybrid_proofs(DEV_FUND_VESTING, 0, &new, &[121, 122, 123]),
    };
    let signers: Vec<HybridKeyPair> = members.iter().take(15).map(|i| hybrid(*i)).collect();
    let build = |fee: u64| {
        let tx = Transaction { chain_id: CHAIN, sender: vesting, nonce: 0, fee, kind: kind.clone() };
        let id = tx.id().unwrap();
        let signatures = signers
            .iter()
            .enumerate()
            .map(|(at, k)| KeySignature {
                key_index: u8::try_from(at).unwrap(),
                key: k.public_key(),
                signature: k.sign_deterministic(&id).unwrap(),
            })
            .collect();
        SignedTransaction { tx, signatures }
    };
    let size = exec::encoded_len(&build(0)).unwrap();
    let fee = minimum_fee(size);
    assert!(fee <= FOUNDER_RELEASE_KEEP, "{size} bytes cost {fee}, the account keeps {FOUNDER_RELEASE_KEEP}");
    apply(&mut view, &build(fee)).unwrap();
    assert_eq!(view.account(&vesting).unwrap().multisig, Some(new));
}
