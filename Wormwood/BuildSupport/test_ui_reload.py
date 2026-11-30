"""Coordinator regressions. No application, project, or real publish directory."""
import contextlib
import io
from pathlib import Path
import tempfile
import subprocess
import sys
import unittest
from unittest.mock import patch
import ui_reload as reload

class CoordinatorTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        (self.root / 'Workstation').mkdir()
        for name in reload.SOURCES:
            (self.root / 'Workstation' / name).write_text(name)
        self.patches = [patch.object(reload, 'ROOT', self.root),
                        patch.object(reload, 'DIRECTORY', self.root / 'output/hot-reload')]
        for item in self.patches:
            item.start()
        self.addCleanup(self.temp.cleanup)
        for item in self.patches:
            self.addCleanup(item.stop)

    def compiler(self, arguments, **kwargs):
        if arguments[0] == 'rustc':
            Path(arguments[-1]).write_bytes(b'fixture library')

    def build(self, compiler=None):
        with patch.object(reload.subprocess, 'check_output', return_value=b'rustc fixture'), \
             patch.object(reload.subprocess, 'run', side_effect=compiler or self.compiler), contextlib.redirect_stdout(io.StringIO()):
            return reload.build()

    def test_build_lock_serializes_independent_processes(self):
        code = """import sys
sys.path.insert(0, sys.argv[1])
from pathlib import Path
from build_lock import build_lock
print('waiting', flush=True)
with build_lock(Path(sys.argv[2])):
    print('acquired', flush=True)
"""
        with reload.build_lock(self.root):
            child = subprocess.Popen([sys.executable, '-c', code, str(Path(reload.__file__).parent), str(self.root)], stdout=subprocess.PIPE, text=True)
            try:
                self.assertEqual(child.stdout.readline().strip(), 'waiting')
                with self.assertRaises(subprocess.TimeoutExpired):
                    child.communicate(timeout=0.15)
            except BaseException:
                child.kill()
                child.communicate()
                raise
        output, _ = child.communicate(timeout=5)
        self.assertEqual(child.returncode, 0)
        self.assertIn('acquired', output)

    def test_failed_build_preserves_current_publication(self):
        first = self.build()
        (self.root / 'Workstation/PanelLayoutCore.rs').write_text('new source')
        with self.assertRaises(RuntimeError):
            self.build(lambda *a, **k: (_ for _ in ()).throw(RuntimeError('compile failed')))
        self.assertEqual(reload.read_json(reload.DIRECTORY / 'current.json')['generation'], first)
        self.assertEqual(reload.read_json(reload.DIRECTORY / 'build-status.json')['state'], 'failed')

    def test_mid_build_edit_discards_stale_result(self):
        first_snapshot = reload.snapshot()
        stale = None
        calls = 0
        def compiler(arguments, **kwargs):
            nonlocal calls
            self.compiler(arguments, **kwargs)
            if arguments[0] == 'rustc':
                calls += 1
                if calls == 1:
                    (self.root / 'Workstation/PanelLayoutCore.rs').write_text('newer source')
        result = self.build(compiler)
        with patch.object(reload.subprocess, 'check_output', return_value=b'rustc fixture'):
            stale = reload.identity(first_snapshot)
        self.assertNotEqual(stale, result)
        self.assertEqual(calls, 2)
        self.assertFalse((reload.DIRECTORY / f'ui-{stale}.dylib').exists())

    def test_history_is_bounded_and_same_generation_skips_compile(self):
        for i in range(5):
            (self.root / 'Workstation/PanelLayoutCore.rs').write_text(str(i))
            last = self.build()
        self.assertEqual(len(list(reload.DIRECTORY.glob('ui-*.dylib'))), 3)
        self.assertEqual(self.build(lambda *a, **k: self.fail('unnecessary rebuild')), last)

if __name__ == '__main__':
    unittest.main()
