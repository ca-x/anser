"""Emit the NSH latest.json for the final, renamed GitHub Release assets."""
import hashlib
import json
import os
from pathlib import Path

app = json.loads(Path('clients/nsh/nsh.json').read_text())
tag = os.environ['GITHUB_REF_NAME']
if tag != 'v' + app['version']:
    raise ValueError('App and release versions differ')
base = f"https://github.com/{app['updater']['github']}/releases/download/{tag}"
platforms = {}
for target, archive in {
    'linux-x86_64': 'linux-x86_64.tar.gz',
    'windows-x86_64': 'windows-x86_64.zip',
    'macos-aarch64': 'macos-arm64.zip',
    'macos-x86_64': 'macos-x86_64.zip',
    'android-aarch64': 'android-arm64.apk',
}.items():
    path = Path('dist') / ('anser-client-' + archive)
    with path.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    platforms[target] = dict(url=f'{base}/{path.name}', size=path.stat().st_size, sha256=digest)
manifest = dict(id=app['id'], version=app['version'], platforms=platforms)
notes = Path('docs/releases') / f'{tag}.md'
if notes.is_file():
    manifest['notes'] = notes.read_text(encoding='utf-8').strip()
Path('dist/latest.json').write_text(json.dumps(manifest, indent=2) + '\n')
