#[path = "BaseEntity.rs"]
mod base_entity;
#[path = "BaseSystem/mod.rs"]
mod base_system;
#[path = "Host/mod.rs"]
mod host;
#[path = "Physics/mod.rs"]
mod physics;
#[path = "Terrain/mod.rs"]
pub(crate) mod terrain;

#[path = "Platform/Desktop.rs"]
mod desktop;
#[path = "Platform/WorldLoading.rs"]
pub(crate) mod world_loading;
#[path = "Platform/Profile.rs"]
pub(crate) mod platform_profile;
#[path = "Platform/Pointer.rs"]
pub(crate) mod platform_pointer;
#[path = "Platform/TitleMenu.rs"]
pub(crate) mod title_menu;
#[path = "Platform/PauseMenu.rs"]
pub(crate) mod pause_menu;
#[path="Worlds/mod.rs"]
pub(crate) mod worlds;
pub fn run_cli(args: &[String]) -> Result<(), String> {
    // Join renderer workers before main returns (including failed startup),
    // rather than from main-thread TLS during operating-system teardown.
    let _workers = base_system::layer_four::appearance_system::ThreadWorkerScope;
    desktop::run(args)
}

#[path = "Platform/iOS/Bridge.rs"]
mod ios_bridge;
#[cfg(any(target_os="ios",test))]
#[path="Platform/iOS/Touch.rs"]
mod ios_touch;

#[path = "Water/mod.rs"]
pub(crate) mod water;
#[path = "Vegetation/mod.rs"]
pub(crate) mod vegetation;
#[path = "Audio/mod.rs"]
pub(crate) mod audio;
#[path = "Render/Water/data.rs"]
pub(crate) mod water_render_data;

#[path="Render/SceneAssets.rs"]
pub(crate) mod scene_assets;
#[path="Render/Limits.rs"]
pub(crate) mod scene_limits;

#[path = "Workstation/mod.rs"]
pub(crate) mod workstation;

#[path = "Theatre/mod.rs"]
pub(crate) mod theatre;

#[path = "Phone/mod.rs"]
pub(crate) mod phone;

#[path="Modding/mod.rs"]
pub(crate) mod modding;

#[cfg(target_os="wasi")]
#[path="Platform/Browser/Bridge.rs"]
mod browser_bridge;

#[path="Platform/Runtime.rs"]
pub(crate) mod platform_runtime;
#[path="Platform/Summer.rs"]
pub(crate) mod timeline_summer;

#[path = "Platform/Instances.rs"]
pub mod instances;

#[cfg(any(target_os="macos",target_os="ios"))]
#[path="Modding/StockDsp.rs"]
pub(crate) mod stock_dsp;

#[cfg(target_os="macos")]
#[path="Platform/InstanceLauncher.rs"]
mod instance_launcher;

#[cfg(any(target_os = "macos",target_os = "ios"))]
#[path = "Modding/StockHost.rs"]
pub(crate) mod stock_host;

#[cfg(target_os="ios")]
#[path="Modding/MobileStockChain.rs"]
pub(crate) mod mobile_stock_chain;

#[path="Platform/NativeServices.rs"]
pub(crate) mod native_services;

#[path="Platform/StockPanel.rs"]
pub(crate) mod stock_panel_service;
