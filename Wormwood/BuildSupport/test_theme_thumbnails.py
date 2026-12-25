"""Regression tests for the bundled Settings and onboarding preview catalog."""
import json
import tempfile
import unittest
from pathlib import Path

from package_assets import validate_theme_thumbnails

THEMES = Path(__file__).resolve().parents[1]/'Art/AudioWorkstation/CardinalThemes'


class ThemeThumbnailTests(unittest.TestCase):
    def test_every_bundled_theme_has_a_decodable_preview(self):
        validate_theme_thumbnails(THEMES)

    def test_missing_new_theme_or_corrupt_preview_blocks_packaging(self):
        catalog = json.loads((THEMES/'thumbnails.catalog').read_text())
        with tempfile.TemporaryDirectory() as folder:
            theme_dir = Path(folder)
            (theme_dir/'New Theme.json').write_text('{}')
            path = theme_dir/'thumbnails.catalog'
            path.write_text(json.dumps(catalog))
            with self.assertRaisesRegex(ValueError, 'New Theme'):
                validate_theme_thumbnails(theme_dir)
            catalog['New Theme'] = 'not a PNG'
            path.write_text(json.dumps(catalog))
            with self.assertRaisesRegex(ValueError, 'New Theme'):
                validate_theme_thumbnails(theme_dir)
            catalog['New Theme'] = catalog['July']
            path.write_text(json.dumps(catalog))
            validate_theme_thumbnails(theme_dir)


if __name__ == '__main__':
    unittest.main()
