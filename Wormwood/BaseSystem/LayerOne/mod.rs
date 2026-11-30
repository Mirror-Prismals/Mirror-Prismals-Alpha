#[path = "GraphicsConnectionSystem.rs"]
pub(crate) mod graphics_connection_system;
#[cfg(not(target_arch="wasm32"))]
#[path = "JackConnectionSystem.rs"]
pub(crate) mod jack_connection_system;
#[cfg(target_arch="wasm32")]
#[path="../../Platform/Browser/Audio.rs"]
pub(crate) mod jack_connection_system;
#[path = "NativeInventorySystem.rs"]
pub(crate) mod native_inventory_system;

#[path = "IOSAudioConnectionSystem.rs"]
pub(crate) mod ios_audio_connection_system;

#[path = "OGCConnectionSystem.rs"]
pub(crate) mod ogc_connection_system;

#[path = "ChuckConnectionSystem.rs"]
pub(crate) mod chuck_connection_system;

#[path = "PluginConnectionSystem.rs"]
pub(crate) mod plugin_connection_system;
