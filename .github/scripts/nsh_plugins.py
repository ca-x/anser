"""Pin or stage official extensions in a disposable host checkout (never vendor them)."""
import argparse
from pathlib import Path
import re
import subprocess

from nsh_delivery import ADDONS, ADDON_DIR, APP, PIN, catalog, plugin_source, previous, trust_policy

TESTS = ('Extensions.test.tsx', 'WithExtensions.tsx')


def sources(repo: Path, *, source=None, pin=False, check_key=False):
    def git(*args):
        return subprocess.check_output(['git', '-C', repo, *args])

    if pin:
        if source is not None:
            raise ValueError('Cannot update the baseline with a CI source override')
        source = plugin_source(git('rev-parse', 'HEAD').decode().strip())
    elif source is not None:
        source = plugin_source(source)
        # A moving main may advance after selection, but must not discard the
        # reviewed baseline or any commit already used by a published extension.
        _, state = previous()
        floors = {plugin_source(item['source']) for item in state.get('addons', {}).values()}
        for floor in floors | {plugin_source()}:
            git('merge-base', '--is-ancestor', floor, source)
    else:
        source = plugin_source()
    git('merge-base', '--is-ancestor', source, 'refs/heads/main')
    if check_key and git('show', source + ':keys/manifest.pub').decode().strip() != trust_policy()['manifest']:
        raise ValueError('Plugin publisher uses a different manifest key')
    files = {}
    for record in git('ls-tree', '-rz', source, '--', 'addons', 'tests').split(b'\0')[:-1]:
        meta, path = record.decode().split('\t', 1)
        match = re.fullmatch(r'addons/([a-z0-9]+)/(nsh\.json|[A-Za-z0-9_-]+\.tsx?)', path)
        if not meta.startswith('100644 blob ') or not (
            (match and match[1] in ADDONS) or path in {f'tests/{name}' for name in TESTS}
        ):
            raise ValueError(f'Unexpected plugin source: {path}')
        dest = ADDON_DIR / match[1] / match[2] if match else APP / Path(path).name
        files[dest] = git('cat-file', 'blob', meta.split()[2])
    if (any(ADDON_DIR / name / 'nsh.json' not in files for name in ADDONS)
            or any(APP / name not in files for name in TESTS)):
        raise ValueError('Incomplete plugin catalog or integration suite')
    if pin:
        PIN.write_text(source + '\n')
    return files


def materialize(files):
    # Refuse to merge with stale files, even if they are ignored by Git.
    if ADDON_DIR.is_symlink() or any(p.is_symlink() or p.exists() for p in (
        *(ADDON_DIR / name for name in ADDONS), *(APP / name for name in TESTS)
    )):
        raise ValueError('Stage plugins only in a clean, disposable checkout')
    for path, data in files.items():
        path.parent.mkdir(exist_ok=True)
        with path.open('xb') as file:
            file.write(data)
    verify(files)


def verify(files):
    catalog()
    local = {path: path.read_bytes() for name in ADDONS for path in (ADDON_DIR / name).iterdir()
             if path.is_file()}
    for name in TESTS:
        path = APP / name
        if path.is_symlink():
            raise ValueError('Linked integration entry')
        local[path] = path.read_bytes()
    if files != local:
        raise ValueError('Staged source differs from pinned anser-plugins commit')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('repo', type=Path, help='Local checkout of ca-x/anser-plugins')
    parser.add_argument('--source', help='Exact anser-plugins commit selected for this run')
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--pin', action='store_true', help='Update only plugins.lock to committed HEAD')
    mode.add_argument('--materialize', action='store_true', help='Extract pinned files in a temporary checkout')
    mode.add_argument('--verify', action='store_true', help='Check staged sources before signing')
    args = parser.parse_args()
    files = sources(args.repo, source=args.source, pin=args.pin, check_key=args.verify)
    if args.materialize:
        materialize(files)
    elif args.verify:
        verify(files)
    print(f'{len(ADDONS)} NSH extensions at ca-x/anser-plugins@{plugin_source(args.source)}')
