"""Build a YunoHost source archive and the two-platform OCI input for start-cli."""
import gzip
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib

here = Path(__file__).resolve().parent
repo = here.parents[1]
work = Path(sys.argv[1]).resolve()
version = json.loads((repo / 'apps/cordn-coordinator/package.json').read_text())['version']
ynh = here / 'yunohost'
if tomllib.loads((ynh / 'manifest.toml').read_text())['version'] != f'{version}~ynh2':
    raise SystemExit('YunoHost version mismatch')

# Official Debian bookworm-slim image layers from docker-library/official-images.
bases = {
    'amd64': ('865e49bb5782df1fa4b4c4d8d474e3583b67bfda', 'b1dd3d113aab1041fd80cc61d9db7ffbc058f756bf46fc149a0d9aa8b85935f4'),
    'arm64': ('657d5664bd8e7d6833fa48225b8110774cc17666', '7f1aa0b5c351d0542b2066749ed47608e5873bcdd1fd14f4df6f0a05cac02f8e'),
}
oci = work / 'oci'
blobs = oci / 'blobs/sha256'
blobs.mkdir(parents=True, exist_ok=True)


def blob(kind, value):
    raw = value if isinstance(value, bytes) else json.dumps(value).encode()
    digest = hashlib.sha256(raw).hexdigest()
    (blobs / digest).write_bytes(raw)
    return dict(mediaType=f'application/vnd.oci.image.{kind}', digest=f'sha256:{digest}', size=len(raw))


def add_file(tar, path, name, mode=0o755):
    entry = tarfile.TarInfo(name)
    entry.mode, entry.size = mode, path.stat().st_size
    with path.open('rb') as source:
        tar.addfile(entry, source)


def build_image(arch, ref, expected):
    binary = work / f'cordn-{arch}'
    with binary.open('rb') as f:
        header = f.read(20)
    if header[:6] != b'\x7fELF\x02\x01' or int.from_bytes(header[18:], 'little') != {'amd64': 62, 'arm64': 183}[arch]:
        raise SystemExit(f'Wrong binary: {binary}')
    layer = work / f'{arch}.tar.gz'
    if not layer.exists():
        url = f'https://raw.githubusercontent.com/debuerreotype/docker-debian-artifacts/{ref}/bookworm/slim/oci/blobs/rootfs.tar.gz'
        subprocess.run(['curl', '--retry', '3', '-fsSL', url, '-o', layer], check=True)
    base = blob('layer.v1.tar+gzip', layer.read_bytes())
    if base['digest'] != 'sha256:' + expected:
        raise SystemExit(f'Bad Debian layer checksum: {layer}')
    with gzip.open(layer, 'rb') as f:
        base_id = hashlib.file_digest(f, 'sha256').hexdigest()
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode='w') as tar:
        add_file(tar, binary, 'usr/local/bin/cordn-web-admin')
        add_file(tar, here / 'run.sh', 'usr/local/bin/run.sh')
    payload = buf.getvalue()
    app = blob('layer.v1.tar+gzip', gzip.compress(payload, mtime=0))
    platform = dict(os='linux', architecture=arch)
    config = blob('config.v1+json', dict(**platform,
        config=dict(Env=['PATH=/usr/local/bin:/usr/bin:/bin'], Cmd=['/usr/local/bin/run.sh']),
        rootfs=dict(type='layers', diff_ids=['sha256:' + base_id, 'sha256:' + hashlib.sha256(payload).hexdigest()])))
    manifest = blob('manifest.v1+json', dict(schemaVersion=2, mediaType='application/vnd.oci.image.manifest.v1+json',
                                             config=config, layers=[base, app]))
    return dict(**manifest, platform=platform)


images = [build_image(arch, *args) for arch, args in bases.items()]
(oci / 'oci-layout').write_text(json.dumps({'imageLayoutVersion': '1.0.0'}))
(oci / 'index.json').write_text(json.dumps(dict(schemaVersion=2, mediaType='application/vnd.oci.image.index.v1+json', manifests=images)))
with tarfile.open(work / f'cordn-{version}-yunohost.tar.gz', 'w:gz') as tar:
    for path in sorted(ynh.rglob('*')):
        if path.is_file():
            add_file(tar, path, f'cordn_ynh/{path.relative_to(ynh)}', 0o755 if path.parent.name == 'scripts' else 0o644)
    for arch in bases:
        add_file(tar, work / f'cordn-{arch}', f'cordn_ynh/bin/cordn-{arch}')
    add_file(tar, here / 'run.sh', 'cordn_ynh/bin/run.sh')
    add_file(tar, repo / 'LICENSE', 'cordn_ynh/LICENSE', 0o644)
shutil.copy(repo / 'LICENSE', work)
shutil.copy(repo / 'apps/cordn-coordinator/src-tauri/icons/128x128@2x.png', work / 'icon.png')
shutil.copy(here / 'startos/instructions.md', work)
(work / 'assets').mkdir(exist_ok=True)
shutil.copy(repo / 'LICENSE', work / 'assets/LICENSE')
