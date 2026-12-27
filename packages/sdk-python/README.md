# swanomaly-sdk: read Swanomaly from Python

A small client of the two interfaces of the chain, on the Python standard library only (Python 3.9 or later, no dependency):

- `PublicApi`: the public API, described by `crates/public-api/openapi.json` (also served at `/v1/openapi.json`);
- `NodeRpc`: the JSON-RPC of a node you run.

Amounts are whole numbers of cygnets (1 SWNM = 100,000,000 cygnets); `to_cygnets` and `format_swnm` convert without floating
point. No public server is assumed: give the address of your own.

## Use it

The package is not published to a registry. From a checkout of the repository, `pip install ./packages/sdk-python`, or add
`packages/sdk-python` to `PYTHONPATH`.

```python
from swanomaly_sdk import NodeRpc, PublicApi, SwanomalyError, format_swnm

api = PublicApi("http://127.0.0.1:38550")
print(api.status()["height"])
print(format_swnm(api.account("swnm1...")["balance"]))

node = NodeRpc("http://127.0.0.1:9545")  # the address your node's JSON-RPC listens on
print(node.network_info()["height"])

try:
    api.transaction("0" * 64)
except SwanomalyError as error:
    print(error.status, error)  # 404 not found
```

`examples/quickstart.py` does a first read from either of them.

## Errors and limits

- Every failure raises `SwanomalyError`: `status` is the HTTP status (`None` when the server was not reached), `code` the
  JSON-RPC error code. Status 429 is the server's rate limit: wait, then ask again. Nothing is retried for you.
- The clients do not hold keys and do not sign. `broadcast` and `send_transaction` take a transaction already signed by a wallet
  or a tool of the node, in Borsh and hexadecimal.
- The block stream (`/v1/stream`) is a WebSocket and is not covered: the standard library has no client for it. The TypeScript
  client (`packages/sdk`) reads it.
- Answers are returned as plain dictionaries and lists, as the server gives them; there are no typed models.
- A node's JSON-RPC is for its operator: keep it on your own machine. The methods that build or submit blocks and shares, and the
  administration methods, have no helper here.
- The API is versioned in its path (`/v1`). This client follows the repository it comes from: use the two from the same version.

## Tests

```sh
python -m unittest discover -s packages/sdk-python/tests
```

The offline tests use a local stand-in server and check that every route of the API description has a method. Two more run when
you name a server: `SWANOMALY_RPC=<node JSON-RPC>` and `SWANOMALY_API=<public API>`.
