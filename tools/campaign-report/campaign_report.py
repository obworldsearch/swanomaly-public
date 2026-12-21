#!/usr/bin/env python3
"""campaign-report: a one-page report of a table sponsorship, built from the public API only (ADR 0169, option A).

    python -I tools/campaign-report/campaign_report.py report --api https://API-HOST --tx TX_ID [--duration-blocks N] --out report.html
    python -I tools/campaign-report/campaign_report.py selftest

It reads: /v1/tx/{id} (the SponsorTable transaction), /v1/sponsorships (the campaign while it runs), /v1/tables, /v1/status, /v1/blocks (blocks of the window)
and /v1/ai/history (the held-out score of the table's model per window of blocks). It sends nothing to the chain and uses no secret, no key and no file of the
repository. Everything in the report is public chain data; what it measures is the work done and the score of a small model on public data, and the report says
so. It states no price, no gain and no date, and it never calls a model score a discovery.

The chain removes a campaign's record when the campaign ends, and the public transaction view does not carry its duration: for a finished campaign pass
--duration-blocks (the sponsor chose it); the window is then [height of the transaction + 1, that + duration).
"""
import argparse
import html
import json
import sys
import threading
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer

CYGNETS_PER_SWNM = 100_000_000  # params.rs; shown for reading only
PAGE = 100  # the API's page limit of /v1/blocks
MAX_BLOCKS = 50_000  # a safety bound on one report (the longest campaign is 262,800 blocks: pass a smaller window or accept the bound)
TIMEOUT = 30


class ReportError(Exception):
    pass


