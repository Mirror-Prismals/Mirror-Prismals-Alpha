//! Compatibility hooks only; the optional Prismals package owns the crab.
use crate::host::Host;
use serde_json::Value;
#[derive(Default)]
pub(crate) struct State;
impl State {
    pub(crate) fn dispatch(&mut self, host: &mut Host, hook: &str, input: &Value) -> Result<Value, String> {
        let mut input = input.clone();
        if hook == "Step" {
            input["water_enabled"] = Value::Bool(host.system_enabled("WaterSystem"));
        }
        host.mod_call("prismals", &format!("SilverSpiderCrabSystem.{hook}"), &input)
    }
}
