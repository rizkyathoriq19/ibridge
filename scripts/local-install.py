#!/usr/bin/env python3
"""Install built iBridge binaries for the current Linux user; no sudo."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone

UNIT = "ibridge.service"
SERVICE = b'''[Unit]
Description=iBridge - iPhone Integration for Linux
ConditionPathExists=%h/.config/ibridge/device.env

[Service]
Type=simple
EnvironmentFile=%h/.config/ibridge/device.env
ExecStart=%h/.local/bin/ibridge ${IBRIDGE_DEVICE} daemon
Restart=on-failure
RestartSec=5
KillSignal=SIGINT
TimeoutStopSec=10

[Install]
WantedBy=default.target
'''


def ctl(*args, check=True):
    return subprocess.run(["/usr/bin/systemctl", "--user", *args], check=check,
                          text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def atomic(path, data, mode):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(data)
            f.flush()
            os.fchmod(f.fileno(), mode)
            os.fsync(f.fileno())
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)


def paths(home):
    return {
        "core": home / ".local/bin/ibridge",
        "gui": home / ".local/bin/ibridge-desktop",
        "unit": home / ".config/systemd/user/ibridge.service",
        "launcher": home / ".local/share/applications/com.airzy.ibridge.desktop",
        "icon": home / ".local/share/icons/hicolor/scalable/apps/com.airzy.ibridge.svg",
    }


def read_manifest(manifest):
    if not manifest.exists():
        return None
    data = json.loads(manifest.read_text())
    if data.get("version") != 1 or set(data.get("sha256", {})) != set(paths(Path.home())):
        raise RuntimeError("Unrecognized installer manifest; inspect it manually")
    return data["sha256"]


def check_files(dest, previous, adopt):
    for key, path in dest.items():
        if path.is_symlink() or (path.exists() and not path.is_file()):
            raise RuntimeError(f"Refusing non-regular destination: {path}")
        if not path.exists():
            continue
        if previous and digest(path) == previous[key]:
            continue
        if not previous and adopt and key in ("core", "unit"):
            if key == "unit":
                text = path.read_text()
                if not re.search(r'^ExecStart=%h/\.local/bin/ibridge \$\{IBRIDGE_DEVICE\} daemon\s*$', text, re.M):
                    raise RuntimeError("Existing unit differs from expected manual iBridge unit")
            continue
        raise RuntimeError(f"Unmanaged or modified file: {path}; not overwriting/removing")


def service_state(unit_path):
    ctl("show-environment")
    result = ctl("show", UNIT, "--property=FragmentPath,ActiveState,UnitFileState", check=False)
    props = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    if "ActiveState" not in props:
        raise RuntimeError(result.stderr.strip() or "Cannot read service state")
    fragment = props.get("FragmentPath", "")
    if fragment and Path(fragment) != unit_path:
        raise RuntimeError(f"Another unit supplies {UNIT}: {fragment}")
    state = props["ActiveState"]
    if state not in ("active", "inactive", "failed"):
        raise RuntimeError(f"Service is {state}; retry after transition ends")
    if props.get("UnitFileState") not in ("", None, "enabled", "disabled"):
        raise RuntimeError(f"Unsupported unit file state: {props.get('UnitFileState')}")
    return state == "active"


def make_payload(args, root, dest):
    core = Path(args.core) if args.core else root / "target/release/ibridge"
    if args.gui:
        gui = Path(args.gui)
    else:
        candidates = [root / "ibridge/src-tauri/target/release" / name for name in ("ibridge", "iBridge")]
        found = [p for p in candidates if p.is_file()]
        if len(found) != 1:
            raise RuntimeError("Specify --gui with the exact GUI executable printed by Tauri build")
        gui = found[0]
    icon = root / "ibridge/public/ibridge.svg"
    for binary in (core, gui):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise RuntimeError(f"Missing executable: {binary}; build release first")
        with binary.open("rb") as f:
            if f.read(4) != b"\x7fELF":
                raise RuntimeError(f"Not a Linux ELF executable: {binary}")
    if core.resolve() == gui.resolve() or digest(core) == digest(gui):
        raise RuntimeError("Core and desktop must be different executables")
    launcher = f'''[Desktop Entry]
Type=Application
Name=iBridge
Comment=Native iPhone media integration for Linux
Exec="{dest['gui']}"
Icon=com.airzy.ibridge
Terminal=false
Categories=AudioVideo;Utility;
'''.encode()
    return {"core": (core.read_bytes(), 0o755), "gui": (gui.read_bytes(), 0o755),
            "unit": (SERVICE, 0o644), "launcher": (launcher, 0o644), "icon": (icon.read_bytes(), 0o644)}


def install(args, root, dest, manifest):
    previous = read_manifest(manifest)
    check_files(dest, previous, args.adopt_existing)
    payload = make_payload(args, root, dest)
    for key, path in dest.items():
        print(f"{'Replace' if path.exists() else 'Install'} {key}: {path}")
    if args.dry_run:
        print("Dry run: no files or service state changed.")
        return
    active = service_state(dest['unit'])
    backup = manifest.parent / "backups" / datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    backup.mkdir(parents=True, mode=0o700)
    for key, path in {**dest, "manifest": manifest}.items():
        if path.exists():
            shutil.copy2(path, backup / key)
    print(f"Backup: {backup}")
    try:
        if active:
            ctl("stop", UNIT)
        for key, path in dest.items():
            atomic(path, *payload[key])
        ctl("daemon-reload")
        if active:
            ctl("start", UNIT)
            if ctl("is-active", "--quiet", UNIT, check=False).returncode != 0:
                raise RuntimeError("Previously active daemon did not return to active state")
        atomic(manifest, json.dumps({"version": 1, "sha256": {k: digest(p) for k, p in dest.items()}}, indent=2).encode(), 0o600)
    except Exception:
        ctl("stop", UNIT, check=False)
        for key, path in {**dest, "manifest": manifest}.items():
            old = backup / key
            if old.exists():
                atomic(path, old.read_bytes(), old.stat().st_mode & 0o777)
            else:
                path.unlink(missing_ok=True)
        ctl("daemon-reload")
        if active:
            ctl("start", UNIT)
        print("Install failed; previous files restored (check service status).", file=sys.stderr)
        raise
    print("Installed. Existing autostart setting preserved; fresh install stays stopped/disabled.")
    print(f"Open application launcher or run {dest['gui']}")


def uninstall(args, dest, manifest):
    previous = read_manifest(manifest)
    if not previous:
        raise RuntimeError("No installer manifest; refusing to remove manual installation")
    check_files(dest, previous, False)
    for path in dest.values():
        print(f"Remove: {path}")
    print("Preserve device.env, Bluetooth bonds, GUI preferences, cache and backups.")
    if args.dry_run:
        print("Dry run: no files or service state changed.")
        return
    service_state(dest['unit'])
    ctl("stop", UNIT)
    ctl("disable", UNIT)
    for path in dest.values():
        path.unlink(missing_ok=True)
    ctl("daemon-reload")
    manifest.unlink()
    print("Uninstalled; user data and backups retained.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("install", "uninstall"))
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--adopt-existing", action="store_true", help="allow migration of manual core/unit only")
    parser.add_argument("--core", help="exact built Rust core executable")
    parser.add_argument("--gui", help="exact built Tauri executable")
    parser.add_argument("--repo", default=".", help="repository root for build paths and icon")
    args = parser.parse_args()
    if os.geteuid() == 0:
        raise RuntimeError("Run as your desktop user, never with sudo")
    home = Path.home()
    if not home.is_absolute() or not re.fullmatch(r"[A-Za-z0-9_./ -]+", str(home)):
        raise RuntimeError("Unsupported home path for this local installer")
    for var, default in (("XDG_CONFIG_HOME", home / ".config"), ("XDG_DATA_HOME", home / ".local/share")):
        if os.environ.get(var) and Path(os.environ[var]) != default:
            raise RuntimeError(f"Custom {var} not supported by this installer version")
    dest = paths(home)
    manifest = home / ".local/state/ibridge-installer/manifest.json"
    if args.action == "install":
        install(args, Path(args.repo).resolve(), dest, manifest)
    else:
        uninstall(args, dest, manifest)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as e:
        print(f"Error: {e}", file=sys.stderr)
        if isinstance(e, subprocess.CalledProcessError) and e.stderr:
            print(e.stderr.strip(), file=sys.stderr)
        sys.exit(1)
