#!/usr/bin/env python3
"""Select and verify the public release's requested cross-platform assets."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import tarfile
import tomllib

version = os.environ.get("RELEASE_VERSION", "")
if not version or any(ch not in "0123456789." for ch in version):
    raise SystemExit("RELEASE_VERSION must be a numeric dotted version, e.g. 0.5.19")
app_config = json.loads(Path("apps/cordn-coordinator/src-tauri/tauri.conf.json").read_text())
if app_config.get("version") != version:
    raise SystemExit(f"Requested version {version} does not match app version {app_config.get('version')}")
expected_certificate_line = "Signing-certificate SHA-256: `80f84f7d629664ebeca758e31b8a1e712c10d89f6efebec4dca2bb37ef0997d2`."
if expected_certificate_line not in Path("docs/android-release-notes.md").read_text():
    raise SystemExit("Android signing-certificate SHA-256 release-note line is missing or changed")

root = Path("artifacts")
out = Path("release-files")
out.mkdir(exist_ok=True)
for old in out.iterdir():
    if old.is_file():
        old.unlink()

files = [p for p in root.rglob("*") if p.is_file()]

# Public asset names and internal package names differ in v0.5.19.
expected = {
    f"cordn-coordinator_{version}_amd64.deb": ("todd-s-coordinator", "amd64"),
    f"cordn-coordinator_{version}_arm64.deb": ("todd-s-coordinator", "arm64"),
    f"cordn-server_{version}_arm64.deb": ("cordn-server", "arm64"),
    f"cordn-coordinator-{version}-1.x86_64.rpm": ("todd-s-coordinator", "x86_64"),
    f"cordn-coordinator-{version}-1.aarch64.rpm": ("todd-s-coordinator", "aarch64"),
    f"cordn-coordinator-{version}-android-arm64.apk": None,
    f"cordn-coordinator-{version}-android-armv7.apk": None,
    f"cordn-{version}-yunohost.tar.gz": None,
    f"cordn-{version}.s9pk": None,
}
if sorted(p.name for p in files) != sorted(expected):
    raise SystemExit(f"Unexpected release matrix: {sorted(p.name for p in files)}")

for src in files:
    if not src.stat().st_size or src.is_symlink():
        raise SystemExit(f"Invalid artifact: {src}")
    if src.suffix == ".deb":
        name, arch = expected[src.name]
        actual = subprocess.check_output([
            "dpkg-deb", "--show", "--showformat=${Package} ${Version} ${Architecture}", src
        ], text=True)
        if actual != f"{name} {version} {arch}":
            raise SystemExit(f"Unexpected DEB metadata in {src}: {actual}")
    elif src.suffix == ".rpm":
        name, arch = expected[src.name]
        actual = subprocess.check_output([
            "rpm", "-qp", "--qf", "%{NAME} %{VERSION} %{RELEASE} %{ARCH}", src
        ], text=True)
        if actual != f"{name} {version} 1 {arch}":
            raise SystemExit(f"Unexpected RPM metadata in {src}: {actual}")
    elif src.suffix == '.gz':
        with tarfile.open(src, 'r:gz') as package:
            manifest = tomllib.loads(package.extractfile('cordn_ynh/manifest.toml').read().decode())
            if manifest['id'] != 'cordn' or manifest['version'] != f'{version}~ynh2':
                raise SystemExit('YunoHost metadata mismatch')
            for name in ('bin/cordn-amd64', 'bin/cordn-arm64', 'bin/run.sh', 'scripts/install',
                         'scripts/remove', 'scripts/backup', 'scripts/restore', 'scripts/upgrade'):
                entry = package.getmember(f'cordn_ynh/{name}')
                if not entry.isfile() or not entry.size or not entry.mode & 0o111:
                    raise SystemExit(f'Invalid YunoHost executable: {name}')
    elif src.suffix == '.s9pk':
        # The build job has already inspected both SquashFS images with start-cli.
        if src.stat().st_size < 1024 * 1024:
            raise SystemExit('Truncated StartOS package')
    elif src.suffix == '.apk':
        abi = src.stem.rsplit("-", 1)[1]
        subprocess.run(["python3", str(Path(__file__).with_name("verify-android-abi.py")), src, abi], check=True)
    dst = out / src.name
    shutil.copy2(src, dst)
    print(f"Included {dst} ({dst.stat().st_size} bytes)")

checksums = out / "SHA256SUMS.txt"
checksums.write_text("".join(
    f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n"
    for p in sorted(out.iterdir()) if p.is_file()
))
if {p.name for p in out.iterdir()} != set(expected) | {checksums.name}:
    raise SystemExit("Expected nine release packages and SHA256SUMS.txt")
print(checksums.read_text(), end="")
