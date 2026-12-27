"""The one error the clients raise."""

from __future__ import annotations


class SwanomalyError(Exception):
    """A request that did not give an answer.

    `status` is the HTTP status (None when the server was not reached), `code` the JSON-RPC error code (None outside JSON-RPC).
    A status of 429 means the server's rate limit: wait before asking again.
    """

    def __init__(self, message: str, status: int | None = None, code: int | None = None) -> None:
        super().__init__(message)
        self.status = status
        self.code = code
