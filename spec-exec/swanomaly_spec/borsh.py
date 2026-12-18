"""Borsh encoding (B.1) driven by schemas declared as data.

Little-endian integers, u32 length prefixes for vectors and strings, a u8 tag for options and
enums. Decoding is strict: unknown tags, non-boolean bytes, invalid UTF-8 and trailing bytes are
errors. Structs decode to dicts; enum values are ``(variant name, payload)`` tuples.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any


class BorshError(ValueError):
    """Malformed Borsh bytes."""


class Reader:
    def __init__(self, data: bytes) -> None:
        self.data = data
        self.pos = 0

    def take(self, n: int) -> bytes:
        if self.pos + n > len(self.data):
            raise BorshError("unexpected end of input")
        out = self.data[self.pos : self.pos + n]
        self.pos += n
        return out


class Schema:
    def encode(self, value: Any, out: bytearray) -> None:
        raise NotImplementedError

    def decode(self, r: Reader) -> Any:
        raise NotImplementedError

    def to_bytes(self, value: Any) -> bytes:
        out = bytearray()
        self.encode(value, out)
        return bytes(out)

    def from_bytes(self, data: bytes) -> Any:
        r = Reader(data)
        value = self.decode(r)
        if r.pos != len(data):
            raise BorshError("trailing bytes")
        return value


@dataclass(frozen=True)
class Int(Schema):
    size: int
    signed: bool = False

    def encode(self, value: Any, out: bytearray) -> None:
        out += int(value).to_bytes(self.size, "little", signed=self.signed)

    def decode(self, r: Reader) -> Any:
        return int.from_bytes(r.take(self.size), "little", signed=self.signed)


class Bool(Schema):
    def encode(self, value: Any, out: bytearray) -> None:
        out.append(1 if value else 0)

    def decode(self, r: Reader) -> Any:
        b = r.take(1)[0]
        if b > 1:
            raise BorshError("invalid bool")
        return b == 1


@dataclass(frozen=True)
class Fixed(Schema):
    size: int

    def encode(self, value: Any, out: bytearray) -> None:
        if len(value) != self.size:
            raise BorshError(f"expected {self.size} bytes")
        out += value

    def decode(self, r: Reader) -> Any:
        return r.take(self.size)


class Bytes(Schema):
    def encode(self, value: Any, out: bytearray) -> None:
        out += len(value).to_bytes(4, "little")
        out += value

    def decode(self, r: Reader) -> Any:
        return r.take(int.from_bytes(r.take(4), "little"))


class Str(Schema):
    def encode(self, value: Any, out: bytearray) -> None:
        b = value.encode()
        out += len(b).to_bytes(4, "little")
        out += b

    def decode(self, r: Reader) -> Any:
        raw = r.take(int.from_bytes(r.take(4), "little"))
        try:
            return raw.decode()
        except UnicodeDecodeError as e:
            raise BorshError("invalid utf-8") from e


@dataclass(frozen=True)
class Vec(Schema):
    item: Schema

    def encode(self, value: Any, out: bytearray) -> None:
        out += len(value).to_bytes(4, "little")
        for v in value:
            self.item.encode(v, out)

    def decode(self, r: Reader) -> Any:
        n = int.from_bytes(r.take(4), "little")
        return [self.item.decode(r) for _ in range(n)]


@dataclass(frozen=True)
class Opt(Schema):
    item: Schema

    def encode(self, value: Any, out: bytearray) -> None:
        if value is None:
            out.append(0)
        else:
            out.append(1)
            self.item.encode(value, out)

    def decode(self, r: Reader) -> Any:
        tag = r.take(1)[0]
        if tag == 0:
            return None
        if tag == 1:
            return self.item.decode(r)
        raise BorshError("invalid option tag")


@dataclass(frozen=True)
class Struct(Schema):
    fields: tuple[tuple[str, Schema], ...]

    def encode(self, value: Any, out: bytearray) -> None:
        for name, schema in self.fields:
            schema.encode(value[name], out)

    def decode(self, r: Reader) -> Any:
        return {name: schema.decode(r) for name, schema in self.fields}


@dataclass(frozen=True)
class Tuple(Schema):
    items: tuple[Schema, ...]

    def encode(self, value: Any, out: bytearray) -> None:
        for schema, v in zip(self.items, value, strict=True):
            schema.encode(v, out)

    def decode(self, r: Reader) -> Any:
        return tuple(schema.decode(r) for schema in self.items)


@dataclass(frozen=True)
class Enum(Schema):
    """Variants in declaration order; the payload schema is None for unit variants."""

    variants: tuple[tuple[str, Schema | None], ...]

    def encode(self, value: Any, out: bytearray) -> None:
        name, payload = value
        for i, (vname, schema) in enumerate(self.variants):
            if vname == name:
                out.append(i)
                if schema is not None:
                    schema.encode(payload, out)
                return
        raise BorshError(f"unknown variant {name}")

    def decode(self, r: Reader) -> Any:
        tag = r.take(1)[0]
        if tag >= len(self.variants):
            raise BorshError("invalid enum tag")
        name, schema = self.variants[tag]
        return (name, None if schema is None else schema.decode(r))


def struct(*fields: tuple[str, Schema]) -> Struct:
    return Struct(tuple(fields))


def enum(*variants: tuple[str, Schema | None]) -> Enum:
    return Enum(tuple(variants))


U8 = Int(1)
U16 = Int(2)
U32 = Int(4)
U64 = Int(8)
U128 = Int(16)
I32 = Int(4, signed=True)
I64 = Int(8, signed=True)
BOOL = Bool()
BYTES = Bytes()
STR = Str()
