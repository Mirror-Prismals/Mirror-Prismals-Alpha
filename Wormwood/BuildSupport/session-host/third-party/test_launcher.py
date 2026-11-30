import contextlib,importlib.util,io,json,stat,tempfile,unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('plugin_launcher',Path(__file__).resolve().parents[1]/'launch_plugin_test.py')
launcher=importlib.util.module_from_spec(spec);spec.loader.exec_module(launcher)
class LauncherTests(unittest.TestCase):
 def test_argument_defaults_and_explicit_paths(self):
  defaults=launcher.parse_args([]);self.assertIsNone(defaults.project);self.assertIsNone(defaults.plugin_root);self.assertEqual(defaults.seconds,86400)
  chosen=launcher.parse_args(['--project','selected.wormwood','--plugin-root','selected-user','--no-browser','--seconds','10'])
  self.assertEqual(chosen.project,Path('selected.wormwood'));self.assertEqual(chosen.plugin_root,Path('selected-user'));self.assertTrue(chosen.no_browser)
  with contextlib.redirect_stderr(io.StringIO()),self.assertRaises(SystemExit):launcher.parse_args(['--seconds','0'])
 def test_custom_project_copy_preserves_content_and_source(self):
  with tempfile.TemporaryDirectory() as d:
   source=Path(d)/'source.wormwood';destination=Path(d)/'copy.wormwood';data={'version':1,'plugins':[{'saved_state':[1,2,3]}],'clips':{'untouched':{'length':2}}};source.write_text(json.dumps(data));before=source.read_bytes()
   launcher.prepare_project(source,destination)
   self.assertEqual(source.read_bytes(),before);self.assertEqual(json.loads(destination.read_text()),data);self.assertEqual(stat.S_IMODE(destination.stat().st_mode),0o600)
   with self.assertRaises(FileExistsError):launcher.prepare_project(source,destination)
 def test_default_fixture_extension_only_changes_copy(self):
  with tempfile.TemporaryDirectory() as d:
   source=Path(d)/'source';copy=Path(d)/'copy';data={'version':1,'clips':{'audio-clip':{'content':{'Audio':{'duration':1}}},'midi-clip':{'content':{'Midi':{'quarters':2,'notes':[{'length':1}]}}}}};source.write_text(json.dumps(data));before=source.read_bytes()
   launcher.prepare_project(source,copy,True);self.assertEqual(source.read_bytes(),before);self.assertEqual(json.loads(copy.read_text())['clips']['audio-clip']['content']['Audio']['duration'],60)
 def test_invalid_and_oversized_projects_are_rejected(self):
  with tempfile.TemporaryDirectory() as d:
   source=Path(d)/'source';copy=Path(d)/'copy';source.write_text('bad')
   with self.assertRaises(ValueError):launcher.prepare_project(source,copy)
   source.write_text('{"version":2}')
   with self.assertRaises(ValueError):launcher.prepare_project(source,copy)
   with source.open('wb') as f:f.truncate(launcher.MAX_PROJECT_BYTES+1)
   with self.assertRaises(ValueError):launcher.prepare_project(source,copy)
   self.assertFalse(copy.exists())
if __name__=='__main__':unittest.main()
