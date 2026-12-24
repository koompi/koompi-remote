#!/usr/bin/env python3
"""Write updates/latest.json, the update manifest KOOMPI Remote checks (ARCHITECTURE §5.5).

    python3 packaging/update-manifest.py <version> <dir-with-artifacts> [--notes TEXT]

<dir-with-artifacts> holds the release files and their updater signatures (.sig), made by a
build with the updater key (source packaging/signing-env.sh first):

    darwin-aarch64   KOOMPI_Remote_<v>_aarch64.app.tar.gz (+ .sig)
                     "KOOMPI Remote.app.tar.gz" from target/release/bundle/macos/ is renamed
                     to that (with its .sig) here, ready to upload
    windows-x86_64   KOOMPI_Remote_<v>_x64-setup.exe (+ .sig), from
                     packaging/windows/build-in-docker.sh ("KOOMPI Remote_<v>_x64-setup.exe"
                     is renamed too)
    linux-x86_64     KOOMPI_Remote_<v>_amd64.AppImage (+ .sig), from
                     packaging/linux/build-in-docker.sh. Only the AppImage updates itself

Every signature is checked before anything is written: it must verify with the public key
of tauri.conf.json (plugins.updater.pubkey), cover that very file, and name <version> in
its trusted comment (the app sets requireSignedVersion). The URLs point at the GitHub
release v<version>: upload the files there before committing the manifest.

Only the standard library: Ed25519 is the RFC 8032 reference algorithm, written out below.
"""

import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
CONF = REPO / "apps" / "desktop" / "src-tauri" / "tauri.conf.json"
OUT = REPO / "updates" / "latest.json"
RELEASES = "https://github.com/koompi/koompi-remote/releases/download/v{version}/"
SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$"
)


class Fail(Exception):
    pass


# ---------------------------------------------------------------- Ed25519 (RFC 8032 §6)

