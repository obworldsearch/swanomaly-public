"""Gateway and bridge together, between a stand-in pool and a client that calls what the miner calls.

    PYTHONPATH=gen:tools/stratum-gateway python -m unittest test_gateway -v
"""

import json
import os
import queue
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import types
import unittest
from concurrent import futures

import grpc
from swanomaly.node.v1 import node_pb2 as pb
from swanomaly.node.v1 import node_pb2_grpc as rpc

import bridge
import gateway

POOL_ADDRESS, WORKER, OTHER = "pooladdress1", "worker1", "worker2"
TXS, SHARES = b"\x01\x00\x00\x00transaction", b"\x01\x00\x00\x00paidshare"


def template(height, tx_root=0):
    """201 bytes with the height, the parent and the table and difficulty fields where the layout puts them."""
    raw = bytearray(201)
    raw[8:16] = height.to_bytes(8, "little")
    raw[16:48] = bytes([height]) * 32
    raw[84] = tx_root
    return bytes(raw)


def reply(height, tx_root=0):
    return pb.TemplateReply(height=height, table_id=1011, table_version=1, difficulty_bits=20 << 16,
                            rarity_bits=6 << 16, hash_bits=14 << 16, template=template(height, tx_root),
                            template_hash=bytes([7]) * 32, transactions=TXS, share_payouts=SHARES)


class FakePool(rpc.NodeServicer, rpc.PoolServicer):
    def __init__(self):
        self.calls = []
        self.streams = []
        self.refuse = None

    def note(self, name, request, context):
        self.calls.append((name, getattr(request, "raw", b""), dict(context.invocation_metadata())))
        if self.refuse is not None:
            context.abort(self.refuse, "refused by the stand-in")

    def GetPoolInfo(self, request, context):
        return pb.PoolInfoReply(pool_address=POOL_ADDRESS, pool_share_bits=4, fee_bps=100, min_payout=5,
                                scheme="stand-in")

    def GetNetworkInfo(self, request, context):
        return pb.NetworkInfoReply(chain_id=1000001, network="swnm")

    def GetTableRegistry(self, request, context):
        return pb.RegistryReply()

    def SubscribeWork(self, request, context):
        work = queue.Queue()
        work.put(reply(5))
        self.streams.append((work, request.miner, dict(context.invocation_metadata())))
        while context.is_active():
            try:
                item = work.get(timeout=0.05)
            except queue.Empty:
                continue
            if item is None:
                context.abort(grpc.StatusCode.UNAVAILABLE, "no fresh work")
            yield item

    def SubmitPoolShare(self, request, context):
        self.note("share", request, context)
        return pb.SubmitReply(status="pool_share")

    def SubmitBlock(self, request, context):
        self.note("block", request, context)
        return pb.SubmitReply(status="extended", hash=bytes([9]) * 32)


def serve(servicer):
    server = grpc.server(futures.ThreadPoolExecutor(max_workers=16))
    rpc.add_NodeServicer_to_server(servicer, server)
    rpc.add_PoolServicer_to_server(servicer, server)
    port = server.add_insecure_port("127.0.0.1:0")
    server.start()
    return server, port


