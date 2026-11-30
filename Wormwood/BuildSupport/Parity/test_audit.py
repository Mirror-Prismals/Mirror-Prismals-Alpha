import unittest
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

if __name__ == "__main__": unittest.main()
