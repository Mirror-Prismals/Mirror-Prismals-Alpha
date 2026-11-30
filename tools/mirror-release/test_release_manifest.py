import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("release_manifest", Path(__file__).with_name("release_manifest.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ReleaseManifestTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.commit = "a" * 40
        self.rows = []
        for product in ["mirror", "prismals"]:
            name = f"{product}-source.zip"
            (self.root / name).write_bytes(product.encode())
            self.rows.append(dict(product=product, kind="source", platform="source", filename=name))

    def build(self):
        return module.manifest(self.root, "alpha-2026.11.30", self.commit, self.rows)

    def test_hashes_both_source_packages_and_binds_revision(self):
        result = self.build()
        self.assertEqual(len(result["artifacts"]), 2)
        self.assertTrue(all(r["source_commit"] == self.commit for r in result["artifacts"]))
        self.assertEqual(result["artifacts"][0]["sha256"], module.digest(self.root / "mirror-source.zip"))

    def test_rejects_changed_previously_validated_asset(self):
        self.rows[0]["sha256"] = "f" * 64
        with self.assertRaisesRegex(ValueError, "changed since validation"):
            self.build()

    def test_rejects_cross_revision_asset(self):
        self.rows[0]["source_commit"] = "b" * 40
        with self.assertRaisesRegex(ValueError, "different source"):
            self.build()

    def test_rejects_path_escape_and_duplicates(self):
        self.rows[0]["filename"] = "../private.zip"
        with self.assertRaisesRegex(ValueError, "Unsafe"):
            self.build()
        self.rows[0]["filename"] = "mirror-source.zip"
        self.rows.append(dict(self.rows[0]))
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.build()


if __name__ == "__main__":
    unittest.main()
