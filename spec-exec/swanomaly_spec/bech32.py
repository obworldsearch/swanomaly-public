"""Bech32m addresses (§6.3, ADR 0007): HRP swnm, tswnm or dswnm (ADR 0052); payload 0x00 || 20 bytes."""

CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"
BECH32M_CONST = 0x2BC830A3


def _polymod(values: list[int]) -> int:
    gen = (0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3)
    chk = 1
    for v in values:
        top = chk >> 25
        chk = (chk & 0x1FFFFFF) << 5 ^ v
        for i in range(5):
            chk ^= gen[i] if (top >> i) & 1 else 0
    return chk


def _hrp_expand(hrp: str) -> list[int]:
    return [ord(x) >> 5 for x in hrp] + [0] + [ord(x) & 31 for x in hrp]


def _convert(data: list[int], frm: int, to: int, pad: bool) -> list[int] | None:
    acc = bits = 0
    out: list[int] = []
    maxv = (1 << to) - 1
    for v in data:
        acc = (acc << frm) | v
        bits += frm
        while bits >= to:
            bits -= to
            out.append((acc >> bits) & maxv)
    if pad and bits:
        out.append((acc << (to - bits)) & maxv)
    elif not pad and (bits >= frm or (acc << (to - bits)) & maxv):
        return None
    return out


def encode(hrp: str, payload: bytes) -> str:
    data = _convert(list(payload), 8, 5, True) or []
    values = _hrp_expand(hrp) + data
    poly = _polymod([*values, 0, 0, 0, 0, 0, 0]) ^ BECH32M_CONST
    checksum = [(poly >> 5 * (5 - i)) & 31 for i in range(6)]
    return hrp + "1" + "".join(CHARSET[d] for d in data + checksum)


def decode(address: str, hrp: str) -> bytes:
    """Strict decoding: one case, the expected HRP, a Bech32m checksum, 21 bytes, version 0."""
    if address.lower() != address and address.upper() != address:
        raise ValueError("mixed case")
    address = address.lower()
    pos = address.rfind("1")
    if address[:pos] != hrp or pos + 7 > len(address):
        raise ValueError("wrong prefix")
    try:
        data = [CHARSET.index(ch) for ch in address[pos + 1 :]]
    except ValueError as e:
        raise ValueError("invalid character") from e
    if _polymod(_hrp_expand(hrp) + data) != BECH32M_CONST:
        raise ValueError("bad checksum")
    payload = _convert(data[:-6], 5, 8, False)
    if payload is None or len(payload) != 21 or payload[0] != 0:
        raise ValueError("invalid payload")
    return bytes(payload)