class Chain(unittest.TestCase):
    certificate = None  # (certificate, key) for the chain over TLS

    def setUp(self):
        self.pool = FakePool()
        pool_server, pool_port = serve(self.pool)
        context = None
        if self.certificate:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(*self.certificate)
        self.gateway = gateway.Gateway(("127.0.0.1", 0), "127.0.0.1:%d" % pool_port, context, 8)
        threading.Thread(target=self.gateway.serve_forever, daemon=True).start()
        self.gateway_port = self.gateway.server_address[1]
        ca = self.certificate[0] if self.certificate else None
        args = types.SimpleNamespace(gateway="127.0.0.1:%d" % self.gateway_port, tls=bool(ca), ca=ca)
        bridge_server, bridge_port = serve(bridge.Bridge(args))
        self.channel = grpc.insecure_channel("127.0.0.1:%d" % bridge_port)
        self.node, self.shares = rpc.NodeStub(self.channel), rpc.PoolStub(self.channel)
        self.meta = [("x-swanomaly-worker", WORKER)]
        self.addCleanup(lambda: (self.channel.close(), bridge_server.stop(None), self.gateway.shutdown(),
                                 self.gateway.server_close(), pool_server.stop(None)))

    def work(self):
        stream = self.node.SubscribeWork(pb.TemplateRequest(miner=POOL_ADDRESS), metadata=self.meta, timeout=20)
        self.addCleanup(stream.cancel)
        return stream

    def test_what_the_miner_asks_for_is_what_the_pool_said(self):
        info = self.shares.GetPoolInfo(pb.Empty(), timeout=10)
        self.assertEqual((info.pool_address, info.pool_share_bits, info.fee_bps, info.min_payout, info.scheme),
                         (POOL_ADDRESS, 4, 100, 5, "stand-in"))
        network = self.node.GetNetworkInfo(pb.Empty(), metadata=self.meta, timeout=10)
        self.assertEqual((network.chain_id, network.network), (1000001, "swnm"))
        self.node.GetTableRegistry(pb.Empty(), metadata=self.meta, timeout=10)

    def test_a_share_and_a_block_reach_the_pool_byte_for_byte(self):
        job = next(self.work())
        expected = reply(5)
        self.assertEqual((job.template, job.template_hash, job.height, job.hash_bits),
                         (expected.template, expected.template_hash, 5, 14 << 16))
        _, miner, meta = self.pool.streams[0]
        self.assertEqual((miner, meta["x-swanomaly-worker"], meta["x-forwarded-for"]),
                         (POOL_ADDRESS, WORKER, "127.0.0.1"))
        nonce, digest, ticket = bytes([1]) * 32, bytes([2]) * 32, bytes([3]) * 32
        leaf = job.template + nonce + digest + ticket
        out = self.shares.SubmitPoolShare(pb.RawRequest(raw=leaf), metadata=self.meta, timeout=10)
        self.assertEqual(out.status, "pool_share")
        self.assertEqual(self.pool.calls[-1][:2], ("share", leaf))
        self.assertEqual(self.pool.calls[-1][2]["x-swanomaly-worker"], WORKER)
        # The miner's block has no transaction and no paid share: the gateway adds those of the job.
        header = job.template + digest + nonce
        out = self.node.SubmitBlock(pb.RawRequest(raw=header + bytes(8)), metadata=self.meta, timeout=10)
        self.assertEqual((out.status, out.hash), ("extended", bytes([9]) * 32))
        self.assertEqual(self.pool.calls[-1][:2], ("block", header + TXS + SHARES))

    def test_a_job_of_a_closed_round_is_stale_and_a_job_of_the_same_round_is_not(self):
        stream = self.work()
        first = next(stream)
        self.pool.streams[0][0].put(reply(5, tx_root=1))
        second = next(stream)
        self.assertNotEqual(first.template, second.template)
        leaf = first.template + bytes(96)
        ask = lambda: self.shares.SubmitPoolShare(pb.RawRequest(raw=leaf), metadata=self.meta, timeout=10).status
        self.assertEqual(ask(), "pool_share")
        self.pool.streams[0][0].put(reply(6))
        self.assertEqual(next(stream).height, 6)
        sent = len(self.pool.calls)
        self.assertEqual(ask(), "stale")
        # Work that pays another address is refused, not merely late. Neither reaches the pool.
        other = first.template[:180] + bytes([1]) * 21 + bytes(96)
        with self.assertRaises(grpc.RpcError) as caught:
            self.shares.SubmitPoolShare(pb.RawRequest(raw=other), metadata=self.meta, timeout=10)
        self.assertEqual(caught.exception.code(), grpc.StatusCode.INVALID_ARGUMENT)
        self.assertEqual(len(self.pool.calls), sent)

    def test_the_pool_s_refusals_keep_their_meaning(self):
        job = next(self.work())
        leaf = job.template + bytes(96)
        for code in (grpc.StatusCode.INVALID_ARGUMENT, grpc.StatusCode.RESOURCE_EXHAUSTED,
                     grpc.StatusCode.UNAVAILABLE):
            self.pool.refuse = code
            with self.assertRaises(grpc.RpcError) as caught:
                self.shares.SubmitPoolShare(pb.RawRequest(raw=leaf), metadata=self.meta, timeout=10)
            self.assertEqual(caught.exception.code(), code)
            self.assertIn("refused by the stand-in", caught.exception.details())

    def test_a_worker_may_submit_without_an_open_stream(self):
        job = next(self.work())
        other = [("x-swanomaly-worker", OTHER)]
        out = self.shares.SubmitPoolShare(pb.RawRequest(raw=job.template + bytes(96)), metadata=other, timeout=30)
        self.assertEqual(out.status, "pool_share")
        self.assertEqual(self.pool.calls[-1][2]["x-swanomaly-worker"], OTHER)

    def test_work_for_another_address_is_refused(self):
        stream = self.node.SubscribeWork(pb.TemplateRequest(miner=OTHER), metadata=self.meta, timeout=20)
        with self.assertRaises(grpc.RpcError) as caught:
            next(stream)
        self.assertEqual(caught.exception.code(), grpc.StatusCode.INVALID_ARGUMENT)

    def test_no_fresh_work_ends_the_miner_s_stream(self):
        stream = self.work()
        next(stream)
        self.pool.streams[0][0].put(None)
        with self.assertRaises(grpc.RpcError) as caught:
            next(stream)
        self.assertEqual(caught.exception.code(), grpc.StatusCode.UNAVAILABLE)

    def test_the_gateway_closes_on_bad_input_and_needs_the_steps_in_order(self):
        if self.certificate:
            self.skipTest("the rules of the messages are checked without TLS")
        def talk(*lines):
            with socket.create_connection(("127.0.0.1", self.gateway_port), timeout=10) as sock:
                sock.sendall(b"".join(lines))
                sock.shutdown(socket.SHUT_WR)
                return [json.loads(line) for line in sock.makefile("rb")]

        def ask(number, method, params):
            return (json.dumps({"id": number, "method": method, "params": params}) + "\n").encode()

        self.assertEqual([a["error"]["code"] for a in talk(b"not json\n")], [1])
        self.assertEqual(talk(b"x" * 5000 + b"\n"), [])
        early = talk(ask(1, "mining.authorize", {"worker": WORKER}), ask(2, "mining.submit", {}))
        self.assertEqual([a["error"]["code"] for a in early], [3, 3])
        hello = ask(1, "mining.subscribe", {"version": 1})
        answers = talk(hello, ask(2, "mining.authorize", {"worker": POOL_ADDRESS}), ask(3, "mining.nothing", {}),
                       ask(4, "mining.submit", {"type": "share"}), ask(5, "mining.ping", {}))
        self.assertEqual([a.get("error", {}).get("code") for a in answers], [None, 3, 2, 3, None])
        self.assertEqual(talk(ask(1, "mining.subscribe", {"version": 2}))[0]["error"]["code"], 1)

    def test_no_certificate_no_listening_beyond_the_machine(self):
        out = subprocess.run([sys.executable, gateway.__file__, "--pool", "127.0.0.1:1", "--listen", "0.0.0.0:0"],
                             capture_output=True, text=True, timeout=30)
        self.assertEqual(out.returncode, 2)
        self.assertIn("certificate", out.stderr)


