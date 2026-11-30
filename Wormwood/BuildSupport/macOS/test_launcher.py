"""Check the real Finder launch configuration without starting AppKit or audio."""
import json
import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest


class LauncherConfiguration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory(prefix='mirror-launch-contract-')
        cls.app = Path(cls.directory.name) / 'Mirror.app'
        contents = cls.app / 'Contents'
        (contents / 'MacOS').mkdir(parents=True)
        (contents / 'Resources' / 'EngineAssets').mkdir(parents=True)
        cls.assets = contents / 'Resources' / 'EngineAssets'
        (cls.assets / 'Mods').mkdir()
        (cls.assets / 'Mods' / 'enabled.json').write_text(
            '{"schema_version":1,"enabled":["color-distortion"]}')
        (contents / 'Info.plist').write_bytes(plistlib.dumps({
            'CFBundleExecutable': 'Wormwood', 'CFBundlePackageType': 'APPL',
            'CFBundleIdentifier': 'org.salamander.mirror.launch-check',
        }))
        (contents / 'Resources' / 'build-info.json').write_text('{"source_revision":"fixture"}')
        cls.launcher = contents / 'MacOS' / 'Wormwood'
        subprocess.run([
            'xcrun', 'clang', '-fobjc-arc', '-framework', 'Cocoa',
            str(Path(__file__).with_name('Launcher.m')), '-o', str(cls.launcher),
        ], check=True, capture_output=True)
        # Exercise the production persistence helpers in fresh Foundation-only
        # processes, without opening AppKit or reading/writing real preferences.
        helper = Path(cls.directory.name) / 'mod-selection.m'
        helper.write_text('''#define main mirror_application_main
#include %s
#undef main
int main(int argc, char **argv) {@autoreleasepool {
 NSString *user=[NSString stringWithUTF8String:argv[2]];
 NSString *assets=[NSString stringWithUTF8String:argv[3]];
 if(strcmp(argv[1],"save")==0){
  NSData *data=[[NSString stringWithUTF8String:argv[4]] dataUsingEncoding:NSUTF8StringEncoding];
  NSArray *values=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
  NSError *error=nil;if(!saveModSelection(values,user,&error))return 1;
 }
 NSDictionary *result=@{@"enabled":readModSelection(user,assets),@"path":modSelectionPath(user,assets)};
 NSData *output=[NSJSONSerialization dataWithJSONObject:result options:0 error:nil];
 [NSFileHandle.fileHandleWithStandardOutput writeData:output];return 0;
}}
''' % json.dumps(str(Path(__file__).with_name('Launcher.m').resolve())))
        cls.selection_helper = Path(cls.directory.name) / 'mod-selection'
        subprocess.run([
            'xcrun', 'clang', '-fobjc-arc', '-framework', 'Cocoa',
            str(helper), '-o', str(cls.selection_helper),
        ], check=True, capture_output=True)

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def inspect(self, overrides=None):
        environment = {key: value for key, value in os.environ.items()
                       if not key.startswith(('WORMWOOD_', 'MIRROR_'))}
        environment.update(overrides or {})
        completed = subprocess.run([str(self.launcher), '--inspect-launch'],
                                   env=environment, text=True, capture_output=True,
                                   check=True, timeout=10)
        return json.loads(completed.stdout)

    def selection(self, user, assets, values=None):
        args = [str(self.selection_helper), 'read' if values is None else 'save',
                str(user), str(assets)]
        if values is not None:
            args.append(json.dumps(values))
        result = subprocess.run(args, text=True, capture_output=True,
                                check=True, timeout=10)
        return json.loads(result.stdout)

    def test_packaged_selection_applies_before_mods_window_opens(self):
        with tempfile.TemporaryDirectory() as directory:
            user = Path(directory) / 'Mods'
            self.assertEqual(self.selection(user, self.assets), {
                'enabled': ['color-distortion'],
                'path': str(self.assets / 'Mods' / 'enabled.json'),
            })
            self.assertFalse(user.exists())

    def test_user_changes_persist_and_explicit_empty_disables_defaults(self):
        with tempfile.TemporaryDirectory() as directory:
            user = Path(directory) / 'Mods'
            self.selection(user, self.assets, ['second', 'color-distortion'])
            self.assertEqual(self.selection(user, self.assets), {
                'enabled': ['color-distortion', 'second'],
                'path': str(user / 'enabled.json'),
            })
            self.selection(user, self.assets, [])
            self.assertEqual(self.selection(user, self.assets)['enabled'], [])
            saved = json.loads((user / 'enabled.json').read_text())
            self.assertEqual(saved, {'schema_version': 1, 'enabled': []})

    def test_invalid_user_selection_does_not_reenable_bundled_mods(self):
        with tempfile.TemporaryDirectory() as directory:
            user = Path(directory) / 'Mods'
            user.mkdir()
            for value in ['{', '{"schema_version":2,"enabled":["color-distortion"]}',
                          '{"schema_version":1,"enabled":["bad,id"]}']:
                (user / 'enabled.json').write_text(value)
                self.assertEqual(self.selection(user, self.assets)['enabled'], [])

    def test_finder_uses_theatre_entry_and_persistent_user_paths(self):
        report = self.inspect()
        self.assertEqual(report['arguments'], ['--interactive', 'planet_surface', 'WebGPU'])
        self.assertEqual(report['engine'], str(self.app / 'Contents/MacOS/wormwood-engine'))
        self.assertEqual(report['configuration']['WORMWOOD_ASSET_ROOT'],
                         str(self.app / 'Contents/Resources/EngineAssets'))
        support = Path.home() / 'Library/Application Support/MirrorPrismals'
        self.assertEqual(report['user_root'], str(support / 'USER'))
        self.assertEqual(report['settings_path'], str(support / 'workstation-settings.json'))
        self.assertEqual(report['build']['source_revision'], 'fixture')
        self.assertEqual(report['configuration']['WORMWOOD_WORKSTATION_RETINA'], '0')
        self.assertEqual(report['configuration']['WORMWOOD_PERFORMANCE'], '0')
        user_mods = Path.home() / 'Library/Application Support/Mirror/Mods'
        selected = self.selection(user_mods, self.assets)
        self.assertEqual(report['configuration']['MIRROR_MODS'],
                         ','.join(selected['enabled']))
        self.assertEqual(report['configuration']['MIRROR_MOD_PATH'], str(user_mods))
        self.assertEqual(report['mod_selection_path'], selected['path'])

    def test_inherited_preview_paths_and_theme_cannot_replace_normal_state(self):
        report = self.inspect({'WORMWOOD_FULLSCREEN': '0',
                               'WORMWOOD_USER_ROOT': '/old-preview/user',
                               'WORMWOOD_SETTINGS_PATH': '/old-preview/settings.json',
                               'WORMWOOD_SETTINGS_DIRECTORY': '/old-preview/settings',
                               'WORMWOOD_THEME': 'old-preview-theme'})
        for key in ['WORMWOOD_FULLSCREEN', 'WORMWOOD_USER_ROOT',
                    'WORMWOOD_SETTINGS_PATH', 'WORMWOOD_SETTINGS_DIRECTORY',
                    'WORMWOOD_THEME']:
            self.assertNotIn(key, report['configuration'])
        support = Path.home() / 'Library/Application Support/MirrorPrismals'
        self.assertEqual(report['user_root'], str(support / 'USER'))
        self.assertEqual(report['settings_path'], str(support / 'workstation-settings.json'))
        self.assertEqual(report['arguments'], ['--interactive', 'planet_surface', 'WebGPU'])
        self.assertEqual(report['configuration']['WORMWOOD_WORKSTATION_REFERENCE_OPTICS'], '0')

    def test_normal_selection_is_not_replaced_by_inherited_feature_overrides(self):
        ordinary = self.inspect()
        inherited = self.inspect({'MIRROR_MODS': 'not-an-installed-package',
                                  'MIRROR_MOD_PATH': '/temporary/feature-profile'})
        for key in ['MIRROR_MODS', 'MIRROR_MOD_PATH']:
            self.assertEqual(inherited['configuration'][key], ordinary['configuration'][key])


if __name__ == '__main__':
    unittest.main()
