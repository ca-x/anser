"""Prepare Anser's native trust policy and stage signed NSH feeds in CI."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

APP = Path('clients/nsh')
ADDON_DIR = APP / 'addons'
PIN = ADDON_DIR / 'plugins.lock'
# Changes to the delivery pipeline alone do not change the installed extension API.
DELIVERY_TOOLS = {
    '.github/workflows/client.yml', '.github/scripts/nsh_plugins.py',
    '.github/scripts/nsh_delivery.py', '.github/scripts/test_nsh_delivery.py',
}
ADDONS = ('statistics', 'blink1', 'lazycat', 'palette', 'reader', 'draft', 'questions', 'player')
OTA_MODES = ('full', 'stable', 'beta')
APP_ID = 'io.github.cax.anser'
REPO = 'ca-x/anser'
PLUGINS = 'ca-x/anser-plugins'
BRANCH = 'nsh-updates'
ORIGIN = f'refs/remotes/origin/{BRANCH}'
API = '1.0'


def git(*args, **kwargs):
    return subprocess.check_output(['git', *args], text=True, **kwargs).strip()


def read(path):
    return json.loads(path.read_text(encoding='utf8'))


def write(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + '\n', encoding='utf8')


def plugin_source(source=None):
    # Local builds default to the reviewed baseline. Never fall back on a missing CI output.
    if source is None:
        source = PIN.read_text().strip()
    if not re.fullmatch('[0-9a-f]{40}', source):
        raise ValueError('Expected a pinned anser-plugins commit')
    return source


def trust_policy():
    policy = json.loads(os.environ.get('ANSER_NSH_TRUST') or '{}')
    if not isinstance(policy, dict) or set(policy) != {'manifest', 'otaRoot', 'extensionRoot'}:
        raise ValueError('Set ANSER_NSH_TRUST with manifest, otaRoot and extensionRoot public keys')
    keys = {base64.b64decode(key, validate=True) for key in policy.values()}
    if len(keys) != 3 or any(len(key) != 32 or not any(key) for key in keys):
        raise ValueError('Require three distinct NSH public keys')
    return policy


def catalog():
    if {p.parent.name for p in ADDON_DIR.glob('*/nsh.json')} != set(ADDONS):
        raise ValueError('Unexpected extension catalog')
    configs = {}
    for name in ADDONS:
        entry = ADDON_DIR / name
        # These are UI packages, not a place for native crates, binaries or
        # links to a host source tree. NSH may create its own local cache.
        if entry.is_symlink() or any(
            path.is_symlink() or not (
                (path.is_dir() and path.name == '.nsh') or
                (path.is_file() and re.fullmatch(r'nsh\.json|[A-Za-z0-9_-]+\.tsx?', path.name))
            ) for path in entry.iterdir()
        ):
            raise ValueError(f'Unexpected extension source: {name}')
        config = read(entry / 'nsh.json')
        allowed = {'name', 'id', 'version', 'build', 'entry', 'capabilities'}
        capabilities = {'speech': True} if name == 'draft' else {}
        if (config['id'] != f'{APP_ID}.{name}' or set(config) - allowed
                or config.get('capabilities', {}) != capabilities
                or not re.fullmatch(r'[A-Za-z0-9_-]+\.tsx?', config['entry'])
                or not (entry / config['entry']).is_file()):
            raise ValueError(f'Invalid extension manifest: {name}')
        configs[name] = config
    return configs


def source_digest(name):
    # Hash original bytes, not CI-injected trust settings or NSH caches.
    files = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
             for p in (ADDON_DIR / name).iterdir() if p.is_file()}
    return hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def prepare(policy, *, host_only=False):
    # Only in disposable CI checkouts. The paired server cannot set any of these keys.
    entries = {} if host_only else {ADDON_DIR / name: config for name, config in catalog().items()}
    entries[APP] = read(APP / 'nsh.json')
    for entry, config in entries.items():
        root = 'otaRoot' if entry == APP else 'extensionRoot'
        config['updater'] = dict(github=REPO, publicKey=policy['manifest'],
                                 packages=dict(roots=[policy[root]], source='runtime'))
        if entry == APP:
            config['extensions'] = dict(api=API, roots=[policy['extensionRoot']], source='runtime')
        write(entry / 'nsh.json', config)


def preinstall(output, source=None):
    # Native/Web jobs receive only signed packages, never the plugin sources or signing keys.
    release = read(output / 'plan.json')
    state = release['state']
    build = read(APP / 'nsh.json')['build']
    if (release['mode'] != 'full' or state['hostBuild'] != build
            or release['head'] != git('rev-parse', 'HEAD')):
        raise ValueError('Signed packages are for a different host')
    source = plugin_source(source)
    directory = output / f'host-{build}'
    if (release['source'] != source or (directory / 'preinstall/plugins.lock').read_text().strip() != source
            or any(state['addons'][name]['source'] != source for name in ADDONS)):
        raise ValueError('Signed packages do not match the tested plugin commit')
    packages = []
    for name in ADDONS:
        if name == 'statistics':
            continue  # Optional, installed from the official feed on demand.
        folder = directory / name
        entry = state['addons'][name]
        path = folder / f"{APP_ID}.{name}-{entry['build']}.nshpkg"
        if (path.is_symlink()
                or read(folder / 'latest.json')['package']['sha256'] != hashlib.sha256(path.read_bytes()).hexdigest()):
            raise ValueError(f'Unexpected preinstalled extension: {name}')
        packages.append(path)
    prepare(trust_policy(), host_only=True)
    destination = APP / 'extensions'
    destination.mkdir()
    for path in packages:
        # nsh package checks the signature, host id and API under the embedded roots.
        shutil.copyfile(path, destination / path.name)


def classify(paths, before, after):
    """Fail closed: a code-only build may not change any other host setting."""
    if {**before, 'build': after['build']} != after:
        return 'full'
    changes = set()
    for path in paths:
        if path.startswith(('docs/', 'website/', 'clients/nsh/tests/')) or path.endswith(('.md', '.test.ts', '.test.tsx')):
            continue
        if path == str(PIN):
            changes.add('extensions')
        elif path in (f'{APP}/nsh.json', f'{APP}/theme.json') or re.fullmatch(
            r'clients/nsh/(?:locales/[\w-]+\.json|(?:components/|pages/)?[\w-]+\.tsx?)', path
        ):
            changes.add('ota')
        else:
            return 'full'
    return '+'.join(sorted(changes)) or 'none'


def previous():
    ref = subprocess.run(['git', 'rev-parse', '--verify', '--quiet', ORIGIN],
                         text=True, stdout=subprocess.PIPE)
    if ref.returncode == 1:
        return '', {}
    ref.check_returncode()
    return ref.stdout.strip(), json.loads(git('show', f'{ORIGIN}:state.json'))


def check_commit(commit, head):
    if not re.fullmatch('[0-9a-f]{40}', commit):
        raise ValueError('Invalid delivery commit')
    git('merge-base', '--is-ancestor', commit, head)


def check_build(number):
    if type(number) is not int or not 0 < number < 2**31:
        raise ValueError('Invalid build number')


def plan_extensions(mode, addons, previous_addons, head, source):
    # Each extension is a separate rollback domain. Full hosts reissue unchanged
    # extensions under a new host URL, but cannot change code at the same build.
    selected = []
    records = dict(previous_addons or {})
    for name, config in addons.items():
        fingerprint = source_digest(name)
        if previous_addons is not None:
            old = previous_addons[name]
            if mode != 'check':
                check_commit(old['commit'], head)
            check_build(old['build'])
            if config['build'] < old['build']:
                raise ValueError(f'Extension build decreased: {name}')
            if config['build'] == old['build']:
                if fingerprint != old['digest']:
                    raise ValueError(f'Changed extension requires a higher build: {name}')
                if mode != 'full':
                    continue
        if mode in ('full', 'extensions', name):
            selected.append(name)
            records[name] = dict(build=config['build'], commit=head, source=source, digest=fingerprint)
    return selected, records


def plan(mode, output, source=None):
    app, addons = read(APP / 'nsh.json'), catalog()
    source = plugin_source(source)
    if app['id'] != APP_ID:
        raise ValueError('Unexpected app id')
    for config in (app, *addons.values()):
        check_build(config['build'])
        if not re.fullmatch(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}', config['version']):
            raise ValueError('Invalid release version')
    parent, state = previous()
    head = git('rev-parse', 'HEAD')
    kind = 'full'
    if parent:
        host = state['host']
        check_build(state['hostBuild'])
        check_build(state['highestBuild'])
        if state['highestBuild'] < state['hostBuild']:
            raise ValueError('Invalid build floor')
        if not re.fullmatch('[0-9a-f]{40}', host):
            raise ValueError('Invalid host commit')
        before = json.loads(git('show', f'{host}:{APP}/nsh.json'))
        if before['build'] != state['hostBuild']:
            raise ValueError('Invalid host build')
        paths = git('diff', '--no-renames', '--name-only', '-z', host, head).split('\0')[:-1]
        # No application code is shipped in extension-only runs. Keep the stricter
        # full-release rule for OTA, native changes, the toolchain and other workflows.
        kind = classify(paths, before, app)
        if mode in ('extensions', *ADDONS) and before == app and kind == 'full':
            other = [path for path in paths if path not in DELIVERY_TOOLS]
            if classify(other, before, app) in ('none', 'extensions'):
                kind = 'extensions'
    selected, records = plan_extensions(mode, addons, state['addons'] if parent else None, head, source)
    if kind == 'none' and selected:
        kind = 'extensions'
    print(f'NSH delivery: {kind} (requested: {mode})')
    if summary := os.environ.get('GITHUB_STEP_SUMMARY'):
        with open(summary, 'a') as file:
            print(f'NSH delivery: **{kind}**, requested **{mode}**', file=file)
            print(f'Official extensions: [{source}](https://github.com/{PLUGINS}/commit/{source})', file=file)

    if mode == 'check':
        return
    policy = trust_policy()
    digest = hashlib.sha256(json.dumps(policy, sort_keys=True).encode()).hexdigest()
    if parent:
        check_commit(state['commit'], head)
        if state['trust'] != digest:
            raise ValueError('Trust policy changed. Plan a separate key migration before signing.')
    if mode == 'full':
        if os.environ['GITHUB_REF_NAME'] != 'v' + app['version']:
            raise ValueError('Full releases require a matching version tag')
        state.update(host=head, hostBuild=app['build'], trust=digest)
    elif kind == 'full':
        raise ValueError('Requires a full native release. Do not publish a package to old hosts.')
    if mode in OTA_MODES:
        if app['build'] <= state.get('highestBuild', 0):
            raise ValueError('Increase app build above all previous native and OTA builds')
        state['highestBuild'] = app['build']
    if mode not in OTA_MODES and not selected:
        raise ValueError('No newer extension builds selected')
    state.update(commit=head, addons=records)
    write(output, dict(mode=mode, selected=selected, source=source, parent=parent, head=head, state=state))


def package(entry, name, directory, keys, root):
    config = read(entry / 'nsh.json')
    out = directory / name
    out.mkdir(parents=True)
    path = out / f"{config['id']}-{config['build']}.nshpkg"
    extra = ['--extension', '--app', APP] if entry != APP else []
    subprocess.run(['nsh', 'publish', entry, *extra, '--source-map', 'none', '--strip-debug',
                    '--cert', keys / f'{root}.cert', '--key', keys / f'{root}.secret', '--out', path], check=True)
    subprocess.run(['nsh', 'verify', path, '--root', keys / f'{root}.pub'], check=True)
    repository = REPO if entry == APP else PLUGINS
    base = f'https://raw.githubusercontent.com/{repository}/{BRANCH}/{directory.name}/{name}'
    subprocess.run(['nsh', 'update-manifest', '--entry', entry, '--package', path,
                    '--base-url', base, '--key', keys / 'manifest.secret', '--out', out], check=True)
    manifest = read(out / 'latest.json')
    asset = manifest['package']
    if (asset['url'] != f'{base}/{path.name}' or asset['sha256'] != hashlib.sha256(path.read_bytes()).hexdigest()
            or manifest['id'] != config['id'] or asset['build'] != config['build']
            or asset['version'] != config['version'] or not (out / 'latest.json.sig').stat().st_size):
        raise ValueError('Unexpected NSH manifest')


def stage(plan_file, output):
    release = read(plan_file)
    mode, state = release['mode'], release['state']
    policy = trust_policy()
    directory = output / f"host-{state['hostBuild']}"
    # Never pass signing credentials to subprocesses as environment variables.
    secrets = {key: os.environ.pop('NSH_' + key, '').strip() for key in
               ('MANIFEST_KEY', 'OTA_KEY', 'OTA_CERT', 'EXTENSION_KEY', 'EXTENSION_CERT')}
    if git('rev-parse', 'HEAD') != release['head']:
        raise ValueError('Plan is for a different commit')
    if hashlib.sha256(json.dumps(policy, sort_keys=True).encode()).hexdigest() != state['trust']:
        raise ValueError('Trust policy changed after planning')
    required = ['MANIFEST_KEY']
    if mode in OTA_MODES:
        required.extend(['OTA_KEY', 'OTA_CERT'])
    if release['selected']:
        required.extend(['EXTENSION_KEY', 'EXTENSION_CERT'])
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as temp:
        keys = Path(temp)
        for name in required:
            value = secrets[name]
            if not value:
                raise ValueError(f'Missing NSH_{name}')
            stem, field = name.lower().split('_')
            (keys / (stem + ('.secret' if field == 'key' else '.cert'))).write_text(value)
        for root in ('ota', 'extension'):
            (keys / f'{root}.pub').write_text(policy[root + 'Root'])
        if mode in OTA_MODES:
            channel = 'beta' if mode == 'beta' else 'stable'
            package(APP, channel, directory, keys, 'ota')
            if channel == 'stable':
                # Stable supersedes the previous beta. Both refer to the same immutable package.
                (directory / 'beta').mkdir()
                for file in ['latest.json', 'latest.json.sig']:
                    shutil.copyfile(directory / 'stable' / file, directory / 'beta' / file)
        for name in release['selected']:
            if name not in ADDONS:
                raise ValueError('Unknown extension')
            package(ADDON_DIR / name, name, directory, keys, 'extension')
    if mode == 'full':
        # Keep the initial host snapshot even when individual extensions are updated later.
        lock = directory / 'preinstall/plugins.lock'
        lock.parent.mkdir()
        lock.write_text(release['source'] + '\n')
    write(output / 'state.json', state)
    write(output / 'plan.json', release)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=('plan', 'prepare', 'stage', 'preinstall'))
    parser.add_argument('--mode', choices=('check', *OTA_MODES, 'extensions', *ADDONS), default='check')
    parser.add_argument('--plan', type=Path, default=Path('delivery-plan.json'))
    parser.add_argument('--out', type=Path, default=Path('signed-feeds'))
    parser.add_argument('--source', help='Exact anser-plugins commit selected for this run')
    args = parser.parse_args()
    if args.command == 'prepare':
        prepare(trust_policy())
    elif args.command == 'preinstall':
        preinstall(args.out, args.source)
    elif args.command == 'plan':
        plan(args.mode, args.plan, args.source)
    else:
        stage(args.plan, args.out)
