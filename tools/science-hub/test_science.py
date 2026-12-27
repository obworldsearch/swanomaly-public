"""Tests of the science hub.

    python -I tools/science-hub/test_science.py <prepared data dir>

The tests of the CPU and GPU backends are skipped when `science_unit` or `science.fatbin` is not built or no GPU answers.
"""

from __future__ import annotations

import dataclasses
import gzip
import json
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import bench as Bench  # noqa: E402
import datasets as D  # noqa: E402
import export as E  # noqa: E402
import net as N  # noqa: E402
import science as S  # noqa: E402

DATA_DIR = Path(sys.argv.pop(1)) if len(sys.argv) > 1 else Path("science-data")
STEPS = 48  # short units: these tests check rules and integers, not learning
MINER = bytes([1]) * 32


def native():
    try:
        return B.Cpu(2)
    except FileNotFoundError:
        return None


def gpu():
    try:
        return B.Cuda()
    except (OSError, RuntimeError):
        return None


CPU, GPU = native(), gpu()


def jobs_of(records, champion, count, miner=MINER):
    seed = S.unit_seed(records.sha256, champion.id(), miner, 0)
    return [S.derive(records.dim, champion, seed, j) for j in range(count)]


class Backends(unittest.TestCase):
    """The same integers everywhere: a CPU checks what a GPU computed."""

    def check(self, other, names, steps):
        reference = B.Python()
        for name in names:
            records = D.load(DATA_DIR, name)
            champion = S.Model(32, S.fresh_weights(records.dim, 32, b"a champion"))
            jobs = jobs_of(records, S.zero_model(records.dim), 12) + jobs_of(records, champion, 4)
            self.assertGreaterEqual({j.hidden for j in jobs}, {0, 32})
            self.assertEqual(other.run(records, jobs, 16, steps), reference.run(records, jobs, 16, steps), name)

    @unittest.skipUnless(CPU, "science_unit not built")
    def test_the_chain_network_gives_the_integers_of_python(self):
        self.check(CPU, ("1004", "storm", "8010"), 12)

    @unittest.skipUnless(GPU, "no GPU or no science.fatbin")
    def test_the_gpu_gives_the_integers_of_python(self):
        self.check(GPU, ("1004", "storm", "8010"), 12)

    @unittest.skipUnless(GPU and CPU, "needs both")
    def test_the_gpu_and_the_cpu_agree_on_full_length_units(self):
        records = D.load(DATA_DIR, "9004")
        jobs = jobs_of(records, S.zero_model(records.dim), 64)
        self.assertEqual(GPU.run(records, jobs, 16, S.STEPS), CPU.run(records, jobs, 16, S.STEPS))


