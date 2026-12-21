import unittest
import tempfile
from pathlib import Path
import audit

class AuditTests(unittest.TestCase):
    def test_multiline_nested_attributes_and_cfg_expression(self):
        text = '#[cfg(any(target_os = "macos",\n all(unix,not(target_os="ios"))))]\nfn f() {if cfg!(target_arch="wasm32") {}}'
        found = list(audit.gates(text))
        self.assertEqual(len(found),2)
        self.assertEqual(found[1]["expression"],'target_arch="wasm32"')

    def test_comments_and_nonplatform_test_gates_do_not_count(self):
        self.assertEqual(list(audit.gates('// cfg!(target_os="macos")\n/* #[cfg(unix)] */\n#[cfg(test)] fn t(){}')),[])

    def test_source_examples_are_not_platform_gates(self):
        self.assertEqual(list(audit.gates('let a = "cfg!(unix)"; let b = r#"#[cfg(target_os="macos")]"#;')),[])

    def test_comments_inside_raw_source_do_not_hide_later_real_gates(self):
        text='let a=r#"word " // raw text\n cfg!(unix)"#;\n#[cfg(target_os="linux")] fn f(){}'
        found=list(audit.gates(text))
        self.assertEqual(len(found),1)
        self.assertEqual(found[0]['expression'],'target_os="linux"')

    def test_extra_identical_gate_is_detected_and_removal_allowed(self):
        gate = {"path":"Workstation/Test.rs","kind":"attribute","expression":'target_os="macos"'}
        ledger = {"gates":[{**gate,"count":1}]}
        self.assertFalse(audit.additions([],ledger))
        self.assertFalse(audit.additions([gate],ledger))
        self.assertEqual(list(audit.additions([gate,gate],ledger).values()),[1])

    def test_new_directory_and_runtime_dispatch_are_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root/"Future").mkdir()
            (root/"Future/Tool.rs").write_text(
                'if CURRENT == Target::Windows {}\n'
                'if std::env::consts::OS == "macos" {}\n'
                'if cfg ! (target_os = "windows") {}\n'
                '#![cfg(unix)]')
            (root/"target").mkdir()
            (root/"target/generated.rs").write_text("#[cfg(unix)]")
            items = audit.inventory(root)
            self.assertEqual([g["line"] for g in items],[1,2,3,4])
            self.assertEqual(len(audit.additions(items,{"gates":[]})),4)

    def test_retired_os_branch_cannot_be_spent_on_new_shared_ui(self):
        key = {"path":"Workstation/Settings.rs","kind":"expression","expression":'target_os="macos"'}
        self.assertTrue(audit.additions([key],{"gates":[{**key,"count":9}]}))

    def test_synthetic_profiles_do_not_exempt_the_rest_of_the_file(self):
        text = ('#[cfg(test)] mod tests { fn t(){ let t=Target::Windows; let s="}"; } }\n'
                '// Target::MacOS\nlet s=r#"Target::Windows"#;\n'
                'if CURRENT == Alias::MacOS {}')
        items = list(audit.gates(text,runtime=True))
        self.assertEqual(items,[{"line":4,"kind":"runtime","expression":"Alias::MacOS"}])

    def test_reviewed_symbols_do_not_reset_existing_debt(self):
        g = {"path":"Platform/NativeServices.rs","kind":"attribute","expression":"unix"}
        ledger={"gates":[{**g,"count":2},{**g,"count":1,"justification":"adapter"}]}
        self.assertFalse(audit.additions([g]*3,ledger))
        self.assertEqual(list(audit.additions([g]*4,ledger).values()),[1])

    def test_platform_environment_probe_requires_adapter(self):
        text = 'let os = option_env!("CARGO_CFG_TARGET_OS"); let help = r#"env!("TARGET")"#;'
        self.assertEqual([g["expression"] for g in audit.gates(text,runtime=True)],["CARGO_CFG_TARGET_OS"])

    def test_source_identity_includes_extra_code_and_excludes_generated_binaries(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            def identity():
                files={}
                audit.inventory(root, files)
                return audit.fingerprint(files)
            code = root/"ui.rs"
            code.write_text("fn first(){}")
            before = identity()
            (root/"target").mkdir()
            (root/"target/cache.rs").write_text("generated")
            self.assertEqual(before,identity())
            code.write_text("fn second(){}")
            self.assertNotEqual(before,identity())
            code.write_text("fn first(){}")
            (root/"extra.wgsl").write_text("more source")
            self.assertNotEqual(before,identity())

if __name__ == "__main__": unittest.main()
