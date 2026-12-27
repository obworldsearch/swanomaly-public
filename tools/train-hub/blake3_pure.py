"""BLAKE3 in pure Python, the subset the specification uses: `derive_key` mode with an extendable output.

For machines without the `blake3` package. Slow (tens of microseconds per 64-byte block): fine for seeds, commitments and pinned data
files. `test_hub.py` checks it against the pinned hashes of the data files, which the Rust computed with the reference library.
"""

from __future__ import annotations

_IV = (0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19)
_PERMUTATION = (2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8)
_CHUNK_START, _CHUNK_END, _PARENT, _ROOT, _CONTEXT, _MATERIAL = 1, 2, 4, 8, 32, 64
_CHUNK, _BLOCK = 1024, 64
_M = 0xFFFFFFFF


def _schedule() -> tuple[tuple[int, ...], ...]:
    order, rounds = tuple(range(16)), []
    for _ in range(7):
        rounds.append(order)
        order = tuple(order[i] for i in _PERMUTATION)
    return tuple(rounds)


_SCHEDULE = _schedule()
_QUARTERS = ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15), (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14))


def _compress(cv: tuple[int, ...], words: list[int], counter: int, length: int, flags: int) -> list[int]:
    s = [*cv, *_IV[:4], counter & _M, (counter >> 32) & _M, length, flags]
    for order in _SCHEDULE:
        i = 0
        for a, b, c, d in _QUARTERS:
            va, vb, vc, vd = s[a], s[b], s[c], s[d]
            va = (va + vb + words[order[i]]) & _M
            vd ^= va
            vd = ((vd >> 16) | (vd << 16)) & _M
            vc = (vc + vd) & _M
            vb ^= vc
            vb = ((vb >> 12) | (vb << 20)) & _M
            va = (va + vb + words[order[i + 1]]) & _M
            vd ^= va
            vd = ((vd >> 8) | (vd << 24)) & _M
            vc = (vc + vd) & _M
            vb ^= vc
            vb = ((vb >> 7) | (vb << 25)) & _M
            s[a], s[b], s[c], s[d] = va, vb, vc, vd
            i += 2
    return [s[i] ^ s[i + 8] for i in range(8)] + [s[i + 8] ^ cv[i] for i in range(8)]


def _words(block: bytes) -> list[int]:
    block = block.ljust(_BLOCK, b"\x00")
    return [int.from_bytes(block[i : i + 4], "little") for i in range(0, _BLOCK, 4)]


def _chunk(key: tuple[int, ...], data: memoryview, index: int, flags: int) -> tuple:
    """The last compression of a chunk, not yet run: (input chaining value, block words, counter, length, flags)."""
    cv = key
    blocks = max(1, (len(data) + _BLOCK - 1) // _BLOCK)
    for i in range(blocks):
        block = bytes(data[i * _BLOCK : (i + 1) * _BLOCK])
        f = flags | (_CHUNK_START if i == 0 else 0)
        if i == blocks - 1:
            return cv, _words(block), index, len(block), f | _CHUNK_END
        cv = tuple(_compress(cv, _words(block), index, _BLOCK, f)[:8])
    raise AssertionError("unreachable")


def _node(key: tuple[int, ...], data: memoryview, index: int, flags: int) -> tuple:
    if len(data) <= _CHUNK:
        return _chunk(key, data, index, flags)
    chunks = (len(data) + _CHUNK - 1) // _CHUNK
    left = 1 << ((chunks - 1).bit_length() - 1)
    a = _compress(*_node(key, data[: left * _CHUNK], index, flags))[:8]
    b = _compress(*_node(key, data[left * _CHUNK :], index + left, flags))[:8]
    return key, a + b, 0, _BLOCK, flags | _PARENT


def _output(key: tuple[int, ...], data: bytes, flags: int, length: int, seek: int) -> bytes:
    cv, words, _, size, f = _node(key, memoryview(data), 0, flags)
    out = bytearray()
    counter = seek // _BLOCK
    while len(out) < seek % _BLOCK + length:
        out += b"".join(w.to_bytes(4, "little") for w in _compress(cv, words, counter, size, f | _ROOT))
        counter += 1
    return bytes(out[seek % _BLOCK : seek % _BLOCK + length])


class blake3:  # noqa: N801 - the name of the package's class
    _contexts: dict[str, tuple[int, ...]] = {}

    def __init__(self, data: bytes = b"", *, derive_key_context: str | None = None) -> None:
        if derive_key_context is None:
            raise NotImplementedError("only derive_key mode")
        key = self._contexts.get(derive_key_context)
        if key is None:
            raw = _output(_IV, derive_key_context.encode(), _CONTEXT, 32, 0)
            key = self._contexts[derive_key_context] = tuple(_words(raw)[:8])
        self._key = key
        self._data = bytearray(data)

    def update(self, data: bytes) -> "blake3":
        self._data += data
        return self

    def digest(self, length: int = 32, seek: int = 0) -> bytes:
        return _output(self._key, bytes(self._data), _MATERIAL, length, seek)
