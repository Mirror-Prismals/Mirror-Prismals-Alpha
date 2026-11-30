import importlib.util
from pathlib import Path, PurePosixPath
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("export_source", Path(__file__).with_name("export_source.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class SourceRules(unittest.TestCase):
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


if __name__ == "__main__":
    unittest.main()
