"""Python client of Swanomaly: the public API and a node's JSON-RPC. Standard library only.

It reads public chain data and broadcasts transactions that are already signed. It does not hold keys and does not sign: use the
wallets or the node's tools for that.
"""

from .amounts import CYGNETS_PER_SWNM, format_swnm, to_cygnets
from .api import PublicApi
from .errors import SwanomalyError
from .node import NodeRpc

__all__ = ["CYGNETS_PER_SWNM", "NodeRpc", "PublicApi", "SwanomalyError", "format_swnm", "to_cygnets"]
__version__ = "0.1.0"