def get(api, path):
    url = api.rstrip("/") + path
    if not url.startswith(("http://", "https://")):
        raise ReportError("the API address must start with http:// or https://")
    req = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": "campaign-report"})
    try:
        with urllib.request.urlopen(req, timeout=TIMEOUT) as r:  # noqa: S310 (scheme checked above)
            return json.loads(r.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        raise ReportError(f"{path}: the API answered {e.code}") from e
    except (urllib.error.URLError, TimeoutError, ValueError) as e:
        raise ReportError(f"{path}: {e}") from e


def collect(api, tx_id, duration_blocks):
    """Reads the public data of one campaign. Returns a plain dict (also the JSON output)."""
    tx = get(api, "/v1/tx/" + urllib.parse.quote(tx_id.lower(), safe=""))
    if tx.get("kind") != "sponsor_table" or tx.get("table_id") is None:
        raise ReportError("that transaction is not a SponsorTable transaction")
    table_id = int(tx["table_id"])
    tip = int(get(api, "/v1/status")["height"])
    tables = {int(t["table_id"]): t for t in get(api, "/v1/tables")}
    table = tables.get(table_id, {})
    live = [s for s in get(api, f"/v1/sponsorships?table_id={table_id}") if s.get("id") == tx["id"]]
    campaign = {"tx": tx["id"], "table_id": table_id, "amount": tx.get("amount"), "included_at": int(tx["height"])}
    if live:
        s = live[0]
        campaign.update(
            state="running" if tip < int(s["end_height"]) else "ending",
            start_height=int(s["start_height"]),
            end_height=int(s["end_height"]),
            weight=int(s["weight"]),
            pool_remaining=int(s["pool_remaining"]),
            source="the running campaign record (/v1/sponsorships)",
        )
    elif duration_blocks:
        start = campaign["included_at"] + 1
        campaign.update(
            state="finished" if tip >= start + duration_blocks else "running (from the stated duration)",
            start_height=start,
            end_height=start + duration_blocks,
            weight=None,
            pool_remaining=None,
            source="the transaction height and the duration given on the command line",
        )
    else:
        raise ReportError(
            "the campaign is not running, so its record is gone and its duration is not on the public transaction: pass --duration-blocks"
        )
    first, last = campaign["start_height"], min(campaign["end_height"] - 1, tip)
    drawn = shares = counted = 0
    before = last + 1
    while before > first and counted < MAX_BLOCKS:
        page = get(api, f"/v1/blocks?before={before}&limit={PAGE}")
        if not page:
            break
        for b in page:
            h = int(b["height"])
            if h < first:
                before = h
                break
            if h <= last:
                counted += 1
                if int(b["table_id"]) == table_id:
                    drawn += 1
                    shares += int(b.get("share_count", 0))
            before = h
        else:
            continue
        break
    campaign.update(blocks_in_window=counted, blocks_on_table=drawn, shares_in_those_blocks=shares, window_complete=counted >= max(0, last - first + 1))
    history = get(api, "/v1/ai/history")
    windows = []
    for m in history.get("models", []):
        if int(m["table_id"]) == table_id:
            windows = m.get("windows", [])
    return {
        "api": api,
        "tip": tip,
        "campaign": campaign,
        "table": {k: table.get(k) for k in ("table_id", "code", "name", "family", "version", "status", "weight", "sponsored_weight")},
        "ai_windows": windows,
        "ai_window_blocks": history.get("window_blocks"),
    }


def e(x):
    return html.escape("" if x is None else str(x))


def render(d):
    c, t = d["campaign"], d["table"]
    swnm = None if c["amount"] is None else c["amount"] / CYGNETS_PER_SWNM
    rows = [
        ("Table", f'{t.get("code")} - {t.get("name")} (id {t.get("table_id")}, version {t.get("version")})'),
        ("Sponsorship transaction", c["tx"]),
        ("Amount sent", "not shown" if swnm is None else f"{swnm:,.8f} SWNM ({c['amount']:,} cygnets)"),
        ("Included at block", f"{c['included_at']:,}"),
        ("Window", f'blocks {c["start_height"]:,} to {c["end_height"] - 1:,}'),
        ("State at block " + f'{d["tip"]:,}', c["state"]),
        ("Draw weight added", "not on the public record any more" if c["weight"] is None else f'{c["weight"]:,}'),
        ("Pool not yet released", "not on the public record any more" if c["pool_remaining"] is None else f'{c["pool_remaining"]:,} cygnets'),
        ("Source of the window", c["source"]),
    ]
    out = ["<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Campaign report</title>",
           "<style>body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#111}"
           "table{border-collapse:collapse;width:100%}td,th{border-bottom:1px solid #ddd;padding:.35rem .5rem;text-align:left;vertical-align:top}"
           "code{word-break:break-all}.note{color:#444}</style></head><body>"]
    out.append(f"<h1>Campaign report: {e(t.get('code'))}</h1>")
    out.append(f'<p class="note">Built from the public API of {e(d["api"])} at block {d["tip"]:,}. Public chain data only.</p>')
    out.append("<h2>The campaign</h2><table>")
    out += [f"<tr><th>{e(k)}</th><td>{e(v)}</td></tr>" for k, v in rows]
    out.append("</table>")
    out.append("<h2>What the miners did in the window</h2><table>")
    full = "" if c["window_complete"] else " (the window is not complete: it is still running, or longer than the bound of this report)"
    out.append(f"<tr><th>Blocks counted in the window</th><td>{c['blocks_in_window']:,}{e(full)}</td></tr>")
    out.append(f"<tr><th>Blocks won on this table</th><td>{c['blocks_on_table']:,}</td></tr>")
    out.append(f"<tr><th>Paid shares in those blocks</th><td>{c['shares_in_those_blocks']:,}</td></tr>")
    out.append("</table>")
    out.append("<h2>The table's model, held-out score per window</h2>")
    if d["ai_windows"]:
        out.append(f'<p class="note">One row per window of {e(d["ai_window_blocks"])} blocks. A lower Brier score is better; skill is the gain over the baseline of the same data.</p>')
        out.append("<table><tr><th>Window</th><th>Scored runs</th><th>Brier</th><th>Baseline</th><th>Skill</th></tr>")
        for w in d["ai_windows"]:
            out.append("<tr>" + "".join(f"<td>{e(w.get(k))}</td>" for k in ("window", "scored_runs", "brier", "baseline_brier", "skill")) + "</tr>")
        out.append("</table>")
    else:
        out.append("<p>The API has no score for this table yet.</p>")
    out.append("<h2>How to read this</h2><ul>"
               "<li>A sponsorship adds draw weight to a table for a number of blocks, so more of the blocks are won on it. The report counts what happened; it does not say why.</li>"
               "<li>The score is the held-out score of a small model trained on public data. It measures the model, not the world. It is not a discovery and not a forecast.</li>"
               "<li>Nothing here is a price, a return or a promise.</li></ul></body></html>")
    return "\n".join(out)


# ---- self test: a fake public API, then the report of a running and of a finished campaign, and the refusals ----
class _Fake(BaseHTTPRequestHandler):
    def log_message(self, *a):  # noqa: D401
        pass

    def do_GET(self):  # noqa: N802
        u = urllib.parse.urlparse(self.path)
        q = urllib.parse.parse_qs(u.query)
        tip = 1000
        if u.path == "/v1/status":
            body = {"height": tip, "hash": "00"}
        elif u.path == "/v1/tx/aa":
            body = {"id": "aa", "height": 99, "kind": "sponsor_table", "amount": 2_000_000_000, "table_id": 1011}
        elif u.path == "/v1/tx/ee":
            body = {"id": "ee", "height": 5, "kind": "sponsor_table", "amount": 100_000_000, "table_id": 1011}
        elif u.path == "/v1/tx/cc":
            body = {"id": "cc", "height": 5, "kind": "transfer", "amount": 1, "table_id": None}
        elif u.path == "/v1/tables":
            body = [{"table_id": 1011, "code": "ATM-11", "name": "Blocking <b>", "version": 1, "status": "active", "weight": 100, "sponsored_weight": 3, "family": "ATM"}]
        elif u.path == "/v1/sponsorships":
            body = [{"id": "aa", "table_id": 1011, "weight": 3, "start_height": 100, "end_height": 820, "pool_remaining": 777}]
        elif u.path == "/v1/blocks":
            before, lim = int(q["before"][0]), int(q["limit"][0])
            body = [{"height": h, "table_id": 1011 if h % 2 == 0 else 1003, "share_count": 2} for h in range(before - 1, max(before - 1 - lim, -1), -1)]
        elif u.path == "/v1/ai/history":
            body = {"window_blocks": 720, "models": [{"table_id": 1011, "code": "ATM-11", "windows": [{"window": 0, "scored_runs": 9, "brier": "0.08", "baseline_brier": "0.09", "skill": "0.11"}]}]}
        else:
            self.send_response(404)
            self.end_headers()
            return
        raw = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(raw)


def selftest():
    srv = HTTPServer(("127.0.0.1", 0), _Fake)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    api = f"http://127.0.0.1:{srv.server_address[1]}"
    try:
        d = collect(api, "aa", None)  # running: window 100..819, 720 blocks, half on the table
        c = d["campaign"]
        assert (c["state"], c["start_height"], c["end_height"], c["weight"], c["pool_remaining"]) == ("ending", 100, 820, 3, 777), c
        assert c["blocks_in_window"] == 720 and c["blocks_on_table"] == 360 and c["shares_in_those_blocks"] == 720 and c["window_complete"], c
        page = render(d)
        assert "Blocking &lt;b&gt;" in page and "Blocking <b>" not in page, "the table name must be escaped"
        assert "20.00000000 SWNM" in page and "Nothing here is a price" in page and "discovery" in page  # the caveat names it only to refuse it
        d2 = collect(api, "aa", None)
        assert d2 == d, "two reads give the same report"
        # A finished campaign, not in /v1/sponsorships any more: needs the duration.
        try:
            collect(api, "ee", None)
        except ReportError as err:
            assert "--duration-blocks" in str(err)
        else:
            raise AssertionError("a finished campaign without its duration must be refused")
        d3 = collect(api, "ee", 100)["campaign"]
        assert (d3["state"], d3["start_height"], d3["end_height"], d3["weight"]) == ("finished", 6, 106, None), d3
        assert d3["blocks_in_window"] == 100 and d3["blocks_on_table"] == 50, d3
        assert "not on the public record" in render(collect(api, "ee", 100))
        try:
            collect(api, "aa-missing", None)
        except ReportError:
            pass
        else:
            raise AssertionError("an unknown transaction must be refused")
        try:
            collect(api, "cc", None)
        except ReportError as err:
            assert "not a SponsorTable" in str(err)
        else:
            raise AssertionError("a transfer must be refused")
    finally:
        srv.shutdown()
    print("campaign-report selftest: ok")


def main(argv):
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("report")
    r.add_argument("--api", required=True, help="base address of a public API, for example https://API-HOST")
    r.add_argument("--tx", required=True, help="id of the SponsorTable transaction (hex)")
    r.add_argument("--duration-blocks", type=int, default=0, help="for a finished campaign: the duration the sponsor chose")
    r.add_argument("--out", required=True, help="the HTML file to write")
    r.add_argument("--json", help="also write the data as JSON")
    sub.add_parser("selftest")
    a = p.parse_args(argv)
    if a.cmd == "selftest":
        selftest()
        return 0
    try:
        d = collect(a.api, a.tx, a.duration_blocks or None)
    except ReportError as err:
        print(f"campaign-report: {err}", file=sys.stderr)
        return 1
    with open(a.out, "w", encoding="utf-8") as f:
        f.write(render(d))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(d, f, indent=2, sort_keys=True)
    print(f"written {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
