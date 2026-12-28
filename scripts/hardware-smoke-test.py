#!/usr/bin/env python3
"""Live hardware MTP verification against a real connected Android USB device via DroidBridge."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path


def call_rpc(port: int, token: str, method: str, params: dict | None = None, timeout: float = 30.0):
    body = json.dumps({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": [f"token:{token}", params or {}],
    }).encode()
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}/jsonrpc",
        data=body,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        payload = json.loads(resp.read())
    if "error" in payload:
        raise RuntimeError(f"{method} failed: {payload['error']}")
    return payload["result"]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def wait_transfer(port: int, token: str, tid: str, cancel_after_bytes: int | None = None):
    cancel_sent = False
    peak_speed = 0
    while True:
        info = call_rpc(port, token, "db.getTransfer", {"transfer_id": tid})
        peak_speed = max(peak_speed, info.get("speed_bps", 0))
        if cancel_after_bytes is not None and not cancel_sent and info["bytes_transferred"] >= cancel_after_bytes:
            call_rpc(port, token, "db.cancelTransfer", {"transfer_id": tid})
            cancel_sent = True
        state = info["state"]
        if state in ("completed", "cancelled", "failed"):
            info["peak_speed_bps"] = peak_speed
            return info
        time.sleep(0.15)


def main() -> int:
    repo = Path(__file__).resolve().parent.parent
    exe = repo / "dist/stage-macos-arm64/DroidBridge.app/Contents/MacOS/droidbridge"
    if not exe.exists():
        exe = repo / "target/debug/droidbridge"
    if not exe.exists():
        print("Build droidbridge first (`cargo build -p droidbridge` or `./scripts/package-macos.sh`).", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="db-hw-") as tmp:
        data_dir = Path(tmp) / "data"
        dl_dir = Path(tmp) / "downloads"
        data_dir.mkdir()
        dl_dir.mkdir()

        proc = subprocess.Popen(
            [str(exe), "serve", "--data", str(data_dir), "--downloads", str(dl_dir)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            rpc_file = data_dir / "rpc.json"
            for _ in range(50):
                if rpc_file.exists():
                    break
                if proc.poll() is not None:
                    raise RuntimeError(f"droidbridge exited early: {proc.stderr.read()}")
                time.sleep(0.1)
            else:
                raise RuntimeError("Timed out waiting for rpc.json")

            rpc = json.loads(rpc_file.read_text())
            port, token = rpc["port"], rpc["token"]

            devices = call_rpc(port, token, "db.refreshDevices")
            if not devices:
                print("No MTP-mode Android device detected.")
                print("On your phone: unlock the screen -> USB notification -> select 'File Transfer / Android Auto' (MTP).")
                return 2

            dev = devices[0]
            print(f"Found device: {dev['name']} ({dev['id']}, state={dev['state']})")
            details = call_rpc(port, token, "db.connect", {"device_id": dev["id"]})
            storages = details["storages"]
            if not storages:
                print(f"Connected, but no storages exposed (state={details['device']['state']}). Unlock phone & enable File Transfer.")
                return 2

            for st in storages:
                print(f"  Storage: {st['description']} -> {st['storage_key']} (free {st['free_space']} / total {st['total_capacity']})")

            root = storages[0]["storage_key"]
            root_entries = call_rpc(port, token, "db.list", {"device_id": dev["id"], "path": root})
            print(f"  Listed {len(root_entries)} root entries in {root}")

            scratch_dir = f"{root}/DroidBridge_HW_Test_{os.getpid()}"
            renamed_dir = f"{root}/DroidBridge_HW_Renamed_{os.getpid()}"
            call_rpc(port, token, "db.createDirectory", {"device_id": dev["id"], "path": scratch_dir})
            print(f"  Created directory: {scratch_dir}")

            try:
                small_src = Path(tmp) / "small.bin"
                small_src.write_bytes(os.urandom(128 * 1024))
                small_sha = sha256_file(small_src)
                small_remote = f"{scratch_dir}/small.bin"

                up = wait_transfer(port, token, call_rpc(port, token, "db.upload", {
                    "device_id": dev["id"],
                    "local_path": str(small_src),
                    "remote_path": small_remote,
                    "conflict_policy": "overwrite",
                })["id"])
                assert up["state"] == "completed", f"small upload failed: {up}"

                small_dl = dl_dir / "small.bin"
                dn = wait_transfer(port, token, call_rpc(port, token, "db.download", {
                    "device_id": dev["id"],
                    "remote_path": small_remote,
                    "local_path": str(small_dl),
                    "conflict_policy": "overwrite",
                })["id"])
                assert dn["state"] == "completed", f"small download failed: {dn}"
                assert sha256_file(small_dl) == small_sha, "small file SHA-256 mismatch"
                print("  Small upload/download SHA-256 verified")

                # Conflict policy: rename creates unique sibling without clobbering small.bin
                dup_up = wait_transfer(port, token, call_rpc(port, token, "db.upload", {
                    "device_id": dev["id"],
                    "local_path": str(small_src),
                    "remote_path": small_remote,
                    "conflict_policy": "rename",
                })["id"])
                assert dup_up["state"] == "completed" and dup_up["remote_path"] != small_remote, f"rename conflict failed: {dup_up}"
                print(f"  Conflict policy (rename) verified: {dup_up['remote_path']}")

                big_src = Path(tmp) / "large_64mib.bin"
                chunk = os.urandom(1024 * 1024)
                with big_src.open("wb") as f:
                    for _ in range(64):
                        f.write(chunk)
                big_sha = sha256_file(big_src)
                big_remote = f"{scratch_dir}/large_64mib.bin"

                t0 = time.monotonic()
                up_big = wait_transfer(port, token, call_rpc(port, token, "db.upload", {
                    "device_id": dev["id"],
                    "local_path": str(big_src),
                    "remote_path": big_remote,
                    "conflict_policy": "overwrite",
                })["id"])
                up_dt = max(time.monotonic() - t0, 0.001)
                assert up_big["state"] == "completed", f"large upload failed: {up_big}"

                big_dl = dl_dir / "large_64mib.bin"
                t1 = time.monotonic()
                dn_big = wait_transfer(port, token, call_rpc(port, token, "db.download", {
                    "device_id": dev["id"],
                    "remote_path": big_remote,
                    "local_path": str(big_dl),
                    "conflict_policy": "overwrite",
                })["id"])
                dn_dt = max(time.monotonic() - t1, 0.001)
                assert dn_big["state"] == "completed", f"large download failed: {dn_big}"
                assert sha256_file(big_dl) == big_sha, "large file SHA-256 mismatch"
                up_mbs = (64.0 / up_dt)
                dn_mbs = (64.0 / dn_dt)
                print(f"  64 MiB streaming upload/download SHA-256 verified (up {up_mbs:.1f} MiB/s, down {dn_mbs:.1f} MiB/s, peak reported {up_big['peak_speed_bps']} / {dn_big['peak_speed_bps']} B/s)")

                cancel_dl = dl_dir / "cancelled_64mib.bin"
                cancelled = wait_transfer(
                    port,
                    token,
                    call_rpc(port, token, "db.download", {
                        "device_id": dev["id"],
                        "remote_path": big_remote,
                        "local_path": str(cancel_dl),
                        "conflict_policy": "overwrite",
                    })["id"],
                    cancel_after_bytes=4 * 1024 * 1024,
                )
                assert cancelled["state"] == "cancelled", f"expected cancelled state, got: {cancelled}"
                assert not cancel_dl.exists(), "cancelled download left partial file behind"
                print("  Mid-transfer cancellation verified and partial file cleaned up")

                call_rpc(port, token, "db.rename", {
                    "device_id": dev["id"],
                    "path": scratch_dir,
                    "new_name": Path(renamed_dir).name,
                })
                stat_res = call_rpc(port, token, "db.stat", {"device_id": dev["id"], "path": renamed_dir})
                assert stat_res["name"] == Path(renamed_dir).name
                print(f"  Renamed folder verified: {renamed_dir}")
            finally:
                for target in (renamed_dir, scratch_dir):
                    try:
                        call_rpc(port, token, "db.delete", {"device_id": dev["id"], "path": target})
                    except Exception:
                        pass
                print("  Cleaned up temporary test directory on device")

            call_rpc(port, token, "db.shutdown")
            print("HARDWARE MTP SMOKE TEST PASSED")
            return 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


if __name__ == "__main__":
    sys.exit(main())
