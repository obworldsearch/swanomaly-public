#!/usr/bin/env python3
"""A small Swanomaly pool written from ../PROTOCOL.md only, in another language than the node.

An example to read, not a pool to run with value: it counts shares per round and worker and prints them; it keeps them in memory, has
no rate limit, no TLS and no payout. The reference pool (crates/swanomaly-pool) has all of that.

Setup, from the root of the repository:

    pip install grpcio grpcio-tools blake3
    python -m grpc_tools.protoc -I crates/swanomaly-rpc/proto --python_out=. --grpc_python_out=. \\
        crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto
    cargo build --release -p swanomaly-pool --example share_check

Run (the generated `swanomaly/` folder must be on PYTHONPATH):

    python crates/swanomaly-pool/example-pool/pool.py --node NODE_HOST:GRPC_PORT --pool-address <address> \\
        --listen 0.0.0.0:28556 --share-check target/release/examples/share_check
"""

import argparse
import collections
import struct
import subprocess
import threading
from concurrent import futures

import grpc
from blake3 import blake3
from swanomaly.node.v1 import node_pb2 as pb
from swanomaly.node.v1 import node_pb2_grpc as rpc

TEMPLATE_LEN, LEAF_LEN, HEADER_LEN = 201, 297, 265
BIT = 65536


def share_level(l, b):
    """Level of a network share: 2 bits easier than a block, and 4 more in the open lottery (b = 0, mainnet from block 300)."""
    return l - b - (6 if b == 0 else 2) * BIT


def pool_level(l, b, k):
    """Level of a pool share. Never harder than a network share, so that no network share is refused."""
    return min(share_level(l, b), l - b - (2 + k) * BIT)


def tagged(tag, data):
    return blake3(data, derive_key_context=tag).digest()


def target(h):
    if h <= 0:
        return 2**256 - 1
    e = 256 * BIT - h
    if e < 0:
        return 0
    f = e & 0xFFFF
    factor = BIT + ((195766423245049 * f + 971821376 * f * f + 5127 * f * f * f + 2**47) >> 48)
    return min(2**256 - 1, (factor << (e >> 16)) >> 16)


class Template:
    def __init__(self, raw):
        (self.version, self.chain_id, self.height) = struct.unpack_from("<IIQ", raw, 0)
        (self.table_id, self.table_version, self.l, self.b, self.flags) = struct.unpack_from("<IIqqI", raw, 56)
        self.miner = raw[180:201]
        self.round = (self.height, raw[16:48], self.table_id, self.table_version, self.l, self.b)


