import json
from pathlib import Path
import plistlib
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import build_app
import mod_trust


class BuildPublicationTests(unittest.TestCase):
    def test_complete_bundle_replaces_old_bundle_without_stale_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            destination = root / 'Mirror.app'
            destination.mkdir()
            (destination / 'old').touch()
            staging = root / 'staging'
            staged = staging / 'Mirror.app'
            staged.mkdir(parents=True)
            (staged / 'new').touch()
            build_app.publish_app(staged, destination)
            self.assertEqual([p.name for p in destination.iterdir()], ['new'])
            self.assertEqual(list(root.glob('.Mirror.app.previous-*')), [])

    def test_failed_publication_restores_previous_app(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            destination = root / 'Mirror.app'
            destination.mkdir()
            (destination / 'old').touch()
            # A missing staged bundle simulates a failed final rename.
            staged = root / 'staging' / 'Mirror.app'
            staged.parent.mkdir()
            with self.assertRaises(FileNotFoundError):
                build_app.publish_app(staged, destination)
            self.assertTrue((destination / 'old').is_file())

    def test_failed_rollback_leaves_recoverable_bundle_outside_staging(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            destination = root / 'Mirror.app'
            destination.mkdir()
            (destination / 'old').touch()
            staged = root / 'staging' / 'Mirror.app'
            staged.mkdir(parents=True)
            original_rename = Path.rename

            def fail_after_backup(source, target):
                if source == destination:
                    return original_rename(source, target)
                raise OSError('rename unavailable')

            with patch.object(Path, 'rename', fail_after_backup):
                with self.assertRaisesRegex(RuntimeError, 'remains at'):
                    build_app.publish_app(staged, destination)
            backups = list(root.glob('.Mirror.app.previous-*'))
            self.assertEqual(len(backups), 1)
            self.assertTrue((backups[0] / 'old').is_file())

    def test_packaging_failure_preserves_previous_app_and_cleans_staging(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'Project.json').write_text(json.dumps({'name': 'Mirror'}))
            destination = root / 'output' / 'Mirror.app'
            destination.mkdir(parents=True)
            (destination / 'old').touch()
            with patch.object(build_app, 'ROOT', root), \
                 patch.object(build_app, 'run'), \
                 patch.object(build_app, 'package_app', side_effect=RuntimeError('bad asset')), \
                 patch('sys.argv', ['build_app.py', '--output-dir', str(destination.parent)]):
                with self.assertRaisesRegex(RuntimeError, 'bad asset'):
                    build_app.main()
            self.assertTrue((destination / 'old').is_file())
            self.assertEqual(list(destination.parent.glob('.mirror-build-*')), [])


class ModPackagingTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name) / 'source'
        self.assets = Path(self.directory.name) / 'EngineAssets'
        self.builtin = self.root / 'Mods' / 'ColorDistortion'
        self.make_package(self.builtin, 'color-distortion')
        # Test explicit authored packages without assuming the current product
        # includes a particular optional mod by default.
        authored=patch.object(build_app,'BUILTIN_MOD_PACKAGES',(('ColorDistortion','color-distortion'),))
        authored.start();self.addCleanup(authored.stop)
        self.selection_text = '{"schema_version":1,"enabled":["color-distortion"]}\n'
        (self.root / 'Mods' / 'enabled.json').write_text(self.selection_text)

    @staticmethod
    def make_package(path, identifier):
        path.mkdir(parents=True)
        (path / 'mod.json').write_text(json.dumps({
            'schema_version': 1, 'api_version': 1, 'id': identifier,
        }))
        (path / 'content.txt').write_text(identifier)

    def test_default_packages_authored_mod_and_preserves_selection_verbatim(self):
        self.make_package(self.root / 'Mods' / 'Unrelated', 'unrelated')
        build_app.stage_mod_packages(self.root, self.assets, [])
        mods = self.assets / 'Mods'
        self.assertEqual(sorted(p.name for p in mods.iterdir()),
                         ['color-distortion', 'enabled.json'])
        self.assertEqual((mods / 'color-distortion' / 'content.txt').read_text(),
                         'color-distortion')
        self.assertEqual((mods / 'enabled.json').read_text(), self.selection_text)

    def test_explicit_optional_package_is_copied_without_enabling_it(self):
        extra = Path(self.directory.name) / 'optional'
        self.make_package(extra, 'optional')
        build_app.stage_mod_packages(self.root, self.assets, [extra])
        mods = self.assets / 'Mods'
        self.assertEqual((mods / 'optional' / 'content.txt').read_text(), 'optional')
        self.assertEqual(json.loads((mods / 'enabled.json').read_text())['enabled'],
                         ['color-distortion'])

    def test_duplicate_mod_id_is_rejected_before_staging(self):
        extra = Path(self.directory.name) / 'duplicate'
        self.make_package(extra, 'color-distortion')
        with self.assertRaisesRegex(ValueError, 'Duplicate mod package'):
            build_app.stage_mod_packages(self.root, self.assets, [extra])
        self.assertFalse(self.assets.exists())

    def test_builtin_manifest_must_match_its_authored_identity(self):
        (self.builtin / 'mod.json').write_text(json.dumps({
            'schema_version': 1, 'api_version': 1, 'id': 'unexpected',
        }))
        with self.assertRaisesRegex(ValueError, 'Expected built-in mod color-distortion'):
            build_app.stage_mod_packages(self.root, self.assets, [])

    def test_invalid_optional_ids_and_versions_are_rejected(self):
        extra = Path(self.directory.name) / 'invalid'
        self.make_package(extra, 'valid')
        for identifier in ('', '../escape', 'Uppercase', 'unicode-é', 'x' * 65):
            with self.subTest(identifier=identifier):
                (extra / 'mod.json').write_text(json.dumps({
                    'schema_version': 1, 'api_version': 1, 'id': identifier,
                }))
                with self.assertRaisesRegex(ValueError, 'Invalid mod package id'):
                    build_app.stage_mod_packages(self.root, self.assets, [extra])
        (extra / 'mod.json').write_text(json.dumps({
            'schema_version': 2, 'api_version': 1, 'id': 'valid',
        }))
        with self.assertRaisesRegex(ValueError, 'Unsupported mod manifest'):
            build_app.stage_mod_packages(self.root, self.assets, [extra])

    def test_selection_cannot_name_an_unpackaged_mod(self):
        (self.root / 'Mods' / 'enabled.json').write_text(json.dumps({
            'schema_version': 1, 'enabled': ['absent'],
        }))
        with self.assertRaisesRegex(ValueError, 'Enabled mod is not packaged'):
            build_app.stage_mod_packages(self.root, self.assets, [])

    def test_oversized_manifest_is_rejected(self):
        (self.builtin / 'mod.json').write_bytes(b' ' * (build_app.MAX_MOD_MANIFEST_BYTES + 1))
        with self.assertRaisesRegex(ValueError, 'Mod manifest exceeds'):
            build_app.stage_mod_packages(self.root, self.assets, [])

    def test_duplicate_enabled_ids_are_rejected(self):
        (self.root / 'Mods' / 'enabled.json').write_text(json.dumps({
            'schema_version': 1, 'enabled': ['color-distortion', 'color-distortion'],
        }))
        with self.assertRaisesRegex(ValueError, 'Invalid authored mod selection'):
            build_app.stage_mod_packages(self.root, self.assets, [])


class OfficialPackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.app = Path(temp.name)/'Mirror.app'
        self.resource = self.app/mod_trust.RESOURCE
        self.resource.parent.mkdir(parents=True)
        self.mods = Path(temp.name)/'packages'
        self.package = self.mods/'prismals'
        self.package.mkdir(parents=True)
        (self.package/'mod.json').write_text('{"id":"prismals"}')
        self.lib = self.package/'libprismals.dylib'
        self.lib.write_bytes(b'example')
        mod_trust.record_packages(self.app, self.mods)

    def test_optional_packages_are_outside_the_official_inventory(self):
        other = self.mods/'other'
        other.mkdir()
        (other/'mod.json').write_text('{"id":"other"}')
        self.assertEqual(list(json.loads(self.resource.read_text())), ['prismals'])
        with self.assertRaises(ValueError):
            mod_trust.record_packages(self.app, self.mods)

    def test_signing_input_must_match_even_when_size_and_name_match(self):
        mod_trust.check_prismals_source(self.app, self.package)
        self.lib.write_bytes(b'changed')
        with self.assertRaises(ValueError):
            mod_trust.check_prismals_source(self.app, self.package)

    def test_release_refreshes_prismals_and_keeps_stock_hashes(self):
        stock = self.mods/'starried'
        stock.mkdir()
        (stock/'mod.json').write_text('{"id":"starried"}')
        mod_trust.record_packages(self.app, self.mods)
        old = json.loads(self.resource.read_text())
        self.lib.write_bytes(b'signed')
        (self.package/'release-provenance.json').write_text('{}')
        mod_trust.record_release_prismals(self.app, self.package)
        new = json.loads(self.resource.read_text())
        self.assertEqual(old['starried'], new['starried'])
        self.assertNotEqual(old['prismals'][self.lib.name],new['prismals'][self.lib.name])
        self.assertIn('release-provenance.json', new['prismals'])

    def test_links_are_rejected_and_finder_metadata_ignored(self):
        (self.package/'.DS_Store').touch()
        mod_trust.check_prismals_source(self.app, self.package)
        (self.package/'alias').symlink_to(self.lib)
        with self.assertRaises(ValueError):
            mod_trust.record_packages(self.app, self.mods)


class FinderLaunchVerificationTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.app = Path(self.directory.name) / 'Mirror.app'
        contents = self.app / 'Contents'
        self.engine = contents / 'MacOS' / 'wormwood-engine'
        self.engine.parent.mkdir(parents=True)
        self.engine.write_bytes(b'engine fixture')
        resources = contents / 'Resources'
        resources.mkdir()
        (contents / 'Info.plist').write_bytes(plistlib.dumps({
            'NSMicrophoneUsageDescription': build_app.MICROPHONE_USAGE_DESCRIPTION,
        }))
        self.metadata = {'engine_sha256': build_app.digest(self.engine)}
        (resources / 'build-info.json').write_text(json.dumps(self.metadata))
        self.report = {
            'arguments': ['--new-session', 'WebGPU'],
            'engine': str(self.engine),
            'configuration': {'WORMWOOD_ASSET_ROOT': str(resources / 'EngineAssets')},
            'build': self.metadata,
        }

    def test_signed_bundle_checks_its_actual_finder_entry(self):
        with patch.object(build_app.subprocess, 'run', return_value=SimpleNamespace(
                stdout=json.dumps(self.report),returncode=0)) as run:
            build_app.verify_launch(self.app)
        self.assertEqual(run.call_args_list[0].args[0],
                         [str(self.engine.with_name('Wormwood')), '--inspect-launch'])

    def test_standalone_daw_entry_is_rejected(self):
        self.report['arguments'] = ['--workstation', 'WebGPU']
        with patch.object(build_app.subprocess, 'run', return_value=SimpleNamespace(
                stdout=json.dumps(self.report))):
            with self.assertRaisesRegex(ValueError, 'open a fresh theatre DAW session'):
                build_app.verify_launch(self.app)

    def test_missing_microphone_description_prevents_publication(self):
        plist = self.app / 'Contents' / 'Info.plist'
        for description in (None, '', '  ', 1):
            with self.subTest(description=description):
                info = {} if description is None else {'NSMicrophoneUsageDescription': description}
                plist.write_bytes(plistlib.dumps(info))
                with self.assertRaisesRegex(ValueError, 'microphone usage description'):
                    build_app.verify_launch(self.app)

    def test_engine_changed_after_signing_is_rejected(self):
        self.engine.write_bytes(b'another engine')
        with patch.object(build_app.subprocess, 'run', return_value=SimpleNamespace(
                stdout=json.dumps(self.report))):
            with self.assertRaisesRegex(ValueError, 'build identity'):
                build_app.verify_launch(self.app)


class CompanionPrivacyTests(unittest.TestCase):
    def test_launcher_carries_permission_description_for_its_game_subprocesses(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            icon = root / 'Art' / 'AppIcon' / 'Ruby.icns'
            icon.parent.mkdir(parents=True)
            icon.write_bytes(b'icon fixture')
            for name, source, requires_microphone in (
                    ('Mirror Launcher', 'LauncherEntry.m', True),
                    ('Mirror Installer', 'Installer.m', False)):
                with self.subTest(name=name):
                    app = root / (name + '.app')
                    with patch.object(build_app, 'ROOT', root), patch.object(build_app, 'run'):
                        build_app.package_companion(app, name, 'org.salamander.fixture', source)
                    with (app / 'Contents' / 'Info.plist').open('rb') as handle:
                        info = plistlib.load(handle)
                    if requires_microphone:
                        self.assertEqual(info['NSMicrophoneUsageDescription'],
                                         build_app.MICROPHONE_USAGE_DESCRIPTION)
                        build_app.verify_microphone_usage(app)
                    else:
                        self.assertNotIn('NSMicrophoneUsageDescription', info)


if __name__ == '__main__':
    unittest.main()
