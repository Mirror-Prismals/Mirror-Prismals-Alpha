"""Regression coverage for Mach-O identity vs dependency discovery."""
import ast
from pathlib import Path
import unittest

class RuntimeDependencies(unittest.TestCase):
    def discover(self, identity, listing):
        tree=ast.parse(Path(__file__).with_name('bundle_runtime.py').read_text())
        function=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=='dependencies')
        def run(tool,operation,path):
            return identity if operation=='-D' else listing
        scope={'run':run}
        exec(compile(ast.Module(body=[function],type_ignores=[]),'<runtime-dependencies>','exec'),scope)
        return scope['dependencies'](Path('/installed/jack_coreaudio.so'))

    def test_driver_build_tree_identity_is_not_a_second_library(self):
        result=self.discover('/installed/jack_coreaudio.so:\n/build/jack_coreaudio.so',
            '/installed/jack_coreaudio.so:\n\t/build/jack_coreaudio.so (compatibility version 0.0.0)\n\t/prefix/lib/libjackserver.dylib (compatibility version 0.1.0)\n\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0)')
        self.assertEqual(result,['/prefix/lib/libjackserver.dylib','/usr/lib/libSystem.B.dylib'])

    def test_executable_keeps_every_actual_dependency(self):
        self.assertEqual(self.discover('/installed/jackd:',
            '/installed/jackd:\n\t/prefix/lib/libjackserver.dylib (compatibility version 0.1.0)'),
            ['/prefix/lib/libjackserver.dylib'])

if __name__=='__main__':unittest.main()
