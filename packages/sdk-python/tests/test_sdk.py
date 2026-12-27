"""Offline tests against a small local server, and live ones that run when a node or an API is named.

    python -m unittest discover -s packages/sdk-python/tests
    SWANOMALY_RPC=http://127.0.0.1:9545 SWANOMALY_API=http://127.0.0.1:38550 python -m unittest discover -s packages/sdk-python/tests
"""

import json
import os
import pathlib
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PACKAGE = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(PACKAGE))

from swanomaly_sdk import NodeRpc, PublicApi, SwanomalyError, format_swnm, to_cygnets  # noqa: E402

OPENAPI = PACKAGE.parent.parent / "crates" / "public-api" / "openapi.json"


class Recorder(BaseHTTPRequestHandler):
    seen = []
    answers = {}

    def log_message(self, *args):
        pass

    def _serve(self):
        length = int(self.headers.get("content-length") or 0)
        body = json.loads(self.rfile.read(length)) if length else None
        Recorder.seen.append((self.command, self.path, body))
        status, answer = Recorder.answers.get(self.path, (200, {"id": "ab", "result": {"balance": 7, "id": "cd"}}))
        data = answer if isinstance(answer, bytes) else json.dumps(answer).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = _serve


class Offline(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), Recorder)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.url = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        Recorder.seen, Recorder.answers = [], {}

    def test_every_route_of_the_api_description_has_a_method(self):
        api = PublicApi(self.url)
        api.status()
        api.blocks(before=9, limit=2)
        api.block(3)
        api.transaction("aa")
        api.account("swnm1x")
        api.address_transactions("swnm1x", limit=5)
        api.rewards("swnm1x", before=4)
        api.network()
        api.network_history(points=10)
        api.supply()
        api.ai()
        api.ai_history()
        api.ai_weights(7, height=100)
        api.proofs(12, limit=3)
        api.contribution()
        api.tables()
        api.sponsorships(table_id=7)
        api.openapi()
        api.graphql("{ status { height } }")
        self.assertEqual(api.broadcast("00ff"), "ab")
        called = {(method, path.split("?")[0]) for method, path, _ in Recorder.seen}
        described = json.loads(OPENAPI.read_text(encoding="utf-8"))["paths"]
        for template, methods in described.items():
            if template == "/v1/stream":
                continue  # a WebSocket: the standard library has no client for it
            prefix, _, suffix = template.partition("{")
            suffix = suffix.partition("}")[2]
            for method in methods:
                self.assertTrue(
                    any(m == method.upper() and (p == template or ("{" in template and p.startswith(prefix) and p.endswith(suffix) and len(p) > len(prefix + suffix))) for m, p in called),
                    f"no call for {method.upper()} {template}",
                )

    def test_queries_and_bodies_are_what_the_api_expects(self):
        api = PublicApi(self.url + "/")
        api.proofs(12)
        api.blocks()
        api.account("a/b?c")
        api.broadcast("00ff")
        self.assertEqual([path for _, path, _ in Recorder.seen], ["/v1/proofs?from=12", "/v1/blocks", "/v1/address/a%2Fb%3Fc", "/v1/tx"])
        self.assertEqual(Recorder.seen[-1][2], {"raw": "00ff"})

    def test_an_error_of_the_api_carries_its_status_and_text(self):
        Recorder.answers["/v1/tx/00"] = (404, {"error": "not found"})
        with self.assertRaises(SwanomalyError) as raised:
            PublicApi(self.url).transaction("00")
        self.assertEqual((raised.exception.status, str(raised.exception)), (404, "not found"))
        Recorder.answers["/v1/supply"] = (429, b"too many requests")
        with self.assertRaises(SwanomalyError) as raised:
            PublicApi(self.url).supply()
        self.assertEqual(raised.exception.status, 429)
        Recorder.answers["/v1/status"] = (200, b"<html>")
        with self.assertRaises(SwanomalyError):
            PublicApi(self.url).status()

    def test_json_rpc_requests_and_errors(self):
        node = NodeRpc(self.url)
        self.assertEqual(node.balance_at("swnm1x", 5), 7)
        self.assertEqual(Recorder.seen[-1][2]["method"], "get_balance_at")
        self.assertEqual(Recorder.seen[-1][2]["params"], {"address": "swnm1x", "height": 5})
        node.block()
        self.assertEqual(Recorder.seen[-1][2]["params"], {})
        self.assertEqual(node.send_transaction("00"), "cd")
        Recorder.answers["/"] = (200, {"error": {"code": -32601, "message": "unknown method"}})
        with self.assertRaises(SwanomalyError) as raised:
            node.difficulty()
        self.assertEqual(raised.exception.code, -32601)

    def test_only_http_urls_and_a_dead_server_says_so(self):
        for url in ("file:///etc/passwd", "127.0.0.1:1"):
            with self.assertRaises(ValueError):
                PublicApi(url)
        with self.assertRaises(SwanomalyError) as raised:
            NodeRpc("http://127.0.0.1:1", timeout=2).network_info()
        self.assertIsNone(raised.exception.status)

    def test_amounts_are_exact(self):
        self.assertEqual(to_cygnets("1.5"), 150_000_000)
        self.assertEqual(to_cygnets("0.00000001"), 1)
        self.assertEqual(to_cygnets("21000000"), 2_100_000_000_000_000)
        self.assertEqual(format_swnm(1), "0.00000001")
        self.assertEqual(to_cygnets(format_swnm(123_456_789_012)), 123_456_789_012)
        for bad in ("-1", "1.000000001", "1e3", "", "1.", " 1"):
            with self.assertRaises(ValueError):
                to_cygnets(bad)
        with self.assertRaises(TypeError):
            to_cygnets(1.5)


