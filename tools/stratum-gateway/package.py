#!/usr/bin/env python3
"""Builds the unsigned gateway archives and their SHA256SUMS from the committed tree. The release signer signs SHA256SUMS.

    pip install grpcio-tools==1.86.1
    python tools/stratum-gateway/package.py --out <empty folder>

On one machine, the same commit and the same grpcio-tools version give the same bytes."""

import argparse
import gzip
import hashlib
import io
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import zipfile

HERE = "tools/stratum-gateway"
FILES = ["gateway.py", "bridge.py", "wire.py", "requirements.txt", "PROTOCOL.md"]
PROTO = "crates/swanomaly-rpc/proto/swanomaly/node/v1/node.proto"


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout


def committed(root, path):
    return git(root, "show", "HEAD:" + path)


def stubs(proto):
    """The two generated modules, at their package path."""
    with tempfile.TemporaryDirectory() as folder:
        source = pathlib.Path(folder, "swanomaly", "node", "v1")
        source.mkdir(parents=True)
        (source / "node.proto").write_bytes(proto)
        subprocess.run([sys.executable, "-m", "grpc_tools.protoc", "-I", folder, "--python_out=" + folder,
                        "--grpc_python_out=" + folder, "swanomaly/node/v1/node.proto"], check=True, cwd=folder)
        return {"swanomaly/node/v1/" + name: (source / name).read_bytes()
                for name in ("node_pb2.py", "node_pb2_grpc.py")}


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--out", required=True, help="an empty or new folder")
    args = p.parse_args()
    root = pathlib.Path(__file__).resolve().parents[2]
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        p.error("the folder is not empty")
    if git(root, "status", "--porcelain", "--untracked-files=no").strip():
        p.error("the tree has uncommitted changes: an archive is built from a commit")
    commit = git(root, "rev-parse", "--short=12", "HEAD").decode().strip()
    stamp = int(git(root, "show", "-s", "--format=%ct", "HEAD"))
    content = {name: committed(root, "%s/%s" % (HERE, name)) for name in FILES}
    content.update(stubs(committed(root, PROTO)))
    content["COMMIT"] = (commit + "\n").encode()
    base = "swanomaly-gateway-" + commit

    packed = io.BytesIO()
    with tarfile.open(fileobj=packed, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        for name in sorted(content):
            info = tarfile.TarInfo(base + "/" + name)
            info.size, info.mtime, info.mode = len(content[name]), stamp, 0o644
            tar.addfile(info, io.BytesIO(content[name]))
    with open(out / (base + ".tar.gz"), "wb") as handle:
        with gzip.GzipFile(filename="", mode="wb", fileobj=handle, mtime=0) as zipped:
            zipped.write(packed.getvalue())
    with zipfile.ZipFile(out / (base + ".zip"), "w", zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(content):
            entry = zipfile.ZipInfo(base + "/" + name, date_time=(2020, 1, 1, 0, 0, 0))
            entry.external_attr, entry.create_system = 0o644 << 16, 3
            archive.writestr(entry, content[name], zipfile.ZIP_DEFLATED)

    lines = ["%s  %s\n" % (hashlib.sha256(path.read_bytes()).hexdigest(), path.name) for path in sorted(out.iterdir())]
    (out / "SHA256SUMS").write_bytes("".join(lines).encode())
    print("".join(lines), end="")
    print("built from commit %s; unsigned: the release signer signs SHA256SUMS" % commit)


if __name__ == "__main__":
    main()
