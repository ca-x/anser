"""Synchronize or verify the offline NSH snapshot against ca-x/anser-plugins."""
import argparse
from pathlib import Path
import re
import subprocess

from nsh_delivery import ADDONS, ADDON_DIR, PIN, catalog


def snapshot(repo: Path, sync: bool):
    def git(*args):
        return subprocess.check_output(['git', '-C', repo, *args])

    source = git('rev-parse', 'HEAD').decode().strip() if sync else PIN.read_text().strip()
    if not re.fullmatch('[0-9a-f]{40}', source):
        raise ValueError('Expected a pinned anser-plugins commit')
    git('merge-base', '--is-ancestor', source, 'HEAD')
    files = {}
    for record in git('ls-tree', '-rz', source, '--', 'addons').split(b'\0')[:-1]:
        meta, path = record.decode().split('\t', 1)
        match = re.fullmatch(r'addons/([a-z0-9]+)/(nsh\.json|[A-Za-z0-9_-]+\.tsx?)', path)
        if not match or match[1] not in ADDONS or not meta.startswith('100644 blob '):
            raise ValueError(f'Unexpected plugin source: {path}')
        files[ADDON_DIR / match[1] / match[2]] = git('cat-file', 'blob', meta.split()[2])
    if any(ADDON_DIR / name / 'nsh.json' not in files for name in ADDONS):
        raise ValueError('Incomplete plugin catalog')
    if sync:
        for name in ADDONS:
            folder = ADDON_DIR / name
            if folder.is_symlink():
                raise ValueError('Linked plugin directory')
            folder.mkdir(exist_ok=True)
            for old in folder.iterdir():
                if old.is_symlink():
                    raise ValueError('Linked plugin file')
                if old not in files and old.suffix in ('.ts', '.tsx'):
                    old.unlink()
        for path, data in files.items():
            path.write_bytes(data)
        PIN.write_text(source + '\n')
    catalog()
    local = {path: path.read_bytes() for name in ADDONS for path in (ADDON_DIR / name).iterdir()
             if path.is_file()}
    if files != local:
        raise ValueError('NSH snapshot differs from ca-x/anser-plugins at ' + source)
    print(f'Checked {len(ADDONS)} NSH extensions at ca-x/anser-plugins@{source}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('repo', type=Path, help='Local checkout of ca-x/anser-plugins')
    parser.add_argument('--sync', action='store_true', help='Replace the vendored snapshot with committed HEAD')
    args = parser.parse_args()
    snapshot(args.repo, args.sync)