P = 2**255 - 19
Q = 2**252 + 27742317777372353535851937790883648493
D = -121665 * pow(121666, P - 2, P) % P
SQRT_M1 = pow(2, (P - 1) // 4, P)


def _add(a, b):
    A = (a[1] - a[0]) * (b[1] - b[0]) % P
    B = (a[1] + a[0]) * (b[1] + b[0]) % P
    C = 2 * a[3] * b[3] * D % P
    Dd = 2 * a[2] * b[2] % P
    E, F, G, H = B - A, Dd - C, Dd + C, B + A
    return (E * F, G * H, F * G, E * H)


def _mul(s, point):
    acc = (0, 1, 1, 0)
    while s > 0:
        if s & 1:
            acc = _add(acc, point)
        point = _add(point, point)
        s >>= 1
    return acc


def _equal(a, b):
    return (a[0] * b[2] - b[0] * a[2]) % P == 0 and (a[1] * b[2] - b[1] * a[2]) % P == 0


def _recover_x(y, sign):
    if y >= P:
        return None
    x2 = (y * y - 1) * pow(D * y * y + 1, P - 2, P)
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P != 0:
        x = x * SQRT_M1 % P
    if (x * x - x2) % P != 0:
        return None
    if (x & 1) != sign:
        x = P - x
    return x


def _decompress(data):
    if len(data) != 32:
        return None
    y = int.from_bytes(data, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    return None if x is None else (x, y, 1, x * y % P)


_GY = 4 * pow(5, P - 2, P) % P
_GX = _recover_x(_GY, 0)
BASE = (_GX, _GY, 1, _GX * _GY % P)


def ed25519_verify(public, message, signature):
    if len(public) != 32 or len(signature) != 64:
        return False
    a = _decompress(public)
    r = _decompress(signature[:32])
    if a is None or r is None:
        return False
    s = int.from_bytes(signature[32:], "little")
    if s >= Q:
        return False
    h = int.from_bytes(hashlib.sha512(signature[:32] + public + message).digest(), "little") % Q
    return _equal(_mul(s, BASE), _add(r, _mul(h, a)))


# ---------------------------------------------------------------- minisign, as Tauri writes it


def _b64(text, what):
    try:
        return base64.b64decode(text.strip(), validate=True)
    except ValueError as e:
        raise Fail(f"{what} is not base64 ({e})")


def read_pubkey(pubkey):
    """`plugins.updater.pubkey` (a `.pub` file's contents) -> (key id, Ed25519 key)."""
    lines = _b64(pubkey, "the public key").decode("utf-8", "replace").splitlines()
    if len(lines) != 2 or not lines[0].startswith("untrusted comment:"):
        raise Fail("the public key is not a minisign public key (is tauri.conf.json still a placeholder?)")
    raw = _b64(lines[1], "the public key")
    if len(raw) != 42 or raw[:2] != b"Ed":
        raise Fail("the public key is not an Ed25519 minisign key")
    return raw[2:10], raw[10:]


def check_signature(path, sig_path, version, key_id, key):
    """The .sig file's contents (the manifest's `signature`) after checking it."""
    if not sig_path.is_file():
        raise Fail(f"{sig_path.name} is missing: build with the updater key (source packaging/signing-env.sh)")
    signature = sig_path.read_text().strip()
    lines = _b64(signature, sig_path.name).decode("utf-8", "replace").splitlines()
    if len(lines) != 4 or not lines[2].startswith("trusted comment: "):
        raise Fail(f"{sig_path.name} is not a minisign signature")
    raw = _b64(lines[1], sig_path.name)
    if len(raw) != 74 or raw[:2] not in (b"Ed", b"ED"):
        raise Fail(f"{sig_path.name} is not an Ed25519 minisign signature")
    if raw[2:10] != key_id:
        raise Fail(
            f"{sig_path.name} was made with key {raw[2:10][::-1].hex().upper()}, "
            f"not the app's updater key {key_id[::-1].hex().upper()}"
        )
    data = path.read_bytes()
    message = hashlib.blake2b(data, digest_size=64).digest() if raw[:2] == b"ED" else data
    if not ed25519_verify(key, message, raw[10:]):
        raise Fail(f"{sig_path.name} does not match {path.name} (a different or changed file)")
    trusted = lines[2][len("trusted comment: "):]
    if not ed25519_verify(key, raw[10:] + trusted.encode(), _b64(lines[3], sig_path.name)):
        raise Fail(f"the trusted comment of {sig_path.name} was changed")
    fields = dict(f.split(":", 1) for f in trusted.split("\t") if ":" in f)
    if fields.get("version") is None:
        raise Fail(f"{sig_path.name} names no version (the app requires one; sign with --app-version {version})")
    if fields["version"].lstrip("v") != version:
        raise Fail(f"{sig_path.name} was signed for version {fields['version']}, not {version}")
    return signature


# ---------------------------------------------------------------- artifacts


def find(folder, release_name, built_names):
    """The artifact under its release name, renaming a bundler-named one (and its .sig)."""
    target = folder / release_name
    if target.is_file():
        return target
    for name in built_names:
        found = folder / name
        if found.is_file():
            os.replace(found, target)
            print(f"renamed {name!r} -> {release_name}")
            sig = folder / (name + ".sig")
            if sig.is_file():
                os.replace(sig, folder / (release_name + ".sig"))
                print(f"renamed {name + '.sig'!r} -> {release_name}.sig")
            return target
    return None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("version", help="the release version, e.g. 0.1.5 (without the v)")
    parser.add_argument("dir", type=Path, help="folder with the release files and their .sig files")
    parser.add_argument("--notes", help="the manifest's short notes line")
    parser.add_argument("--out", type=Path, default=OUT, help=f"where to write (default {OUT.relative_to(REPO)})")
    parser.add_argument("--base-url", help="URL the files are downloaded from (default: the GitHub release)")
    parser.add_argument("--pubkey-file", type=Path, help="public key to check against (default: tauri.conf.json)")
    parser.add_argument("--partial", action="store_true", help="allow a missing platform (its users get an error)")
    args = parser.parse_args(argv)

    version = args.version.strip().lstrip("v")
    if not SEMVER.match(version):
        raise Fail(f"{args.version!r} is not a semver version")
    folder = args.dir
    if not folder.is_dir():
        raise Fail(f"{folder} is not a folder")
    if args.pubkey_file:
        pubkey = args.pubkey_file.read_text()
    else:
        pubkey = json.loads(CONF.read_text())["plugins"]["updater"]["pubkey"]
        conf_version = json.loads(CONF.read_text()).get("version")
        if conf_version != version:
            print(f"note: tauri.conf.json is at version {conf_version}, the manifest is for {version}")
    key_id, key = read_pubkey(pubkey)
    base_url = args.base_url or RELEASES.format(version=version)
    if not base_url.endswith("/"):
        base_url += "/"

    artifacts = {
        "darwin-aarch64": (f"KOOMPI_Remote_{version}_aarch64.app.tar.gz", ["KOOMPI Remote.app.tar.gz"]),
        "windows-x86_64": (
            f"KOOMPI_Remote_{version}_x64-setup.exe",
            [f"KOOMPI Remote_{version}_x64-setup.exe"],
        ),
        "linux-x86_64": (
            f"KOOMPI_Remote_{version}_amd64.AppImage",
            [f"KOOMPI Remote_{version}_amd64.AppImage"],
        ),
    }
    platforms = {}
    for platform, (release_name, built_names) in artifacts.items():
        path = find(folder, release_name, built_names)
        if path is None:
            if args.partial:
                print(f"warning: no {release_name}: {platform} is left out, and its users get an update error")
                continue
            raise Fail(f"no {release_name} in {folder} (or pass --partial)")
        signature = check_signature(path, folder / (release_name + ".sig"), version, key_id, key)
        platforms[platform] = {"signature": signature, "url": base_url + release_name}
        print(f"{platform}: {release_name} ({path.stat().st_size} bytes), signature verified")
    if not platforms:
        raise Fail("no platform to publish")

    now = datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0)
    manifest = {
        "version": version,
        "notes": args.notes or f"KOOMPI Remote {version}",
        "pub_date": now.isoformat().replace("+00:00", "Z"),
        "platforms": platforms,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    tmp = args.out.with_name(args.out.name + ".tmp")
    tmp.write_text(json.dumps(manifest, indent=2) + "\n")
    os.replace(tmp, args.out)
    print(f"wrote {args.out}")
    print("upload to the release v" + version + ": " + ", ".join(sorted(p["url"].rsplit("/", 1)[1] for p in platforms.values())))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Fail as e:
        print(f"update-manifest: {e}", file=sys.stderr)
        sys.exit(1)