@unittest.skipUnless(shutil.which("openssl"), "openssl makes the test certificate")
class OverTls(Chain):
    """Every test of the chain again with TLS, and a load that sends and receives at once."""

    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.certificate = (os.path.join(folder.name, "cert.pem"), os.path.join(folder.name, "key.pem"))
        subprocess.run(["openssl", "req", "-x509", "-newkey", "ed25519", "-nodes", "-days", "1", "-subj", "/CN=gateway",
                        "-addext", "subjectAltName=IP:127.0.0.1", "-keyout", cls.certificate[1],
                        "-out", cls.certificate[0]], check=True, capture_output=True, timeout=30)

    def test_no_line_is_lost_while_jobs_and_submissions_cross(self):
        job = next(self.work())
        leaf = job.template + bytes(96)
        stop = threading.Event()

        def jobs():
            while not stop.wait(0.001):
                self.pool.streams[0][0].put(reply(5))

        def submit(_):
            return self.shares.SubmitPoolShare(pb.RawRequest(raw=leaf), metadata=self.meta, timeout=20).status

        threading.Thread(target=jobs, daemon=True).start()
        self.addCleanup(stop.set)
        started = time.monotonic()
        with futures.ThreadPoolExecutor(max_workers=8) as workers:
            statuses = list(workers.map(submit, range(800)))
        self.assertEqual(statuses.count("pool_share"), 800)
        self.assertLess(time.monotonic() - started, 60)


if __name__ == "__main__":
    unittest.main()