class Pool(rpc.NodeServicer, rpc.PoolServicer):
    def __init__(self, args):
        self.args = args
        self.node = rpc.NodeStub(grpc.insecure_channel(args.node))
        self.lock = threading.Lock()
        self.current = None  # the template of the open round, as the node sent it
        self.seen = set()
        self.counts = collections.defaultdict(collections.Counter)  # height -> worker -> shares
        self.checker = subprocess.Popen([args.share_check], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.checker_lock = threading.Lock()
        threading.Thread(target=self.follow, daemon=True).start()

    def follow(self):
        """One stream of its own, so that the pool knows the open round even between two workers."""
        while True:
            try:
                for reply in self.node.SubscribeWork(pb.TemplateRequest(miner=self.args.pool_address)):
                    t = Template(reply.template)
                    with self.lock:
                        if self.current is None or t.round != self.current.round:
                            self.seen.clear()
                        self.current = t
            except grpc.RpcError as e:
                print("node stream lost:", e.code(), flush=True)
                with self.lock:
                    self.current = None
                threading.Event().wait(2)

    def worker_of(self, context):
        worker = dict(context.invocation_metadata()).get("x-swanomaly-worker", "")
        if not worker:
            context.abort(grpc.StatusCode.UNAUTHENTICATED, "a call needs x-swanomaly-worker: <payout address>")
        if worker == self.args.pool_address:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "the worker address must not be the pool address")
        return worker

    def passed(self, context, call, request):
        try:
            return call(request, timeout=30)
        except grpc.RpcError as e:
            context.abort(e.code(), e.details())

    def GetPoolInfo(self, request, context):
        return pb.PoolInfoReply(pool_address=self.args.pool_address, pool_share_bits=self.args.share_bits,
                                fee_bps=0, min_payout=0, scheme="example: counts only, no payout")

    def GetNetworkInfo(self, request, context):
        return self.passed(context, self.node.GetNetworkInfo, request)

    def GetTableRegistry(self, request, context):
        return self.passed(context, self.node.GetTableRegistry, request)

    def SubscribeWork(self, request, context):
        worker = self.worker_of(context)
        if request.miner != self.args.pool_address:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "this pool pays " + self.args.pool_address)
        print("worker subscribed", worker, flush=True)
        stream = self.node.SubscribeWork(request)
        context.add_callback(stream.cancel)
        try:
            yield from stream
        except grpc.RpcError as e:
            context.abort(grpc.StatusCode.UNAVAILABLE, "no fresh work from the node: %s" % e.code())

    def SubmitShare(self, request, context):
        return self.SubmitPoolShare(request, context)

    def SubmitPoolShare(self, request, context):
        worker = self.worker_of(context)
        raw = request.raw
        if len(raw) != LEAF_LEN:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "not a share")
        t = Template(raw)
        nonce, digest, ticket = raw[201:233], raw[233:265], raw[265:297]
        with self.lock:
            current = self.current
        if current is None or t.round != current.round:
            return pb.SubmitReply(status="stale")
        template_hash = tagged("swanomaly/v1/template", raw[:TEMPLATE_LEN])
        value = int.from_bytes(ticket, "big")
        if (t.miner != current.miner or t.version != current.version or t.flags != current.flags or t.chain_id != current.chain_id
                or ticket != tagged("swanomaly/v1/ticket", digest + template_hash)
                or value >= target(pool_level(t.l, t.b, self.args.share_bits))):
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "wrong share")
        seed = tagged("swanomaly/v1/seed", template_hash + nonce)
        with self.lock:
            if seed in self.seen:
                return pb.SubmitReply(status="already_known")
            self.seen.add(seed)
        with self.checker_lock:
            self.checker.stdin.write(raw.hex() + "\n")
            self.checker.stdin.flush()
            answer = self.checker.stdout.readline().strip()
        if answer != "ok":
            print("share refused", worker, answer, flush=True)
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, answer)
        with self.lock:
            self.counts[t.height][worker] += 1
            print("share counted: height", t.height, dict(self.counts[t.height]), flush=True)
        if value < target(share_level(t.l, t.b)):
            try:
                status = self.node.SubmitShare(pb.RawRequest(raw=raw), timeout=30).status
                print("network share forwarded:", status, flush=True)
            except grpc.RpcError as e:
                print("network share refused by the node:", e.details(), flush=True)
        return pb.SubmitReply(status="pool_share")

    def SubmitBlock(self, request, context):
        worker = self.worker_of(context)
        with self.lock:
            current = self.current
        if len(request.raw) < HEADER_LEN or current is None or request.raw[180:201] != current.miner:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "the block does not pay this pool")
        reply = self.passed(context, self.node.SubmitBlock, request)
        print("block of", worker, "->", reply.status, reply.hash.hex(), flush=True)
        return reply


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--node", required=True, help="host:port of the gRPC of your own node")
    p.add_argument("--pool-address", required=True)
    p.add_argument("--listen", default="127.0.0.1:28556")
    p.add_argument("--share-bits", type=int, default=10)
    p.add_argument("--share-check", required=True, help="the share_check example binary")
    args = p.parse_args()
    pool = Pool(args)
    # One thread per open work stream plus the calls: enough for the example, not for a public pool.
    server = grpc.server(futures.ThreadPoolExecutor(max_workers=64))
    rpc.add_NodeServicer_to_server(pool, server)
    rpc.add_PoolServicer_to_server(pool, server)
    server.add_insecure_port(args.listen)
    server.start()
    print("example pool listening on", args.listen, flush=True)
    server.wait_for_termination()


if __name__ == "__main__":
    main()
