import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from package_assets import stage_drum_pads


class DrumPadAssetsTests(unittest.TestCase):
    def test_copies_runtime_bank_without_authoring_or_preview_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)/'source'
            source = root/'Art/AudioWorkstation/DrumPads'
            source.mkdir(parents=True)
            pixels = bytes(256*256*4)
            manifest = {'schema': 1, 'width': 256, 'height': 256, 'colors': 8, 'states': 3,
                        'images_sha256': hashlib.sha256(pixels).hexdigest(),
                        'entries': [{'color': c, 'state': s, 'offset': 0, 'width': 256, 'height': 256}
                                    for c in range(8) for s in range(3)]}
            (source/'manifest.json').write_text(json.dumps(manifest))
            (source/'images.rgba8').write_bytes(pixels)
            (source/'DrumPads.blend').write_bytes(b'authoring')
            (source/'preview.png').write_bytes(b'preview')
            output = Path(tmp)/'package'
            stage_drum_pads(root, output)
            self.assertEqual(sorted(p.name for p in (output/'Art/AudioWorkstation/DrumPads').iterdir()),
                             ['images.rgba8', 'manifest.json'])
            (source/'images.rgba8').write_bytes(pixels[:-4])
            with self.assertRaisesRegex(ValueError, 'incomplete'):
                stage_drum_pads(root, Path(tmp)/'bad-package')
            self.assertFalse((Path(tmp)/'bad-package').exists())


if __name__ == '__main__':
    unittest.main()