@unittest.skipUnless(os.environ.get("SWANOMALY_RPC"), "set SWANOMALY_RPC to a node's JSON-RPC to run")
class LiveNode(unittest.TestCase):
    def test_read_methods_answer(self):
        node = NodeRpc(os.environ["SWANOMALY_RPC"])
        info = node.network_info()
        tip = node.block()
        self.assertGreaterEqual(tip["header"]["height"], 0)
        self.assertEqual(node.header(height=0)["header"]["height"], 0)
        self.assertEqual(node.header(block_hash=info["genesis_hash"])["header"]["height"], 0)
        for answer in (node.difficulty(), node.table_registry(), node.draw(), node.tokenomics()):
            self.assertIsInstance(answer, dict)
        tables = node.table_registry()["tables"]
        self.assertTrue(tables)
        with self.assertRaises(SwanomalyError) as raised:
            node.header(height=10**9)
        self.assertIsNotNone(raised.exception.code)
        with self.assertRaises(SwanomalyError):
            node.account("not-an-address")
        with self.assertRaises(SwanomalyError):
            node.send_transaction("00")


@unittest.skipUnless(os.environ.get("SWANOMALY_API"), "set SWANOMALY_API to a public API to run")
class LiveApi(unittest.TestCase):
    def test_read_routes_answer(self):
        api = PublicApi(os.environ["SWANOMALY_API"])
        status = api.status()
        latest = api.blocks(limit=1)[0]
        self.assertLessEqual(latest["height"], status["height"] + 1)
        self.assertEqual(api.block(latest["height"])["height"], latest["height"])
        self.assertEqual(api.account(latest["miner"])["address"], latest["miner"])
        api.rewards(latest["miner"], limit=1)
        for answer in (api.network(), api.supply(), api.ai(), api.tables(), api.proofs(1, limit=1), api.sponsorships()):
            self.assertIsNotNone(answer)
        with self.assertRaises(SwanomalyError) as raised:
            api.transaction("0" * 64)
        self.assertEqual(raised.exception.status, 404)


if __name__ == "__main__":
    unittest.main()
