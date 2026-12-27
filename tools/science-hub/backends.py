"""Three ways to train and score candidate models, all with the same integers, so any of them checks any other.

- `python`: pure Python, no dependency (reference, slow);
- `cpu`: `science_unit`, the chain's own integer network (`crates/swanomaly-mined-train/examples/science_unit.rs`);
- `cuda`: `kernel_science.cu` through the CUDA driver that the NVIDIA driver installs (no library to add).

A backend takes jobs `(lr, clip, state, hidden, weights)` and returns for each `(weights, state, squared error)` after
`steps` steps of `batch` records; `steps = 0` only scores.
"""

from __future__ import annotations

import ctypes
import os
import struct
import subprocess
import sys
import tempfile
import threading
import time
from array import array
from pathlib import Path
from typing import NamedTuple

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import datasets as D  # noqa: E402

m = D.m
OUT = HERE / "out"
_M64 = (1 << 64) - 1


class Job(NamedTuple):
    lr: int
    clip: int
    state: int
    hidden: int
    weights: tuple[int, ...]


class Result(NamedTuple):
    weights: tuple[int, ...]
    state: int
    error: int


class Python:
    name = "python"

    def run(self, records: D.Records, jobs: list[Job], batch: int, steps: int) -> list[Result]:
        import hub  # tools/train-hub: the unrolled integer kernels of the first prototype

        score = records.score_set()
        out = []
        for job in jobs:
            sse, grad = hub.kernels(records.dim, job.hidden)
            weights, state = list(job.weights), job.state
            n = m.params(records.dim, job.hidden)
            for _ in range(steps):
                chosen = []
                for _ in range(batch):
                    state = (state + 0x9E3779B97F4A7C15) & _M64
                    z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & _M64
                    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _M64
                    chosen.append(records.example((z ^ (z >> 31)) % records.n_train))
                total = [0] * n
                grad(weights, chosen, total)
                mean = [m.div_trunc(v, batch) for v in total]
                weights = m.apply_update(weights, m.clip_l2(mean, job.clip), job.lr)
            out.append(Result(tuple(weights), state, sse(weights, score)))
        return out


def native_binary() -> Path:
    return OUT / ("science_unit.exe" if os.name == "nt" else "science_unit-linux")


