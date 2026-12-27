"""Hub over HTTP on the loopback address: honest miners, forgeries, identity and size limits.

    python -I tools/train-hub/test_net.py <data dir>
"""

from __future__ import annotations

import sys
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402
import net  # noqa: E402

DATA: dict[int, H.Data] = {}


class Net(unittest.TestCase):
    def setUp(self) -> None:
        hub = H.Hub()
        for d in DATA.values():
            hub.add(d)
        self.service = net.Service(hub)
        self.listener = net.server(self.service, 0)
        self.port = self.listener.server_address[1]
        threading.Thread(target=self.listener.serve_forever, daemon=True).start()
        self.audit_one_in = H.AUDIT_ONE_IN

    def tearDown(self) -> None:
        H.AUDIT_ONE_IN = self.audit_one_in
        self.listener.shutdown()
        self.listener.server_close()

    def miner(self) -> net.Miner:
        return net.Miner(self.port, DATA)

    def test_honest_miners_move_a_champion(self) -> None:
        miners = [self.miner() for _ in range(4)]
        moved = []
        for _ in range(2):
            self.assertEqual([x.unit() for x in miners], ["ok"] * 4)
            moved += self.service.close_round()
        self.assertTrue(moved)
        self.assertGreater(miners[0].sent, 0)

    def test_one_unit_per_miner_and_per_round(self) -> None:
        miner = self.miner()
        self.assertEqual(miner.unit(), "ok")
        self.assertEqual(miner.unit(), "round_done")
        self.service.close_round()
        self.assertEqual(miner.unit(), "ok")

    def test_nobody_works_in_another_name(self) -> None:
        victim, thief = self.miner(), self.miner()
        thief.miner = victim.miner
        self.assertEqual(thief.post("/task", {}), (403, {"error": "bad_mac"}))

    def test_false_score_is_struck_then_banned(self) -> None:
        miner = self.miner()
        for _ in range(H.STRIKES_TO_BAN):
            work, message = miner.prepare()
            message["error"] -= 1
            self.assertEqual(miner.answer(work, message), "wrong_score")
            self.service.close_round()
        self.assertEqual(miner.unit(), "banned")

    def test_challenge_left_unopened_is_a_strike(self) -> None:
        H.AUDIT_ONE_IN = 1  # every unit challenged
        miner = self.miner()
        _, message = miner.prepare()
        code, reply = miner.post("/submit", message)
        self.assertEqual(code, 200)
        self.assertIn("challenge", reply)
        self.service.close_round()
        self.assertEqual(self.service.hub.strikes[miner.miner], 1)

    def test_every_challenge_answered_honestly_passes(self) -> None:
        H.AUDIT_ONE_IN = 1
        self.assertEqual(self.miner().unit(), "ok")

    def test_malformed_and_oversized_requests(self) -> None:
        miner = self.miner()
        _, message = miner.prepare()
        for bad in ({**message, "weights": "x"}, {**message, "error": 1.5}, {**message, "best": 99}, {}):
            self.assertEqual(miner.post("/submit", bad), (400, {"error": "bad_request"}))
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}/register", b"x" * (net.MAX_BODY + 1))
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with self.assertRaises((urllib.error.HTTPError, urllib.error.URLError, ConnectionError)):
            opener.open(request, timeout=20)

    def test_a_task_nobody_worked_on_is_not_stale(self) -> None:
        for _ in range(H.SATURATED_AFTER + 1):
            self.service.close_round()
        self.assertEqual(self.service.hub.saturated(), [])


if __name__ == "__main__":
    directory = Path(sys.argv.pop(1))
    DATA.update(net.load(directory, "9001,15001"))
    unittest.main()
