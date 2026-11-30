import ast,os,pathlib,subprocess,tempfile,unittest
class RuntimeOverrides(unittest.TestCase):
 def test_generated_wrapper_defaults_and_preserves_jack_overrides(self):
  source=pathlib.Path(__file__).with_name('bundle_runtime.py').read_text()
  tree=ast.parse(source)
  call=next(n for n in ast.walk(tree) if isinstance(n,ast.Call) and isinstance(n.func,ast.Attribute) and isinstance(n.func.value,ast.Name) and n.func.value.id=='launcher' and n.func.attr=='write_text')
  roots=[pathlib.Path('/glfw'),pathlib.Path('/wgpu'),pathlib.Path('/jack')]
  mapping={r:pathlib.Path(n) for r,n in zip(roots,['libglfw.dylib','libwgpu.dylib','libjack.dylib'])}
  text=eval(compile(ast.Expression(call.args[0]),'<wrapper>','eval'),{'mapping':mapping,'roots':roots})
  with tempfile.TemporaryDirectory() as tmp:
   base=pathlib.Path(tmp)/'Contents';(base/'MacOS').mkdir(parents=True);wrapper=base/'MacOS/Wormwood';wrapper.write_text(text)
   native=base/'MacOS/Wormwood-native';native.write_text('#!/bin/sh\nprintf "%s\\n" "$WORMWOOD_JACK_LIBRARY" "$WORMWOOD_JACKD" "$JACK_DRIVER_DIR" "$JACK_INTERNAL_DIR" "$WORMWOOD_OPUS_LIBRARY"\n');native.chmod(0o755)
   env={k:v for k,v in os.environ.items() if k not in ['WORMWOOD_JACK_LIBRARY','WORMWOOD_JACKD','JACK_DRIVER_DIR','JACK_INTERNAL_DIR','WORMWOOD_OPUS_LIBRARY']}
   lines=subprocess.check_output(['sh',str(wrapper)],env=env,text=True).splitlines();self.assertEqual(lines[0],str(base/'Frameworks/libjack.dylib'));self.assertEqual(lines[4],str(base/'Frameworks/libopus.0.dylib'))
   overrides={'WORMWOOD_JACK_LIBRARY':'/custom/libjack.dylib','WORMWOOD_JACKD':'/custom/jackd','JACK_DRIVER_DIR':'/drivers','JACK_INTERNAL_DIR':'/internal','WORMWOOD_OPUS_LIBRARY':'/custom/libopus.dylib'}
   self.assertEqual(subprocess.check_output(['sh',str(wrapper)],env={**env,**overrides},text=True).splitlines(),list(overrides.values()))
if __name__=='__main__':unittest.main()
