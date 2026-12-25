import importlib.util
from pathlib import Path, PurePosixPath
import tempfile
import unittest
from unittest import mock
import subprocess
import zipfile

spec = importlib.util.spec_from_file_location("export_source", Path(__file__).with_name("export_source.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class SourceRules(unittest.TestCase):
    def test_public_policy_is_staged_and_in_both_downloads(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for directory in ("Wormwood", "Prismals", "tools/mirror-release"):
                (root / directory).mkdir(parents=True)
            (root / "Wormwood/SECURITY.md").write_text("Report privately")
            module.stage(root, root / "public")
            self.assertEqual((root / "public/SECURITY.md").read_text(), "Report privately")
        for product, prefix in (("mirror", "Wormwood"), ("prismals", "Prismals")):
            rows = {f"{prefix}/Cargo.standalone.toml": ("t",0),
                    f"{prefix}/Cargo.standalone.lock": ("l",0), "SECURITY.md": ("p",0)}
            self.assertEqual(module.archive_members(product, rows)[prefix + "/SECURITY.md"], ("p",0))

    def repository_fixture(self, root):
        files = {"Wormwood/main.rs": "mirror", "Wormwood/Cargo.standalone.toml": "mirror manifest",
                 "Wormwood/Cargo.standalone.lock": "mirror lock", "Prismals/src/lib.rs": "prismals",
                 "Prismals/Cargo.standalone.toml": "mod manifest", "Prismals/Cargo.standalone.lock": "mod lock",
                 "Wormwood/Modding/API/src/lib.rs": "api"}
        for name, content in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        def git(*args):
            return subprocess.check_output(["git", "-C", str(root), *args], stderr=subprocess.DEVNULL).decode().strip()
        git("init", "-q")
        git("config", "user.name", "Source test")
        git("config", "user.email", "source-test@invalid.local")
        git("add", ".")
        git("commit", "-qm", "fixture")
        return git("rev-parse", "HEAD")

    def test_private_and_generated_trees_are_excluded(self):
        for name in ("Wormwood/USER/Workstation/Current.wormwood", "Wormwood/.git/config",
                     "Wormwood/output/Mirror.app/Contents/MacOS/wormwood", "Prismals/target/release/lib.dylib",
                     "Wormwood/.env.local", "Wormwood/Art/thing.blend1", "Wormwood/README.md",
                     "Wormwood/GAME_DESIGN.txt", "Prismals/LICENSE"):
            self.assertFalse(module.selected(PurePosixPath(name)), name)

    def test_assets_source_and_upstream_notices_are_preserved(self):
        for name in ("Wormwood/Art/scene.blend", "Prismals/Assets/Player/model.glb",
                     "Wormwood/Audio/native/CHUCK-LICENSE.GPL", "Wormwood/Audio/Plugins/vendor/clap/LICENSE",
                     "Wormwood/THIRD_PARTY_NOTICES.md", "Wormwood/Cargo.standalone.lock",
                     "Wormwood/Modding/StockEffects/cores/hyacinth-dsp/src/engines/data/ubiquitin.bin"):
            self.assertTrue(module.selected(PurePosixPath(name)), name)

    def test_prismals_source_has_only_its_shared_interface(self):
        rows = {"Prismals/src/lib.rs": ("p", 0), "Prismals/Cargo.toml": ("a", 0),
                "Prismals/Cargo.lock": ("b", 0), "Prismals/Cargo.standalone.toml": ("c", 0),
                "Prismals/Cargo.standalone.lock": ("d", 0),
                "Wormwood/Modding/API/src/lib.rs": ("api", 0),
                "Wormwood/main.rs": ("engine", 0), "Wormwood/Art/large.blend": ("art", 0)}
        result = module.archive_members("prismals", rows)
        self.assertEqual(result["Prismals/Cargo.toml"][0], "c")
        self.assertIn("Prismals/Dependencies/mirror-mod-api/src/lib.rs", result)
        self.assertFalse(any(name.startswith("Wormwood/") for name in result))

    def test_missing_template_fails_instead_of_broken_source(self):
        with self.assertRaisesRegex(ValueError, "standalone build input"):
            module.archive_members("mirror", {"Wormwood/main.rs": ("a", 0)})

    def test_source_mutated_after_inventory_leaves_no_archives(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "repo"
            root.mkdir()
            commit = self.repository_fixture(root)
            output = Path(directory) / "artifacts"
            original = module.archive_members
            def change_second_product(product, tracked):
                if product == "prismals":
                    # Same byte length proves this check validates content,
                    # rather than only size or a fresh mutable-file digest.
                    (root / "Prismals/src/lib.rs").write_text("mutated!")
                return original(product, tracked)
            with mock.patch.object(module, "archive_members", side_effect=change_second_product):
                with self.assertRaisesRegex(ValueError, "changed while archiving"):
                    module.archives(root, commit, "test", output)
            self.assertFalse(list(output.glob("*.zip")))
            self.assertFalse(list(output.glob("*.partial")))
            self.assertFalse((output.parent / "source-artifacts.json").exists())

    def test_archives_are_deterministic_and_preserve_original_provenance(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "repo"
            root.mkdir()
            commit = self.repository_fixture(root)
            first = module.archives(root, commit, "test", Path(directory) / "one")
            second = module.archives(root, commit, "test", Path(directory) / "two")
            self.assertEqual([row["sha256"] for row in first], [row["sha256"] for row in second])
            for row in first:
                with zipfile.ZipFile(Path(directory) / "one" / row["filename"]) as archive:
                    self.assertIsNone(archive.testzip())
                self.assertEqual(row["source_commit"], commit)


if __name__ == "__main__":
    unittest.main()
