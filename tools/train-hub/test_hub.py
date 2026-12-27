"""Tests of the hub slice. Run: `python -I tools/train-hub/test_hub.py <directory of .rds files>`."""

from __future__ import annotations

import dataclasses
import random
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402

DATA_DIR = Path(sys.argv.pop(1)) if len(sys.argv) > 1 else Path("real-data")
MINER = bytes([1]) * 32
BEACON_QUIET, BEACON_AUDIT = None, None


class Kernels(unittest.TestCase):
    def test_the_fast_code_gives_the_integers_of_the_specification(self):
        rng = random.Random(7)
        for dim, hidden in ((5, 0), (5, 8), (64, 0), (10, 8)):
            sse, grad = H.kernels(dim, hidden)
            w = [rng.randint(-200_000, 200_000) for _ in range(H.m.params(dim, hidden))]
            records = [([rng.randint(-H.m.INPUT_LIMIT, H.m.INPUT_LIMIT) for _ in range(dim)], rng.randint(0, 1) << 16)
                       for _ in range(64)]
            want_sse = sum((H.m.predict(dim, hidden, w, x) - t) ** 2 for x, t in records)
            self.assertEqual(sse(w, records), want_sse, (dim, hidden))
            fast, slow = [0] * len(w), [0] * len(w)
            grad(w, records, fast)
            for x, t in records:
                H.m.add_gradient(dim, hidden, w, x, bool(t), slow)
            self.assertEqual(fast, slow, (dim, hidden))


class Rules(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = H.Data(DATA_DIR / "9004.rds")  # loading checks the pin, so it also checks the pure BLAKE3

    def setUp(self):
        self.hub = H.Hub()
        self.hub.add(self.data)
        self.champion = self.hub.tasks[9_004].champion
        self.work = H.mine(self.data, self.champion, MINER, 0)

    def beacon(self, sub, audited):
        for n in range(10_000):
            b = n.to_bytes(32, "little")
            if (self.hub.audit(b, sub) is not None) == audited:
                return b
        raise AssertionError("no beacon")

    def submit(self, sub, audited=False, opening=None):
        return self.hub.submit(sub, self.beacon(sub, audited), opening or self.work.open)

    def test_an_honest_unit_is_accepted_and_moves_the_champion(self):
        self.assertEqual(self.submit(self.work.submission, audited=True), "ok")
        self.assertTrue(self.hub.close_round(9_004))
        task = self.hub.tasks[9_004]
        self.assertEqual((task.version, task.champion), (1, self.work.submission.model))
        self.assertLess(task.error, H.score(self.data, self.champion, self.data.selection))

    def test_a_false_score_is_a_strike(self):
        lie = dataclasses.replace(self.work.submission, error=self.work.submission.error // 2)
        self.assertEqual(self.submit(lie), "wrong_score")

    def test_weights_that_the_seed_does_not_give_are_refused(self):
        sub = self.work.submission
        forged = H.Model(sub.model.hidden, tuple([sub.model.weights[0] + 1, *sub.model.weights[1:]]))
        forged_sub = dataclasses.replace(sub, model=forged, error=H.score(self.data, forged, self.data.selection))
        self.assertEqual(self.submit(forged_sub), "not_reproducible")

    def test_another_miners_unit_cannot_be_claimed(self):
        stolen = dataclasses.replace(self.work.submission, miner=bytes([2]) * 32)
        self.assertEqual(self.submit(stolen), "not_reproducible")

    def test_candidates_that_were_not_computed_are_caught_by_the_audit_and_two_strikes_ban(self):
        for unit_no in (0, 1):
            work = H.mine(self.data, self.champion, MINER, unit_no)
            sub = work.submission
            # The lazy miner kept his best candidate and made up the seven others.
            fake = [leaf if j == sub.best else bytes([j]) * 32 for j, leaf in enumerate(work.leaves)]
            lazy = dataclasses.replace(sub, root=H.h.merkle_root(fake))
            opening = lambda j, w=work, f=fake: (w.hashes[j], w.errors[j], H.merkle_proof(f, j))  # noqa: E731
            self.assertEqual(self.submit(lazy, audited=True, opening=opening), "audit_failed")
        self.assertTrue(self.hub.banned(MINER))
        self.assertEqual(self.submit(H.mine(self.data, self.champion, MINER, 2).submission), "banned")

    def test_a_unit_is_used_once_and_only_on_the_current_champion(self):
        self.assertEqual(self.submit(self.work.submission), "ok")
        self.assertEqual(self.submit(self.work.submission), "unit_reused")
        self.hub.close_round(9_004)
        late = H.mine(self.data, self.champion, bytes([3]) * 32, 0)
        self.assertEqual(self.submit(late.submission, opening=late.open), "stale_champion")

    def test_the_same_submissions_give_the_same_model_and_version_head(self):
        other = H.Hub()
        other.add(self.data)
        for hub in (self.hub, other):
            for n in range(3):
                work = H.mine(self.data, self.champion, bytes([n + 1]) * 32, 0)
                hub.submit(work.submission, bytes(32), work.open)
            hub.close_round(9_004)
        a, b = self.hub.tasks[9_004], other.tasks[9_004]
        self.assertEqual((a.champion, a.head, a.version), (b.champion, b.head, b.version))

    def test_a_task_without_gain_is_marked_saturated_and_drawn_less(self):
        self.hub.add(H.Data(DATA_DIR / "1004.rds"))
        for _ in range(H.SATURATED_AFTER):
            self.hub.close_round(9_004)
        self.assertEqual(self.hub.saturated(), [9_004])
        draws = [self.hub.assign(n.to_bytes(32, "little"), bytes(32)) for n in range(400)]
        self.assertGreater(draws.count(1_004), 2 * draws.count(9_004))

    def test_merkle_proofs_for_any_number_of_leaves(self):
        for n in range(1, 10):
            leaves = [bytes([i]) * 32 for i in range(n)]
            root = H.h.merkle_root(leaves)
            for i in range(n):
                self.assertTrue(H.merkle_check(root, leaves[i], H.merkle_proof(leaves, i)), (n, i))
                self.assertFalse(H.merkle_check(root, bytes([99]) * 32, H.merkle_proof(leaves, i)))


if __name__ == "__main__":
    unittest.main(verbosity=2)
