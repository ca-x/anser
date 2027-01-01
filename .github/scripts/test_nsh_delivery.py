"""Local policy tests: no real keys, signing, network, or GitHub writes."""
from base64 import b64encode
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import nsh_delivery as delivery
from nsh_plugins import TESTS, materialize, sources, verify


PUBLISH = Path(__file__).resolve().with_name('publish-feeds.sh')
ROOT = PUBLISH.parents[2]
POLICY = {name: b64encode(bytes([i]) * 32).decode()
          for i, name in enumerate(('manifest', 'otaRoot', 'extensionRoot'), start=1)}


class DeliveryTests(unittest.TestCase):
    def test_fail_closed_classification(self):
        host = dict(build=41, version='1.0.0', capabilities={})
        code = dict(host, build=42)
        paths = ['clients/nsh/nsh.json', 'clients/nsh/pages/Inbox.tsx', 'clients/nsh/locales/en.json']
        self.assertEqual(delivery.classify(paths, host, code), 'ota')
        site = ['website/src/main.jsx', 'docs/screenshots/en/server-mcp.png']
        self.assertEqual(delivery.classify(site, host, host), 'none')
        self.assertEqual(delivery.classify(site + [str(delivery.PIN)], host, host), 'extensions')
        self.assertEqual(delivery.classify(site + ['clients/web/src/main.tsx'], host, host), 'full')
        self.assertEqual(delivery.classify([str(delivery.PIN)], host, host), 'extensions')
        self.assertEqual(delivery.classify(['clients/nsh/addons/statistics/Statistics.ts'], host, host), 'full')
        for path in ('clients/nsh/native/src/lib.rs', 'clients/nsh/nsh.lock', 'clients/nsh/addons/api.ts',
                     'crates/anser-blink1/src/lib.rs', 'clients/nsh/assets/logo.png', 'Cargo.lock',
                     '.github/workflows/client.yml', 'unknown'):
            self.assertEqual(delivery.classify(paths + [path], host, code), 'full', path)
        for change in [dict(version='1.0.1'), dict(capabilities=dict(audio=True)), dict(updater={})]:
            self.assertEqual(delivery.classify(paths, host, dict(code, **change)), 'full')

    def test_trust_is_mandatory_and_separate(self):
        for policy in [{}, dict(POLICY, extensionRoot=POLICY['otaRoot']), dict(POLICY, manifest='aWQ=')]:
            with patch.dict(os.environ, ANSER_NSH_TRUST=json.dumps(policy)), self.assertRaises(ValueError):
                delivery.trust_policy()

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        original = Path.cwd()
        os.chdir(temp.name)
        self.addCleanup(os.chdir, original)
        env = patch.dict(os.environ, ANSER_NSH_TRUST=json.dumps(POLICY), GITHUB_REF_NAME='v1.0.0',
                         GITHUB_STEP_SUMMARY='', GIT_CONFIG_GLOBAL=os.devnull)
        env.start()
        self.addCleanup(env.stop)
        delivery.git('init', '-q', '-b', 'main')
        delivery.git('config', 'user.name', 'Test')
        delivery.git('config', 'user.email', 'test@example.invalid')
        delivery.git('init', '-q', '--bare', 'remote.git')
        delivery.git('remote', 'add', 'origin', str(Path('remote.git').resolve()))
        for name in delivery.ADDONS:
            folder = delivery.ADDON_DIR / name
            folder.mkdir(parents=True)
            config = dict(id=f'{delivery.APP_ID}.{name}', entry=name.title() + '.ts')
            if name == 'draft':
                config['capabilities'] = {'speech': True}
            delivery.write(folder / 'nsh.json', dict(config, build=1, version='1.0.0'))
            (folder / config['entry']).write_text('// fixture')
        (delivery.ADDON_DIR / '.gitignore').write_text('*/\n')
        delivery.PIN.write_text('a' * 40)
        self.app = delivery.APP / 'nsh.json'
        self.addon = delivery.ADDON_DIR / 'statistics/nsh.json'
        delivery.write(self.app, dict(id=delivery.APP_ID, build=41, version='1.0.0'))
        self.commit()
        self.out = Path('signed-feeds')
        self.out.mkdir()
        self.plan = self.out / 'plan.json'

    def commit(self):
        delivery.git('add', 'clients')
        delivery.git('commit', '--allow-empty', '-qm', 'test')

    def stage_fake(self, mode, source=None):
        delivery.plan(mode, self.plan, source)
        plan = delivery.read(self.plan)
        keys = dict(NSH_MANIFEST_KEY='test')
        if mode in delivery.OTA_MODES:
            keys.update(NSH_OTA_KEY='test', NSH_OTA_CERT='test')
        if mode == 'full' or mode not in delivery.OTA_MODES:
            keys.update(NSH_EXTENSION_KEY='test', NSH_EXTENSION_CERT='test')

        def package(entry, name, directory, files, root):
            self.assertEqual(root, 'ota' if entry == delivery.APP else 'extension')
            self.assertTrue((files / f'{root}.secret').exists())
            folder = directory / name
            folder.mkdir(parents=True)
            build = delivery.read(entry / 'nsh.json')['build']
            (folder / f'app-{build}.nshpkg').write_text('inert test data')
            (folder / 'latest.json').write_text(f'{name}-{build}')
            (folder / 'latest.json.sig').write_text('test')

        with patch.dict(os.environ, keys), patch.object(delivery, 'package', package), patch('os.umask'):
            delivery.stage(self.plan, self.out)
        return plan

    def publish_fake(self, mode, source=None):
        plan = self.stage_fake(mode, source)
        subprocess.run(['bash', PUBLISH], check=True, capture_output=True)
        # A retry must be idempotent. Keep previous files in git, not in the next artifact.
        subprocess.run(['bash', PUBLISH], check=True, capture_output=True)
        shutil.rmtree(self.out)
        self.out.mkdir()
        return plan

    def test_prepare_in_disposable_checkout(self):
        delivery.prepare(delivery.trust_policy())
        app = delivery.read(self.app)
        self.assertEqual(app['extensions']['roots'], [POLICY['extensionRoot']])
        self.assertEqual(app['updater']['packages']['roots'], [POLICY['otaRoot']])
        for name in delivery.ADDONS:
            config = delivery.read(delivery.ADDON_DIR / name / 'nsh.json')
            self.assertEqual(config['updater']['packages']['roots'], [POLICY['extensionRoot']])
            self.assertEqual(config['updater']['publicKey'], POLICY['manifest'])

    def test_first_host_monotonicity_and_atomic_retention(self):
        with self.assertRaises(ValueError):
            delivery.plan('beta', self.plan)
        self.publish_fake('full')
        delivery.write(self.app, dict(id=delivery.APP_ID, build=42, version='1.0.0'))
        self.commit()
        self.publish_fake('beta')
        for mode in ['stable', 'beta', 'full', 'statistics']:
            with self.assertRaises(ValueError, msg=mode):
                delivery.plan(mode, self.plan)
        files = delivery.git('ls-tree', '-r', '--name-only', delivery.ORIGIN)
        self.assertIn('app-41.nshpkg', files)
        self.assertIn('app-42.nshpkg', files)
        self.assertNotIn('plan.json', files)
        delivery.write(self.addon, dict(delivery.read(self.addon), build=2, version='1.0.1'))
        self.commit()
        delivery.plan('statistics', self.plan)
        self.assertEqual(delivery.read(self.plan)['state']['addons']['statistics']['build'], 2)
        (delivery.APP / 'nsh.lock').write_text('{}')
        self.commit()
        with self.assertRaises(ValueError):
            delivery.plan('statistics', self.plan)

    def plugin_repo(self):
        repo = Path('plugin-source')
        for name in delivery.ADDONS:
            shutil.move(delivery.ADDON_DIR / name, repo / 'addons' / name)
        (repo / 'keys').mkdir()
        (repo / 'keys/manifest.pub').write_text(POLICY['manifest'])
        (repo / 'tests').mkdir()
        for filename in TESTS:
            (repo / 'tests' / filename).write_text('// fixtures')
        delivery.git('init', '-q', '-b', 'main', str(repo))
        self.plugin_commit(repo)
        sources(repo, pin=True)
        return repo

    def plugin_commit(self, repo):
        delivery.git('-C', str(repo), 'add', '.')
        delivery.git('-C', str(repo), '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
                     'commit', '-qm', 'update extensions')
        return delivery.git('-C', str(repo), 'rev-parse', 'refs/heads/main')

    def test_verify_source_pin_and_fail_on_local_drift(self):
        repo = self.plugin_repo()
        self.assertFalse(self.addon.exists())
        files = sources(repo, check_key=True)
        materialize(files)
        with self.assertRaisesRegex(ValueError, 'disposable'):
            materialize(files)
        self.commit()
        state = self.publish_fake('full')['state']
        self.assertEqual(state['addons']['player']['source'], delivery.PIN.read_text().strip())
        (self.addon.parent / 'Statistics.ts').write_text('// unreviewed change')
        with self.assertRaisesRegex(ValueError, 'differs'):
            verify(files)
        delivery.PIN.write_text('main')
        with self.assertRaisesRegex(ValueError, 'pinned'):
            sources(repo)

    def test_select_latest_once_then_verify_against_the_same_commit(self):
        repo = self.plugin_repo()
        baseline = delivery.plugin_source()
        entry = repo / 'addons/statistics/Statistics.ts'
        entry.write_text('// candidate')
        candidate = self.plugin_commit(repo)
        entry.write_text('// not committed')
        files = sources(repo, source=candidate)
        materialize(files)
        self.assertEqual((self.addon.parent / entry.name).read_text(), '// candidate')
        newer = self.plugin_commit(repo)
        verify(sources(repo, source=candidate, check_key=True))
        with self.assertRaisesRegex(ValueError, 'differs'):
            verify(sources(repo, source=newer, check_key=True))
        self.assertEqual(delivery.plugin_source(), baseline)
        self.commit()
        self.publish_fake('full', candidate)
        # A force-push or a stale job cannot move behind the last delivery.
        with self.assertRaises(subprocess.CalledProcessError):
            sources(repo, source=baseline)
        (repo / 'keys/manifest.pub').write_text('not the trusted publisher')
        with self.assertRaisesRegex(ValueError, 'manifest key'):
            sources(repo, source=self.plugin_commit(repo), check_key=True)

    def test_candidate_must_be_between_the_baseline_and_main(self):
        repo = self.plugin_repo()
        baseline = delivery.plugin_source()
        (repo / 'README.md').write_text('new baseline')
        newer = self.plugin_commit(repo)
        delivery.PIN.write_text(newer)
        with self.assertRaises(subprocess.CalledProcessError):
            sources(repo, source=baseline)
        delivery.PIN.write_text(baseline)
        delivery.git('-C', str(repo), 'branch', '-f', 'saved', newer)
        delivery.git('-C', str(repo), 'reset', '--hard', baseline)
        with self.assertRaises(subprocess.CalledProcessError):
            sources(repo, source=newer)
        for invalid in ['', 'main', 'a' * 39, 'a' * 40 + '\nother']:
            with self.assertRaisesRegex(ValueError, 'pinned'):
                sources(repo, source=invalid)

    def test_only_preinstall_seven_current_packages_without_source(self):
        candidate = 'b' * 40
        plan = self.stage_fake('full', candidate)
        self.assertNotEqual(delivery.plugin_source(), candidate)
        for name in delivery.ADDONS:
            shutil.rmtree(delivery.ADDON_DIR / name)
            folder = self.out / 'host-41' / name
            path = folder / f'{delivery.APP_ID}.{name}-1.nshpkg'
            path.write_text(name)
            delivery.write(folder / 'latest.json', dict(package=dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest())))
        delivery.write(self.plan, dict(plan, head='0' * 40))
        with self.assertRaisesRegex(ValueError, 'different host'):
            delivery.preinstall(self.out, candidate)
        delivery.write(self.plan, plan)
        with self.assertRaisesRegex(ValueError, 'tested plugin commit'):
            delivery.preinstall(self.out)
        lock = self.out / 'host-41/preinstall/plugins.lock'
        self.assertEqual(lock.read_text().strip(), candidate)
        lock.write_text('f' * 40)
        with self.assertRaisesRegex(ValueError, 'tested plugin commit'):
            delivery.preinstall(self.out, candidate)
        lock.write_text(candidate)
        plan['state']['addons']['statistics']['source'] = 'c' * 40
        delivery.write(self.plan, plan)
        with self.assertRaisesRegex(ValueError, 'tested plugin commit'):
            delivery.preinstall(self.out, candidate)
        plan['state']['addons']['statistics']['source'] = candidate
        delivery.write(self.plan, plan)
        path.write_text('other')
        with self.assertRaisesRegex(ValueError, 'Unexpected preinstalled'):
            delivery.preinstall(self.out, candidate)
        path.write_text(name)
        delivery.preinstall(self.out, candidate)
        installed = {file.read_text() for file in (delivery.APP / 'extensions').iterdir()}
        self.assertEqual(installed, set(delivery.ADDONS) - {'statistics'})
        self.assertEqual(delivery.read(self.app)['extensions']['roots'], [POLICY['extensionRoot']])

    def test_independent_builds_and_feeds(self):
        initial = self.publish_fake('full')
        self.assertEqual(initial['selected'], list(delivery.ADDONS))
        for tool in delivery.DELIVERY_TOOLS:
            path = Path(tool)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('CI only')
        delivery.git('add', '.github')
        for name in ('player', 'reader'):
            path = delivery.ADDON_DIR / name / 'nsh.json'
            delivery.write(path, dict(delivery.read(path), build=2))
        self.commit()
        first = self.publish_fake('player', 'b' * 40)
        self.assertEqual(first['selected'], ['player'])
        self.assertEqual(first['state']['addons']['reader']['source'], 'a' * 40)
        self.assertEqual(first['state']['addons']['player']['source'], 'b' * 40)
        self.assertEqual(first['state']['addons']['reader']['build'], 1)
        second = self.publish_fake('extensions', 'b' * 40)
        self.assertEqual(second['selected'], ['reader'])
        self.assertEqual(second['state']['highestBuild'], 41)
        with self.assertRaisesRegex(ValueError, 'No newer'):
            delivery.plan('extensions', self.plan, 'b' * 40)
        self.assertEqual(delivery.git('show', f'{delivery.ORIGIN}:host-41/preinstall/plugins.lock'), 'a' * 40)
        self.assertEqual(delivery.plugin_source(), 'a' * 40)
        for name in delivery.ADDONS:
            manifest = delivery.git('show', f'{delivery.ORIGIN}:host-41/{name}/latest.json')
            self.assertEqual(manifest, f"{name}-{second['state']['addons'][name]['build']}")
        delivery.write(self.app, dict(delivery.read(self.app), build=42))
        self.commit()
        with self.assertRaisesRegex(ValueError, 'full native release'):
            delivery.plan('stable', self.plan, 'b' * 40)

    def test_stable_supersedes_beta_without_republishing_extensions(self):
        self.publish_fake('full')
        for mode, build in [('beta', 42), ('stable', 43)]:
            delivery.write(self.app, dict(delivery.read(self.app), build=build))
            self.commit()
            self.assertEqual(self.publish_fake(mode)['selected'], [])
            for channel in ('stable', 'beta'):
                manifest = delivery.git('show', f'{delivery.ORIGIN}:host-41/{channel}/latest.json')
                self.assertEqual(manifest, 'stable-43' if build == 43 else 'stable-41' if channel == 'stable' else 'beta-42')

    def test_cannot_reuse_build_or_increase_capabilities(self):
        self.publish_fake('full')
        (self.addon.parent / 'Statistics.ts').write_text('// change')
        self.commit()
        for mode in ('statistics', 'check', 'full'):
            with self.assertRaisesRegex(ValueError, 'higher build: statistics'):
                delivery.plan(mode, self.plan, 'b' * 40)
        original = delivery.read(self.addon)
        for field in [dict(capabilities={'audio': True}), dict(id='other'), dict(rust={}), dict(entry='../api.ts')]:
            delivery.write(self.addon, dict(original, build=2, **field))
            with self.assertRaisesRegex(ValueError, 'Invalid extension manifest'):
                delivery.plan('statistics', self.plan)

    def test_no_native_payloads_or_links_in_extension_sources(self):
        folder = delivery.ADDON_DIR / 'blink1'
        for name in ('lib.rs', 'Cargo.toml', 'driver.so', 'bridge.ts'):
            path = folder / name
            if name == 'bridge.ts':
                path.symlink_to(self.app.resolve())
            else:
                path.write_text('not an extension')
            with self.assertRaisesRegex(ValueError, 'Unexpected extension source: blink1'):
                delivery.catalog()
            path.unlink()

    def test_stale_publication_does_not_overwrite_another_feed(self):
        self.publish_fake('full')
        delivery.write(self.app, dict(delivery.read(self.app), build=42))
        self.commit()
        self.stage_fake('beta')
        os.rename(self.out, 'saved')
        self.out.mkdir()
        self.publish_fake('stable')
        self.out.rmdir()
        os.rename('saved', self.out)
        self.assertNotEqual(subprocess.run(['bash', PUBLISH], capture_output=True).returncode, 0)
        self.assertEqual(delivery.git('show', f'{delivery.ORIGIN}:host-41/beta/latest.json'), 'stable-42')

    def test_workflow_catalog(self):
        workflow = (ROOT / '.github/workflows/nsh-ota.yml').read_text()
        self.assertIn('options: [beta, stable, extensions, ' + ', '.join(delivery.ADDONS) + ']', workflow)
        # Detect accidental re-vendoring, including ignored or generated sources staged via git add -f.
        tracked = delivery.git('-C', str(ROOT), 'ls-files', '--', str(delivery.ADDON_DIR)).splitlines()
        self.assertFalse([path for path in tracked if Path(path).parent != delivery.ADDON_DIR])
