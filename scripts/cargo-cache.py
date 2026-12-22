"""Seed only terminal-pr dependencies. Cargo owns the writable target in each checkout."""
import ctypes
import hashlib
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile


def output(*args):
    return subprocess.check_output(args, stderr=subprocess.DEVNULL).strip()


def cache_key(profile, configs):
    digest = hashlib.sha256()
    for part in (output(os.getenv("RUSTC") or "rustc", "-vV"), output("cargo", "-V"), profile.encode(),
                 Path("Cargo.toml").read_bytes(), Path("Cargo.lock").read_bytes()):
        digest.update(part + b"\0")
    for folder in configs:
        for name in ("config", "config.toml"):
            path = folder / name
            if path.is_file():
                config = path.read_bytes()
                if any(key in config for key in (b"build-dir", b"target-dir", b"include")):
                    return None
                digest.update(config + b"\0")
    for name in sorted(os.environ):
        if name.startswith(("CARGO_PROFILE_", "CARGO_TARGET_", "RUST", "CARGO_BUILD_")) or name in (
                "CARGO_ENCODED_RUSTFLAGS", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET", "CC", "CFLAGS"):
            digest.update(os.fsencode(name + "=" + os.environ[name]) + b"\0")
    return digest.hexdigest()


def clone(source, dest):
    # clonefile fails on unsupported volumes and never overwrites a concurrent winner.
    if ctypes.CDLL(None).clonefile(os.fsencode(source), os.fsencode(dest), 0):
        raise OSError("APFS clone unavailable")


def main(action, profile):
    if sys.platform != "darwin" or any(os.getenv(k) for k in (
            "BLOCKODILE_RUN", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR")):
        return
    if profile not in ("debug", "release") or Path("target").is_symlink():
        return
    # A configured build-dir may be shared or external. Leave it entirely to Cargo.
    cargo_home = Path(os.getenv("CARGO_HOME") or Path.home() / ".cargo")
    here = Path.cwd()
    configs = [cargo_home, *(p / ".cargo" for p in (here, *here.parents))]
    key = cache_key(profile, configs)
    if not key:
        return
    root = Path(os.getenv("BLOCKODILE_CARGO_CACHE") or Path.home() / "Library/Caches/Blockodile/cargo")
    import fcntl
    repo = output("git", "rev-parse", "--path-format=absolute", "--git-common-dir")
    root = root / hashlib.sha256(repo).hexdigest()
    root.mkdir(parents=True, exist_ok=True)
    # Never wait for another build. Only staging and cloning use this lock.
    with (root / (profile + ".lock")).open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        snapshot(action, profile, root, key)


def snapshot(action, profile, root, key):
    seed = root / profile
    local = Path("target") / profile
    if seed.is_symlink() or local.is_symlink():
        return
    matches = seed.exists() and (seed / "key").read_text() == key
    if action == "restore" and matches and not local.exists():
        local.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=local.parent) as tmp:
            stage = Path(tmp) / profile
            clone(seed / "deps-only", stage)
            stage.rename(local)
        print("Reused Cargo dependencies for " + profile)
    if action == "save" and local.is_dir() and not matches:
        with tempfile.TemporaryDirectory(dir=root) as tmp:
            stage = Path(tmp) / "snapshot"
            dependencies(local, stage / "deps-only")
            (stage / "key").write_text(key)
            if seed.exists():
                seed.rename(Path(tmp) / "retired")
            stage.rename(seed)


def dependencies(local, stage):
    # Only registry dependencies of this single-package helper. Never clone the
    # profile root, incremental state, examples or the terminal-pr package.
    crates = set(re.findall(r'^name = "([\w-]+)"$', Path("Cargo.lock").read_text(), re.M))
    crates.discard("terminal-pr")
    libs = {name.replace("-", "_") for name in crates}
    for folder in (".fingerprint", "build", "deps"):
        source = local / folder
        if source.is_symlink():
            raise OSError("Unexpected Cargo output directory")
        dest = stage / folder
        dest.mkdir(parents=True)
        for entry in source.iterdir():
            if entry.is_symlink():
                continue
            if folder == "deps":
                match = re.fullmatch(r"(?:lib)?(\w+)-[0-9a-f]{16}\.(?:rlib|rmeta|dylib|d)", entry.name)
                if match and (match[1] in libs or entry.name.split("-")[0] in libs) and entry.is_file():
                    clone(entry, dest / entry.name)
            else:
                match = re.fullmatch(r"([\w-]+)-[0-9a-f]{16}", entry.name)
                if match and match[1] in crates and entry.is_dir():
                    clone(entry, dest / entry.name)


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, subprocess.CalledProcessError, AttributeError):
        # Optional optimization. An unsupported filesystem or racing writer is a cache miss.
        pass
