#!/usr/bin/env python3
"""The pool side of the gateway: JSON lines to the rigs, the native protocol to a pool. See PROTOCOL.md."""

import argparse
import base64
import json
import socketserver
import ssl
import sys
import threading

import grpc
from swanomaly.node.v1 import node_pb2 as pb
from swanomaly.node.v1 import node_pb2_grpc as rpc

from wire import Wire

CLIENT_LINE = 4096
SILENCE = 180
TEMPLATE_LEN = 201
# gRPC status of the pool -> error code of a mining.submit.
CODES = {
    grpc.StatusCode.UNAUTHENTICATED: 3,
    grpc.StatusCode.INVALID_ARGUMENT: 5,
    grpc.StatusCode.RESOURCE_EXHAUSTED: 6,
}


class Refused(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def from_pool(error):
    return Refused(CODES.get(error.code(), 7), error.details() or error.code().name)


def fixed_hex(params, name, length):
    try:
        value = bytes.fromhex(params[name])
    except (KeyError, TypeError, ValueError):
        raise Refused(1, name + " is missing or is not hex") from None
    if len(value) != length:
        raise Refused(1, "%s must be %d bytes" % (name, length))
    return value


class Session(socketserver.StreamRequestHandler):
    def setup(self):
        self.request.settimeout(SILENCE)
        if self.server.context is not None:
            self.request = self.server.context.wrap_socket(self.request, server_side=True)
        super().setup()
        self.wire = Wire(self.request)
        self.jobs_lock = threading.Lock()
        self.jobs = {}  # job_id -> TemplateReply of the open round
        self.round = None
        self.counter = 0
        self.worker = None
        self.stream = None
        self.info = None

    def send(self, message):
        self.wire.send((json.dumps(message, separators=(",", ":")) + "\n").encode())

    def metadata(self):
        meta = [("x-forwarded-for", self.client_address[0])]
        if self.worker:
            meta.append(("x-swanomaly-worker", self.worker))
        return meta

    def handle(self):
        try:
            while True:
                line = self.wire.line(CLIENT_LINE, SILENCE)
                if not line:
                    return
                try:
                    request = json.loads(line)
                    number, method, params = request["id"], request["method"], request.get("params") or {}
                    assert isinstance(params, dict)
                except (ValueError, KeyError, TypeError, AssertionError):
                    self.send({"id": None, "error": {"code": 1, "message": "unreadable request"}})
                    return
                try:
                    result = self.call(method, params)
                    self.send({"id": number, "result": result})
                    if method == "mining.authorize":
                        threading.Thread(target=self.follow, daemon=True).start()
                except Refused as error:
                    self.send({"id": number, "error": {"code": error.code, "message": str(error)}})
        except (OSError, ValueError):  # the other end went away, or the work stream closed the connection
            pass

    def finish(self):
        if self.stream is not None:
            self.stream.cancel()
        try:
            super().finish()
        except OSError:
            pass

    def call(self, method, params):
        if method == "mining.ping":
            return {}
        if method == "mining.subscribe":
            return self.subscribe(params)
        if self.info is None:
            raise Refused(3, "mining.subscribe comes first")
        if method == "mining.registry":
            try:
                reply = self.server.node.GetTableRegistry(pb.Empty(), metadata=self.metadata(), timeout=30)
            except grpc.RpcError as error:
                raise from_pool(error) from None
            return {"registry": base64.b64encode(reply.SerializeToString()).decode()}
        if method == "mining.authorize":
            return self.authorize(params)
        if method == "mining.submit":
            return self.submit(params)
        raise Refused(2, "unknown method")

    def subscribe(self, params):
        if params.get("version") != 1:
            raise Refused(1, "version 1 is the only one")
        try:
            info = self.server.pool.GetPoolInfo(pb.Empty(), timeout=30)
            network = self.server.node.GetNetworkInfo(pb.Empty(), metadata=self.metadata(), timeout=30)
        except grpc.RpcError as error:
            raise from_pool(error) from None
        self.info = info
        return {
            "version": 1,
            "pool_address": info.pool_address,
            "pool_share_bits": info.pool_share_bits,
            "fee_bps": info.fee_bps,
            "min_payout": info.min_payout,
            "scheme": info.scheme,
            "network_info": base64.b64encode(network.SerializeToString()).decode(),
        }

    def authorize(self, params):
        if self.worker is not None:
            raise Refused(3, "one worker per connection")
        worker = str(params.get("worker", "")).split(".", 1)[0]
        if not worker or len(worker) > 128 or not worker.isascii() or not worker.isalnum():
            raise Refused(3, "worker must be a payout address, or address.rig")
        if worker == self.info.pool_address:
            raise Refused(3, "the pool address is not a worker")
        self.worker = worker
        return {"worker": worker}

    def follow(self):
        """Passes the pool's work on as jobs; closes the connection when there is no fresh work."""
        try:
            request = pb.TemplateRequest(miner=self.info.pool_address)
            self.stream = self.server.node.SubscribeWork(request, metadata=self.metadata())
            for reply in self.stream:
                if len(reply.template) != TEMPLATE_LEN:
                    break
                round_key = (reply.template[8:48], reply.template[56:80])
                with self.jobs_lock:
                    clean = round_key != self.round
                    if clean:
                        self.jobs.clear()
                        self.round = round_key
                    self.counter += 1
                    job_id = str(self.counter)
                    self.jobs[job_id] = reply
                    while len(self.jobs) > 64:
                        del self.jobs[next(iter(self.jobs))]
                self.send({"method": "mining.notify", "params": {
                    "job_id": job_id,
                    "template": reply.template.hex(),
                    "template_hash": reply.template_hash.hex(),
                    "height": reply.height,
                    "table_id": reply.table_id,
                    "table_version": reply.table_version,
                    "difficulty_bits": reply.difficulty_bits,
                    "rarity_bits": reply.rarity_bits,
                    "pool_share_bits": self.info.pool_share_bits,
                    "clean": clean,
                }})
        except (grpc.RpcError, OSError, ValueError) as error:
            code = error.code().name if isinstance(error, grpc.RpcError) else type(error).__name__
            print("work stream of", self.worker, "ended:", code, file=sys.stderr, flush=True)
        self.wire.close()

    def submit(self, params):
        if self.worker is None:
            raise Refused(3, "mining.authorize comes first")
        kind = params.get("type")
        if kind not in ("share", "block"):
            raise Refused(1, "type is share or block")
        nonce = fixed_hex(params, "nonce", 32)
        digest = fixed_hex(params, "trace_digest", 32)
        ticket = fixed_hex(params, "ticket", 32) if kind == "share" else b""
        with self.jobs_lock:
            job = self.jobs.get(str(params.get("job_id")))
        if job is None:
            return {"status": "stale", "hash": ""}
        if kind == "share":
            call, raw = self.server.pool.SubmitPoolShare, job.template + nonce + digest + ticket
        else:
            # A header is the template, then the trace digest, then the nonce; a block is the header, the transactions, the shares.
            call, raw = self.server.node.SubmitBlock, job.template + digest + nonce + job.transactions + job.share_payouts
        try:
            reply = call(pb.RawRequest(raw=raw), metadata=self.metadata(), timeout=60)
        except grpc.RpcError as error:
            raise from_pool(error) from None
        if kind == "block":
            print("block of", self.worker, "->", reply.status, reply.hash.hex(), flush=True)
        return {"status": reply.status, "hash": reply.hash.hex()}


class Gateway(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, address, pool_target, context, max_clients):
        channel = grpc.insecure_channel(pool_target)
        self.node, self.pool = rpc.NodeStub(channel), rpc.PoolStub(channel)
        self.context = context
        self.slots = threading.BoundedSemaphore(max_clients)
        super().__init__(address, Session)

    def process_request(self, request, client_address):
        if not self.slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        super().process_request(request, client_address)

    def handle_error(self, request, client_address):
        # A failed TLS handshake or a client that went away: one line, not a traceback.
        print("connection from", client_address[0], "ended:", type(sys.exc_info()[1]).__name__, file=sys.stderr, flush=True)

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--pool", required=True, help="host:port of the pool's gRPC")
    p.add_argument("--listen", default="127.0.0.1:28600")
    p.add_argument("--cert", help="TLS certificate chain (PEM)")
    p.add_argument("--key", help="TLS private key (PEM)")
    p.add_argument("--max-clients", type=int, default=200)
    args = p.parse_args()
    host, port = args.listen.rsplit(":", 1)
    context = None
    if args.cert:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(args.cert, args.key)
    elif host not in ("127.0.0.1", "localhost"):
        p.error("a certificate is needed to listen beyond this machine (--cert, --key)")
    with Gateway((host, int(port)), args.pool, context, args.max_clients) as server:
        print("gateway listening on", args.listen, "for the pool", args.pool, flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
