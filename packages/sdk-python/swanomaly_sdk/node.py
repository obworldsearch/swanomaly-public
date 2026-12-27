"""A node's JSON-RPC, for those who run a node. The node binds it to its own machine by default: do not expose it."""

from __future__ import annotations

from typing import Any

from ._http import origin, request_json
from .errors import SwanomalyError


class NodeRpc:
    """`NodeRpc("http://127.0.0.1:9545").network_info()` (use the address your node was started with)."""

    def __init__(self, url: str, timeout: float = 20.0) -> None:
        self.url = origin(url)
        self.timeout = timeout

    def call(self, method: str, **params: Any) -> Any:
        """One method by name; parameters that are None are left out."""
        kept = {name: value for name, value in params.items() if value is not None}
        request = {"jsonrpc": "2.0", "id": 1, "method": method, "params": kept}
        answer = request_json(self.url + "/", request, self.timeout)
        if not isinstance(answer, dict):
            raise SwanomalyError("the answer is not a JSON-RPC answer")
        error = answer.get("error")
        if error is not None:
            raise SwanomalyError(error.get("message", "error"), status=200, code=error.get("code"))
        return answer.get("result")

    def network_info(self) -> dict:
        return self.call("get_network_info")

    def block(self, height: int | None = None, block_hash: str | None = None) -> dict:
        """The tip when neither a height nor a hash is given."""
        return self.call("get_block", height=height, hash=block_hash)

    def header(self, height: int | None = None, block_hash: str | None = None) -> dict:
        return self.call("get_header", height=height, hash=block_hash)

    def account(self, address: str) -> dict:
        return self.call("get_account", address=address)

    def balance_at(self, address: str, height: int) -> int:
        """The balance after a block, in cygnets. A node keeps the last 1,440 blocks."""
        return self.call("get_balance_at", address=address, height=height)["balance"]

    def difficulty(self) -> dict:
        return self.call("get_difficulty")

    def table_registry(self) -> dict:
        return self.call("get_table_registry")

    def draw(self) -> dict:
        return self.call("get_draw")

    def model(self, table_id: int, height: int | None = None) -> Any:
        return self.call("get_model", table_id=table_id, height=height)

    def tokenomics(self) -> dict:
        return self.call("get_tokenomics")

    def send_transaction(self, raw_hex: str) -> str:
        """Sends a signed transaction (Borsh, hexadecimal) and returns its id."""
        return self.call("send_transaction", raw=raw_hex)["id"]