class Cpu:
    name = "cpu"

    def __init__(self, threads: int = 1, binary: Path | None = None) -> None:
        self.threads = max(1, threads)
        self.binary = binary or native_binary()
        if not self.binary.is_file():
            raise FileNotFoundError(f"{self.binary}: build it first (see tools/science-hub/README.md)")
        self.cache = Path(tempfile.mkdtemp(prefix="science-records-"))
        self.kept: dict[str, subprocess.Popen] = {}  # one running checker per records file, when the program can stay
        self.stays: bool | None = None
        self.turn = threading.Lock()  # one request at a time through a running checker

    def _file(self, records: D.Records) -> Path:
        path = self.cache / f"{records.sha256}.srec"
        if not path.exists():
            path.write_bytes(records.raw)
        return path

    def run(self, records: D.Records, jobs: list[Job], batch: int, steps: int) -> list[Result]:
        parts = [struct.pack("<III", batch, steps, len(jobs))]
        for j in jobs:
            parts.append(struct.pack("<qqQI", j.lr, j.clip, j.state, j.hidden))
            parts.append(struct.pack(f"<{len(j.weights)}i", *j.weights))
        reply = self._ask(records, b"".join(parts))
        out, at = [], 0
        for j in jobs:
            n = len(j.weights)
            weights = struct.unpack_from(f"<{n}i", reply, at)
            state, error = struct.unpack_from("<QQ", reply, at + 4 * n)
            out.append(Result(weights, state, error))
            at += 4 * n + 16
        if at != len(reply):
            raise RuntimeError("unexpected output of science_unit")
        return out

    def _once(self, records: D.Records, request: bytes, *mode: str) -> subprocess.CompletedProcess:
        return subprocess.run([str(self.binary), str(self._file(records)), str(self.threads), *mode], input=request,
                              capture_output=True, check=False)

    def _ask(self, records: D.Records, request: bytes) -> bytes:
        """The program kept running reads the records once; an older one is started for every request."""
        if self.stays is None:  # asked to serve and given nothing, the program that can simply ends
            self.stays = self._once(records, b"", "serve").returncode == 0
        if not self.stays:
            done = self._once(records, request)
            if done.returncode:
                raise RuntimeError(done.stderr.decode("utf-8", "replace").strip())
            return done.stdout
        with self.turn:
            return self._exchange(records, request)

    def _exchange(self, records: D.Records, request: bytes) -> bytes:
        checker = self.kept.get(records.sha256)
        if checker is None or checker.poll() is not None:
            checker = self.kept[records.sha256] = subprocess.Popen(
                [str(self.binary), str(self._file(records)), str(self.threads), "serve"],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            checker.stdin.write(struct.pack("<I", len(request)) + request)
            checker.stdin.flush()
            size = struct.unpack("<I", checker.stdout.read(4))[0]
            reply = checker.stdout.read(size)
            if len(reply) != size:
                raise OSError("cut short")
        except (OSError, struct.error) as why:
            checker.kill()
            del self.kept[records.sha256]
            raise RuntimeError("science_unit stopped") from why
        return reply


class Cuda:
    """One GPU, the first one. Launches are kept short (about `SLICE` seconds) so that a shared or display GPU stays usable."""

    name = "cuda"
    SLICE = 0.2
    MAX_JOBS = 16_384  # per launch: bounds GPU memory to about 500 MB

    def __init__(self, fatbin: Path | None = None) -> None:
        lib = ctypes.WinDLL("nvcuda.dll") if os.name == "nt" else ctypes.CDLL("libcuda.so.1")
        self.lib = lib
        self._call("cuInit", 0)
        device = ctypes.c_int()
        self._call("cuDeviceGet", ctypes.byref(device), 0)
        name = ctypes.create_string_buffer(128)
        self._call("cuDeviceGetName", name, 128, device)
        self.device_name = name.value.decode()
        self.context = ctypes.c_void_p()
        self._call("cuCtxCreate_v2", ctypes.byref(self.context), 0, device)
        module = ctypes.c_void_p()
        self._call("cuModuleLoadData", ctypes.byref(module), (fatbin or OUT / "science.fatbin").read_bytes())
        self.functions = {}
        for f in ("science_train", "science_score"):
            handle = ctypes.c_void_p()
            self._call("cuModuleGetFunction", ctypes.byref(handle), module, f.encode())
            self.functions[f] = handle
        self.records: dict[str, int] = {}
        self.busy = 0.0  # seconds spent in launches

    def _call(self, function: str, *args) -> None:
        code = getattr(self.lib, function)(*args)
        if code:
            raise RuntimeError(f"{function}: CUDA error {code}")

    def _alloc(self, size: int) -> int:
        pointer = ctypes.c_uint64()
        self._call("cuMemAlloc_v2", ctypes.byref(pointer), ctypes.c_size_t(max(size, 4)))
        return pointer.value

    def _free(self, pointer: int) -> None:
        self._call("cuMemFree_v2", ctypes.c_uint64(pointer))

    def _put(self, pointer: int, data) -> None:
        raw = bytes(data)
        self._call("cuMemcpyHtoD_v2", ctypes.c_uint64(pointer), raw, ctypes.c_size_t(len(raw)))

    def _get(self, pointer: int, size: int) -> bytes:
        buffer = ctypes.create_string_buffer(size)
        self._call("cuMemcpyDtoH_v2", buffer, ctypes.c_uint64(pointer), ctypes.c_size_t(size))
        return buffer.raw

    def _launch(self, function: str, threads: int, *args) -> float:
        holders = (ctypes.c_void_p * len(args))(*[ctypes.cast(ctypes.pointer(a), ctypes.c_void_p) for a in args])
        block = 64
        started = time.perf_counter()
        self._call("cuLaunchKernel", self.functions[function], (threads + block - 1) // block, 1, 1, block, 1, 1, 0,
                   None, holders, None)
        self._call("cuCtxSynchronize")
        took = time.perf_counter() - started
        self.busy += took
        return took

    def _records(self, records: D.Records) -> int:
        if records.sha256 not in self.records:
            pointer = self._alloc(len(records.values) * 4)
            self._put(pointer, records.values)
            self.records[records.sha256] = pointer
        return self.records[records.sha256]

    def run(self, records: D.Records, jobs: list[Job], batch: int, steps: int) -> list[Result]:
        order = sorted(range(len(jobs)), key=lambda i: jobs[i].hidden)  # same shapes side by side
        out: list[Result | None] = [None] * len(jobs)
        for start in range(0, len(order), self.MAX_JOBS):
            chosen = order[start : start + self.MAX_JOBS]
            for i, result in zip(chosen, self._group(records, [jobs[i] for i in chosen], batch, steps)):
                out[i] = result
        return out  # type: ignore[return-value]

    def _group(self, records: D.Records, jobs: list[Job], batch: int, steps: int) -> list[Result]:
        n, dim = len(jobs), records.dim
        pmax = max(len(j.weights) for j in jobs)
        weights = array("i", bytes(4 * n * pmax))
        for i, j in enumerate(jobs):
            weights[i : i + n * len(j.weights) : n] = array("i", j.weights)
        table = b"".join(struct.pack("<qqQII", j.lr, j.clip, j.state, j.hidden, 0) for j in jobs)
        data = self._records(records)
        pointers = [self._alloc(len(table)), self._alloc(4 * n * pmax), self._alloc(8 * n * pmax), self._alloc(8 * n)]
        jp, wp, gp, ep = pointers
        try:
            self._put(jp, table)
            self._put(wp, weights)
            u64, u32 = ctypes.c_uint64, ctypes.c_uint32
            done, chunk = 0, 8
            while done < steps:
                now = min(chunk, steps - done)
                took = self._launch("science_train", n, u64(jp), u64(wp), u64(gp), u64(data), u64(records.n_train),
                                    u32(dim), u32(batch), u32(now), u32(n))
                done += now
                chunk = max(1, min(4 * now, int(now * self.SLICE / max(took, 1e-4))))
            self._call("cuMemsetD8_v2", u64(ep), ctypes.c_ubyte(0), ctypes.c_size_t(8 * n))
            first, end, width = records.n_train, records.n_train + records.n_score, 250
            while first < end:
                count = min(width, end - first)
                took = self._launch("science_score", n, u64(jp), u64(wp), u64(data), u64(first), u64(count), u32(dim),
                                    u32(n), u64(ep))
                first += count
                width = max(16, min(4 * count, int(count * self.SLICE / max(took, 1e-4))))
            got = array("i")
            got.frombytes(self._get(wp, 4 * n * pmax))
            table = self._get(jp, len(table))
            errors = struct.unpack(f"<{n}Q", self._get(ep, 8 * n))
        finally:
            for p in pointers:
                self._free(p)
        return [Result(tuple(got[i : i + n * len(j.weights) : n]), struct.unpack_from("<Q", table, i * 32 + 16)[0],
                       errors[i]) for i, j in enumerate(jobs)]


def verifier(threads: int = 1):
    """What checks results: never a GPU. The chain's network when it is built, else pure Python."""
    try:
        return Cpu(threads)
    except FileNotFoundError:
        return Python()


def make(name: str, threads: int = 1):
    return {"python": lambda: Python(), "cpu": lambda: Cpu(threads), "cuda": lambda: Cuda()}[name]()
