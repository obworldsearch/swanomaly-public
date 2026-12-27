"""Tagged hashing (B.1, B.2), binary Merkle trees (B.1) and the state commitment (ADR 0013)."""

from blake3 import blake3

ADDRESS = "swanomaly/v1/address"
ADDRESS_HYBRID = "swanomaly/v1/address-hybrid"  # ADR 0134
KEY_ROTATION = "swanomaly/v1/key-rotation"  # ADR 0176
BLOCK = "swanomaly/v1/block"
BEACON = "swanomaly/v1/beacon"
TEMPLATE = "swanomaly/v1/template"
SEED = "swanomaly/v1/seed"
TRACE = "swanomaly/v1/trace"
TICKET = "swanomaly/v1/ticket"
MERKLE = "swanomaly/v1/merkle"
TX = "swanomaly/v1/tx"
STATE_KEY = "swanomaly/v1/state-key"
STATE_VALUE = "swanomaly/v1/state-value"

ZERO = bytes(32)


def tagged_hash(tag: str, *parts: bytes) -> bytes:
    """H(tag, data) = BLAKE3 derive_key(context = tag, key_material = data), 32 bytes."""
    h = blake3(derive_key_context=tag)
    for p in parts:
        h.update(p)
    return h.digest()


def tagged_xof(tag: str, *parts: bytes, length: int, seek: int = 0) -> bytes:
    """Extendable output of the same derive_key hasher."""
    h = blake3(derive_key_context=tag)
    for p in parts:
        h.update(p)
    return h.digest(length=length, seek=seek)


def merkle_leaf(leaf: bytes) -> bytes:
    return tagged_hash(MERKLE, b"\x00", leaf)


def merkle_node(left: bytes, right: bytes) -> bytes:
    return tagged_hash(MERKLE, b"\x01", left, right)


def merkle_root(leaves: list[bytes]) -> bytes:
    """Root over raw leaves: an odd node at the end of a level is promoted unchanged; the empty root is zero."""
    level = [merkle_leaf(x) for x in leaves]
    if not level:
        return ZERO
    while len(level) > 1:
        nxt = [merkle_node(level[i], level[i + 1]) for i in range(0, len(level) - 1, 2)]
        if len(level) % 2 == 1:
            nxt.append(level[-1])
        level = nxt
    return level[0]


def state_key(kind: int, ident: bytes) -> bytes:
    """JMT key = H("swanomaly/v1/state-key", kind byte || id bytes) (B.6)."""
    return tagged_hash(STATE_KEY, bytes([kind]), ident)


def state_root(entries: dict[bytes, bytes]) -> bytes:
    """Root of the state: the binary sparse Merkle tree of depth 256 over JMT keys in which every
    subtree holding exactly one leaf is that leaf (ADR 0013 row 1).

    leaf = merkle_leaf(key || H("swanomaly/v1/state-value", value)); node = merkle_node; empty = zero.
    """
    leaves = sorted((k, tagged_hash(STATE_VALUE, v)) for k, v in entries.items())

    def bit(key: bytes, i: int) -> int:
        return (key[i // 8] >> (7 - i % 8)) & 1

    def rec(lo: int, hi: int, depth: int) -> bytes:
        if hi == lo:
            return ZERO
        if hi - lo == 1:
            k, vh = leaves[lo]
            return merkle_leaf(k + vh)
        split = lo
        while split < hi and bit(leaves[split][0], depth) == 0:
            split += 1
        return merkle_node(rec(lo, split, depth + 1), rec(split, hi, depth + 1))

    return rec(0, len(leaves), 0)


def address_from_key(key: tuple[str, object]) -> bytes:
    """Address of an ``AuthKey`` value (§6.3, ADR 0134).

    Ed25519: 0x00 || first 20 bytes of H("swanomaly/v1/address", ed25519 public key).
    Hybrid: 0x01 || first 20 bytes of H("swanomaly/v1/address-hybrid", ed25519 key || ML-DSA-65 key).
    """
    scheme, payload = key
    if scheme == "Ed25519":
        return b"\x00" + tagged_hash(ADDRESS, payload)[:20]  # type: ignore[arg-type]
    return b"\x01" + tagged_hash(ADDRESS_HYBRID, payload["ed25519"] + payload["ml_dsa_65"])[:20]  # type: ignore[index]


def protocol_account(name: str) -> bytes:
    """Keyless protocol account address (ADR 0007)."""
    return b"\x00" + tagged_hash(ADDRESS, b"swanomaly-protocol-account:" + name.encode())[:20]
