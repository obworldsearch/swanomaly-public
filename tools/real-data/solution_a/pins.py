"""Puts the pins of the passed files into real.rs, the Python specification and the data folder of the genesis.
    python -I pins.py <out folder of run.sh> <new real-data folder> <folder with the five unchanged files>
Only a table whose criteria passed is changed. Prints the BLAKE3 arrays it wrote (from real_data_hash, run in the dev image)."""
import json, os, re, shutil, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FILES = {"8006": "T", "9004": "F0", "8010": "V2"}


def blake(folder):
    env = dict(os.environ, MSYS_NO_PATHCONV="1")
    text = subprocess.run(["docker", "run", "--rm", "--network", "none", "-v", f"{folder}:/d:ro", "-v", "d3-target:/tmp/target", "swanomaly-dev:11",
                           "/tmp/target/release/examples/real_data_hash", "/d"], check=True, capture_output=True, text=True, env=env).stdout
    return [int(x, 16) for x in re.findall(r"0x([0-9a-f]{2})", text)]


def rust_array(h):
    return "[\n    " + "\n    ".join(", ".join(f"0x{b:02x}" for b in h[i:i + 19]) + "," for i in range(0, 32, 19)) + "\n]"


def patch(path, pattern, repl):
    s = path.read_text(encoding="utf-8")
    s, n = re.subn(pattern, repl, s, count=1, flags=re.S)
    assert n == 1, (path, pattern)
    path.write_text(s, encoding="utf-8", newline="\n")


def main():
    out, data, old = (Path(a).resolve() for a in sys.argv[1:4])
    report = json.loads((out / "criteria.json").read_text())
    data.mkdir(parents=True, exist_ok=True)
    for t in ("1003", "1004", "9001", "15001", "23012"):
        shutil.copyfile(old / f"{t}.rds", data / f"{t}.rds")
    real = ROOT / "crates/swanomaly-mined-train/src/real.rs"
    spec = ROOT / "spec-exec/swanomaly_spec/train_real.py"
    for table, name in FILES.items():
        if not report.get(table, {}).get("PASS"):
            print(table, "did not pass: nothing changed, no file copied")
            continue
        folder = out / name
        h = blake(folder)
        assert len(h) == 32
        shutil.copyfile(folder / f"{table}.rds", data / f"{table}.rds")
        if table == "8010":
            patch(real, r"(pub const TESS_HASH: Hash = )\[.*?\]", lambda m: m[1] + rust_array(h))
        else:
            key = f"{table[0]}_{table[1:]}"
            patch(real, rf"(table_id: {key},\s*dim: 10,\s*hash: )\[.*?\]", lambda m: m[1] + rust_array(h).replace("\n", "\n        "))
            patch(spec, rf'({key}: \(10, )"[0-9a-f]+"', lambda m: m[1] + '"' + bytes(h).hex() + '"')
        print(table, "pinned", bytes(h).hex())


if __name__ == "__main__":
    main()
