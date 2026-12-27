"""One HTTP request with a JSON answer, on the standard library."""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

from .errors import SwanomalyError


def origin(url: str) -> str:
    """The URL without its trailing slash; only http and https (urllib would also open files)."""
    if urllib.parse.urlsplit(url).scheme not in ("http", "https"):
        raise ValueError(f"not an http or https URL: {url!r}")
    return url.rstrip("/")


def request_json(url: str, body: Any, timeout: float) -> Any:
    """GET when `body` is None, else a JSON POST."""
    headers = {"accept": "application/json"}
    data = None
    if body is not None:
        headers["content-type"] = "application/json"
        data = json.dumps(body).encode()
    try:
        with urllib.request.urlopen(urllib.request.Request(url, data=data, headers=headers), timeout=timeout) as answer:
            status, text = answer.status, answer.read()
    except urllib.error.HTTPError as error:
        status, text = error.code, error.read()
        message = text.decode("utf-8", "replace").strip()
        try:
            found = json.loads(text).get("error", message)
            message = found.get("message", message) if isinstance(found, dict) else found
        except (ValueError, AttributeError):
            pass
        raise SwanomalyError(message or f"HTTP {status}", status=status) from None
    except (urllib.error.URLError, OSError) as error:
        raise SwanomalyError(f"{url}: {getattr(error, 'reason', error)}") from None
    try:
        return json.loads(text)
    except ValueError:
        raise SwanomalyError(f"{url}: the answer is not JSON", status=status) from None
