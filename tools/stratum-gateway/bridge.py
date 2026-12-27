#!/usr/bin/env python3
"""The rig side of the gateway: the native pool protocol on localhost for the official miner, JSON lines to a gateway.
See PROTOCOL.md."""

import argparse
import base64
import collections
import json
import queue
import socket
import ssl
import threading
from concurrent import futures

import grpc
from swanomaly.node.v1 import node_pb2 as pb
from swanomaly.node.v1 import node_pb2_grpc as rpc

from wire import Wire

SERVER_LINE = 2 * 1024 * 1024
TEMPLATE_LEN, LEAF_LEN, HEADER_LEN = 201, 297, 265
STATUS = {3: grpc.StatusCode.UNAUTHENTICATED, 5: grpc.StatusCode.INVALID_ARGUMENT,
          6: grpc.StatusCode.RESOURCE_EXHAUSTED}


class Refused(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


class Link:
    """One connection to the gateway: answers by id, jobs as they come."""

    def __init__(self, args, worker=None):
        host, port = args.gateway.rsplit(":", 1)
        sock = socket.create_connection((host, int(port)), timeout=15)
        if args.tls or args.ca:
            sock = ssl.create_default_context(cafile=args.ca).wrap_socket(sock, server_hostname=host)
        self.wire = Wire(sock)
        self.lock = threading.Lock()
        self.waiting = {}
        self.number = 0
        self.jobs = collections.OrderedDict()  # template bytes -> job_id
        self.news = threading.Condition(self.lock)  # a new job, or the end of the connection
        self.latest, self.count = None, 0  # the last mining.notify, and how many came
        self.closed = threading.Event()
        threading.Thread(target=self.read, daemon=True).start()
        self.info = self.call("mining.subscribe", {"version": 1, "agent": "swanomaly-bridge/1"})
        if worker:
            self.call("mining.authorize", {"worker": worker})
            threading.Thread(target=self.ping, daemon=True).start()

    def read(self):
        try:
            while True:
                line = self.wire.line(SERVER_LINE)
                if not line:
                    break
                message = json.loads(line)
                if message.get("method") == "mining.notify":
                    params = message["params"]
                    with self.lock:
                        if params["clean"]:
                            self.jobs.clear()
                        self.jobs[bytes.fromhex(params["template"])] = params["job_id"]
                        while len(self.jobs) > 64:
                            self.jobs.popitem(last=False)
                        self.latest, self.count = params, self.count + 1
                        self.news.notify_all()
                else:
                    with self.lock:
                        box = self.waiting.pop(message.get("id"), None)
                    if box is not None:
                        box.put(message)
        except (OSError, ValueError, KeyError):
            pass
        self.close()

    def close(self):
        self.closed.set()
        with self.lock:
            self.news.notify_all()
            boxes, self.waiting = list(self.waiting.values()), {}
        for box in boxes:
            box.put(None)
        self.wire.close()

    def next_job(self, seen, timeout):
        """Waits for a job after the first `seen` ones; the latest and the count, or None."""
        with self.news:
            self.news.wait_for(lambda: self.count > seen or self.closed.is_set(), timeout)
            return (self.latest, self.count) if self.count > seen else None

    def job_of(self, template):
        """The job of a template, and the pool address its jobs pay. A connection just opened waits for its first job."""
        self.next_job(0, 15)
        with self.lock:
            return self.jobs.get(template), next(iter(self.jobs), b"")[180:TEMPLATE_LEN]

    def call(self, method, params):
        box = queue.Queue()
        with self.lock:
            if self.closed.is_set():
                raise Refused(7, "the gateway closed the connection")
            self.number += 1
            self.waiting[self.number] = box
            data = json.dumps({"id": self.number, "method": method, "params": params}, separators=(",", ":"))
        try:
            self.wire.send((data + "\n").encode())
        except (OSError, ValueError):
            raise Refused(7, "the link to the gateway is lost") from None
        try:
            answer = box.get(timeout=90)
        except queue.Empty:
            raise Refused(7, "the gateway did not answer") from None
        if answer is None:
            raise Refused(7, "the gateway closed the connection")
        if "error" in answer and answer["error"]:
            raise Refused(answer["error"]["code"], answer["error"]["message"])
        return answer["result"]

    def ping(self):
        while not self.closed.wait(30):
            try:
                self.call("mining.ping", {})
            except Refused:
                return


class Bridge(rpc.NodeServicer, rpc.PoolServicer):
    def __init__(self, args):
        self.args = args
        self.lock = threading.Lock()
        self.links = {}  # worker -> the Link that carries its jobs and submissions

    def fail(self, context, error):
        context.abort(STATUS.get(error.code, grpc.StatusCode.UNAVAILABLE), str(error))

    def worker_of(self, context):
        worker = dict(context.invocation_metadata()).get("x-swanomaly-worker", "")
        if not worker:
            context.abort(grpc.StatusCode.UNAUTHENTICATED, "a call needs x-swanomaly-worker: <payout address>")
        return worker

    def once(self, context, ask):
        """A short connection of its own, for what does not depend on a worker."""
        try:
            link = Link(self.args)
            try:
                return ask(link)
            finally:
                link.close()
        except Refused as error:
            self.fail(context, error)
        except (OSError, ssl.SSLError) as error:
            context.abort(grpc.StatusCode.UNAVAILABLE, "the gateway cannot be reached: %s" % error)

    def link_of(self, context, worker):
        try:
            with self.lock:
                link = self.links.get(worker)
                if link is None or link.closed.is_set():
                    link = self.links[worker] = Link(self.args, worker)
            return link
        except Refused as error:
            self.fail(context, error)
        except (OSError, ssl.SSLError) as error:
            context.abort(grpc.StatusCode.UNAVAILABLE, "the gateway cannot be reached: %s" % error)

    def GetPoolInfo(self, request, context):
        info = self.once(context, lambda link: link.info)
        return pb.PoolInfoReply(pool_address=info["pool_address"], pool_share_bits=info["pool_share_bits"],
                                fee_bps=info["fee_bps"], min_payout=info["min_payout"], scheme=info["scheme"])

    def GetNetworkInfo(self, request, context):
        info = self.once(context, lambda link: link.info)
        return pb.NetworkInfoReply.FromString(base64.b64decode(info["network_info"]))

    def GetTableRegistry(self, request, context):
        result = self.once(context, lambda link: link.call("mining.registry", {}))
        return pb.RegistryReply.FromString(base64.b64decode(result["registry"]))

    def SubscribeWork(self, request, context):
        worker = self.worker_of(context)
        link = self.link_of(context, worker)
        if request.miner != link.info["pool_address"]:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "this pool pays " + link.info["pool_address"])
        print("miner subscribed", worker, flush=True)
        empty = bytes(4)  # an empty Borsh list: the server adds the transactions and the paid shares to a block itself
        seen = 0
        while context.is_active():
            job = link.next_job(seen, 1)
            if job is None:
                if link.closed.is_set():
                    context.abort(grpc.StatusCode.UNAVAILABLE, "the gateway closed the connection")
                continue
            params, seen = job
            template = bytes.fromhex(params["template"])
            yield pb.TemplateReply(
                height=params["height"], table_id=params["table_id"], table_version=params["table_version"],
                difficulty_bits=params["difficulty_bits"], rarity_bits=params["rarity_bits"],
                hash_bits=params["difficulty_bits"] - params["rarity_bits"],
                template_hash=bytes.fromhex(params["template_hash"]), template=template,
                transactions=empty, share_payouts=empty)

    def submit(self, context, template, kind, fields):
        worker = self.worker_of(context)
        # The native protocol lets a worker submit without an open stream: a connection is opened for it when there is none.
        link = self.link_of(context, worker)
        job_id, paid = link.job_of(template)
        if job_id is None:
            if paid and template[180:TEMPLATE_LEN] != paid:
                context.abort(grpc.StatusCode.INVALID_ARGUMENT, "the template does not pay this pool")
            return pb.SubmitReply(status="stale")
        try:
            result = link.call("mining.submit", dict(fields, job_id=job_id, type=kind))
        except Refused as error:
            self.fail(context, error)
        print(kind, "->", result["status"], flush=True)
        return pb.SubmitReply(status=result["status"], hash=bytes.fromhex(result["hash"]))

    def SubmitPoolShare(self, request, context):
        raw = request.raw
        if len(raw) != LEAF_LEN:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "not a share")
        return self.submit(context, raw[:TEMPLATE_LEN], "share", {
            "nonce": raw[201:233].hex(), "trace_digest": raw[233:265].hex(), "ticket": raw[265:297].hex()})

    def SubmitShare(self, request, context):
        return self.SubmitPoolShare(request, context)

    def SubmitBlock(self, request, context):
        raw = request.raw
        if len(raw) < HEADER_LEN:
            context.abort(grpc.StatusCode.INVALID_ARGUMENT, "not a block")
        return self.submit(context, raw[:TEMPLATE_LEN], "block", {
            "trace_digest": raw[201:233].hex(), "nonce": raw[233:265].hex()})


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--gateway", required=True, help="host:port of the pool's gateway")
    p.add_argument("--listen", default="127.0.0.1:28700", help="where the miner connects; keep it on this machine")
    p.add_argument("--tls", action="store_true", help="TLS to the gateway, checked against the system's trust store")
    p.add_argument("--ca", help="trust this certificate (PEM) instead of the system's store")
    args = p.parse_args()
    bridge = Bridge(args)
    server = grpc.server(futures.ThreadPoolExecutor(max_workers=32))
    rpc.add_NodeServicer_to_server(bridge, server)
    rpc.add_PoolServicer_to_server(bridge, server)
    server.add_insecure_port(args.listen)
    server.start()
    print("bridge listening on", args.listen, "for", args.gateway, flush=True)
    server.wait_for_termination()


if __name__ == "__main__":
    main()
