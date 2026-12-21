//! Standalone development UI module; built with rustc, without the engine.
//! AGENTS: Do not build/publish this hot-reload module unless the user explicitly
//! asks to use hot reloading. Ordinary changes use ./Build.command.
#![allow(dead_code)]
#[path="PanelMotion.rs"] mod panel_motion;
// This isolated development harness exercises the desktop protocol.
const TOUCH_LAYOUT: bool = false;
#[path="PanelLayoutCore.rs"] mod panel_layout_core;
#[path="ReloadProtocol.rs"] mod reload_protocol;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wormwood_ui_layout_v1(version:u32, request:*const reload_protocol::Request, reply:*mut reload_protocol::Reply)->i32 {
    if version!=reload_protocol::VERSION || request.is_null() || reply.is_null() {return 1;}
    match std::panic::catch_unwind(||unsafe{(&*request).evaluate()}) {
        Ok(Ok(value))=>{unsafe{reply.write(value)};0}, _=>2,
    }
}
