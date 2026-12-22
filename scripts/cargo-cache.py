"""Seed only terminal-pr dependencies. Cargo owns the writable target in each checkout."""
import ctypes
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def output(*args):
    return subprocess.check_output(args, stderr=subprocess.DEVNULL).strip()


def cache_key(profile, configs):
    digest = hashlib.sha256()
    for part in (output("git", "rev-parse", "--path-format=absolute", "--git-common-dir"),
                 output(os.getenv("RUSTC") or "rustc", "-vV"), output("cargo", "-V"), profile.encode(),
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
    seed = root / key
    local = Path("target") / profile
    if action == "restore" and seed.is_dir() and not local.exists():
        local.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=local.parent) as tmp:
            stage = Path(tmp) / profile
            clone(seed / profile, stage)
            stage.rename(local)
        print("Reused Cargo dependencies for " + profile)
    if action == "save" and local.is_dir() and not local.is_symlink() and not seed.exists():
        root.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root) as tmp:
            stage = Path(tmp) / "target"
            stage.mkdir()
            clone(local.parent / "CACHEDIR.TAG", stage / "CACHEDIR.TAG")
            clone(local, stage / profile)
            # Never let another checkout inherit this checkout's code or tests.
            subprocess.run(["cargo", "clean", "--offline", "--locked", "-p", "terminal-pr",
                            "--target-dir", str(stage)], check=True, stderr=subprocess.DEVNULL)
            stage.rename(seed)


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, subprocess.CalledProcessError, AttributeError):
        # Optional optimization. An unsupported filesystem or racing writer is a cache miss.
        pass
