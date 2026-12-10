"""Vendor every crates.io dependency of rpgm-viewer into a local directory.

Why: this environment's Windows schannel cannot do TLS, so cargo cannot talk
to crates.io at all, and routing cargo through a local relay is far too slow
(the sparse index is fetched one entry at a time). Python's OpenSSL works, so
we download and unpack the crates in parallel and hand cargo a `directory`
source instead.
"""

import concurrent.futures as futures
import hashlib
import io
import json
import os
import re
import shutil
import sys
import tarfile
import threading
import time
import urllib.request

WORKSPACE = r"C:\Users\easya\Documents\deepseek-harness\default-workspace"
LOCK = os.path.join(WORKSPACE, "rpgm-viewer-src", "Cargo.lock")
VENDOR = os.path.join(WORKSPACE, ".cargo-vendor")
WORKERS = int(os.environ.get("VENDOR_WORKERS", "8"))
ATTEMPTS = 3

print_lock = threading.Lock()
done = 0


def parse_lock(path):
    packages = []
    current = {}
    field = re.compile(r'^(name|version|source|checksum) = "([^"]*)"$')
    with open(path, encoding="utf-8") as handle:
        for raw in handle:
            line = raw.strip()
            if line == "[[package]]":
                if current:
                    packages.append(current)
                current = {}
                continue
            match = field.match(line)
            if match:
                current[match.group(1)] = match.group(2)
    if current:
        packages.append(current)
    return [
        pkg
        for pkg in packages
        if pkg.get("source", "").startswith("registry+") and "checksum" in pkg
    ]


def unpack(pkg):
    global done
    name, version, checksum = pkg["name"], pkg["version"], pkg["checksum"]
    dest = os.path.join(VENDOR, "%s-%s" % (name, version))
    marker = os.path.join(dest, ".cargo-checksum.json")
    if os.path.exists(marker):
        with print_lock:
            done += 1
        return "cached"

    url = "https://static.crates.io/crates/%s/%s/download" % (name, version)
    last_error = None
    for attempt in range(ATTEMPTS):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "vendor/1.0"})
            with urllib.request.urlopen(request, timeout=180) as response:
                data = response.read()
            break
        except Exception as exc:  # noqa: BLE001
            last_error = exc
            time.sleep(1.5 * (attempt + 1))
    else:
        raise RuntimeError("download failed for %s-%s: %s" % (name, version, last_error))

    actual = hashlib.sha256(data).hexdigest()
    if actual != checksum:
        raise RuntimeError("checksum mismatch for %s-%s" % (name, version))

    if os.path.isdir(dest):
        shutil.rmtree(dest, ignore_errors=True)
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        for member in archive.getmembers():
            archive.extract(member, VENDOR)

    with open(marker, "w", encoding="utf-8") as handle:
        json.dump({"files": {}, "package": checksum}, handle)

    with print_lock:
        done += 1
        if done % 25 == 0:
            print("vendored %d crates..." % done, flush=True)
    return "downloaded"


def main():
    packages = parse_lock(LOCK)
    os.makedirs(VENDOR, exist_ok=True)
    print("packages to vendor: %d" % len(packages), flush=True)

    failures = []
    with futures.ThreadPoolExecutor(max_workers=WORKERS) as pool:
        future_map = {pool.submit(unpack, pkg): pkg for pkg in packages}
        for future in futures.as_completed(future_map):
            pkg = future_map[future]
            try:
                future.result()
            except Exception as exc:  # noqa: BLE001
                failures.append((pkg, exc))
                print("FAILED %s-%s: %s" % (pkg["name"], pkg["version"], exc), flush=True)

    print("done: %d ok, %d failed" % (len(packages) - len(failures), len(failures)))
    if failures:
        sys.exit(1)


if __name__ == "__main__":
    main()
