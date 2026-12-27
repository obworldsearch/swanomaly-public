"""The public API (`crates/public-api/openapi.json`). Answers are returned as the API gives them."""

from __future__ import annotations

import urllib.parse
from typing import Any

from ._http import origin, request_json


def _query(**params: Any) -> str:
    kept = {name.rstrip("_"): value for name, value in params.items() if value is not None}
    return "?" + urllib.parse.urlencode(kept) if kept else ""


def _segment(value: Any) -> str:
    return urllib.parse.quote(str(value), safe="")


class PublicApi:
    """`PublicApi("http://127.0.0.1:38550").status()`."""

    def __init__(self, base_url: str, timeout: float = 20.0) -> None:
        self.base_url = origin(base_url)
        self.timeout = timeout

    def _get(self, path: str) -> Any:
        return request_json(self.base_url + path, None, self.timeout)

    def status(self) -> dict:
        return self._get("/v1/status")

    def blocks(self, before: int | None = None, limit: int | None = None) -> list:
        return self._get("/v1/blocks" + _query(before=before, limit=limit))

    def block(self, height_or_hash: int | str) -> dict:
        return self._get(f"/v1/blocks/{_segment(height_or_hash)}")

    def transaction(self, tx_id: str) -> dict:
        return self._get(f"/v1/tx/{_segment(tx_id)}")

    def account(self, address: str) -> dict:
        return self._get(f"/v1/address/{_segment(address)}")

    def address_transactions(self, address: str, limit: int | None = None) -> list:
        return self._get(f"/v1/address/{_segment(address)}/txs" + _query(limit=limit))

    def rewards(self, address: str, before: int | None = None, limit: int | None = None) -> dict:
        """Blocks the address won and shares paid to it."""
        return self._get(f"/v1/address/{_segment(address)}/rewards" + _query(before=before, limit=limit))

    def network(self) -> dict:
        return self._get("/v1/network")

    def network_history(self, points: int | None = None) -> Any:
        return self._get("/v1/network/history" + _query(points=points))

    def supply(self) -> dict:
        return self._get("/v1/supply")

    def ai(self) -> dict:
        return self._get("/v1/ai")

    def ai_history(self) -> Any:
        return self._get("/v1/ai/history")

    def ai_weights(self, table_id: int, height: int | None = None) -> dict:
        return self._get(f"/v1/ai/{_segment(table_id)}/weights" + _query(height=height))

    def proofs(self, from_height: int, limit: int | None = None) -> list:
        """Data to check up to 25 blocks again, oldest first."""
        return self._get("/v1/proofs" + _query(from_=from_height, limit=limit))

    def contribution(self) -> dict:
        return self._get("/v1/contribution")

    def tables(self) -> list:
        return self._get("/v1/tables")

    def sponsorships(self, table_id: int | None = None) -> list:
        return self._get("/v1/sponsorships" + _query(table_id=table_id))

    def openapi(self) -> dict:
        return self._get("/v1/openapi.json")

    def graphql(self, query: str, variables: dict | None = None) -> dict:
        body = {"query": query, "variables": variables or {}}
        return request_json(self.base_url + "/v1/graphql", body, self.timeout)

    def broadcast(self, raw_hex: str) -> str:
        """Sends a signed transaction (Borsh, hexadecimal) and returns its id."""
        return request_json(self.base_url + "/v1/tx", {"raw": raw_hex}, self.timeout)["id"]
