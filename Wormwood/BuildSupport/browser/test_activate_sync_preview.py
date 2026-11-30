import hashlib, importlib.util, io, json, tarfile, tempfile, unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('activation',Path(__file__).with_name('activate_sync_preview.py'));activation=importlib.util.module_from_spec(spec);spec.loader.exec_module(activation)
class ActivationTests(unittest.TestCase):
 def test_verified_update_does_not_mutate_hardlinked_base_or_public_root(self):
  with tempfile.TemporaryDirectory() as folder:
   root=Path(folder);public=root/'public';state=root/'state';state.mkdir();base=public/'releases'/('a'*20);base.mkdir(parents=True);(public/'sync-preview').mkdir();(public/'sync-preview/index.html').write_text('old preview');(public/'index.html').write_text('public root');(base/'same').write_bytes(b'same');(base/'changed').write_bytes(b'old');(base/'retired').write_bytes(b'retired')
   files={'same':b'same','changed':b'new','added':b'added'};manifest={'base_release':'a'*20,'preview_release':'b'*20,'files':{k:hashlib.sha256(v).hexdigest() for k,v in files.items()},'changed':['changed','added']};m=root/'manifest.json';m.write_text(json.dumps(manifest));archive=root/'delta.tar.gz'
   with tarfile.open(archive,'w:gz') as tar:
    for name,value in [('changed',b'new'),('added',b'added'),('preview-index.html',b'<base href="/releases/'+b'b'*20+b'/">')]:
     info=tarfile.TarInfo(name);info.size=len(value);tar.addfile(info,io.BytesIO(value))
   result=activation.activate(m,archive,public,state);self.assertTrue(result['public_root_unchanged']);self.assertEqual((base/'changed').read_bytes(),b'old');self.assertTrue((base/'retired').exists());self.assertEqual((public/'index.html').read_text(),'public root');self.assertFalse((public/'releases'/('b'*20)/'retired').exists())
 def test_unsafe_paths_rejected(self):
  for name in ('../escape','/absolute','a/../b','a\\b','a//b','./a'):
   with self.assertRaises(ValueError):activation.relative(name)
if __name__=='__main__':unittest.main()
