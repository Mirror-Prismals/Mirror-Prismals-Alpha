import json
from pathlib import Path
import tempfile
import unittest

from license_materials import digest, stage_engine_licenses, stage_runtime_licenses


class LicenseMaterialsTests(unittest.TestCase):
    def test_actual_closure_notices_and_build_metadata_are_preserved(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            package = base / 'Cellar/jack/1.9.22_1'
            (package / 'lib').mkdir(parents=True)
            (package / '.brew').mkdir()
            source = package / 'lib/libjack.dylib'
            source.write_bytes(b'before install-name changes')
            for name in ('COPYING', 'INSTALL_RECEIPT.json', 'sbom.spdx.json', '.brew/jack.rb'):
                (package / name).write_text('upstream ' + name)
            app = base / 'Mirror.app'
            binary = app / 'Contents/Frameworks/libjack.dylib'
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b'after install-name changes')
            result = stage_runtime_licenses({source: binary}, app)
            record = result['packages'][0]
            self.assertFalse(result['release_clearance'])
            self.assertEqual(record['package'], 'jack')
            self.assertEqual(record['binaries'][0]['source_sha256'], digest(source))
            self.assertNotEqual(record['binaries'][0]['source_sha256'], record['binaries'][0]['pre_signing_sha256'])
            copied = app / 'Contents/Resources/RuntimeLicenses/jack/1.9.22_1'
            self.assertEqual((copied / 'COPYING').read_bytes(), (package / 'COPYING').read_bytes())
            self.assertTrue((copied / 'formula-jack.rb').is_file())
            self.assertEqual(len(record['materials']), 4)

    def test_unrecognised_or_unnoticed_dependencies_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            source = base / 'unknown.dylib'
            source.touch()
            (base / 'Mirror.app').mkdir()
            (base / 'Mirror.app/binary').touch()
            with self.assertRaisesRegex(ValueError, 'No reviewed runtime package'):
                stage_runtime_licenses({source: base / 'Mirror.app/binary'}, base / 'Mirror.app')
            package = base / 'Cellar/new-lib/1/lib'
            package.mkdir(parents=True)
            source = package / 'new.dylib'
            source.touch()
            with self.assertRaisesRegex(ValueError, 'Missing upstream notice'):
                stage_runtime_licenses({source: base / 'Mirror.app/binary'}, base / 'Mirror.app')
            self.assertFalse((base / 'Mirror.app/Contents/Resources/RuntimeLicenses').exists())

    def test_db_condition_is_reported_without_granting_clearance(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            package = base / 'Cellar/berkeley-db@5/5.3.28_1'
            package.mkdir(parents=True)
            source = package / 'libdb.dylib'
            source.touch()
            (package / 'LICENSE').write_text('Sleepycat')
            app = base / 'Mirror.app'
            binary = app / 'Contents/Frameworks/libdb.dylib'
            binary.parent.mkdir(parents=True)
            binary.touch()
            report = stage_runtime_licenses({source: binary}, app)
            self.assertFalse(report['release_clearance'])
            self.assertTrue(any('Sleepycat' in item for item in report['unresolved']))

    def test_engine_notices_include_both_chuck_alternatives_and_source_fingerprints(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            root = base / 'source'
            native = root / 'Audio/native'
            (native / 'chuck').mkdir(parents=True)
            (native / 'chuck/chuck.cpp').write_text('code')
            (native / 'CMakeLists.txt').write_text('build config')
            (root / 'build.rs').write_text('build config')
            (root / 'LICENSE').write_text('historic Apache text')
            for name in ('CHUCK-LICENSE.MIT', 'CHUCK-LICENSE.GPL'):
                (native / name).write_text(name)
            licenses = root / 'BuildSupport/Licenses'
            licenses.mkdir(parents=True)
            for name in ('libsndfile-NOTICE.txt', 'LGPL-2.1.txt', 'GSM-COPYRIGHT.txt'):
                (licenses / name).write_text(name)
            assets = base / 'assets'
            stage_engine_licenses(root, assets)
            result = assets / 'ThirdPartyLicenses/ChucK'
            self.assertTrue((result / 'CHUCK-LICENSE.MIT').is_file())
            self.assertTrue((result / 'CHUCK-LICENSE.GPL').is_file())
            embedded = result.parent / 'libsndfile'
            self.assertEqual((embedded / 'libsndfile-NOTICE.txt').read_text(), 'libsndfile-NOTICE.txt')
            self.assertEqual((embedded / 'libsndfile-LGPL-2.1.txt').read_text(), 'LGPL-2.1.txt')
            self.assertEqual((embedded / 'GSM-COPYRIGHT.txt').read_text(), 'GSM-COPYRIGHT.txt')
            evidence = json.loads((result / 'source-provenance.json').read_text())
            self.assertEqual(len(evidence['files']), 3)
            self.assertEqual(len(evidence['unresolved']), 2)
            self.assertEqual((result.parent / 'HISTORICAL-APACHE-2.0.txt').read_text(), 'historic Apache text')


if __name__ == '__main__':
    unittest.main()