class Rules(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.records = D.load(DATA_DIR, "9004")
        cls.backend = CPU or B.Python()

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.ledger = Path(self.dir.name) / "ledger.jsonl"
        self.hub = S.Hub(self.backend, self.ledger, steps=STEPS)
        self.hub.add("9004", self.records)
        self.count = 8
        self.work = S.compute(self.records, self.hub.unit("9004", 0, self.count), MINER, self.backend)

    def beacon_opening(self, sub, include):
        """A beacon whose challenge does (or does not) include candidate `include`."""
        for n in range(10_000):
            beacon = n.to_bytes(32, "little")
            if include in self.hub.challenge(beacon, sub, self.count):
                return beacon
        raise AssertionError("no beacon")

    def submit(self, sub=None, beacon=bytes(32), opening=None, count=None):
        return self.hub.submit(sub or self.work.submission, count or self.count, beacon, opening or self.work.open)

    def test_an_honest_unit_moves_the_champion_and_replays(self):
        self.assertEqual(self.submit(), "ok")
        self.assertTrue(self.hub.close_round("9004"))
        self.assertLess(self.hub.tasks["9004"].error, self.records.baseline())
        events = S.read_ledger(self.ledger)
        got = S.replay(events, {"9004": self.records}, self.backend)
        self.assertEqual(got["champions_recomputed"], 1)
        self.assertEqual(got["models"]["9004"], self.hub.tasks["9004"].champion.id().hex())

    def test_a_lowered_error_is_refused(self):
        sub = dataclasses.replace(self.work.submission, error=self.work.submission.error - 1)
        self.assertEqual(self.submit(sub), "wrong_score")
        self.assertFalse(self.hub.close_round("9004"))

    def test_weights_the_miner_chose_are_refused(self):
        # A model that scores well but is not what candidate `best` computes, with its true error.
        model = self.work.submission.model
        forged = S.Model(model.hidden, (model.weights[0] + 1, *model.weights[1:]))
        error = self.hub._score(self.records, forged)
        sub = dataclasses.replace(self.work.submission, model=forged, error=error)
        self.assertEqual(self.submit(sub), "not_reproducible")

    def test_a_candidate_that_was_not_computed_is_caught_when_audited(self):
        target = (self.work.submission.best + 1) % self.count
        fake = list(self.work.errors)
        fake[target] += 5
        leaves = [S.leaf(S.unit_seed(self.records.sha256, self.work.submission.champion_hash, MINER, 0), j,
                         self.work.hashes[j], fake[j]) for j in range(self.count)]
        root, proof = S.merkle_proofs(leaves)
        work = S.Work(dataclasses.replace(self.work.submission, root=root), self.work.hashes, fake, leaves, proof)
        beacon = self.beacon_opening(work.submission, target)
        self.assertEqual(self.submit(work.submission, beacon, work.open), "audit_failed")
        self.assertEqual(self.hub.strikes[MINER], 1)

    def test_an_opening_that_is_not_the_committed_one_is_refused(self):
        sub = dataclasses.replace(self.work.submission, root=bytes(32))
        self.assertEqual(self.submit(sub), "bad_proof")

    def test_hiding_the_best_candidate_is_caught_when_it_is_audited(self):
        best = self.work.submission.best
        other = max(range(self.count), key=lambda j: self.work.errors[j])
        job = S.derive(self.records.dim, self.hub.tasks["9004"].champion,
                       S.unit_seed(self.records.sha256, self.work.submission.champion_hash, MINER, 0), other)
        result = self.backend.run(self.records, [job], 16, STEPS)[0]
        sub = dataclasses.replace(self.work.submission, best=other, model=S.Model(job.hidden, result.weights),
                                  error=result.error)
        self.assertEqual(self.submit(sub, self.beacon_opening(sub, best)), "not_the_best")

    def test_silence_is_a_strike_and_two_strikes_ban(self):
        self.assertEqual(self.submit(opening=lambda _: None), "unanswered")
        second = S.compute(self.records, self.hub.unit("9004", 1, self.count), MINER, self.backend)
        self.assertEqual(self.submit(second.submission, opening=lambda _: None), "unanswered")
        self.assertEqual(self.submit(), "banned")

    def test_a_unit_counts_once_and_only_for_its_champion(self):
        self.assertEqual(self.submit(), "ok")
        self.assertEqual(self.submit(), "unit_reused")
        self.hub.close_round("9004")
        sub = dataclasses.replace(self.work.submission, unit_no=7)
        self.assertEqual(self.submit(sub), "stale_champion")

    def test_an_edited_ledger_is_detected(self):
        self.submit()
        self.hub.close_round("9004")
        text = self.ledger.read_text()
        self.ledger.write_text(text.replace('"verdict":"ok"', '"verdict":"no"'))
        with self.assertRaises(ValueError):
            S.read_ledger(self.ledger)

    def test_the_benchmark_reaches_the_champion_of_the_hub(self):
        hub = S.Hub(self.backend, None)  # full-length units, as the benchmark
        hub.add("9004", self.records)
        champion, error = hub.tasks["9004"].champion, hub.tasks["9004"].error
        for round_no in range(2):
            for n in range(3):
                unit = hub.unit("9004", round_no, Bench.PER_UNIT)
                work = S.compute(self.records, unit, Bench.miner_id(0, n), self.backend)
                self.assertEqual(hub.submit(work.submission, unit.count, bytes(32), work.open), "ok")
            hub.close_round("9004")
            champion, error, _ = Bench.one_round(self.records, champion, error, 3, 0, round_no, self.backend, chunk=2)
            self.assertEqual(hub.tasks["9004"].champion, champion)
            self.assertEqual(hub.tasks["9004"].error, error)

    def test_hardware_changes_only_the_number_of_candidates(self):
        self.assertEqual(S.unit_size({"gpu": False, "threads": 1}), 8)
        self.assertEqual(S.unit_size({"threads": 500}), S.CPU_CANDIDATES_MAX)
        self.assertEqual(S.unit_size({"gpu": True}), S.GPU_CANDIDATES)
        small = S.compute(self.records, self.hub.unit("9004", 3, 4), MINER, self.backend)
        large = S.compute(self.records, self.hub.unit("9004", 3, 8), MINER, self.backend)
        self.assertEqual(large.hashes[:4], small.hashes)


class Draws:
    """A stand-in coverage engine: the hub's rules do not depend on what a draw computes."""

    name = "draws"
    data_sha256 = "ab" * 32

    def plan(self, k):
        return f"curve-{k % 3}", 0.001 * (k + 1), 1.0 + k, 0.5

    def compute(self, k):
        file, depth, period, phase = self.plan(k)
        return {"k": k, "file": file, "depth": depth, "period": period, "phase": phase, "recovered": k % 2 == 0}

    def valid(self, record, k):
        return isinstance(record, dict) and record.get("k") == k

    def same(self, a, b):
        return a == b


class CoverageRules(unittest.TestCase):
    def setUp(self):
        self.hub = S.Hub(B.Python(), None)
        self.engine = Draws()
        self.hub.add_coverage(self.engine)

    def records(self, first, count):
        return [self.engine.compute(k) for k in range(first, first + count)]

    def test_honest_draws_are_kept_and_the_next_unit_is_different(self):
        first, count = self.hub.coverage_range("draws", 20)
        self.assertEqual(self.hub.submit_coverage("draws", MINER, first, count, self.records(first, count), bytes(32)), "ok")
        self.assertEqual(len(self.hub.coverage["draws"].records), 20)
        self.assertEqual(self.hub.coverage_range("draws", 20), (20, 20))

    def test_invented_results_are_refused_and_the_draws_given_out_again(self):
        first, count = self.hub.coverage_range("draws", 10)
        fake = [{**r, "recovered": not r["recovered"]} for r in self.records(first, count)]  # every draw wrong
        self.assertEqual(self.hub.submit_coverage("draws", MINER, first, count, fake, bytes(32)), "audit_failed")
        self.assertEqual(self.hub.coverage_range("draws", 10), (first, count))
        self.assertEqual(self.hub.coverage["draws"].records, {})

    def test_a_result_for_another_curve_is_refused(self):
        first, count = self.hub.coverage_range("draws", 4)
        records = self.records(first, count)
        records[2]["file"] = "curve-9"
        self.assertEqual(self.hub.submit_coverage("draws", MINER, first, count, records, bytes(32)), "not_the_plan")


class Archive(unittest.TestCase):
    """The ledger is compressed away between rounds and nothing is lost: the chain still holds from event 0."""

    def setUp(self):
        self.backend = CPU or B.Python()
        self.records = D.load(DATA_DIR, "9001")
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "state"
        self.folder.mkdir()
        self.ledger = self.folder / "ledger.jsonl"

    def hub(self):
        hub = S.Hub(self.backend, self.ledger, steps=STEPS, resume=True)
        hub.add("9001", self.records)
        return hub

    def rounds(self, hub, first, count):
        for unit_no in range(first, first + count):
            work = S.compute(self.records, hub.unit("9001", unit_no, 4), MINER, self.backend)
            self.assertEqual(hub.submit(work.submission, 4, bytes(32), work.open), "ok")
            hub.close_round("9001")

    def test_archived_twice_and_resumed_the_chain_and_champions_hold(self):
        hub = self.hub()
        self.rounds(hub, 0, 2)
        hub.strikes[bytes([9]) * 32] = 1
        first = hub.rotate()
        self.rounds(hub, 2, 2)
        second = hub.rotate()
        self.rounds(hub, 4, 1)
        again = self.hub()
        self.assertEqual(again.tasks["9001"].champion.id(), hub.tasks["9001"].champion.id())
        self.assertEqual((again.tasks["9001"].version, again.last_unit), (hub.tasks["9001"].version, 4))
        self.assertEqual(again.strikes, hub.strikes)
        self.rounds(again, 5, 1)
        events = S.read_history(self.ledger)
        self.assertEqual([e["seq"] for e in events], list(range(len(events))))
        self.assertEqual(sum(e["type"] == "unit" for e in events), 6)
        replayed = S.replay(events, {"9001": self.records}, self.backend)
        self.assertEqual(replayed["models"]["9001"], again.tasks["9001"].champion.id().hex())
        self.assertLess(first.stat().st_size, len(gzip.decompress(first.read_bytes())))

        kept = first.read_bytes()
        first.unlink()  # a missing segment is said, not skipped
        with self.assertRaisesRegex(ValueError, "missing or altered"):
            S.read_history(self.ledger)
        first.write_bytes(gzip.compress(gzip.decompress(kept).replace(b'"count":4', b'"count":5', 1), 6))
        with self.assertRaises(ValueError):
            S.read_history(self.ledger)
        first.write_bytes(kept)
        second.write_bytes(second.read_bytes()[:-20])
        with self.assertRaises(ValueError):
            S.read_history(self.ledger)

    def test_an_archiving_cut_short_loses_nothing(self):
        hub = self.hub()
        self.rounds(hub, 0, 2)
        whole = self.ledger.read_bytes()
        hub.rotate()
        self.ledger.write_bytes(whole)  # as if it had stopped before the ledger was replaced
        self.assertEqual(len(S.read_history(self.ledger)), len(S.read_ledger(self.ledger)))
        again = self.hub()
        self.rounds(again, 2, 1)
        again.rotate()
        self.assertEqual(len(S.segments(self.folder / "archive")), 1)
        self.assertEqual(sum(e["type"] == "unit" for e in S.read_history(self.ledger)), 3)

    def test_segments_leave_only_after_their_copy_is_verified(self):
        hub = self.hub()
        for unit_no in range(3):
            self.rounds(hub, unit_no, 1)
            hub.rotate()
        archive, away = self.folder / "archive", self.folder.parent / "backup"
        self.assertEqual(S.offload(archive, away, 10**9), [])  # copied, nothing removed
        self.assertEqual(len(S.segments(away)), 3)
        oldest = S.segments(archive)[0]
        (away / oldest.name).write_bytes(bytes(oldest.stat().st_size))  # a bad copy of the right size
        with self.assertRaisesRegex(OSError, "differs"):
            S.offload(archive, away, 0)
        self.assertEqual(len(S.segments(archive)), 3)
        (away / oldest.name).unlink()
        self.assertEqual(len(S.offload(archive, away, 0)), 3)
        self.assertEqual(S.segments(archive), [])
        self.assertEqual(len((archive / "moved.log").read_text().splitlines()), 3)
        with self.assertRaisesRegex(ValueError, "missing"):
            S.read_history(self.ledger)
        self.assertEqual(S.read_history(self.ledger, (away,))[0]["seq"], 0)

    def test_the_service_archives_between_rounds_and_warns_before_it_stops(self):
        hub = self.hub()
        guard = N.Guard(self.folder, max_state_gb=1.0)
        service = N.Service(hub, self.folder, guard, segment_bytes=1)
        self.addCleanup(service.close)
        service.close_round()
        self.assertEqual(len(S.segments(self.folder / "archive")), 1)
        self.assertIsNone(service.watch())
        self.assertEqual(service.health()["warnings"], [])
        guard.max_state_gb = guard.used() / 0.9 / 1e9
        self.assertIsNone(service.watch())
        self.assertEqual(service.health()["warnings"], ["state_80_percent"])
        guard.max_state_gb = guard.used() / 2 / 1e9
        self.assertEqual(service.watch(), "state_full")

    def test_the_restore_test_reads_a_copy_and_says_what_is_wrong(self):
        hub = self.hub()
        service = N.Service(hub, self.folder, segment_bytes=1)
        self.rounds(hub, 0, 2)
        service.close_round()
        self.rounds(hub, 2, 1)
        service.close()
        copy = self.folder.parent / "restored"
        shutil.copytree(self.folder, copy)
        with (copy / "ledger.jsonl").open("ab") as f:
            f.write(b'{"being written')
        before = (copy / "ledger.jsonl").read_bytes()
        said = N.check_state(copy, data=DATA_DIR, backend=self.backend)
        self.assertIn("champions recomputed: ", said)
        self.assertEqual((copy / "ledger.jsonl").read_bytes(), before)
        (copy / "state.db").write_bytes(b"not a database" * 100)
        with self.assertRaisesRegex(ValueError, "state.db"):
            N.check_state(copy)
        S.segments(copy / "archive")[0].unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            N.check_state(copy)


class Reach(unittest.TestCase):
    def test_a_hub_that_is_down_is_asked_again_more_and_more_rarely(self):
        answers = [ConnectionRefusedError(), TimeoutError()] + [ConnectionResetError()] * 4 + ["ok"]
        waits = []

        def call():
            value = answers.pop(0)
            if isinstance(value, Exception):
                raise value
            return value

        self.assertEqual(N.reach(call, waits.append), "ok")
        self.assertEqual(waits, [5.0, 10.0, 20.0, 40.0, 60.0, 60.0])

    def test_an_error_that_is_not_the_network_is_not_retried(self):
        def call():
            raise ValueError("bad reply")

        self.assertRaises(ValueError, N.reach, call, self.fail)


class Network(unittest.TestCase):
    def test_a_worker_registers_computes_is_checked_and_the_export_rebuilds_it(self):
        records = D.load(DATA_DIR, "9004")
        backend = CPU or B.Python()
        with tempfile.TemporaryDirectory() as tmp:
            ledger = Path(tmp) / "ledger.jsonl"
            hub = S.Hub(backend, ledger, steps=STEPS)
            hub.add("9004", records)
            service = N.Service(hub)
            listener = N.server(service, 0)
            thread = threading.Thread(target=listener.serve_forever, daemon=True)
            thread.start()
            try:
                port = listener.server_address[1]
                worker = N.Worker(f"http://127.0.0.1:{port}", {"9004": records}, backend)
                self.assertEqual(worker.unit(), "ok")
                self.assertEqual(worker.unit(), "round_done")
                code, reply = worker.post("/task", {}, signed=False)
                self.assertEqual(code, 400)
                service.close_round()
                self.assertEqual(worker.unit(), "ok")
                service.close_round()
            finally:
                listener.shutdown()
                listener.server_close()
            value = E.build(S.read_ledger(ledger), DATA_DIR, backend, "simulated")
            self.assertEqual(value["schema"], E.SCHEMA)
            self.assertEqual(value["participants"], {"kind": "simulated", "identities": 1})
            self.assertEqual(value["tasks"]["9004"]["units"], 2)
            self.assertGreaterEqual(value["champions_recomputed"], 1)
            self.assertEqual(value["tasks"]["9004"]["model"]["id"], hub.tasks["9004"].champion.id().hex())

    def test_coverage_units_travel_and_unreturned_ones_come_back(self):
        hub = S.Hub(B.Python(), None)
        engine = Draws()
        hub.add_coverage(engine)
        service = N.Service(hub)
        service.unit_seconds = 0  # the silent worker's draws are given up at the first round's end
        listener = N.server(service, 0)
        threading.Thread(target=listener.serve_forever, daemon=True).start()
        try:
            url = f"http://127.0.0.1:{listener.server_address[1]}"
            coverage = {"draws": (engine, lambda ks: [engine.compute(k) for k in ks])}
            silent = N.Worker(url, {}, B.Python(), coverage=coverage)
            self.assertEqual(silent.post("/task", {})[1]["first"], 0)
            service.close_round()
            worker = N.Worker(url, {}, B.Python(), coverage=coverage)
            self.assertEqual(worker.unit(), "ok")
            self.assertEqual(sorted(hub.coverage["draws"].records), list(range(10)))
        finally:
            listener.shutdown()
            listener.server_close()

    def serve(self, service, **tls):
        listener = N.server(service, 0, **tls)
        threading.Thread(target=listener.serve_forever, daemon=True).start()
        self.addCleanup(listener.server_close)
        self.addCleanup(listener.shutdown)
        return f"127.0.0.1:{listener.server_address[1]}"

    def test_a_worker_without_data_downloads_only_what_may_be_given_out(self):
        backend = CPU or B.Python()
        hub = S.Hub(backend, None, steps=STEPS)
        for name in ("9001", "9004"):  # 9001 may be given out, 9004 (catalogue labels) may not
            hub.add(name, D.load(DATA_DIR, name))
        service = N.Service(hub)
        url = "http://" + self.serve(service)
        worker = N.Worker(url, {}, backend, max_candidates=3)
        work, message = worker.prepare()
        self.assertEqual(work.submission.task, "9001")
        self.assertEqual(len(work.leaves), 3)  # never above the worker's own limit
        self.assertEqual(worker.answer(work, message), "ok")
        self.assertEqual(N.about("9001")["domain"], "Space weather")
        with worker.opener.open(f"{url}/status") as response:
            self.assertIn("use", response.read().decode())
        self.assertIsNone(worker.fetch("9004", hub.tasks["9004"].records.sha256))
        service.close_round()
        history = worker.post("/history", {})[1]
        self.assertEqual((history["units"], history["accepted"], history["refused"]), (1, 1, 0))
        self.assertEqual(history["tasks"]["9001"]["champions"], history["champions"])
        self.assertEqual(history["champions"], hub.tasks["9001"].version)
        self.assertEqual(history["tasks"]["9001"]["gain_ppm"] > 0, history["champions"] == 1)

    def test_a_unit_outlives_the_round_and_a_slow_card_gets_a_smaller_one(self):
        backend = CPU or B.Python()
        hub = S.Hub(backend, None, steps=STEPS)
        hub.add("9001", D.load(DATA_DIR, "9001"))
        service = N.Service(hub)
        url = "http://" + self.serve(service)
        slow = N.Worker(url, {}, backend, max_candidates=3)
        work, message = slow.prepare()
        service.close_round()
        service.close_round()
        self.assertEqual(slow.answer(work, message), "ok")  # two rounds ended while it computed
        service.close_round()

        work, message = slow.prepare()  # now the champion moves while it computes: counted stale, no strike
        service.close_round()
        task = hub.tasks["9001"]
        task.champion = S.Model(task.champion.hidden, tuple(w + 1 for w in task.champion.weights))
        self.assertEqual(slow.answer(work, message), "stale_champion")
        self.assertEqual(hub.strikes, {})

        service.close_round()
        service.unit_seconds = 0
        work, message = slow.prepare()
        service.close_round()  # abandoned for too long: given up
        self.assertEqual(slow.answer(work, message), "no_unit")

        card = bytes.fromhex(service.register({"hardware": {"gpu": True, "threads": 1, "max_candidates": 4096}})["miner"])
        unit = service.task(card, {})
        self.assertEqual(unit["count"], 4096)
        service.issued_at[card] -= N.SLOW_SECONDS + 1
        service.submit(card, {"weights": unit["weights"], "hidden": unit["hidden"], "root": "00" * 32, "best": 0, "error": 0,
                              "champion": hub.tasks[unit["task"]].champion.id().hex()})
        service.close_round()
        self.assertEqual(service.task(card, {})["count"], 2048)

    def test_over_tls_a_private_certificate_must_be_named(self):
        if not shutil.which("openssl"):
            self.skipTest("no openssl to make a certificate")
        backend = CPU or B.Python()
        hub = S.Hub(backend, None, steps=STEPS)
        hub.add("9001", D.load(DATA_DIR, "9001"))
        with tempfile.TemporaryDirectory() as tmp:
            cert, key = Path(tmp) / "cert.pem", Path(tmp) / "key.pem"
            subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", str(key), "-out",
                            str(cert), "-days", "1", "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1"],
                           capture_output=True, check=True)
            url = "https://" + self.serve(N.Service(hub), cert=cert, key=key)
            with self.assertRaises(OSError):
                N.Worker(url, {}, backend)
            worker = N.Worker(url, {}, backend, ca=cert)
            self.assertEqual(worker.unit(), "ok")

    def get(self, worker, path):
        with worker.opener.open(worker.url + path) as response:
            return json.loads(response.read())

    def test_counts_models_and_keys_outlive_a_restart(self):
        backend, records = CPU or B.Python(), D.load(DATA_DIR, "9001")
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "state"
            folder.mkdir()
            hub = S.Hub(backend, folder / "ledger.jsonl", steps=STEPS, resume=True)
            hub.add("9001", records)
            service = N.Service(hub, folder)
            worker = N.Worker("http://" + self.serve(service), {}, backend, max_candidates=4)
            self.assertEqual(worker.unit(), "ok")
            service.close_round()
            model, version = hub.tasks["9001"].champion.id(), hub.tasks["9001"].version
            before = self.get(worker, "/v1/public/stats")
            service.close()
            with (folder / "ledger.jsonl").open("ab") as f:
                f.write(b'{"cut short')  # a crash while writing

            again = S.Hub(backend, folder / "ledger.jsonl", steps=STEPS, resume=True)
            again.add("9001", records)
            self.assertEqual((again.tasks["9001"].champion.id(), again.tasks["9001"].version), (model, version))
            second = N.Service(again, folder)
            worker.url = "http://" + self.serve(second)
            self.assertEqual(worker.unit(), "ok")  # the same key is still known
            second.cache.clear()
            after = self.get(worker, "/v1/public/stats")
            self.assertEqual(after["tasks"]["validated"], before["tasks"]["validated"] + 1)
            self.assertEqual(after["since"], before["since"])
            one = self.get(worker, f"/v1/public/workers/{worker.public_id}")
            self.assertEqual((one["tasks"]["issued"], one["tasks"]["validated"]), (2, 2))
            text = json.dumps([after, one])
            for secret in (worker.miner.hex(), worker.key.hex(), "127.0.0.1"):
                self.assertNotIn(secret, text)
            S.read_ledger(folder / "ledger.jsonl")  # one unbroken chain over the two runs
            second.close()

    def test_a_suspended_hub_takes_no_work_and_blames_nobody(self):
        backend = CPU or B.Python()
        hub = S.Hub(backend, None, steps=STEPS)
        hub.add("9001", D.load(DATA_DIR, "9001"))
        service = N.Service(hub, guard=N.Guard(max_gb_day=1.0))
        worker = N.Worker("http://" + self.serve(service), {}, backend, max_candidates=2)
        work, message = worker.prepare()
        service.add_bytes(2 * 10**9)
        self.assertEqual(service.watch(), "bandwidth")
        self.assertEqual(worker.answer(work, message), "suspended")
        self.assertEqual(self.get(worker, "/health")["state"], "suspended")
        service.traffic[1] = 0
        for _ in range(N.GOOD_CHECKS_TO_RESUME):
            service.watch()
        self.assertEqual(worker.answer(work, message), "ok")
        self.assertEqual(hub.strikes, {})

    def test_a_node_that_is_late_or_silent_suspends_the_hub(self):
        self.assertEqual(N.Guard(node_rpc="http://127.0.0.1:9").reason(0), "node_unreachable")

        class Late(N.Guard):
            def tip_age(self):
                return 1_000.0

        self.assertEqual(Late(node_rpc="x", max_tip_age=900).reason(0), "node_late")
        self.assertIsNone(Late(node_rpc="x", max_tip_age=1_100).reason(0))

    def test_a_silent_connection_holds_nobody(self):
        backend = CPU or B.Python()
        hub = S.Hub(backend, None, steps=STEPS)
        hub.add("9001", D.load(DATA_DIR, "9001"))
        address = self.serve(N.Service(hub))
        host, port = address.split(":")
        silent = socket.create_connection((host, int(port)))
        self.addCleanup(silent.close)
        started = time.monotonic()
        self.assertEqual(N.Worker("http://" + address, {}, backend, max_candidates=1).unit(), "ok")
        self.assertLess(time.monotonic() - started, 5.0)

    def test_a_worker_refuses_plain_http_to_another_machine(self):
        with self.assertRaises(ValueError):
            N.Worker("http://example.org:80", {}, B.Python())


if __name__ == "__main__":
    unittest.main(verbosity=1)
